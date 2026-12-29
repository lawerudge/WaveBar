//! LRCLIB Lyricsfile 1.0 uses absolute milliseconds, with optional per-word ends.
use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
struct Document {
    lines: Vec<Line>,
}

#[derive(Deserialize)]
struct Line {
    text: String,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    words: Option<Vec<Word>>,
}

#[derive(Deserialize)]
struct Word {
    text: String,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
}

type WordTiming = (Vec<(i64, usize)>, Vec<i64>);

// Use the line as the source of glyph positions. Editors may put the separator on
// either side of a token or leave spaces out. An invalid row keeps its line timing.
fn align(text: &str, tokens: &[Word], begin: i64, end: i64) -> Option<WordTiming> {
    if tokens.is_empty() || tokens.len() > 512 {
        return None;
    }
    // Some editors omit typographical punctuation or change the case of a word.
    // Accept those differences only if every sung letter still matches in order.
    let mut remaining = text;
    let mut marks = Vec::new();
    let mut stops = Vec::new();
    let mut units = 0;
    for token in tokens {
        let part = token.text.trim();
        if part.is_empty() {
            continue;
        }
        let at = token.start_ms?;
        if at < begin - 200 {return None;}
        let at = at.max(begin);
        if !(begin..end).contains(&at) || marks.last().is_some_and(|&(prev, _)| at < prev) {
            return None;
        }
        let rest = remaining.trim_start();
        units += remaining[..remaining.len() - rest.len()].encode_utf16().count();
        let mut skip = 0;
        let matched = if let Some(tail) = rest.strip_prefix(part) {
            rest.len() - tail.len()
        } else {
            let mut chars = rest.char_indices().filter(|(_, c)| c.is_alphanumeric());
            let mut bytes = 0;
            for expected in part.chars().filter(|c| c.is_alphanumeric()) {
                let (offset,actual) = chars.next()?;
                if !actual.to_lowercase().eq(expected.to_lowercase()) {return None;}
                if bytes == 0 {skip = rest[..offset].encode_utf16().count();}
                bytes = offset + actual.len_utf8();
            }
            if bytes == 0 {continue;}
            bytes
        };
        marks.push((at, units + skip));
        units += rest[..matched].encode_utf16().count();
        remaining = &rest[matched..];
        if token.end_ms.is_some_and(|t|t<=at || t>end+200){return None;}
        let stop = token.end_ms.unwrap_or(end).min(end);
        stops.push(stop);
    }
    if marks.is_empty() || remaining.chars().any(char::is_alphanumeric) {
        return None;
    }
    let raw = marks.clone();
    merge_syllables(text, &mut marks);
    marks.dedup_by_key(|m| m.0);
    let mut i = 0;
    let mut ends = Vec::with_capacity(marks.len());
    for (n, _) in marks.iter().enumerate() {
        let next = marks.get(n + 1).map_or(end, |m| m.0);
        while i < raw.len() && raw[i].0 < next {
            i += 1;
        }
        ends.push(stops[i - 1].min(next));
    }
    Some((marks, ends))
}

fn parse(yaml: &str, duration: i64) -> Option<Lyrics> {
    if yaml.len() > 1_048_576 {
        return None;
    }
    let doc: Document = serde_saphyr::from_str(yaml).ok()?;
    let limit = duration + 2_000;
    let mut lines = Vec::new();
    let mut section = None;
    for row in doc.lines.into_iter().take(10_000) {
        let words = row.words.unwrap_or_default();
        let mut text = row.text.trim();
        if let Some((chorus, rest)) = section_marker(text) {
            section = Some(chorus);
            text = rest.trim();
            if text.is_empty() {
                continue;
            }
        }
        let Some(at) = row.start_ms.or_else(|| words.first()?.start_ms) else {
            continue;
        };
        if !(0..limit).contains(&at) || text.encode_utf16().count() > 1024 {
            continue;
        }
        let end = row.end_ms.filter(|&t| t > at && t <= limit);
        let (words, word_ends) = align(text, &words, at, end.unwrap_or(limit)).unwrap_or_default();
        lines.push(LyricLine {
            at_ms: at,
            end_ms: end,
            text: text.to_string(),
            precise_word_marks:false,words,
            word_ends,
            estimated: estimate_tokens(text),
            section,
            chorus: section == Some(true),
        });
    }
    lines.sort_by_key(|l| (l.at_ms, !l.text.is_empty()));
    word_sync::validate(&mut lines,Some(limit));
    if lines.iter().all(|l| l.words.is_empty()) {return None;}
    mark_refrains(&mut lines);
    let label=if lines.iter().any(LyricLine::has_word_marks){"Оригинал · Word Sync LRCLIB"}else{"Оригинал · LRCLIB"};
    Some(Lyrics { translation_evidence:TranslationEvidence::Unknown, translated_by:None, local_file:false, alternate_edition:false,word_origins:word_sync::Origins::LRCLIB, lines, variant:label.into() })
}

