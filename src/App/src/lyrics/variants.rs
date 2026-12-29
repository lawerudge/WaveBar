//! User-picked LRCLIB editions. Persist the record ID, not lyrics or a listening log.
use super::*;
use std::collections::HashSet;
const PATH: &str = r"Software\NowPlayingTaskbar\WordSync";
fn name(t: &Track) -> String {
    let identity = format!("{}|{}|{}", matching::norm(&t.artist), matching::norm(&t.title), t.duration_s);
    let hash = identity.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("{hash:016x}")
}
pub fn selected(t: &Track) -> u32 {
    crate::reg_dword(PATH, &name(t)).unwrap_or(0)
}

#[derive(Clone)]
pub(super) struct Edition {
    pub id: u32,
    pub seconds: i64,
    pub lyrics: Arc<Lyrics>,
    coverage: usize,
    first_ms: i64,
    album: String,
    credit: Credit,
}

// Neither the LRCLIB record nor the base Lyricsfile schema has an author field.
// Retain only explicit credits from the LRC header, never infer an author from the performer or album.
#[derive(Clone,Default)]
struct Credit { writer: String, timing: String }

fn display_metadata(value:&str)->String {
    let mut out=String::new();
    let mut space=false;
    for (i,c) in value.trim().chars().take(257).enumerate() {
        if i==256 {out.push('…');break}
        if c.is_control() || c.is_whitespace() {space=!out.is_empty();continue}
        if matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {continue}
        if space {out.push(' ');space=false}
        out.push(if c=='│'{'¦'}else{c});
    }
    out
}
fn lrc_credit(raw:&str)->Credit{
    let mut result=Credit::default();
    for line in raw.trim_start_matches('\u{feff}').lines().take(96) {
        let line=line.trim();
        if line.is_empty(){continue}
        // Never reinterpret a timestamped lyric, or text embedded in a lyric, as metadata.
        let mut rest=line;
        while let Some(tail)=rest.strip_prefix('[') {
            let Some((tag,after))=tail.split_once(']') else{return result};
            let Some((key,value))=tag.split_once(':') else{return result};
            if !key.bytes().all(|c|c.is_ascii_alphabetic()) {return result}
            if key.eq_ignore_ascii_case("au") && result.writer.is_empty(){result.writer=display_metadata(value);}
            if key.eq_ignore_ascii_case("by") && result.timing.is_empty(){result.timing=display_metadata(value);}
            rest=after.trim_start();
        }
        if !rest.is_empty() || (!result.writer.is_empty()&&!result.timing.is_empty()) {break}
    }
    result
}
// The native item retains readable detail text for accessibility and hover.
// A reserved, printable divider separates the short visual projection from details;
// display_metadata prevents an embedded provider value from becoming a divider.
const DETAIL_DIVIDER:&str=" │ ";
pub(crate) fn compact_caption(label:&str)->&str{label.split_once(DETAIL_DIVIDER).map_or(label,|(short,_)|short)}
pub(crate) fn full_caption(label:&str)->Option<&str>{label.split_once(DETAIL_DIVIDER).map(|(_,full)|full)}
pub(crate) fn compact_parts(label:&str)->Option<(&str,&str)>{
    full_caption(label)?;
    let short=compact_caption(label);
    let (before,_time)=short.rsplit_once(" · ")?;
    let (name,_percentage)=before.rsplit_once(" · ")?;
    Some((name,&short[name.len()..]))
}
fn seconds_label(ms:i64,lang:u32)->String{
    let whole=ms.max(0)/1000;
    let tenths=ms.max(0)/100%10;
    let n=if whole>=60{whole%60}else{whole};
    let decimal=if tenths==0{n.to_string()}else{
        format!("{}{}{}", n,if matches!(lang,1|6){'.'}else{','},tenths)
    };
    let seconds=crate::loc::local(lang,"{0} с").replace("{0}",&decimal);
    if whole>=60{crate::loc::local(lang,"{0} мин {1}").replace("{0}",&(whole/60).to_string()).replace("{1}",&seconds)}else{seconds}
}
impl Edition {
    fn label(&self)->String {
        let tr=crate::loc::tr;
        let named=|key:&str,name:&str|format!("{}: {}",tr(key),name);
        let short_name= if !self.credit.writer.is_empty(){self.credit.writer.clone()}
            else if !self.credit.timing.is_empty(){format!("{} ({})",self.credit.timing,tr("разметка"))}
            else{tr("Автор не указан").to_owned()};
        let time=seconds_label(self.first_ms,crate::loc::current());
        let short=format!("{} · {}% · {}",short_name,self.coverage,tr("старт {0}").replace("{0}",&time));
        let mut detail=Vec::with_capacity(6);
        if !self.credit.writer.is_empty(){detail.push(named("Автор текста",&self.credit.writer));}
        else {detail.push(tr("Автор не указан").to_owned());}
        if !self.credit.timing.is_empty(){detail.push(named("Разметка",&self.credit.timing));}
        if !self.album.is_empty(){detail.push(named("Альбом",&self.album));}
        detail.push(format!("#{}",self.id));
        detail.push(tr("Строк с метками слов: {0}%").replace("{0}",&self.coverage.to_string()));
        detail.push(tr("Первая метка слова от начала трека: {0}").replace("{0}",&time));
        format!("{short}{DETAIL_DIVIDER}{}",detail.join(" · "))
    }
}
pub(super) fn edition(
    row: &JsonObject,
    title: &str,
    artist: &str,
    seconds: Option<i64>,
    words_only: bool,
) -> Option<Edition> {
    let get = |key: &str| row.GetNamedString(&HSTRING::from(key)).unwrap_or_default().to_string_lossy();
    let id = row.GetNamedNumber(windows::core::h!("id")).ok()? as u32;
    let length = row.GetNamedNumber(windows::core::h!("duration")).ok()?;
    if id == 0
        || !(1.0..=3600.).contains(&length)
        || seconds.is_some_and(|s| (length - s as f64).abs() > 5.)
        || !lyricsfile::same_title(&get("trackName"), title)
        || !lyricsfile::same_artist(&get("artistName"), artist)
    {
        return None;
    }
    let track = Track {
        title: title.into(),
        artist: artist.into(),
        album: get("albumName"),
        duration_s: length.round() as i64,
        priority: 0,
        original_only: false, precise: true,
    };
    let synced=get("syncedLyrics");
    let mut l = lyricsfile::from_record(row, &track).unwrap_or_else(|| parse_catalog_lrc(&synced,&track));
    if (words_only && !l.has_words()) || !l.lines.iter().any(|line| !line.text.is_empty()) {
        return None;
    }
    let first = l.lines.iter().find_map(|line| line.words.first().map(|(ms, _)| *ms)).unwrap_or(0).max(0);
    let coverage=l.coverage()/10;
    l.variant = if l.has_words() {
        format!("Оригинал · Word Sync LRCLIB #{id}")
    } else {
        format!("Оригинал · LRCLIB #{id}")
    };
    Some(Edition { id, seconds: track.duration_s, lyrics: Arc::new(l), coverage, first_ms:first, album:display_metadata(&track.album), credit:lrc_credit(&synced) })
}
#[derive(Default)]
struct State {
    track: Option<Track>,
    editions: Vec<Edition>,
    loading: bool,
    failed: bool,
    request: Option<Arc<Queue>>,
}
static STATE: std::sync::LazyLock<Mutex<State>> = std::sync::LazyLock::new(Default::default);

