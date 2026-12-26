//! Read word-level TTML and compare it with the original line-timed recording.
use super::{merge_syllables, word_sync::Origins, LyricLine, Lyrics};
use windows::core::{h, HSTRING, Interface};
use windows::Data::Xml::Dom::{NodeType, IXmlNode, XmlDocument, XmlElement, XmlLoadSettings};

struct Timestamp {
    at: i64,
    end: i64,
    offset: usize,
}

fn time_ms(value: &str) -> Option<i64> {
    let numeric = |s: &str| s.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0);
    let ms = if let Some(v) = value.strip_suffix("ms") {
        numeric(v)?
    } else if let Some(v) = value.strip_suffix('s') {
        numeric(v)? * 1000.0
    } else {
        let mut seconds = 0.0;
        if !value.contains(':') { return None; }
        for component in value.split(':') { seconds = 60.0 * seconds + numeric(component)?; }
        seconds * 1000.0
    };
    (ms <= 3_650_000.0).then_some(ms.round() as i64)
}

fn interval(el: &XmlElement) -> Option<(i64, i64)> {
    let start = time_ms(&el.GetAttribute(h!("begin")).ok()?.to_string_lossy())?;
    let end = time_ms(&el.GetAttribute(h!("end")).ok()?.to_string_lossy())?;
    (end > start).then_some((start, end))
}

fn append(text: &mut String, units: &mut usize, input: &str) {
    for ch in input.chars() {
        if *units >= 512 { break; }
        if ch.is_whitespace() {
            if text.is_empty() || text.ends_with(' ') { continue; }
            text.push(' ');
            *units += 1;
        } else {
            text.push(ch);
            *units += ch.len_utf16();
        }
    }
}

// Do not treat explicitly translated or phonetic annotations as sung original words.
fn alternate_role(el:&XmlElement)->bool {
    [h!("ttm:role"),h!("role")].iter().any(|key| {
        let v=el.GetAttribute(key).unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        v.split_whitespace().any(|s|matches!(s,"translation"|"x-translation"|"x-transliteration"|"transliteration"|"x-romanization"|"x-romanized"))
    })
}

fn read_line(node: &IXmlNode, limit: i64) -> Option<LyricLine> {
    let mut parent=Some(node.clone());
    while let Some(n)=parent.take() {
        if let Ok(el)=n.cast::<XmlElement>() {if alternate_role(&el){return None;}}
        parent=n.ParentNode().ok();
    }
    let (begin, end) = interval(&node.cast().ok()?)?;
    if end > limit { return None; }
    let mut text = String::new();
    let mut units = 0;
    let mut marks = Vec::<Timestamp>::new();
    let mut valid=true;
    let children = node.ChildNodes().ok()?;
    for i in 0..children.Length().ok()?.min(1024) {
        let child = children.Item(i).ok()?;
        let ty = child.NodeType().ok()?;
        if ty == NodeType::TextNode || ty == NodeType::DataSectionNode {
            let raw=child.InnerText().ok()?.to_string_lossy();
            if raw.chars().any(|c|c.is_alphanumeric() || c as u32>=0x1f000){valid=false;}
            append(&mut text, &mut units, &raw);
            continue;
        }
        if ty != NodeType::ElementNode { continue; }
        let el: XmlElement = child.cast().ok()?;
        let role = el.GetAttribute(h!("ttm:role")).unwrap_or_default().to_string_lossy();
        if alternate_role(&el) || (!role.is_empty() && role != "x-word") { continue; }
        let value = child.InnerText().ok()?.to_string_lossy();
        let offset = units;
        append(&mut text, &mut units, &value);
        if offset != units && !value.trim().is_empty() {
            let Some((at,stop))=interval(&el) else {valid=false;continue;};
            if at<begin-200 || stop>end+200 {valid=false;continue;}
            let at = at.max(begin);
            let stop = stop.min(end);
            if stop <= at || marks.last().is_some_and(|last| at <= last.at) { valid=false;continue; }
            marks.push(Timestamp { at, end: stop, offset });
        }
    }
    if units >= 512 { return None; }
    text.truncate(text.trim_end().len());
    if text.is_empty(){return None;}
    if !valid {marks.clear();}  // keep the usable paragraph as a line fallback
    let estimated=super::estimate_tokens(&text);
    let mut words = marks.iter().map(|m| (m.at, m.offset)).collect::<Vec<_>>();
    merge_syllables(&text, &mut words);
    words.dedup_by_key(|word| word.0);
    let word_ends = words.iter().enumerate().scan(0, |index, (n, &(start, _))| {
        let next = words.get(n + 1).map_or(end, |w| w.0);
        let mut last_end = start;
        while let Some(mark) = marks.get(*index).filter(|m| m.at < next) {
            last_end = last_end.max(mark.end);
            *index += 1;
        }
        Some(last_end.min(next))
    }).collect();
    Some(LyricLine { at_ms: begin, end_ms: Some(end), text, precise_word_marks:false,words, word_ends,
        estimated, section: None, chorus: false })
}

