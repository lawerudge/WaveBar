//! A finished underline is a display state, never a new word timing.
use super::{estimated_span, Cue, Lyrics};

impl Lyrics {
    pub(crate) fn finished_karaoke_cue(&self, shown:&str, cue:Cue, pos:i64, duration:i64, mode:u32)->Option<Cue>{
        if cue.word.is_some() || cue.start>pos || shown.is_empty() {return None;}
        let index=self.lines.partition_point(|l|l.at_ms<=cue.start).checked_sub(1)?;
        let line=&self.lines[index];
        // Never borrow an identically spelled line from a previous track, a muted
        // upcoming cue, or another row of the same track.
        if line.at_ms!=cue.start || line.text!=shown {return None;}
        let following=self.lines.get(index+1);
        let boundary=following.map_or(duration,|l|l.at_ms);
        let probe=if mode<2 && !line.words.is_empty(){
            let units=line.text.encode_utf16().count();
            line.words.iter().rev().find(|(_,offset)|*offset<units)?.0
        }else if matches!(mode,0|2) && !line.estimated.is_empty(){
            let end=line.end_ms.map_or(boundary,|v|if boundary>0 {v.min(boundary)} else {v});
            let stop=line.at_ms+estimated_span(line.estimated.last()?.weight,end-line.at_ms);
            stop.checked_sub(1)?
        }else{
            // A plain line only has a completed stroke when there is an actual
            // end. Preserve normal live progress on unbounded/untimed lines.
            line.end_ms.or_else(||following.filter(|l|l.text.is_empty()).map(|l|l.at_ms))?.checked_sub(1)?
        };
        if probe<line.at_ms || pos<=probe {return None;}
        let (previous,replay)=self.cue_by_mode(probe,duration,mode);
        if previous!=Some(shown) || replay.start!=cue.start {return None;}
        let finished=if replay.word.is_some(){replay.word_end}else{replay.end};
        if !finished.is_some_and(|end|end<=pos) {return None;}
        Some(replay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn karaoke_v12_silent_tail_is_visual_only_not_a_timing_or_interword_fill() {
        let mut l=super::super::parse_lrc("[00:00]<00:00>Unit <00:01>test\n[00:02.30]<00:02.30>Unit <00:03.30>test\n[00:06]");
        l.lines[0].word_ends=vec![600,1500]; l.lines[0].end_ms=Some(1700);
        let sample=|pos|{
            let (shown,cue,_)=l.display(pos,6000,0,false,false);
            let held=shown.and_then(|shown|l.finished_karaoke_cue(shown,cue,pos,6000,0));
            (cue,held)
        };
        let (between,held)=sample(800);
        assert!(between.word.is_none() && held.is_none(),"do not invent timing or finish future words early");
        for t in [1500,1699,1700,2299] {
            let (truth,held)=sample(t);
            assert!(truth.word.is_none());
            let held=held.expect("last word was complete and the same row is still displayed");
            assert_eq!(held.word,Some((5,9))); assert_eq!(held.word_end,Some(1500));
        }
        let (new,held)=sample(2300); assert_eq!(new.start,2300); assert!(held.is_none());
        let (before,held)=sample(-10); assert!(before.word.is_none() && held.is_none());
    }
}
