//! Display-only segmentation for approximate One Word mode.
//! The Windows system ICU word iterator keeps UTF-16 boundaries and uses its
//! offline CJK dictionaries. It supplies NO playback timestamps or source
//! evidence; original text/marks and ordinary line-estimation stay unchanged.
use super::{Token,estimate_tokens,token_weight};
use std::{cell::RefCell,collections::VecDeque,ffi::{c_char,c_void},rc::Rc,sync::OnceLock};
use windows::core::{w,PCSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress,LoadLibraryExW,LOAD_LIBRARY_SEARCH_SYSTEM32};

const MAX_TEXT:usize=16*1024;
const CACHE_ROWS:usize=16;
fn cjk(c:char)->bool {
    matches!(c as u32,0x3040..=0x30ff|0x3100..=0x312f|0x31a0..=0x31bf|
        0x31f0..=0x31ff|0x3400..=0x4dbf|0x4e00..=0x9fff|0xf900..=0xfaff|
        0xff66..=0xff9d|0x1b000..=0x1b12f|0x20000..=0x323af)
}
fn kana(c:char)->bool {
    matches!(c as u32,0x3040..=0x30ff|0x31f0..=0x31ff|0xff66..=0xff9d|0x1b000..=0x1b12f)
}
pub(super) fn needs_cjk(text:&str)->bool {
    if text.len()>MAX_TEXT || text.is_ascii(){return false}
    // Keep ordinary whitespace-delimited multilingual lines exactly as before.
    text.split_whitespace().any(|chunk|chunk.chars().any(cjk) &&
        chunk.chars().filter(|c|c.is_alphanumeric()).nth(1).is_some())
}

type Open=unsafe extern "C" fn(i32,*const c_char,*const u16,i32,*mut i32)->*mut c_void;
type Close=unsafe extern "C" fn(*mut c_void);
type Next=unsafe extern "C" fn(*mut c_void)->i32;
struct Icu {open:Open,close:Close,first:Next,next:Next,status:Next}
fn icu()->Option<&'static Icu> {
    static API:OnceLock<Option<Icu>>=OnceLock::new();
    API.get_or_init(||unsafe {
        // Only the Windows inbox DLL, never a downloaded library or app-local
        // DLL. Retain its module reference for the process lifetime.
        let module=LoadLibraryExW(w!("icu.dll"),None,LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        macro_rules! sym {($name:literal,$ty:ty)=>{
            std::mem::transmute::<unsafe extern "system" fn()->isize,$ty>(
                GetProcAddress(module,PCSTR(concat!($name,"\0").as_ptr()))?)
        }}
        Some(Icu{open:sym!("ubrk_open",Open),close:sym!("ubrk_close",Close),
            first:sym!("ubrk_first",Next),next:sym!("ubrk_next",Next),
            status:sym!("ubrk_getRuleStatus",Next)})
    }).as_ref()
}
struct Breaks<'a> {api:&'a Icu,handle:*mut c_void}
impl Drop for Breaks<'_> {
    fn drop(&mut self){unsafe{(self.api.close)(self.handle);}}
}

fn dictionary_tokens(text:&str)->Option<Vec<Token>> {
    let api=icu()?;
    let wide:Vec<u16>=text.encode_utf16().collect();
    let len=i32::try_from(wide.len()).ok()?;
    let locale=if text.chars().any(kana){b"ja\0"}else{b"zh\0"};
    let mut error=0i32;
    // UBRK_WORD=1. Positive UErrorCode is a failure; negative is a warning.
    let handle=unsafe{(api.open)(1,locale.as_ptr().cast(),wide.as_ptr(),len,&mut error)};
    if handle.is_null(){return None}
    let iter=Breaks{api,handle};
    if error>0||unsafe{(api.first)(iter.handle)}!=0{return None}
    let mut start=0usize;
    let mut ranges:Vec<(usize,usize)>=Vec::new();
    let mut prefix=None;
    loop {
        let n=unsafe{(api.next)(iter.handle)};
        if n == -1 {break}
        let end=usize::try_from(n).ok()?;
        if end<=start||end>wide.len(){return None}
        // ICU boundaries remain in UTF-16 units. Reject a boundary that
        // would split a supplementary Unicode character.
        let piece=String::from_utf16(&wide[start..end]).ok()?;
        if piece.chars().any(char::is_whitespace) {
            prefix=None;
        }else if unsafe{(api.status)(iter.handle)}>=100 ||
            piece.chars().any(char::is_alphanumeric) {
            ranges.push((prefix.take().unwrap_or(start),end));
        }else if let Some(last)=ranges.last_mut().filter(|r|r.1==start) {
            // Adjacent punctuation/emoji stays with the same displayed unit.
            // Isolated punctuation between spaces is not a sung word.
            last.1=end;
        }else{
            prefix.get_or_insert(start);
        }
        start=end;
    }
    if start!=wide.len(){return None}
    let mut weight=0;
    let mut out=Vec::with_capacity(ranges.len());
    for (from,to) in ranges {
        let token=String::from_utf16(&wide[from..to]).ok()?;
        if !token.chars().any(char::is_alphanumeric){continue}
        weight+=token_weight(&token);
        out.push(Token{from,to,weight});
    }
    (!out.is_empty()).then_some(out)
}