pub(super) fn parse(ttml: &str, duration: i64) -> Option<Vec<LyricLine>> {
    let xml = XmlDocument::new().ok()?;
    let settings = XmlLoadSettings::new().ok()?;
    settings.SetProhibitDtd(true).ok()?;
    settings.SetResolveExternals(false).ok()?;
    settings.SetMaxElementDepth(24).ok()?;
    settings.SetElementContentWhiteSpace(true).ok()?;
    xml.LoadXmlWithSettings(&HSTRING::from(ttml), &settings).ok()?;
    let paragraphs = xml.SelectNodes(h!("//*[local-name()='body']//*[local-name()='p']")).ok()?;
    let mut lines: Vec<_> = (0..paragraphs.Length().ok()?.min(2000))
        .filter_map(|i| read_line(&paragraphs.Item(i).ok()?, duration + 1000)).collect();
    lines.sort_by_key(|line| line.at_ms);
    Some(lines)
}

#[cfg(test)]
pub(super) fn refine(existing: &Lyrics, ttml: &str, duration: i64) -> Option<Lyrics> {
    let mut timed = parse(ttml, duration)?;
    super::word_sync::validate(&mut timed,Some(duration+1000));
    refine_lines(existing, &timed, duration, "Оригинал · Better Lyrics · TTML",Origins::TTML)
}

fn key(text:&str)->String {
    text.chars().filter(|c|c.is_alphanumeric() || *c as u32>=0x1f000).flat_map(char::to_lowercase).collect()
}

// Reproject glyph positions, not provider spelling. Do not copy byte or UTF-16
// offsets directly between strings merely because punctuation/case normalized.
fn positions(donor:&LyricLine, canonical:&str)->Option<Vec<(i64,usize)>> {
    if donor.text==canonical {return Some(donor.words.clone());}
    let glyphs=|s:&str| {
        let mut units=0;
        s.chars().filter_map(|ch|{let at=units;units+=ch.len_utf16();
            (ch.is_alphanumeric() || ch as u32>=0x1f000).then_some((ch,at))}).collect::<Vec<_>>()
    };
    let (a,b)=(glyphs(&donor.text),glyphs(canonical));
    if a.len()!=b.len() || a.iter().zip(&b).any(|((x,_),(y,_))|!x.to_lowercase().eq(y.to_lowercase())){return None;}
    let old_len=donor.text.encode_utf16().count();
    let new_len=canonical.encode_utf16().count();
    donor.words.iter().map(|&(stamp,u)|{
        let mapped=if u==0{0}else if u==old_len{new_len}else{b.get(a.partition_point(|g|g.1<u))?.1};
        Some((stamp,mapped))
    }).collect()
}

pub(super) fn refine_lines(existing:&Lyrics,timed:&[LyricLine],duration:i64,variant:&str,origin:Origins)->Option<Lyrics>{
    fill_missing(existing,timed,duration,variant,origin,false)
}