pub(crate) fn from_record(record: &JsonObject, track: &Track) -> Option<Lyrics> {
    if !track.precise || record.GetNamedBoolean(windows::core::h!("hasWordSync")).ok()==Some(false) {
        return None;
    }
    let yaml = record.GetNamedString(windows::core::h!("lyricsfile")).ok()?;
    let duration=track.duration_s*1000;
    let timed=parse(&yaml.to_string_lossy(),duration)?;
    // Both encodings belong to this exact record. Some uploads contain only a
    // word-timed excerpt in Lyricsfile, but the complete line-synced text.
    if let Ok(raw)=record.GetNamedString(windows::core::h!("syncedLyrics")) {
        let mut canonical=parse_catalog_lrc(&raw.to_string_lossy(),track);
        if canonical.text_rows()>timed.text_rows() {
            canonical.variant="Оригинал · LRCLIB".into();
            if let Some(result)=ttml::fill_missing(&canonical,&timed.lines,duration,&timed.variant,timed.word_origins,true){return Some(result);}
            return Some(canonical); // never replace a complete recording with an unrelated excerpt
        }
    }
    Some(timed)
}

pub(super) fn same_artist(a:&str,b:&str)->bool {
    recording_alias::equivalent(a,b,base_artist)
}
fn base_artist(a: &str, b: &str) -> bool {
    let a = matching::first_artist(a);
    let b = matching::first_artist(b);
    !matching::norm(&a).is_empty()
        && (matching::norm(&a) == matching::norm(&b) || matching::translit(&a) == matching::translit(&b))
}

fn recording_name(name: &str) -> String {
    let n=matching::norm(name);
    let mut cut=n.len();
    for marker in [" feat "," ft "," featuring "] {
        if let Some(i)=n.find(marker) {
            let suffix=&n[i..];
            if !recording_alias::qualifier(&n[i+marker.len()..]) && !suffix.split_whitespace().any(|w| matches!(w,"live"|"remix"|"edit"|"slowed"|"sped"|"acoustic"|"instrumental"|"version")) {
                cut=cut.min(i);
            }
        }
    }
    n[..cut].replace(' ', "")
}

pub(super) fn same_title(a:&str,b:&str)->bool {
    recording_alias::equivalent(a,b,base_title)
}
fn base_title(a:&str,b:&str)->bool {
    let a=recording_name(a);
    !a.is_empty() && a==recording_name(b)
}

