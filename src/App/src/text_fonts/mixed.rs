// Explicit, equally sized fallback only for mixed Latin/Cyrillic and East Asian
// text: GDI's implicit font-link scaling otherwise inflates CJK ink on some
// embedded faces, making the entire lyric/card line shrink.
use std::mem::size_of;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{RECT,SIZE};
use windows::Win32::Graphics::Gdi::*;

#[derive(Clone,Copy,PartialEq,Eq)]
enum Kind { Primary,Cjk,Emoji }

fn cjk(c:char)->bool {
    matches!(c,'\u{3000}'..='\u{30ff}'|'\u{31c0}'..='\u{31ff}'|
        '\u{3400}'..='\u{4dbf}'|'\u{4e00}'..='\u{9fff}'|'\u{f900}'..='\u{faff}'|
        '\u{20000}'..='\u{323af}'|'\u{1100}'..='\u{11ff}'|'\u{3130}'..='\u{318f}'|
        '\u{a960}'..='\u{a97f}'|'\u{ac00}'..='\u{d7ff}'|'\u{ff00}'..='\u{ffef}')
}
fn attached(c:char)->bool {
    matches!(c,'\u{0300}'..='\u{036f}'|'\u{1ab0}'..='\u{1aff}'|'\u{1dc0}'..='\u{1dff}'|
        '\u{20d0}'..='\u{20ff}'|'\u{3099}'|'\u{309a}'|'\u{fe00}'..='\u{fe0f}'|
        '\u{fe20}'..='\u{fe2f}'|'\u{1f3fb}'..='\u{1f3ff}'|'\u{e0100}'..='\u{e01ef}'|'\u{e0020}'..='\u{e007f}'|'\u{200d}')
}
fn groups(text:&str)->Vec<(Kind,std::ops::Range<usize>)> {
    let mut groups:Vec<(Kind,std::ops::Range<usize>)>=Vec::new();
    let mut at=0;
    let mut join=false;
    for c in text.chars() {
        let kind=if (attached(c)||join)&&!groups.is_empty(){groups.last().unwrap().0}
            else if cjk(c){Kind::Cjk}
            else if matches!(c,'\u{1f000}'..='\u{1faff}'|'\u{2600}'..='\u{27bf}'){Kind::Emoji}
            else{Kind::Primary};
        let end=at+c.len_utf16();
        if let Some((_,span))=groups.last_mut().filter(|(k,_)|*k==kind){span.end=end;}
        else{groups.push((kind,at..end));}
        at=end;join=c=='\u{200d}';
    }
    groups
}
struct Run {
    range:std::ops::Range<usize>,
    font:HFONT,
    x:i32,
    ascent:i32,
    width:i32,
}
pub(crate) struct Layout {
    runs:Vec<Run>,
    fonts:Vec<HFONT>,
    pub(crate) edges:Vec<i32>,
    pub(crate) width:i32,
    primary_ascent:i32,
    primary_height:i32,
}
impl Drop for Layout {
    fn drop(&mut self){for &f in &self.fonts{crate::del_font(f)}}
}
unsafe fn alternate(logical:&LOGFONTW, face:&str)->Option<HFONT>{
    let mut lf=*logical;
    // Keep an em-sized fallback proportional to the primary run's cap height
    // instead of GDI's oversized font-link ratio.
    let height=(f64::from(lf.lfHeight)*0.90).round() as i32;
    lf.lfHeight=if lf.lfHeight<0{height.min(-1)}else{height.max(1)};
    lf.lfFaceName=[0;32];
    for (dst,src) in lf.lfFaceName.iter_mut().zip(face.encode_utf16()){*dst=src;}
    let font=CreateFontIndirectW(&lf);
    (!font.0.is_null()).then_some(font)
}

/// Caller has selected the original font into dc. Uses the same runs, widths
/// and UTF-16 boundaries for measurement, drawing and the timed-word mask.
pub(crate) unsafe fn layout(dc:HDC,font:HFONT,wide:&[u16])->Option<Layout>{
    if wide.iter().all(|&u|u<0x3000) {return None;}
    let text=String::from_utf16(wide).ok()?;
    if !text.chars().any(cjk) || !text.chars().any(|c|matches!(c,'A'..='Z'|'a'..='z'|'\u{00c0}'..='\u{024f}'|'\u{0400}'..='\u{052f}')) ||
        text.chars().any(|c| matches!(c,'\r'|'\n'|'\t'|'\u{0590}'..='\u{08ff}'|'\u{fb1d}'..='\u{fdff}'|'\u{fe70}'..='\u{fefc}')){return None;}
    let groups=groups(&text);
    let mut primary=TEXTMETRICW::default();
    if !GetTextMetricsW(dc,&mut primary).as_bool(){return None;}
    let mut logical=LOGFONTW::default();
    if GetObjectW(HGDIOBJ(font.0),size_of::<LOGFONTW>() as i32,Some((&mut logical as *mut LOGFONTW).cast()))==0{return None;}
    let mut plan=Layout{runs:Vec::new(),fonts:Vec::new(),edges:vec![0;wide.len()+1],width:0,
        primary_ascent:primary.tmAscent,primary_height:primary.tmHeight};
    let mut cjk_font=None;
    let mut emoji_font=None;
    let mut changed=false;
    for (kind,range) in groups {
        let text=&wide[range.clone()];
        let missing=kind!=Kind::Primary&&{
            let mut glyphs=vec![0u16;text.len()];
            let result=GetGlyphIndicesW(dc,PCWSTR(text.as_ptr()),text.len() as i32,glyphs.as_mut_ptr(),GGI_MARK_NONEXISTING_GLYPHS);
            result==u32::MAX||glyphs.contains(&u16::MAX)
        };
        let use_font=if missing {
            let (cached,face)=if kind==Kind::Cjk{(&mut cjk_font,"Segoe UI")}else{(&mut emoji_font,"Segoe UI Emoji")};
            if cached.is_none() {
                let f=alternate(&logical,face)?;
                plan.fonts.push(f);*cached=Some(f);
            }
            changed=true;cached.unwrap()
        }else{font};
        let old=SelectObject(dc,HGDIOBJ(use_font.0));
        let mut metric=TEXTMETRICW::default();
        let mut size=SIZE::default();
        let positions=&mut plan.edges[range.start+1..range.end+1];
        let ok=GetTextMetricsW(dc,&mut metric).as_bool()&&GetTextExtentExPointW(dc,PCWSTR(text.as_ptr()),text.len() as i32,i32::MAX,None,
            Some(positions.as_mut_ptr()),&mut size).as_bool();
        SelectObject(dc,old);
        if !ok{return None;}
        for edge in positions { *edge+=plan.width; }
        plan.runs.push(Run{range,font:use_font,x:plan.width,ascent:metric.tmAscent,width:size.cx});
        plan.width+=size.cx;
    }
    changed.then_some(plan)
}