pub fn choose(track: &Track, id: u32) -> bool {
    if id != 0 {
        let state = STATE.lock().unwrap_or_else(|e|e.into_inner());
        if state.track.as_ref() != Some(track) || !state.editions.iter().any(|e| e.id == id) {
            return false;
        }
    }
    crate::set_dword(PATH, &name(track), id);
    selected(track) == id
}

pub(super) fn preferred(track: &Track, q: &Queue, gen: u64, refresh: bool) -> Option<Arc<Lyrics>> {
    if !track.precise {
        return None;
    }
    let id = selected(track);
    if id == 0 {
        return None;
    }
    let cached = {
        let state = STATE.lock().ok()?;
        state.editions.iter().find(|e| state.track.as_ref() == Some(track) && e.id == id).map(|e|e.lyrics.clone())
    };
    if !refresh && cached.is_some() { return cached; }
    if cancelled(q, gen) { return None; }
    // A card retry should recheck the selected edition too. Keep the known
    // good timing if the provider is cooling down or sends a weaker edition.
    let fresh = (|| {
        let response = http_get_path(Site::Lrclib, format!("/api/get/{id}"), q, gen).ok()?;
        if response.code != 200 { return None; }
        let row = JsonObject::Parse(&HSTRING::from(response.body.as_str())).ok()?;
        let e = edition(&row, &track.title, &track.artist, Some(track.duration_s), true)?;
        (id == e.id).then_some(e)
    })();
    let Some(fresh) = fresh else { return cached; };
    if cached.as_ref().is_some_and(|old| old.coverage() > fresh.lyrics.coverage()) { return cached; }
    let result=fresh.lyrics.clone();
    if refresh && !cancelled(q,gen) {
        if let Ok(mut state)=STATE.lock() {
            if state.track.as_ref()==Some(track) {
                if let Some(row)=state.editions.iter_mut().find(|e| e.id==id) { *row=fresh; }
            }
        }
    }
    Some(result)
}

