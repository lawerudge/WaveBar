//! Test-only supplemental regressions: no music, no files, no native windows,
//! no registry, no network. Inputs are invented QA labels.
use super::*;

#[test]
fn same_timestamp_equal_text_requires_the_exact_display_row() {
    // Identical visible strings and timestamps do not make a line-only edition
    // inherit another row's real timing. Model a tie after both records were parsed.
    let mut l=parse_lrc("[00:01]<00:01>First <00:02>second<00:03>\n[00:04]");
    assert!(l.lines[0].has_word_marks());
    let mut plain=l.lines[0].clone();
    plain.words.clear();plain.word_ends.clear();plain.precise_word_marks=false;
    l.lines.insert(1,plain);
    let at=2100;
    let (shown,c)=l.cue_by_mode(at,4000,0);
    let shown=shown.unwrap();
    assert_eq!(l.lines[0].text,l.lines[1].text);
    assert!(l.has_marks_for_display(c.start,l.lines[0].text.as_str()));
    assert!(std::ptr::eq(shown,l.lines[1].text.as_str()));
    assert!(!l.has_marks_for_display(c.start,shown));
    let approx=l.approximate_word(at,4000,shown,c).unwrap();
    assert!(!approx.timed_words && approx.word.is_some());
    let copy=shown.to_owned();
    assert!(l.approximate_word(at,4000,&copy,c).is_none());
}

#[test]
fn phrase_wrapper_and_short_rest_do_not_invent_a_word_or_badge() {
    let l=parse_lrc("[00:01]<00:01>Sample quiet words<00:02.40>\n[00:03]Next quiet line\n[00:04]");
    assert!(!l.has_original_words());
    for mode in [0,1,2,3] {
        let (shown,c)=l.cue_by_mode(2399,4000,mode);
        let shown=shown.unwrap();
        assert!(!l.has_marks_for_display(c.start,shown));
        let last=l.approximate_word(2399,4000,shown,c).unwrap();
        assert_eq!(last.word_end,Some(2400));
        assert!(last.word.is_some() && !last.timed_words);
        for at in [2400,2401,2700,2999] {
            let (shown,marker)=l.cue_by_mode(at,4000,mode);
            if let Some(shown)=shown {
                assert!(!l.has_marks_for_display(marker.start,shown));
                let gap=l.approximate_word(at,4000,shown,marker).unwrap();
                assert!(gap.word.is_none()&&!gap.timed_words);
            }
        }
        let (next,c)=l.cue_by_mode(3000,4000,mode);
        assert_eq!(next,Some("Next quiet line"));
        assert!(l.approximate_word(3000,4000,next.unwrap(),c).unwrap().word.is_some());
    }
}

#[test]
fn final_line_estimate_is_bounded_and_seek_order_independent() {
    let l=parse_lrc("[00:06]Alpha Beta");
    let run=|at,mode| {
        let (shown,c)=l.cue_by_mode(at,6340,mode);
        let e=l.approximate_word(at,6340,shown.unwrap(),c).unwrap();
        assert!(!e.timed_words);
        (e.word,e.word_start,e.word_end)
    };
    for mode in [0,1,2,3] {
        let first=run(6000,mode);
        let last=run(6339,mode);
        assert_eq!(first.0,Some((0,5)));
        assert_eq!(last.0,Some((6,10)));
        assert_eq!(last.2,Some(6340));
        assert_eq!(run(6340,mode).0,None);
        assert_eq!(run(7000,mode).0,None);
        assert_eq!(run(6000,mode),first);
        assert_eq!(run(6339,mode),last);
    }
    assert!(!l.has_original_words() && l.coverage()==0);
}