// Never borrow timings from a namesake, live edit or another artist. A different
// album (single vs. album/compilation) is acceptable for the same recording.
pub(super) fn best_match(records: &JsonArray, track: &Track) -> Option<Lyrics> {
    if !track.precise {
        return None;
    }
    let mut candidates = Vec::new();
    let norm = matching::norm;
    for i in 0..records.Size().ok()?.min(50) {
        let Ok(record) = records.GetObjectAt(i) else { continue };
        if record.GetNamedBoolean(windows::core::h!("hasWordSync")).ok()==Some(false) {
            continue;
        }
        let get = |key: &str| record.GetNamedString(&HSTRING::from(key)).unwrap_or_default().to_string_lossy();
        let diff = (record.GetNamedNumber(windows::core::h!("duration")).unwrap_or_default()
            - track.duration_s as f64)
            .abs();
        if !diff.is_finite() || diff > tolerance().min(5.0)
            || !same_title(&get("trackName"), &track.title)
            || !same_artist(&get("artistName"), &track.artist)
        {
            continue;
        }
        candidates.push(((norm(&get("albumName")) != norm(&track.album), (diff * 1000.) as u32), record));
    }
    candidates.sort_by_key(|entry| entry.0);
    let mut best: Option<Lyrics> = None;
    for (_,record) in candidates {
        let Some(lyrics) = from_record(&record,track) else { continue; };
        let better=best.as_ref().is_none_or(|b|{
            let rows=|l:&Lyrics|l.lines.iter().filter(|row|row.has_word_marks()).count();
            if b.text_rows()>lyrics.text_rows().saturating_mul(2) && rows(b)>rows(&lyrics){return false;}
            if lyrics.text_rows()>b.text_rows().saturating_mul(2) && rows(&lyrics)>rows(b){return true;}
            (lyrics.coverage(),rows(&lyrics))>(b.coverage(),rows(b))
        });
        if better{best=Some(lyrics);}
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = r#"
version: '1.0'
lines:
- text: '🌙 Я пою'
  start_ms: 1000
  end_ms: 3000
  words:
  - {text: '🌙 ', start_ms: 1100, end_ms: 1300}
  - {text: Я, start_ms: 1400}
  - {text: по, start_ms: 2100}
  - {text: ю, start_ms: 2300, end_ms: 2700}
- text: 'Тише ночь'
  start_ms: 3300
  end_ms: 5000
  words:
  - {text: Ошибка, start_ms: 4600}
"#;
    #[test]
    fn exact_boundaries_gaps_utf16_and_fallback_per_line() {
        let l = parse(SAMPLE, 6000).unwrap();
        let cue = |t, mode| l.cue_by_mode(t, 6000, mode).1;
        assert_eq!(cue(1099, 0).word, None);
        assert_eq!(cue(1100, 0).word, Some((0, 3)));
        assert_eq!(cue(1300, 0).word, None);
        assert_eq!(cue(1400, 0).word, Some((3, 5)));
        assert_eq!(cue(2150, 0).word, Some((5, 8)));
        assert_eq!(cue(2300, 0).word_start, 2100);
        assert_eq!(cue(2300, 0).word_end, Some(2700));
        assert_eq!(cue(2700, 0).word, None);
        assert!(cue(3400, 0).word.is_some());
        assert_eq!(cue(3400, 1).word, None);
        assert!(!cue(2350, 2).timed_words);
        assert_eq!(cue(2350, 3).word, None);
        assert!(parse("lines: []", 6000).is_none());
        assert!(parse("not: [valid", 6000).is_none());
    }
    #[test]
    fn search_checks_recording_and_parses_word_sync_before_plain_lrc() {
        let track = Track {
            title: "Test".into(),
            artist: "Singer".into(),
            album: "A".into(),
            duration_s: 60,
            priority: 0,
            original_only: false, precise: true,
        };
        assert!(!same_artist("The Weeknd", "The Cure"));
        assert!(same_artist("Кино", "Kino"));
        let best_match =
            |body: &str, track: &Track| super::best_match(&JsonArray::Parse(&HSTRING::from(body)).unwrap(), track);
        let row = r#"{"trackName":"Test","artistName":"Singer","duration":60,"hasWordSync":true,"syncedLyrics":"[00:01]Line","lyricsfile":"lines:\n- text: hello\n  start_ms: 1000\n  words: [{text: hello, start_ms: 1200}]"}"#;
        assert!(best_match(&format!("[{}]", row.replace("Singer", "Another")), &track).is_none());
        assert!(best_match(&format!("[{}]", row.replace("Test", "Test (Live)")), &track).is_none());
        assert!(best_match(&format!("[{}]", row.replace(":60,", ":70,")), &track).is_none());
        assert!(best_match(&format!("[{}]", row), &track).unwrap().cue_at(1200).1.timed_words);
        let Lookup::Synced(l) = decode(row, &track) else { panic!() };
        assert_eq!(l.line_at(1200), Some("hello"));
        let Lookup::Synced(l) = decode(row, &Track { precise: false, ..track }) else { panic!() };
        assert_eq!(l.line_at(1200), Some("Line"));
    }
}