pub fn menu(track: Option<&Track>) -> (Vec<(u32, String)>, usize, bool) {
    if local_only(){return (vec![(0,"Только локальные тексты".into())],0,false);}
    let Some(t) = track else { return (vec![(0, "Нет текущей песни".into())], 0, false) };
    if !t.precise {
        return (vec![(0, "Включите приоритет Word Sync".into())], 0, false);
    }
    let id = selected(t);
    let state = STATE.lock().unwrap_or_else(|e|e.into_inner());
    let active = state.track.as_ref() == Some(t);
    let loading = active && state.loading;
    let caption = if loading {
        "Поиск версий…"
    } else if active && state.editions.is_empty() {
        if state.failed {
            "Поиск недоступен"
        } else {
            "Авто · нет версий Word Sync"
        }
    } else {
        "Автоматически"
    };
    let mut items = vec![(0, caption.to_owned())];
    if active {
        items.extend(state.editions.iter().map(|e| (e.id, e.label())));
    }
    if id != 0 && !items.iter().any(|i| i.0 == id) {
        items.push((id, format!("#{id} · сохранённая версия")));
    }
    let ix = items.iter().position(|i| i.0 == id).unwrap_or(0);
    (items, ix, !loading)
}

fn scan(track: &Track, queue: &Queue) -> (Vec<Edition>, bool) {
    let mut list = Vec::new();
    let mut seen = HashSet::new();
    let mut failed = true;
    for (n, path) in search_paths(track).into_iter().enumerate() {
        if n > 0 {
            std::thread::sleep(Duration::from_millis(380));
        }
        if cancelled(queue, 0) {
            break;
        }
        let Ok(r) = http_get_path(Site::Lrclib, path, queue, 0) else {
            break;
        };
        if r.code == 429 || r.code == 503 {
            break;
        }
        let Ok(rows) = JsonArray::Parse(&HSTRING::from(r.body.as_str())) else {
            continue;
        };
        failed = false;
        for i in 0..rows.Size().unwrap_or_default().min(20) {
            let Ok(row) = rows.GetObjectAt(i) else { continue };
            let id = row.GetNamedNumber(windows::core::h!("id")).unwrap_or_default() as u32;
            if id == 0 || !seen.insert(id) {
                continue;
            }
            if let Some(e) = edition(&row, &track.title, &track.artist, Some(track.duration_s), true) {
                list.push(e);
                if list.len() >= 32 {
                    break;
                }
            }
        }
        if list.len() >= 32 {
            break;
        }
    }
    list.sort_by_key(|e| (std::cmp::Reverse(e.lyrics.coverage()), (track.duration_s - e.seconds).abs(), e.id));
    (list, failed)
}

pub fn stop(){
    let mut state=STATE.lock().unwrap_or_else(|e|e.into_inner());
    if let Some(q)=state.request.take(){q.stopped.store(true,Ordering::Release);}
    *state=State::default();
}

pub fn start(track: Track) {
    if !track.precise || local_only() {
        return;
    }
    let queue = Arc::new(Queue::auxiliary());
    {
        let mut state = STATE.lock().unwrap_or_else(|e|e.into_inner());
        if let Some(old) = state.request.take() {
            old.stopped.store(true, Ordering::Release);
        }
        *state =
            State { track: Some(track.clone()), loading: true, request: Some(queue.clone()), ..Default::default() };
    }
    std::thread::spawn(move || {
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
        let (editions, failed) = scan(&track, &queue);
        let mut state = STATE.lock().unwrap_or_else(|e|e.into_inner());
        if !cancelled(&queue, 0) {
            state.editions = editions;
            state.loading = false;
            state.failed = failed;
            state.request = None;
        }
        drop(state);
        if initialized {
            unsafe { RoUninitialize() };
        }
    });
}

