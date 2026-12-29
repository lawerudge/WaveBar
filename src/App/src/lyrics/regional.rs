//! Public provider-specific formats documented by Better Lyrics.
//! https://docs.betterlyrics.org/docs/providers
use super::*;

// QRC stores the timed rows in an XML attribute. Extract the bounded value
// directly to preserve newlines instead of XML attribute whitespace folding.
fn qrc_body(document: &str) -> Option<String> {
    let tail = document.split_once("LyricContent=\"")?.1;
    // Some QRC records contain literal quotes inside the lyric itself. The
    // attribute is the last value on Lyric_1, so stop at the actual tag end.
    let end = tail.rfind("\"/>").or_else(|| tail.rfind("\" />"))
        .or_else(|| tail.rfind("\"></Lyric_1>"))?;
    let raw = &tail[..end];
    if raw.len() > 1_048_576 { return None; }
    let mut result = String::with_capacity(raw.len());
    let mut remaining = raw;
    while let Some((before, after)) = remaining.split_once('&') {
        result.push_str(before);
        // The source sometimes emits literal ampersands, too. Decode only
        // known XML entities, with no DTDs or general entity resolution.
        let decoded = after.as_bytes().iter().take(16).position(|c| *c == b';').and_then(|i| {
            let entity = after.get(..i)?;
            let ch = match entity {
                "quot" => '"', "apos" => '\'', "amp" => '&', "lt" => '<', "gt" => '>',
                value if value.starts_with("#x") => char::from_u32(u32::from_str_radix(&value[2..], 16).ok()?)?,
                value if value.starts_with('#') => char::from_u32(value[1..].parse().ok()?)?,
                _ => return None,
            };
            Some((ch, &after[i + 1..]))
        });
        if let Some((ch, rest)) = decoded {
            result.push(ch);
            remaining = rest;
        } else {
            result.push('&');
            remaining = after;
        }
    }
    result.push_str(remaining);
    Some(result)
}

fn interval(s: &str) -> Option<(i64, i64)> {
    let (begin, duration) = s.split_once(',')?;
    let begin = begin.parse::<i64>().ok()?;
    let duration = duration.parse::<i64>().ok()?;
    if !(0..=3_650_000).contains(&begin) || !(0..=3_650_000).contains(&duration) { return None; }
    Some((begin, begin.checked_add(duration)?))
}

fn qrc_line(raw: &str, duration: i64) -> Option<LyricLine> {
    let (span, rest) = raw.strip_prefix('[')?.split_once(']')?;
    let (begin, end) = interval(span)?;
    if end > duration + 1000 || end <= begin { return None; }
    let mut text = String::new();
    let mut units = 0;
    let mut words = Vec::new();
    let mut stops = Vec::new();
    let mut tail = rest;
    // The marker follows its word in QRC. A literal parenthesis in a lyric
    // stays in the text unless its contents form a valid timing pair.
    while let Some((open, (start, stop), consumed)) = tail.match_indices('(').find_map(|(i, _)| {
        let at = &tail[i + 1..];
        let (pair, _) = at.split_once(')')?;
        Some((i, interval(pair)?, i + 2 + pair.len()))
    }) {
        let token = &tail[..open];
        if units + token.encode_utf16().count() > 512 || words.len() >= 512 { return None; }
        if start < begin || stop > end + 50 || words.last().is_some_and(|&(prev, _)| start < prev) {
            return None;
        }
        if !token.trim().is_empty() && stop > start {
            words.push((start, units));
            stops.push((start, stop.min(end)));
        }
        units += token.encode_utf16().count();
        text.push_str(token);
        tail = &tail[consumed..];
    }
    if !tail.trim().is_empty() || words.is_empty() || text.trim().is_empty() { return None; }
    text.truncate(text.trim_end().len());
    merge_syllables(&text, &mut words);
    words.dedup_by_key(|word| word.0);
    let mut index = 0;
    let word_ends = words.iter().enumerate().map(|(i, &(start, _))| {
        let next = words.get(i + 1).map_or(end, |word| word.0);
        let mut stop = start;
        while let Some(mark) = stops.get(index).filter(|mark| mark.0 < next) {
            stop = stop.max(mark.1);
            index += 1;
        }
        stop.min(next)
    }).collect();
    Some(LyricLine {
        at_ms: begin, end_ms: Some(end), text, precise_word_marks:false,words, word_ends,
        estimated: Vec::new(), section: None, chorus: false,
    })
}