pub(super) fn fill_missing(existing:&Lyrics,timed:&[LyricLine],duration:i64,variant:&str,origin:Origins,same_record:bool)->Option<Lyrics>{
    if !existing.is_original_text() || timed.iter().all(|l|!l.has_word_marks()){return None;}
    let mut lyrics=existing.clone();
    let keys:Vec<_>=timed.iter().map(|l|key(&l.text)).collect();
    let mut evidence=std::collections::HashSet::new();
    let (mut cursor,mut count,mut filled)=(0,0,0);
    for i in 0..lyrics.lines.len(){
        let line=&lyrics.lines[i];
        let k=key(&line.text);
        if k.is_empty(){continue;}
        let from=timed.partition_point(|l|l.at_ms<line.at_ms-1500).max(cursor);
        let until=timed.partition_point(|l|l.at_ms<=line.at_ms+1500);
        let Some(n)=(from..until).filter(|&n|keys[n]==k).min_by_key(|&n|timed[n].at_ms.abs_diff(line.at_ms))else{continue;};
        let explicit_length=k.chars().count();
        let distinctive=explicit_length>=5 || (k.chars().any(super::recording_alias::east) && explicit_length>=2);
        if distinctive{evidence.insert(k);}
        cursor=n+1;count+=1;
        let donor=&timed[n];
        if line.has_word_marks() || !donor.has_word_marks(){continue;} // preserve exact higher-source marks
        let Some(words)=positions(donor,&line.text)else{continue;};
        let mut copy=line.clone();
        let next=lyrics.lines.get(i+1).map_or(duration+1000,|l|l.at_ms);
        if words[0].0<copy.at_ms{
            let prev=i.checked_sub(1).map(|p|&lyrics.lines[p]);
            if prev.is_some_and(|p|donor.at_ms<=p.at_ms || p.words.last().is_some_and(|w|w.0>=donor.at_ms)
                || p.word_ends.last().is_some_and(|e|*e>donor.at_ms)) {continue;}
            copy.at_ms=donor.at_ms;
        }
        copy.words=words;copy.word_ends=donor.word_ends.clone();
        copy.end_ms=donor.end_ms.map(|e|e.min(next)).or(copy.end_ms);
        super::word_sync::validate(std::slice::from_mut(&mut copy),Some(next));
        if !copy.has_word_marks(){continue;}
        lyrics.lines[i]=copy;filled+=1;
    }
    // A provider match also requires corroboration by the existing recording.
    // Two distinct lines avoid trusting a repeated chorus. Rows from the SAME
    // LRCLIB record already share both an ID and exact metadata.
    let one_strong=existing.text_rows()==1 && keys.len()==1 && keys[0].chars().count()>=12
        && timed[0].at_ms.abs_diff(existing.lines.iter().find(|l|!l.text.is_empty())?.at_ms)<=200;
    if filled==0 || (!same_record && !one_strong && (evidence.len()<2 || count*2<existing.text_rows().min(keys.len()))) {return None;}
    lyrics.word_origins=if existing.has_words(){existing.word_origins.with(origin)}else{origin};
    let supplier=variant.strip_prefix("Оригинал · ").unwrap_or(variant);
    if !lyrics.variant.contains(supplier){
        if existing.has_words(){lyrics.variant.push_str(" + ");}else{lyrics.variant.push_str(" · метки слов ");}
        lyrics.variant.push_str(supplier);
    }
    Some(lyrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precise_words_stop_at_their_ends_instead_of_waiting_for_the_next_word() {
        let document = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
          <p begin="00:00:01.100" end="3.5s"><span begin="1.1s" end="1.4s">Hel</span><span begin="1.4s" end="1.7s">lo</span> <span begin="2.5s" end="3.4s">there</span></p>
          <p begin="5.05s" end="7s"><span begin="5050ms" end="5.6s">Bright</span> <span begin="5.8s" end="7s">days</span></p>
          </div></body></tt>"#;
        let existing = super::super::parse_lrc("[00:01]Hello there\n[00:05]Bright days");
        let synced = refine(&existing, document, 10_000).unwrap();
        let cue = |ms| synced.cue_for_player(ms, 10_000, false).1;
        assert_eq!(cue(1450).word, Some((0,6)));
        assert_eq!(cue(1450).word_start, 1100);
        assert_eq!(cue(1450).word_end, Some(1700));
        assert_eq!(cue(1699).next, Some(1700));
        assert_eq!(cue(1700).word, None);
        assert_eq!(cue(1700).next, Some(2500));
        assert_eq!(cue(2500).word, Some((6,11)));
        assert_eq!(synced.line_at(3500), None);
        let different_recording = super::super::parse_lrc("[00:11]Hello there\n[00:15]Bright days");
        assert!(refine(&different_recording, document, 20_000).is_none());
    }
}