#[cfg(test)]
pub(crate) fn seed_ui_fixture(track:&Track){
    let mut list=Vec::new();
    for i in 0..14 {
        let header=match i{0=>"[au:Алёна Мирская]",1=>"[by:Кай Лин]",2=>"",
            3=>"[au:Марина Ветрова][by:Ян Ли]",4=>"[au:長谷川美緒]",5=>"[au:Анна Северная и тестовый коллектив инструментальной лаборатории с очень длинным названием в этой примерной записи без сокращений]",
            _=>"[au:Лина Рощина]"};
        let row=JsonObject::Parse(&HSTRING::from(format!(r#"{{"id":{},"trackName":"QA Editions","artistName":"QA Artist","albumName":"Северный сад","duration":180,"syncedLyrics":"{}\n[00:04]<00:04>Alpha <00:05>beta\n[00:08]Gamma delta"}}"#,500001+i,header))).unwrap();
        list.push(edition(&row,&track.title,&track.artist,Some(180),true).unwrap());
    }
    *STATE.lock().unwrap_or_else(|e|e.into_inner())=State{track:Some(track.clone()),editions:list,..Default::default()};
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn word_sync_credit_comes_only_from_explicit_lrc_metadata() {
        let a=lrc_credit("\u{feff}[ar:Performer][al:Album]\r\n[aU: Анастасия Ли ]\r\n[BY: Lin  Wei]\n[00:00.1] line");
        assert_eq!(a.writer,"Анастасия Ли");assert_eq!(a.timing,"Lin Wei");
        let a=lrc_credit("[al:Not a person]\n[ar:Performer]\n[00:00]line\n[au:Not a header]");
        assert!(a.writer.is_empty()&&a.timing.is_empty());
        assert_eq!(lrc_credit("[by:Timing only]").writer,"");
        assert_eq!(display_metadata("Тест\r\n\0  строки"),"Тест строки");
    }
    #[test]
    fn word_sync_compact_projection_preserves_identity_and_explains_metrics(){
        assert_eq!(seconds_label(0,2),"0 с");
        assert_eq!(seconds_label(650,2),"0,6 с");
        assert_eq!(seconds_label(4000,2),"4 с");
        assert_eq!(seconds_label(64400,2),"1 мин 4,4 с");
        assert_eq!(seconds_label(650,1),"0.6 s");
        assert_eq!(seconds_label(64400,1),"1 min 4.4 s");
        let row=JsonObject::Parse(&HSTRING::from(r#"{"id":123,"trackName":"QA","artistName":"Band","albumName":"Sample │ Album","duration":180,"syncedLyrics":"[au:Author · Name]\n[by:Sync Editor]\n[00:04]<00:04>Alpha <00:05>beta\n[00:08]Gamma"}"#)).unwrap();
        let e=edition(&row,"QA","Band",Some(180),true).unwrap();
        assert_eq!(e.id,123);
        let label=e.label();let short=compact_caption(&label);let full=full_caption(&label).unwrap();
        assert!(short.starts_with("Author · Name · 50% · "));
        assert!(!short.contains("#123"));
        assert!(full.contains("#123")&&full.contains("Sync Editor")&&full.contains("Sample ¦ Album")&&full.contains("50%"));
        let (head,tail)=compact_parts(&label).unwrap();assert_eq!(head,"Author · Name");
        assert!(tail.starts_with(" · 50% · "));
        assert!(compact_parts("Automatically").is_none());
        assert_eq!(compact_caption("Automatically"),"Automatically");
    }
    #[test]
    fn edition_checks_song_and_duration() {
        let row=JsonObject::Parse(&HSTRING::from(r#"{"id":123,"trackName":"Song","artistName":"Band","duration":180,"syncedLyrics":"[00:04]<00:04>More <00:05>words"}"#)).unwrap();
        assert_eq!(edition(&row, "Song", "Band", Some(180), true).unwrap().id, 123);
        assert!(edition(&row, "Other", "Band", Some(180), true).is_none());
        assert!(edition(&row, "Song", "Band", Some(209), true).is_none());
    }
    #[test]
    #[ignore = "Uses a public test song to check access to alternative Word Sync editions"]
    fn live_editions() {
        let t = Track {
            title: "Blinding Lights".into(),
            artist: "The Weeknd".into(),
            album: "After Hours".into(),
            duration_s: 200,
            priority: 0,
            original_only: false, precise: true,
        };
        let (list, err) = scan(&t, &Queue::auxiliary());
        println!("{} validated versions", list.len());
        assert!(!err && list.len() > 1 && list.iter().all(|e| e.lyrics.has_words()));
    }
}