pub(super) fn qq(document: &str, track: &Track) -> Option<Lyrics> {
    let body = qrc_body(document)?;
    let mut lines = Vec::new();
    for raw in body.lines().take(4000).map(str::trim) {
        if let Some(title) = raw.strip_prefix("[ti:").and_then(|s| s.strip_suffix(']')) {
            if !title.trim().is_empty() && !lyricsfile::same_title(title,&track.title) { return None; }
        }
        if let Some(artist) = raw.strip_prefix("[ar:").and_then(|s| s.strip_suffix(']')) {
            if !artist.trim().is_empty() && !lyricsfile::same_artist(artist,&track.artist) { return None; }
        }
        if let Some(line) = qrc_line(raw, track.duration_s * 1000) {
            let title_credit = line.at_ms < 10_000 && (lyricsfile::same_title(&line.text, &track.title)
                || lyricsfile::same_artist(&line.text, &track.artist));
            if !title_credit && !matching::is_credit_line(&line.text) {
                lines.push(line);
            }
        }
    }
    finish(lines, "Оригинал · Better Lyrics · QQ", word_sync::Origins::QQ,track)
}

pub(super) fn kugou(text: &str, track: &Track) -> Option<Lyrics> {
    for row in text.lines().take(4000).map(str::trim) {
        let value=|k:&str|row.strip_prefix(k).and_then(|v|v.strip_suffix(']')).map(str::trim).filter(|v|!v.is_empty());
        if value("[ti:").is_some_and(|s|!lyricsfile::same_title(s,&track.title)) ||
            value("[ar:").is_some_and(|s|!lyricsfile::same_artist(s,&track.artist)) {return None;}
    }
    finish(parse_lrc(text).lines, "Оригинал · Better Lyrics · KuGou",word_sync::Origins::KUGOU,track)
}

pub(super) fn finish(mut lines: Vec<LyricLine>, variant: &str, word_origins:word_sync::Origins,track: &Track) -> Option<Lyrics> {
    lines.retain(|line| !matching::is_credit_line(&line.text));
    lines.sort_by_key(|line| line.at_ms);
    if lines.iter().all(|line| line.text.trim().is_empty()) ||
        lines.iter().any(|line| line.at_ms<0 || line.end_ms.unwrap_or(line.at_ms) > track.duration_s * 1000 + 1000) {
        return None;
    }
    word_sync::validate(&mut lines,Some(track.duration_s*1000+1000));
    mark_refrains(&mut lines);
    Some(Lyrics { translation_evidence:TranslationEvidence::Unknown, translated_by:None, local_file:false, alternate_edition:false,word_origins, lines, variant: variant.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Track {
        Track { title: "夜の歌".into(), artist: "Example".into(), album: String::new(),
            duration_s: 30, priority: 2, original_only: false, precise: true }
    }

    #[test]
    fn qq_preserves_japanese_words_explicit_ends_and_xml_entities() {
        let xml = r#"<QrcInfos><LyricInfo><Lyric_1 LyricContent="[ti:夜の歌]&#10;[ar:Example]
[1000,2200]夜(1000,400)の(1600,200)星(2200,800)
[5000,1800]A &amp; (5000,600)B(6000,700)
"/></LyricInfo></QrcInfos>"#;
        let parsed = qq(xml, &track()).unwrap();
        assert_eq!(parsed.lines[0].text, "夜の星");
        assert_eq!(parsed.lines[1].text, "A & B");
        let cue = parsed.cue_for_player(1300, 30_000, false).1;
        assert_eq!(cue.word, Some((0,1)));
        assert_eq!(cue.word_end, Some(1400));
        assert!(parsed.cue_for_player(1500, 30_000, false).1.word.is_none());
        assert!(qq(&xml.replace("Example", "Another"), &track()).is_none());
        assert!(qq(&xml.replace("夜の歌]", "夜の歌 (夜歌)]"), &track()).is_some());
        assert!(qq(&xml.replace("夜の歌]", "夜の歌 (Live)]"), &track()).is_none());
        assert_eq!(qq(&xml.replace("夜(1000,400)", "\"夜\"(1000,400)"), &track()).unwrap().lines.len(), 2);
        assert!(qrc_line("[1000,200]word(10,500)", 30_000).is_none());
    }

    #[test]
    fn kugou_rejects_an_out_of_range_timeline() {
        assert!(kugou("[00:06]夜の星\n[00:08]光", &track()).is_some());
        assert!(kugou("[01:00]別の歌", &track()).is_none());
    }
}
