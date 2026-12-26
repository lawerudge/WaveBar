//! Language preference selects existing translations; it never labels romanization a translation.
use crate::lyrics::{self, Lyrics, Track};
use std::path::{Path, PathBuf};
use windows::{core::HSTRING, Data::Json::JsonArray};

pub fn code(priority: u32) -> &'static str { match priority { 1=>"en",2=>"ja",3=>"zh",5=>"ru",_=>"original" } }
pub fn label(priority: u32) -> &'static str { match priority {1=>"EN",2=>"JA",3=>"ZH",5=>"RU",_=>"Оригинал"} }

pub fn directory() -> PathBuf {
    if let Some(path) = std::env::var_os("WAVEBAR_LYRICS_DIR").or_else(|| std::env::var_os("NOWPLAYING_LYRICS_DIR")) { return path.into(); }
    crate::storage::root().join("Lyrics")
}

fn file_name(track: &Track) -> String {
    let key = format!("{}|{}|{}|{}",track.artist,track.title,track.album,track.duration_s);
    let hash = key.bytes().fold(0xcbf29ce484222325u64,|h,b|(h^b as u64).wrapping_mul(0x100000001b3));
    format!("{hash:016x}.{}.lrc",code(track.priority))
}

fn read_limited(path: &Path) -> Result<Vec<u8>,String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e|e.to_string())?;
    if !file.metadata().map_err(|e|e.to_string())?.is_file() {return Err("Выберите файл субтитров".into());}
    let mut bytes = Vec::new();
    file.take(1_048_577).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len() > 1_048_576 {return Err("Файл больше 1 МБ".into());}
    Ok(bytes)
}

pub fn local(track: &Track) -> Option<Lyrics> {
    local_in(track, &directory())
}

fn local_in(track: &Track, directory: &Path) -> Option<Lyrics> {
    local_edition(track, directory).or_else(|| {
        if track.priority == 0 { return None; }
        let mut original = track.clone();
        original.priority = 0;
        local_edition(&original, directory)
    })
}

fn local_edition(track: &Track, directory: &Path) -> Option<Lyrics> {
    let path = directory.join(file_name(track));
    let text = String::from_utf8(read_limited(&path).ok()?).ok()?;
    let mut result = lyrics::parse_track_lrc(&text,track);
    if result.lines.iter().all(|l|l.text.is_empty()) { return None; }
    result.local_file = true;
    result.alternate_edition=track.priority!=0;
    result.variant = format!("{} · локальный текст",label(track.priority));
    Some(result)
}

pub fn import(track: &Track, path: &Path) -> Result<(),String> {
    import_at(track,path,&directory())
}

fn import_at(track: &Track, path: &Path, directory: &Path) -> Result<(),String> {
    let bytes = read_limited(path)?;
    let text = if bytes.starts_with(&[0xff,0xfe]) {
        let (pairs,tail)=bytes[2..].as_chunks::<2>();
        if !tail.is_empty(){return Err("Не удалось прочитать UTF-16".into())}
        let words: Vec<u16> = pairs.iter().copied().map(u16::from_le_bytes).collect();
        String::from_utf16(&words).map_err(|_|"Не удалось прочитать UTF-16".to_string())?
    } else { String::from_utf8(bytes).map_err(|_|"Сохраните файл в UTF-8 или UTF-16 LE".to_string())? };
    let lrc = if path.extension().is_some_and(|e|e.eq_ignore_ascii_case("srt")) { srt_to_lrc(&text)? } else { text };
    if lyrics::parse_lrc(&lrc).lines.iter().all(|l|l.text.is_empty()) { return Err("В файле нет строк с временными метками".into()); }
    let dir = directory;
    std::fs::create_dir_all(dir).map_err(|e|e.to_string())?;
    let target=dir.join(file_name(track));
    // A temporary file prevents readers from seeing an incomplete translation.
    use std::io::Write;
    if lrc.len()>1_048_576 {return Err("Текст больше 1 МБ".into());}
    let temporary=target.with_extension(format!("{}.tmp",std::process::id()));
    let mut f=std::fs::File::create_new(&temporary).map_err(|e|e.to_string())?;
    let written=f.write_all(lrc.as_bytes());
    drop(f);
    let result=written.and_then(|_|std::fs::rename(&temporary,&target));
    if result.is_err() {let _=std::fs::remove_file(&temporary);}
    result.map_err(|e|e.to_string())
}