thread_local! {
    static CACHE:RefCell<VecDeque<(String,Rc<[Token]>)>>=const{RefCell::new(VecDeque::new())};
}
/// Bounded, per-render-thread cache keyed by the actual source text, not its
/// track name or language. A translation replaces text and cannot reuse older
/// ranges. The regional line-only path also avoids allocating on each frame.
/// Unsupported inbox ICU versions retain the existing safe whitespace fallback.
pub(super) fn cached(text:&str)->Option<Rc<[Token]>> {
    if text.len()>MAX_TEXT{return None}
    CACHE.with(|state| {
        let mut rows=state.borrow_mut();
        if let Some(i)=rows.iter().position(|(key,_)|key==text) {
            let item=rows.remove(i).unwrap();
            let tokens=item.1.clone();
            rows.push_front(item);
            return Some(tokens)
        }
        let tokens:Rc<[Token]>=if needs_cjk(text) {
            dictionary_tokens(text).unwrap_or_else(||estimate_tokens(text))
        }else{estimate_tokens(text)}.into();
        rows.push_front((text.to_owned(),tokens.clone()));
        rows.truncate(CACHE_ROWS);
        Some(tokens)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::parse_lrc;
    fn actual(text:&str,tokens:&[Token])->Vec<String> {
        let wide:Vec<_>=text.encode_utf16().collect();
        tokens.iter().map(|t|String::from_utf16(&wide[t.from..t.to]).unwrap()).collect()
    }
    #[test]
    fn unspaced_ja_zh_words_move_without_source_evidence() {
        for text in ["今日は良い天気です。","我们明天一起去公园。"] {
            let l=parse_lrc(&format!("[00:01]{text}\n[00:04]"));
            assert!(!l.has_original_words() && l.coverage()==0);
            let tokens=cached(text).unwrap();
            assert!(tokens.len()>=3,"{text}: {:?}",actual(text,&tokens));
            assert_eq!(tokens.last().unwrap().to,text.encode_utf16().count());
            let mut observed=Vec::new();
            for at in (1000..4000).step_by(5) {
                let (shown,c)=l.cue_by_mode(at,4000,0);
                assert_eq!(shown,Some(text)); // ordinary source row untouched
                let estimate=l.approximate_word(at,4000,shown.unwrap(),c).unwrap();
                assert!(!estimate.timed_words);
                if let Some(pair)=estimate.word{
                    if observed.last()!=Some(&pair){observed.push(pair);}
                }
            }
            assert_eq!(observed,tokens.iter().map(|t|(t.from,t.to)).collect::<Vec<_>>());
            assert!(!l.has_original_words() && l.coverage()==0);
        }
    }

    #[test]
    fn mixed_cjk_boundaries_keep_combining_marks_emoji_and_punctuation() {
        let text="Cafe\u{301}「東京」👩\u{200d}💻明天！";
        let tokens=cached(text).unwrap();
        let words=actual(text,&tokens);
        assert!(words.len()>=3,"{words:?}");
        assert!(words.iter().any(|w|w.contains("Cafe\u{301}")));
        assert_eq!(words.concat(),text);
        assert!(words.last().unwrap().ends_with('！'));
        assert!(words.iter().any(|w|w.contains("👩\u{200d}💻")));
        let wide:Vec<_>=text.encode_utf16().collect();
        for t in tokens.iter(){assert!(t.from<t.to && t.to<=wide.len());}
        // No cache miss/re-tokenization on later frames or regional fallback.
        assert!(Rc::ptr_eq(&tokens,&cached(text).unwrap()));
        assert!(!Rc::ptr_eq(&tokens,&cached("不同文本").unwrap()));
        let mut regional=parse_lrc(&format!("[00:01]{text}\n[00:04]"));
        regional.lines[0].estimated.clear();
        let (shown,c)=regional.cue_by_mode(1500,4000,0);
        assert!(regional.approximate_word(1500,4000,shown.unwrap(),c).unwrap().word.is_some());
        assert!(Rc::ptr_eq(&tokens,&cached(text).unwrap()));
    }

    #[test]
    fn ordinary_and_exact_words_keep_existing_boundaries() {
        let text="Go 夜 свет";
        assert!(!needs_cjk(text));
        let old=estimate_tokens(text);
        let new=cached(text).unwrap();
        assert_eq!(actual(text,&old),actual(text,&new));
        let l=parse_lrc("[00:01]<00:01>今日<00:02>明日<00:03>\n[00:04]");
        assert!(l.has_original_words());
        let (shown,word)=l.cue_by_mode(1500,4000,0);
        assert!(word.timed_words&&l.has_marks_for_display(word.start,shown.unwrap()));
        assert_eq!(word.word,Some((0,2)));
        assert_eq!(word.word_end,Some(2000));
        // Renderer consults this exact mark before any approximate segmentation.
        assert!(l.has_original_words() && l.coverage()>0);
    }
}
