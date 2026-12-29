//! Validate at ingestion; rendering and the badge only inspect trusted marks.
//! Line/estimated timing is never promoted to word timing.
use super::{LyricLine, Lyrics};

// A mask allows honest attribution after missing lines are enriched by a
// second provider. It does NOT control whether the Sync badge is available.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct Origins(u8);
impl Origins {
    pub(super) const LRC:Self=Self(32);
    pub(super) const LRCLIB:Self=Self(1);
    pub(super) const TTML:Self=Self(2);
    pub(super) const QQ:Self=Self(4);
    pub(super) const KUGOU:Self=Self(8);
    pub(super) const NETEASE:Self=Self(16);
    pub(super) fn with(self,other:Self)->Self{Self(self.0|other.0)}
    pub(super) fn priority(self)->u32 {self.0.trailing_zeros()}
    pub(super) fn label(self)->&'static str {
        match self {Self::LRCLIB=>"Word Sync · LRCLIB",Self::TTML=>"Word Sync · Better Lyrics",
            Self::QQ=>"Word Sync · QQ",Self::KUGOU=>"Word Sync · KuGou",Self::NETEASE=>"Word Sync · NetEase",
            Self::LRC=>"Word Sync · LRC",_=>"Word Sync"}
    }
}

pub(super) fn validate(lines:&mut [LyricLine], duration:Option<i64>) {
    // All four decoders supply stable time-sorted rows. An empty LRC row cuts
    // off the previous line too. Validate in O(lines + glyphs + marks).
    let mut next=duration.unwrap_or(3_650_000);
    let mut group_at=i64::MAX;
    let mut bound=next;
    for line in lines.iter_mut().rev() {
        if line.at_ms!=group_at {bound=next;group_at=line.at_ms;next=next.min(line.at_ms);}
        line.precise_word_marks=false;
        if line.words.is_empty() {continue;}
        let upper=bound.min(line.end_ms.unwrap_or(i64::MAX));
        let Some(precise)=classify(line,upper) else {line.words.clear();line.word_ends.clear();continue;};
        line.precise_word_marks=precise;
        if let Some(last)=line.word_ends.last_mut() {*last=(*last).min(upper);}
    }
}

// None = structurally corrupt. Some(false) = a real whole-line segment;
// its explicit start/end belongs to the renderer but cannot activate Sync.
fn classify(l:&LyricLine,upper:i64)->Option<bool> {
    if l.at_ms<0 || l.at_ms>=upper || l.text.trim().is_empty() ||
        (!l.word_ends.is_empty() && l.word_ends.len()!=l.words.len()) {return None;}
    let mut chars=l.text.chars();
    let mut units=0;
    let mut starts=0;
    let mut prev=None;
    for (n,&(ms,pos)) in l.words.iter().enumerate() {
        if ms<l.at_ms || ms>upper || prev.is_some_and(|(t,u)|ms<=t||pos<=u) {return None;}
        while units<pos {
            let Some(ch)=chars.next() else{return None;};
            units+=ch.len_utf16();
        }
        if units!=pos {return None;} // A mark cannot split a surrogate pair.
        let terminal=chars.clone().next().is_none();
        if terminal {
            if n+1!=l.words.len() || !l.word_ends.is_empty() {return None;}
        } else {
            if ms>=upper {return None;}
            starts+=1;
        }
        if let Some(&stop)=l.word_ends.get(n) {
            if stop<=ms || l.words.get(n+1).is_some_and(|w|stop>w.0) {return None;}
        }
        prev=Some((ms,pos));
    }
    // A single tag spanning "one two three" is a line wrapper, not words.
    if starts>1 {return Some(true);}
    if starts==0 {return None;}
    // A single span exactly equal to the paragraph is not proof of any word
    // timing (also true for Japanese/Chinese text written without spaces).
    let separate=l.words[0].0!=l.at_ms || l.words.len()>1 || l.word_ends.first().is_some_and(|e|*e<upper);
    let multiple=l.text.split_whitespace().filter(|s|s.chars().any(char::is_alphanumeric)).nth(1).is_some();
    // A whole unsegmented CJK run is not evidence of word boundaries either.
    let unsegmented=l.text.chars().filter(|c|super::recording_alias::east(*c)).nth(1).is_some();
    Some(separate && !multiple && !unsegmented)
}

pub(super) fn lrc(text:&str,duration:i64)->Lyrics {
    let mut l=super::parse_lrc(text);
    validate(&mut l.lines,Some(duration));
    l
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_valid_phrase_keeps_the_full_render_interval_without_claiming_word_sync() {
        for phrase in ["City lights are shining","Над городом свет","街灯明亮","街の明かり"] {
            let l=lrc(&format!("[00:00]<00:00>{phrase}<00:02.30>\n[00:03]Next track line\n[00:06]"),6000);
            let (text,cue)=l.cue_by_mode(1100,6000,0);
            assert_eq!(text,Some(phrase));
            assert_eq!(cue.word,Some((0,phrase.encode_utf16().count())),"{phrase}");
            assert_eq!((cue.word_start,cue.word_end),(0,Some(2300)));
            assert!(!l.has_original_words() && l.coverage()==0);
        }
    }

    #[test]
    fn invalid_marks_keep_line_fallback_not_a_word_badge() {
        for x in ["[00:01]two words","[00:01]<00:01>two words","[00:01]<00:01>青い空","[00:01]one two<00:03>",
            "[00:01]<00:01>one <00:01>two","[00:01]<00:02>one <00:01>two",
            "[00:01]<00:01>one <10:00>two","[00:02]<00:01>one <00:03>two"] {
            let l=lrc(x,6000);assert!(!l.has_words(),"{x}");
            assert!(!l.lines[0].text.is_empty());
        }
        let l=lrc("[00:01]<00:01>🌜 <00:02>two<00:03>\n[00:05]plain row",6000);
        assert!(l.has_original_words());assert_eq!(l.coverage(),500);
        assert_eq!(l.cue_at(2250).1.word,Some((3,6)));
    }
}