fn srt_time(s: &str) -> Option<i64> {
    let s=s.split_whitespace().next()?;
    let values: Vec<_> = s.split([':',',','.']).collect();
    if values.len()!=4 {return None;}
    let h=values[0].parse::<i64>().ok()?;
    let m=values[1].parse::<i64>().ok()?;
    let sec=values[2].parse::<i64>().ok()?;
    let ms=values[3].parse::<i64>().ok()?;
    if !(0..=6).contains(&h)||!(0..60).contains(&m)||!(0..60).contains(&sec)||!(0..1000).contains(&ms) {return None;}
    Some(((h*60+m)*60+sec)*1000+ms)
}

fn srt_to_lrc(text: &str) -> Result<String,String> {
    let text=text.replace("\r\n","\n");
    let mut out=String::new();
    for block in text.split("\n\n").take(10000) {
        let mut lines=block.lines();
        let Some(timing)=lines.find(|l|l.contains("-->")) else {continue};
        let Some((start,end))=timing.split_once("-->") else {continue};
        let (Some(start),Some(end))=(srt_time(start),srt_time(end)) else {continue};
        if end<=start {continue;}
        let words=lines.map(str::trim).filter(|s|!s.is_empty()).collect::<Vec<_>>().join(" · ");
        out.push_str(&format!("[{:02}:{:02}.{:03}]{}\n[{:02}:{:02}.{:03}]\n",start/60000,start/1000%60,start%1000,words,end/60000,end/1000%60,end%1000));
    }
    if out.is_empty() { Err("Не найдены временные метки SRT".into()) } else { Ok(out) }
}

fn normalized(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase() }

pub(crate) fn translation_title(title: &str, priority: u32) -> Option<String> {
    let lower=normalized(title);
    let markers: &[&str]=match priority {
        1=>&["english translation","english translated","英訳","英語訳"],
        2=>&["japanese translation","日本語訳"],
        3=>&["chinese translation","中文翻译","中文翻譯"],
        4=>&["russian translation","русский перевод","перевод на русский"],
        5=>&["ukrainian translation","український переклад"],
        6=>&["polish translation","polskie tłumaczenie"],
        7=>&["german translation","deutsche übersetzung"],
        8=>&["spanish translation","traducción al español"],
        9=>&["french translation","traduction française"],_=>return None };
    for marker in markers {
        for suffix in [format!(" ({marker})"),format!(" [{marker}]"),format!(" - {marker}")] {
            if let Some(base)=lower.strip_suffix(&suffix) {return Some(base.trim().to_string());}
        }
    }
    None
}