/// Reuse the same conservative cut rules in compact metadata and mixed-text ellipsis.
#[derive(Default)]
pub(crate) struct ClusterBoundaries { join:bool, regional:bool }
impl ClusterBoundaries {
    pub(crate) fn boundary_before(&mut self,c:char)->bool {
        let flag=matches!(c,'\u{1f1e6}'..='\u{1f1ff}');
        let cut=!attached(c)&&!self.join&&!(flag&&self.regional);
        self.join=c=='\u{200d}';
        self.regional=flag&&!self.regional;
        cut
    }
}

/// No split inside a surrogate pair, combining cluster, ZWJ sequence or a
/// regional-indicator pair. Existing real lyric marks retain their UTF-16 offsets.
fn prefix_to_fit(text:&str,edges:&[i32],budget:i32)->usize {
    let (mut units,mut best)=(0,0);
    let mut breaks=ClusterBoundaries::default();
    for c in text.chars(){
        if breaks.boundary_before(c) {
            if edges[units]<=budget {best=units;}else{break;}
        }
        units+=c.len_utf16();
    }
    if units==text.encode_utf16().count()&&edges[units]<=budget{best=units;}
    best
}

pub(crate) unsafe fn draw(dc:HDC,font:HFONT,wide:&[u16],w:i32,h:i32,flags:DRAW_TEXT_FORMAT)->bool{
    if flags.0&DT_SINGLELINE.0==0 || flags.0&(DT_WORDBREAK.0|DT_RTLREADING.0|DT_PATH_ELLIPSIS.0|DT_WORD_ELLIPSIS.0)!=0{return false;}
    let Some(mut plan)=layout(dc,font,wide) else{return false;};
    let mut shortened=Vec::new();
    let mut rendered=wide;
    if plan.width>w && flags.0&DT_END_ELLIPSIS.0!=0 {
        let Ok(text)=String::from_utf16(wide) else{return false;};
        let ellipsis=[0x2026u16];
        let mut size=SIZE::default();
        if !GetTextExtentPoint32W(dc,&ellipsis,&mut size).as_bool(){return false;}
        let cut=prefix_to_fit(&text,&plan.edges,w-size.cx);
        shortened.extend_from_slice(&wide[..cut]);
        while shortened.last().is_some_and(|&u|char::from_u32(u as u32).is_some_and(char::is_whitespace)){shortened.pop();}
        shortened.extend_from_slice(&ellipsis);
        if let Some(next)=layout(dc,font,&shortened){plan=next;rendered=&shortened;}
        else {
            // The fitted prefix may no longer contain CJK; then keep the usual
            // primary-font native drawing, rather than reverting to the full line.
            let mut rc=RECT{left:0,top:0,right:w,bottom:h};
            DrawTextW(dc,&mut shortened,&mut rc,flags|DT_NOPREFIX);
            return true;
        }
    }
    let x=if flags.0&DT_CENTER.0!=0{(w-plan.width)/2}else if flags.0&DT_RIGHT.0!=0{w-plan.width}else{0};
    let top=if flags.0&DT_VCENTER.0!=0{(h-plan.primary_height)/2}else if flags.0&DT_BOTTOM.0!=0{h-plan.primary_height}else{0};
    let baseline=top+plan.primary_ascent;
    for run in &plan.runs {
        let old=SelectObject(dc,HGDIOBJ(run.font.0));
        let left=x+run.x;
        let mut rc=RECT{left,top:baseline-run.ascent,right:(left+run.width+1).max(w),bottom:h};
        let mut text=rendered[run.range.clone()].to_vec();
        DrawTextW(dc,&mut text,&mut rc,DT_LEFT|DT_TOP|DT_SINGLELINE|DT_NOPREFIX|DT_NOCLIP);
        SelectObject(dc,old);
    }
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn mixed_ellipsis_keeps_grapheme_boundaries() {
        let text="aは\u{3099}👩\u{200d}🎤🇯🇵b";
        let e:Vec<i32>=(0..=text.encode_utf16().count() as i32).collect();
        for (budget,expected) in [(2,1),(3,3),(4,3),(6,3),(8,8),(10,8),(12,12),(13,13)] {
            assert_eq!(super::prefix_to_fit(text,&e,budget),expected,"{budget}");
        }
    }
}