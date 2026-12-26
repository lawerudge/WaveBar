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
    label: String,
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
    let mut l = lyricsfile::from_record(row, &track).unwrap_or_else(|| parse_catalog_lrc(&get("syncedLyrics"),&track));
    if (words_only && !l.has_words()) || !l.lines.iter().any(|line| !line.text.is_empty()) {
        return None;
    }
    let first = l.lines.iter().find_map(|line| line.words.first().map(|(ms, _)| *ms)).unwrap_or(0).max(0);
    let label = format!(
        "#{id} · {}% · {}:{:02}.{} · {}",
        l.coverage() / 10,
        first / 60000,
        first / 1000 % 60,
        first / 100 % 10,
        track.album.replace(['\r', '\n', '\0'], " ").chars().take(55).collect::<String>()
    );
    l.variant = if l.has_words() {
        format!("Оригинал · Word Sync LRCLIB #{id}")
    } else {
        format!("Оригинал · LRCLIB #{id}")
    };
    Some(Edition { id, seconds: track.duration_s, lyrics: Arc::new(l), label })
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
        items.extend(state.editions.iter().map(|e| (e.id, e.label.clone())));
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
mod tests {
    use super::*;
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