pub fn select_search(body: &str, track: &Track) -> Option<Lyrics> {
    let records=JsonArray::Parse(&HSTRING::from(body)).ok()?;
    let mut fallback = None;
    for i in 0..records.Size().ok()?.min(100) {
        let Ok(record)=records.GetObjectAt(i) else {continue};
        let get=|n:&str|record.GetNamedString(&HSTRING::from(n)).map(|s|s.to_string()).unwrap_or_default();
        if normalized(&get("artistName"))!=normalized(&track.artist) {continue;}
        if !record.GetNamedNumber(&HSTRING::from("duration")).is_ok_and(|d|(d-track.duration_s as f64).abs()<=2.0) {continue;}
        // Persisted preference IDs and catalogue marker IDs are different namespaces.
        let edition = match track.priority { 1..=3 => track.priority, 5 => 4, _ => return None };
        if translation_title(&get("trackName"),edition).as_deref()!=Some(normalized(&track.title).as_str()) {continue;}
        let mut lyrics = lyrics::lyricsfile::from_record(&record, track).unwrap_or_else(|| lyrics::parse_catalog_lrc(&get("syncedLyrics"),track));
        if lyrics.lines.iter().all(|l|l.text.is_empty()) {continue;}
        lyrics.alternate_edition=true;
        lyrics.variant=format!("{} · перевод LRCLIB",label(track.priority));
        if lyrics.has_words() {
            lyrics.variant.push_str(" · Word Sync");
            return Some(lyrics);
        }
        fallback.get_or_insert(lyrics);
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn russian_is_its_own_prepared_edition_and_local_miss_uses_the_original() {
        let body=r#"[{"trackName":"Evening (Русский перевод)","artistName":"Test","duration":180,"syncedLyrics":"[00:01]Свет ночи"},{"trackName":"Evening (Ukrainian Translation)","artistName":"Test","duration":180,"syncedLyrics":"[00:01]Світло ночі"}]"#;
        let mut track=Track{title:"Evening".into(),artist:"Test".into(),album:"".into(),duration_s:180,priority:5,original_only:false,precise:true};
        assert_eq!(select_search(body,&track).unwrap().line_at(1500),Some("Свет ночи"));
        let unique=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("wavebar-original-only-{}-{unique}",std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        track.priority=0;let original=dir.join(file_name(&track));
        std::fs::write(&original,"[00:01]<00:01>Evening <00:02>light").unwrap();
        for priority in [1,2,3,5] {
            track.priority=priority;
            let file=local_in(&track,&dir).unwrap();
            assert!(file.is_original_text() && file.has_words());
            assert_eq!(file.line_at(1500),Some("Evening light"));
        }
        let ru=dir.join(file_name(&track));
        std::fs::write(&ru,"[00:01]Свет ночи").unwrap();
        let file=local_in(&track,&dir).unwrap();
        assert_eq!(file.line_at(1500),Some("Свет ночи"));
        assert!(file.local_file && !file.is_original_text());
        std::fs::remove_file(ru).unwrap();std::fs::remove_file(original).unwrap();std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn srt_conversion_keeps_timing_and_empty_gap_markers() {
        let lrc=srt_to_lrc("1\n00:00:02,500 --> 00:00:04,000\nAn English line\n\n2\n00:00:05,000 --> 00:00:06,000\nAnother line\n").unwrap();
        let lyrics=lyrics::parse_lrc(&lrc);
        assert_eq!(lyrics.line_at(2600),Some("An English line"));
        assert_eq!(lyrics.line_at(4500),None);
        assert_eq!(lyrics.line_at(5200),Some("Another line"));
    }
    #[test]
    fn romanization_and_unrelated_recordings_are_not_english_translations() {
        let track=Track {title:"青い空".into(),artist:"Example".into(),album:"Album".into(),duration_s:180,priority:1,original_only: false, precise: true};
        assert!(select_search(r#"[{"trackName":"青い空 (Romanized)","artistName":"Example","duration":180,"syncedLyrics":"[00:01]Aoi sora"}]"#,&track).is_none());
        let translated=select_search(r#"[{"trackName":"青い空 (English Translation)","artistName":"Example","duration":180,"syncedLyrics":"[00:01]Blue sky"}]"#,&track).unwrap();
        assert_eq!(translated.line_at(1000),Some("Blue sky"));
        let mut other=track.clone(); other.duration_s=240;
        assert!(select_search(r#"[{"trackName":"青い空 (English Translation)","artistName":"Example","duration":180,"syncedLyrics":"[00:01]Blue sky"}]"#,&other).is_none());
    }
    #[test]
    fn imported_subtitle_can_be_replaced_and_keeps_its_language_and_timing() {
        let unique=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("wavebar-lyrics-test-{}-{unique}",std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let track=Track {title:"Example".into(),artist:"Artist".into(),album:"Album".into(),duration_s:180,priority:1,original_only: false, precise: true};
        let input=dir.join("translation.srt");
        std::fs::write(&input,"1\n00:00:01,000 --> 00:00:02,000\nFirst version\n").unwrap();
        import_at(&track,&input,&dir).unwrap();
        std::fs::write(&input,"1\n00:00:01,000 --> 00:00:02,000\nUpdated version\n").unwrap();
        import_at(&track,&input,&dir).unwrap();
        std::fs::write(&input,[0xff,0xfe,0x41]).unwrap();
        assert_eq!(import_at(&track,&input,&dir).unwrap_err(),"Не удалось прочитать UTF-16");
        let target=dir.join(file_name(&track));
        let read=lyrics::parse_lrc(&std::fs::read_to_string(&target).unwrap());
        assert_eq!(read.line_at(1200),Some("Updated version"));
        assert!(target.file_name().unwrap().to_string_lossy().ends_with(".en.lrc"));
        std::fs::remove_file(target).unwrap();std::fs::remove_file(input).unwrap();std::fs::remove_dir(dir).unwrap();
    }
}
