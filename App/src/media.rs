//! Reads "what is playing now" from Windows' System Media Transport Controls (the same source as
//! the volume flyout / lock screen media widget): only recognized players and confirmed web music.
//! Runs on its own thread. Session events wake it on seeks, pauses and rate changes.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode};
use windows::Media::MediaPlaybackType;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

/// Album art, square, premultiplied BGRA (as GDI wants it).
pub struct Art {
    pub side: i32,
    pub px: Vec<u32>,
    /// Average colour (r, g, b), used to tint the card.
    pub avg: (u8, u8, u8),
    pub palette: [crate::Rgb; 2],
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub has_session: bool,
    pub playing: bool,
    pub(crate) card_play: Option<play_button::Route>,
    pub shuffle: Option<bool>,
    /// A positive, fresh Spotify UIA observation; the native bool cannot distinguish Smart.
    pub(crate) shuffle_smart: bool,
    /// Local identity of this GSMTC session instance, not just its app name.
    pub shuffle_session: u64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source: String,
    pub pos_ms: i64,
    pub dur_ms: i64,
    /// A known seekable recording changed before Windows provided its new range.
    pub(crate) timeline_pending: bool,
    pub(crate) position_unknown:bool,
    pub rate: f64,
    /// Time at which pos_ms was measured. Retained when temporarily reusing a snapshot.
    pub captured_at: Option<Instant>,
    pub art: Option<Arc<Art>>,
    pub(crate) cover_pending:bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShuffleTrack {
    session: u64,
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: String,
}

impl ShuffleTrack {
    pub fn from_snapshot(s: &Snapshot) -> Self {
        Self { session: s.shuffle_session, source: s.source.clone(), title: s.title.clone(),
            artist: s.artist.clone(), album: s.album.clone() }
    }

    pub(super) fn matches(&self, s: &Snapshot) -> bool {
        self.session == s.shuffle_session && self.source == s.source && self.title == s.title
            && self.artist == s.artist && self.album == s.album
    }
}

pub enum Cmd {
    Refresh,
    Resync,
    PowerResumed,
    Toggle,
    Next,
    Prev,
    /// Resolve a fraction against the confirmed range of this particular recording.
    Seek(ShuffleTrack, f32, Instant),
    Shuffle(ShuffleTrack, Instant),
}

mod covers;
mod handoff;
use handoff::{CoverRead, Sample};
type ArtRequest = (u64, String, Properties);
static NEXT_ART_GENERATION:AtomicU64=AtomicU64::new(1);
fn wake(tx:&Weak<Sender<Cmd>>, pending:&AtomicBool) {
    if !pending.swap(true,Ordering::AcqRel) { if let Some(tx)=tx.upgrade(){let _=tx.send(Cmd::Refresh);} }
}
mod actions;
pub(crate) mod play_button;
const ART_SIDE: i32 = 176;
/// 100-ns ticks between 1601-01-01 (WinRT DateTime) and 1970-01-01.
const EPOCH_DIFF_TICKS: i64 = 116_444_736_000_000_000;

struct Watch {
    session: Session,
    timeline: Option<i64>,
    playback: Option<i64>,
    metadata: Option<i64>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(token) = self.timeline { let _ = self.session.RemoveTimelinePropertiesChanged(token); }
        if let Some(token) = self.playback { let _ = self.session.RemovePlaybackInfoChanged(token); }
        if let Some(token) = self.metadata { let _ = self.session.RemoveMediaPropertiesChanged(token); }
    }
}

impl Watch {
    fn new(session: Session, tx: Weak<Sender<Cmd>>, pending: Arc<AtomicBool>, metadata_dirty: Arc<AtomicBool>) -> Self {
        // Never block a WinRT callback on a media read or build up a queue of obsolete samples.
        let notify = move || {
            wake(&tx,&pending);
            Ok(())
        };
        let changed = notify.clone();
        let timeline = session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| changed())).ok();
        let changed = notify.clone();
        let playback = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| changed())).ok();
        let metadata = session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            metadata_dirty.store(true, Ordering::Release);
            notify()
        })).ok();
        Self { session, timeline, playback, metadata }
    }
}

enum NativeIntent { Toggle, Next, Prev, Seek(u64,i64,Instant) }
#[derive(Default)]
struct NativeQueue {
    queued:std::collections::VecDeque<(Session,NativeIntent)>,
    active:Option<(windows_future::IAsyncOperation<bool>,Instant)>,
}
impl NativeQueue {
    fn push(&mut self, s:Session, intent:NativeIntent){
        if matches!(intent,NativeIntent::Seek(..)){self.queued.retain(|(_,c)|!matches!(c,NativeIntent::Seek(..)));}
        if self.queued.len()<32{self.queued.push_back((s,intent));}
    }
    fn retain_seek(&mut self,generation:u64){
        self.queued.retain(|(_,i)|!matches!(i,NativeIntent::Seek(g,_,at) if *g!=generation || at.elapsed()>=Duration::from_secs(2)));
    }
    fn tick(&mut self, session:Option<&Session>, seek_ready:bool)->bool {
        if let Some((op,at))=self.active.take(){
            match op.Status() {
                Ok(windows_future::AsyncStatus::Started) if at.elapsed()<Duration::from_secs(2)=>{self.active=Some((op,at));return false;}
                Ok(windows_future::AsyncStatus::Completed)=>{let _=op.GetResults();}
                _=>{let _=op.Cancel();}
            }
            // Re-read identity/range before running the next action; a completed skip
            // may have replaced the recording since a seek was originally queued.
            return true;
        }
        while let Some((s,intent))=self.queued.pop_front(){
            if Some(&s)!=session{continue;}
            if matches!(intent,NativeIntent::Seek(..)) {
                if !seek_ready {self.queued.push_front((s,intent));break;}
                if !s.GetPlaybackInfo().and_then(|i|i.Controls()).and_then(|c|c.IsPlaybackPositionEnabled()).unwrap_or(false) {continue;}
            }
            let op=match intent {
                NativeIntent::Toggle=>s.TryTogglePlayPauseAsync(),NativeIntent::Next=>s.TrySkipNextAsync(),
                NativeIntent::Prev=>s.TrySkipPreviousAsync(),NativeIntent::Seek(_,ms,_)=>s.TryChangePlaybackPositionAsync(ms.saturating_mul(10_000)),
            };
            if let Ok(op)=op{self.active=Some((op,Instant::now()));break;}
        }
        false
    }
}

pub fn spawn(rx: Receiver<Cmd>, tx: Weak<Sender<Cmd>>, deliver: impl Fn(Snapshot) + Send + 'static) {
    std::thread::spawn(move || {
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
        let pending = Arc::new(AtomicBool::new(false));
        let cover_wake=(tx.clone(),pending.clone());
        let (art_tx, art_rx) = std::sync::mpsc::channel::<ArtRequest>();
        let (cover_tx, cover_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() { return; }
            let mut store = covers::Store::new();
            while let Ok(mut request) = art_rx.recv() {
                while let Ok(newest) = art_rx.try_recv() { request = newest; }
                let (generation, key, props) = request;
                if let Some(hit) = store.lookup(&key) {
                    if cover_tx.send((generation, CoverRead::Cache(hit))).is_err() { break; }
                    wake(&cover_wake.0,&cover_wake.1);
                }
                // A cached cover appears immediately. A newer thumbnail from the
                // player wins, but a failed refresh must never erase the hit.
                let read = read_thumbnail(&props);
                if let CoverRead::Ready(ref cover)=read {store.remember(&key,cover);}
                if cover_tx.send((generation, read)).is_err() { break; }
                wake(&cover_wake.0,&cover_wake.1);
            }
            unsafe { RoUninitialize(); }
        });
        let mut plays=Plays::default(); let mut probes=Vec::new();
        let mut mgr: Option<Manager> = None;
        let mut cache = SessionCache::default();
        let mut seek: Option<(ShuffleTrack,f32,Instant)>=None;
        let mut native=NativeQueue::default();
        let metadata_dirty = Arc::new(AtomicBool::new(true));
        let mut watch: Option<Watch> = None;
        let mut session_epoch = 0u64;
        let shuffle = actions::Controller::new(tx.clone(),pending.clone());
        let mut card_play = play_button::Controller::new(tx.clone());
        let mut last_good: Option<Snapshot> = None;
        let mut last_good_at = Instant::now();
        let mut resync = false;
        let mut power_resumed = false;
        loop {
            let reacquiring=watch.is_none() && last_good.is_some() && last_good_at.elapsed()<Duration::from_millis(1250);
            let command = rx.recv_timeout(if native.active.is_some() || reacquiring {Duration::from_millis(32)}else{cache.poll_interval()});
            match command {
                Ok(Cmd::Refresh) => pending.store(false, Ordering::Release),
                Ok(Cmd::Resync) => resync = true,
                Ok(Cmd::PowerResumed) => power_resumed = true,
                Ok(Cmd::Shuffle(track, clicked)) => {
                    // Re-resolve the selected session at execution. Never use a
                    // replacement session simply because it has the same AUMID.
                    let selected = mgr.as_ref().and_then(|m| pick_session(m, &mut plays, &mut probes));
                    if let (Some(manager), Some(selected)) = (mgr.as_ref(), selected.filter(|s|
                        watch.as_ref().is_some_and(|w| &w.session == s)
                        && session_epoch == track.session))
                    {
                        shuffle.dispatch(manager, selected, track, clicked);
                    }
                }
                Ok(Cmd::Seek(track, fraction, clicked)) => {
                    if fraction.is_finite() { seek=Some((track,fraction.clamp(0.,1.),clicked)); }
                }
                Ok(cmd) => {
                    if mgr.is_none() {
                        mgr = Manager::RequestAsync().ok().and_then(|op| op.join().ok());
                    }
                    let sess = mgr.as_ref().and_then(|m|pick_session(m,&mut plays,&mut probes));
                    if let Some(s) = &sess {
                        let intent=match cmd { Cmd::Toggle=>NativeIntent::Toggle, Cmd::Next=>NativeIntent::Next,
                            Cmd::Prev=>NativeIntent::Prev, _=>unreachable!() };
                        native.push(s.clone(),intent);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if mgr.is_none() {
                mgr = Manager::RequestAsync().ok().and_then(|op| op.join().ok());
            }
            let sess = mgr.as_ref().and_then(|m|pick_session(m,&mut plays,&mut probes));
            if watch.as_ref().map(|w| &w.session) != sess.as_ref() {
                card_play.clear();
                shuffle.clear();
                session_epoch = session_epoch.wrapping_add(1).max(1);
                cache = SessionCache::default();
                // A provider can briefly replace its session while skipping. Never borrow
                // another application's artwork, or bring back art after the grace period.
                if let Some(last)=last_good.as_ref().filter(|v|last_good_at.elapsed()<Duration::from_millis(1250)
                    && sess.as_ref().and_then(|s|s.SourceAppUserModelId().ok()).is_some_and(|id|id.to_string()==v.source)) {
                    cache.cover.current=last.art.clone();
                }
                metadata_dirty.store(true, Ordering::Release);
                watch = sess.clone().map(|s| Watch::new(s, tx.clone(), pending.clone(), metadata_dirty.clone()));
            }
            while let Ok((generation, read)) = cover_rx.try_recv() {
                if cache.cover.receive(generation,read)==Some(true){cache.art_pending=false;}
            }
            let fresh = sess.as_ref().and_then(|s| read(
                s, &mut cache, &metadata_dirty, &art_tx, &mut resync, &mut power_resumed
            ));
            let snapshot = if let (Some((mut snapshot,status,status_sampled_at)), Some(s), Some(manager)) = (fresh, sess.as_ref(), mgr.as_ref()) {
                snapshot.shuffle_session = session_epoch;
                if let Some((track,fraction,clicked))=seek.take() {
                    if track.matches(&snapshot) && !cache.switched.is_some_and(|at|clicked<at) && clicked.elapsed()<Duration::from_secs(2) {
                        if snapshot.dur_ms>0 && !snapshot.timeline_pending && !cache.timeline.probing() && cache.metadata_request.is_none() {
                            let time=cache.start.saturating_add((snapshot.dur_ms as f64*fraction as f64).round() as i64);
                            native.push(s.clone(), NativeIntent::Seek(cache.cover.generation,time,clicked));
                        }else if snapshot.timeline_pending || cache.timeline.probing() || cache.metadata_request.is_some(){seek=Some((track,fraction,clicked));}
                    }
                }
                card_play.publish(s, &mut snapshot, status, status_sampled_at);
                shuffle.observe(manager, s, &mut snapshot);
                last_good_at = Instant::now();
                last_good = Some(snapshot.clone());
                snapshot
            } else {
                card_play.clear();
                shuffle.clear();
                // Spotify may briefly withdraw its media session while changing tracks.
                // A short grace period prevents a false disappearance/reappearance animation.
                if last_good_at.elapsed() <= Duration::from_millis(1250) && !last_good.as_ref().is_some_and(|p|browser(&p.source)) {
                    let mut held = last_good.clone().unwrap_or_default();
                    held.card_play = None;
                    held.shuffle_session = 0;
                    held.shuffle = None;
                    held.shuffle_smart = false;
                    held.cover_pending=true;
                    held
                } else {
                    last_good = None;
                    Snapshot::default()
                }
            };
            // A queued seek must still target the same identity when it reaches the front.
            native.retain_seek(cache.cover.generation);
            let ready=snapshot.has_session && !snapshot.position_unknown && snapshot.dur_ms>0 && snapshot.shuffle_session!=0 && !cache.timeline.probing() && cache.metadata_request.is_none() && !metadata_dirty.load(Ordering::Acquire);
            if native.tick(sess.as_ref(),ready) {metadata_dirty.store(true,Ordering::Release);wake(&tx,&pending);}
            if metadata_dirty.load(Ordering::Acquire) && sess.is_some(){wake(&tx,&pending);}
            deliver(snapshot);
        }
        shuffle.clear();
        drop(native);
        drop(cache);
        drop(probes);
        drop(card_play);
        drop(watch);
        drop(mgr);
        if initialized { unsafe { RoUninitialize() }; }
    });
}

/// Browser sessions are excluded even when a page incorrectly labels video as Music.
fn music_source(id: &str, playback: Option<MediaPlaybackType>) -> bool {
    if playback == Some(MediaPlaybackType::Video) || playback == Some(MediaPlaybackType::Image) { return false; }
    // The Windows Music tag also covers local players and arbitrary media.
    // Browser sessions are checked against the extension separately.
    matches!(crate::dynamics::player_key(id).as_str(),
        "spotify" | "yandexmusic" | "applemusic" | "apple music" |
        "vkmusic" | "vk music" | "vk-music" | "com.vk.music")
}

pub static PRIORITY:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(0);
fn browser(id:&str)->bool{
    let id=id.to_lowercase();
    ["chrome","msedge","brave","vivaldi","opera","browser","firefox","chromium","microsoftedge"].iter().any(|name|id.contains(name))
}
fn preferred(priority:u32,id:&str,site:Option<&str>)->bool {
    match priority {
        1=>crate::dynamics::player_key(id)=="spotify" || (browser(id) && site==Some("open.spotify.com")),
        2=>crate::dynamics::player_key(id)=="yandexmusic" || (browser(id) && matches!(site,
            Some("music.yandex.ru" | "music.yandex.by" | "music.yandex.kz" | "music.yandex.com" | "music.yandex.uz"))),
        3=>crate::dynamics::player_key(id)=="applemusic" || site==Some("music.apple.com"),
        4=>site==Some("music.youtube.com"),
        5=>matches!(site,Some("soundcloud.com"|"www.soundcloud.com")),
        6=>matches!(site,Some("vk.com"|"m.vk.com"|"www.vk.com"|"vk.ru")),
        7=>site.is_some(),
        _=>false,
    }
}
#[derive(Default)]
struct Plays { previous:std::collections::HashMap<String,(bool,u64)>, tick:u64 }
impl Plays{
    fn rank(&mut self,source:&str,playing:bool,prefer:bool,current:bool)->(bool,bool,u64,bool){
        let e=self.previous.entry(source.to_owned()).or_default();
        if playing && !e.0 {e.1=self.tick;}
        e.0=playing;
        (playing,prefer,e.1,current)
    }
}
struct Probe { session:Session, op:windows_future::IAsyncOperation<Properties>, started:Instant, track:Option<(String,String)> }
fn web_site(probes:&mut Vec<Probe>,s:&Session)->Option<String>{
    if !crate::web_music::active(){probes.clear();return None}
    probes.retain(|p|p.started.elapsed()<Duration::from_secs(2));
    let Some(p)=probes.iter_mut().find(|p|&p.session==s) else {
        probes.push(Probe{session:s.clone(),op:s.TryGetMediaPropertiesAsync().ok()?,started:Instant::now(),track:None});
        return None;
    };
    if p.op.Status().ok()?==windows_future::AsyncStatus::Completed {
        let v=p.op.GetResults().ok()?;
        p.track=Some((v.Title().ok()?.to_string(),v.Artist().unwrap_or_default().to_string()));
        p.op=s.TryGetMediaPropertiesAsync().ok()?;
        p.started=Instant::now();
    }
    let (title,artist)=p.track.as_ref()?;
    crate::web_music::confirm(title,artist)
}
fn pick_session(mgr:&Manager,plays:&mut Plays,probes:&mut Vec<Probe>)->Option<Session>{
    let priority=PRIORITY.load(Ordering::Relaxed);
    let current=mgr.GetCurrentSession().ok();
    plays.tick+=1;
    let mut seen=Vec::new();
    let mut best=None;
    for s in mgr.GetSessions().ok()? {
        let source=s.SourceAppUserModelId().unwrap_or_default().to_string();
        let Ok(info)=s.GetPlaybackInfo() else{continue};
        let kind=info.PlaybackType().ok().and_then(|p|p.Value().ok());
        let playing=info.PlaybackStatus().ok()==Some(Status::Playing);
        let site=if browser(&source) {
            if !playing {continue;}
            let Some(site)=web_site(probes,&s) else{continue;};
            Some(site)
        }else{
            if !music_source(&source,kind){continue}
            None
        };
        let id=format!("{}|{}",source,site.as_deref().unwrap_or(""));
        let rank=plays.rank(&id,playing,preferred(priority,&source,site.as_deref()),current.as_ref()==Some(&s));
        seen.push(id);
        if best.as_ref().is_none_or(|(r,_)|rank>*r){best=Some((rank,s));}
    }
    plays.previous.retain(|k,_|seen.contains(k));
    best.map(|(_,s)|s)
}
#[test]
fn most_recent_play_wins_unless_manually_overridden(){
    let mut p=Plays::default();
    p.tick=1;
    p.rank("Spotify",true,false,true);
    p.tick=2;
    let y=p.rank("Yandex",true,false,false);
    assert!(y>p.rank("Spotify",true,false,true));
    assert!(y<p.rank("Spotify",true,true,false));
    assert!(y>p.rank("Spotify",false,true,false));
    p.tick=3;
    assert!(y<p.rank("Spotify",true,false,false));
    assert!(preferred(4,"chrome.exe",Some("music.youtube.com")));
    assert!(!preferred(4,"chrome.exe",Some("youtube.com")));
}

#[test]
fn existing_app_priority_accepts_only_a_confirmed_matching_web_player() {
    assert!(preferred(1,"Spotify.exe",None) && preferred(2,"YandexMusic.exe",None));
    assert!(!preferred(1,"chrome.exe",None));
    assert!(preferred(1,"chrome.exe",Some("open.spotify.com")));
    assert!(!preferred(1,"another-player.exe",Some("open.spotify.com")));
    assert!(!preferred(1,"chrome.exe",Some("open.spotify.com.invalid")));
    for domain in ["music.yandex.ru","music.yandex.by","music.yandex.kz","music.yandex.com","music.yandex.uz"] {
        assert!(preferred(2,"browser.exe",Some(domain)));
        assert!(!preferred(1,"browser.exe",Some(domain)));
    }
    assert!(!preferred(2,"browser.exe",Some("music.yandex.kz.invalid")));
    let mut plays=Plays::default();
    let desktop=plays.rank("Spotify.exe",true,preferred(1,"Spotify.exe",None),false);
    let alternative=plays.rank("browser.exe",true,preferred(1,"browser.exe",Some("music.yandex.ru")),true);
    assert!(desktop>alternative,"the existing desktop preference must still work");
    let desktop=plays.rank("Spotify.exe",true,preferred(2,"Spotify.exe",None),true);
    let yandex_web=plays.rank("browser.exe",true,preferred(2,"browser.exe",Some("music.yandex.ru")),false);
    assert!(yandex_web>desktop,"confirmed Yandex web session must win its own existing priority");
    assert!(preferred(6,"chrome.exe",Some("vk.ru")) && !preferred(6,"chrome.exe",Some("vkvideo.ru")));
    assert!(preferred(7,"chrome.exe",Some("play.qobuz.com")));
}

#[derive(Default)]
struct SessionCache {
    metadata: Option<Metadata>,
    metadata_request: Option<(windows_future::IAsyncOperation<Properties>, Instant)>,
    metadata_checked: Option<Instant>,
    cover: handoff::Cover,
    timeline: handoff::Timeline,
    switched: Option<Instant>,
    start:i64,
    art_pending: bool,
    tries: u32,
    requested_art: Option<Instant>,
    clock: Option<Playhead>,
}

impl SessionCache {
    fn poll_interval(&self)->Duration {
        let now=Instant::now();
        if self.metadata_request.as_ref().is_some_and(|(_,at)|now.saturating_duration_since(*at)<Duration::from_millis(450))
            || self.timeline.probing() || self.timeline.changing() && self.switched.is_some_and(|at|now.saturating_duration_since(at)<Duration::from_millis(450)) {
            Duration::from_millis(24)
        }else{Duration::from_millis(180)}
    }
}

struct Metadata {
    key: String,
    title: String,
    artist: String,
    album: String,
    source: String,
}

pub fn valid_rate(rate: f64) -> f64 {
    if (0.05..=16.0).contains(&rate) { rate } else { 1.0 }
}

pub fn advance(elapsed: Duration, rate: f64) -> i64 {
    (elapsed.as_secs_f64() * 1000.0 * valid_rate(rate)).round() as i64
}

/// One monotonic clock per recording. A repeated player timestamp isn't a new observation.
#[derive(Clone, Copy)]
struct Playhead {
    raw: i64,
    stamp: Option<i64>,
    pos: i64,
    at: Instant,
    sampled_at: Instant,
    awaiting_fresh_timeline: bool,
    playing: bool,
    rate: f64,
}

impl Playhead {
    fn position(self, now: Instant) -> i64 {
        let elapsed = if self.playing { advance(now.saturating_duration_since(self.at), self.rate) } else { 0 };
        self.pos.saturating_add(elapsed)
    }

    fn after_suspend(mut self, now: Instant) -> Self {
        self.pos = self.position(self.sampled_at);
        self.at = now;
        self.sampled_at = now;
        self.awaiting_fresh_timeline = true;
        self
    }
}

fn synchronize(previous: Option<&Playhead>, raw: i64, stamp: Option<i64>, age_ms: i64,
               playing: bool, rate: f64, now: Instant) -> Playhead {
    let mut pos = raw;
    let mut awaiting_fresh_timeline = false;
    if playing { pos = pos.saturating_add((age_ms as f64 * rate).round() as i64); }
    if let Some(old) = previous {
        let predicted = old.position(now);
        if old.raw == raw && old.stamp == stamp {
            if old.playing == playing && old.rate == rate {
                return Playhead { sampled_at: now, ..*old };
            }
            // Some players update playback before reporting a fresh media position.
            pos = predicted;
            awaiting_fresh_timeline = true;
        } else {
            // Some sessions advance Position while leaving LastUpdatedTime unchanged.
            let transport_changed = old.playing != playing || old.rate != rate;
            if stamp == old.stamp || ((old.awaiting_fresh_timeline || transport_changed) && age_ms > 1500) {
                pos = raw;
            }
            let drift = pos.saturating_sub(predicted);
            if !old.awaiting_fresh_timeline && playing && old.playing && rate == old.rate
                && (-80..=80).contains(&drift)
            {
                // Correct most of the error on every fresh observation, without jittering words.
                pos = (predicted + drift * 3 / 4).max(old.pos);
            }
        }
    }
    Playhead {
        raw, stamp, pos: pos.max(0), at: now, sampled_at: now,
        awaiting_fresh_timeline, playing, rate,
    }
}

fn display_metadata(value: &[u16]) -> String {
    // Limit untrusted media properties before copying them into each snapshot.
    char::decode_utf16(value.iter().copied().take(4096))
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

#[test]
fn metadata_is_bounded_and_single_line() {
    assert_eq!(display_metadata(&"曲\0🎵\nA".encode_utf16().collect::<Vec<_>>()), "曲 🎵 A");
    assert_eq!(display_metadata(&[65; 8192]).len(),4096);
}

fn update_metadata(s: &Session, cache: &mut SessionCache, dirty: &AtomicBool,
                   art_tx: &Sender<ArtRequest>) {
    let period=if cache.timeline.probing(){Duration::from_millis(100)}else{Duration::from_millis(900)};
    let due = cache.metadata_checked.is_none_or(|t| t.elapsed() >= period);
    // A provider metadata notification supersedes the request started for the preceding
    // recording, even when it is still pending. Never publish that intermediate result.
    let invalidated=dirty.swap(false,Ordering::AcqRel);
    if invalidated { if let Some((op,_))=cache.metadata_request.take(){let _=op.Cancel();} }
    if cache.metadata_request.is_none() && (invalidated || due) {
        let now = Instant::now();
        cache.metadata_checked = Some(now);
        cache.metadata_request = s.TryGetMediaPropertiesAsync().ok().map(|op| (op, now));
    }
    let Some((op, requested)) = cache.metadata_request.take() else { return; };
    match op.Status() {
        Ok(windows_future::AsyncStatus::Completed) => {},
        Ok(windows_future::AsyncStatus::Started) if requested.elapsed() < Duration::from_secs(2) => {
            cache.metadata_request = Some((op, requested));
            return;
        }
        _ => { let _ = op.Cancel(); return; }
    }
    let Ok(props) = op.GetResults() else { return; };
    if dirty.load(Ordering::Acquire) {return;}
    let title = props.Title().map(|h| display_metadata(&h)).unwrap_or_default();
    let artist = props.Artist().map(|h| display_metadata(&h)).unwrap_or_default();
    let album = props.AlbumTitle().map(|h| display_metadata(&h)).unwrap_or_default();
    let source = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
    let allowed=if browser(&source){crate::web_music::confirm(&title,&artist).is_some()}
        else{music_source(&source,props.PlaybackType().ok().and_then(|p|p.Value().ok()))};
    if !allowed {
        cache.metadata = None;
        return;
    }
    if title.is_empty() && artist.is_empty() { return; }
    let key = format!("{source}\u{1}{title}\u{1}{artist}\u{1}{album}");
    if cache.metadata.as_ref().is_none_or(|meta| meta.key != key) {
        cache.metadata = Some(Metadata { key: key.clone(), title, artist, album, source });
        let now=Instant::now();
        cache.timeline.switch(now);
        cache.switched=Some(now);
        cache.cover.switch(NEXT_ART_GENERATION.fetch_add(1,Ordering::Relaxed));
        cache.art_pending = false;
        cache.tries = 0;
        cache.requested_art = None;
        cache.clock = None;
    }
    if cache.cover.current.is_none() && !cache.art_pending
        && cache.requested_art.is_none_or(|t| t.elapsed() >= covers::retry(cache.tries)) {
        cache.tries = cache.tries.saturating_add(1);
        cache.requested_art = Some(Instant::now());
        cache.art_pending = art_tx.send((cache.cover.generation,key, props)).is_ok();
    }
}

fn read(s: &Session, cache: &mut SessionCache, dirty: &AtomicBool,
        art_tx: &Sender<ArtRequest>, resync: &mut bool,
        power_resumed: &mut bool) -> Option<(Snapshot,Status,Instant)> {
    update_metadata(s, cache, dirty, art_tx);
    let meta = cache.metadata.as_ref()?;
    if browser(&meta.source) && crate::web_music::confirm(&meta.title,&meta.artist).is_none(){return None;}
    // A card intent can only be confirmed by a stable sample taken after its ack.
    // Do not date an old status with the later timestamp used for the timeline.
    let status_sampled_at = Instant::now();
    let info = s.GetPlaybackInfo().ok()?;
    let status = info.PlaybackStatus().ok()?;
    let playing = status == Status::Playing;
    let rate = valid_rate(info.PlaybackRate().and_then(|v| v.Value()).unwrap_or(1.0));
    let ms = |d: windows::Foundation::TimeSpan| d.Duration / 10_000;
    let timeline = s.GetTimelineProperties().ok();
    let start = timeline.as_ref().and_then(|t| t.StartTime().ok()).map(ms).unwrap_or(0);
    let dur = (timeline.as_ref().and_then(|t| t.EndTime().ok()).map(ms).unwrap_or(0) - start).max(0);
    let raw = timeline.as_ref().and_then(|t| t.Position().ok()).map(|p| ms(p) - start);
    let stamp = timeline.as_ref().and_then(|t| t.LastUpdatedTime().ok()).map(|t| t.UniversalTime);
    let at = Instant::now();
    let wall = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| (d.as_nanos() / 100) as i64).unwrap_or(0) + EPOCH_DIFF_TICKS;
    let age = stamp.map(|t| wall.saturating_sub(t) / 10_000).filter(|ms| (0..6 * 3_600_000).contains(ms)).unwrap_or(0);
    let mut previous = cache.clock;
    if raw.is_some() {
        let awake = std::mem::take(power_resumed);
        let manual = std::mem::take(resync);
        if awake {
            previous = previous.map(|clock| clock.after_suspend(at));
        } else if manual {
            previous = None;
        }
    }
    if raw.is_some() && dirty.load(Ordering::Acquire) {return None;}
    let changing=cache.timeline.changing();
    let handoff=cache.timeline.retiring();
    if let Some(raw)=raw {
        if cache.timeline.accept(Sample{raw,stamp,duration:dur},at){
            cache.start=start;
            // Some sessions send a new timeline before (or instead of) their metadata
            // event. Probe the identity at this discontinuity, not 900 ms later.
            if cache.timeline.reset_seen_at(at) {dirty.store(true,Ordering::Release);}
            // Do not add the retired track's timestamp age to a new position.
            cache.clock=Some(synchronize(previous.as_ref(),raw,stamp,if changing && handoff{0}else{age},playing,rate,at));
        }
    }
    // A missing/stale position must not keep an old running clock alive after Pause.
    if let Some(old)=cache.clock.filter(|old|old.playing!=playing || old.rate!=rate) {
        cache.clock=Some(synchronize(Some(&old),old.raw,old.stamp,0,playing,rate,at));
    }
    let dur=cache.timeline.last.map_or(0,|s|s.duration);
    let pos=cache.clock.map_or(0,|clock|clock.position(at));
    let pos=if dur>0 {pos.min(dur)} else {pos};
    let timeline_pending=cache.timeline.changing() && cache.switched.is_some_and(|t|t.elapsed()<Duration::from_secs(2))
        && info.Controls().and_then(|c|c.IsPlaybackPositionEnabled()).unwrap_or(false);
    Some((Snapshot { has_session: true, playing, card_play: None, shuffle: info.IsShuffleActive().and_then(|v| v.Value()).ok(), shuffle_smart: false, shuffle_session: 0, title: meta.title.clone(), artist: meta.artist.clone(),
        album: meta.album.clone(), source: meta.source.clone(), pos_ms: pos, dur_ms: dur,
        captured_at: cache.clock.map(|_|at), timeline_pending, position_unknown:cache.clock.is_none(), rate, art: cache.cover.shown(), cover_pending:cache.cover.pending() },status,status_sampled_at))
}

fn bounded<T: windows_core::RuntimeType + 'static>(op: windows_future::IAsyncOperation<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        match op.Status().ok()? {
            windows_future::AsyncStatus::Completed => return op.GetResults().ok(),
            windows_future::AsyncStatus::Started if start.elapsed() < Duration::from_millis(1800) => {
                std::thread::sleep(Duration::from_millis(12));
            }
            _ => { let _ = op.Cancel(); return None; }
        }
    }
}

// WinRT's projected property maps both a successful null and a failed getter into Err.
// Preserve the HRESULT distinction: an IPC/decode error must not erase the retained cover.
fn read_thumbnail(props:&Properties)->CoverRead {
    use windows_core::Interface;
    let mut raw=std::ptr::null_mut();
    let result=unsafe{(Interface::vtable(props).Thumbnail)(Interface::as_raw(props), &mut raw)};
    if result.is_err(){return CoverRead::Failed;}
    if raw.is_null(){return CoverRead::Absent;}
    let stream=unsafe{windows::Storage::Streams::IRandomAccessStreamReference::from_raw(raw)};
    load_art(stream).map_or(CoverRead::Failed,|art|CoverRead::Ready(Arc::new(art)))
}

fn load_art(r: windows::Storage::Streams::IRandomAccessStreamReference) -> Option<Art> {
    let stream = bounded(r.OpenReadAsync().ok()?)?;
    let dec = bounded(BitmapDecoder::CreateAsync(&stream).ok()?)?;
    let (w, h) = (dec.PixelWidth().ok()? as f64, dec.PixelHeight().ok()? as f64);
    if w < 8.0 || h < 8.0 || w*h > 64_000_000.0 || w.max(h) > 16.0*w.min(h) {
        return None;
    }
    // Scale so the short side is ART_SIDE, then centre-crop to a square.
    let k = ART_SIDE as f64 / w.min(h);
    let (sw, sh) = (((w * k).round() as u32).max(ART_SIDE as u32), ((h * k).round() as u32).max(ART_SIDE as u32));
    let tf = BitmapTransform::new().ok()?;
    tf.SetScaledWidth(sw).ok()?;
    tf.SetScaledHeight(sh).ok()?;
    let data = bounded(dec
        .GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &tf, ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage)
        .ok()?)?
        .DetachPixelData()
        .ok()?;
    let bytes: &[u8] = &data;
    if bytes.len() < sw.checked_mul(sh)?.checked_mul(4)? as usize || !bytes.as_chunks::<4>().0.iter().any(|p| p[3] > 16) {
        return None;
    }
    let side = ART_SIDE as usize;
    let (x0, y0) = ((sw as usize - side) / 2, (sh as usize - side) / 2);
    let mut px = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let i = ((y0 + y) * sw as usize + x0 + x) * 4;
            let (b, g, r) = (bytes[i] as u32, bytes[i + 1] as u32, bytes[i + 2] as u32);
            px.push(0xFF00_0000 | r << 16 | g << 8 | b);
        }
    }
    assemble_art(px)
}

fn assemble_art(px: Vec<u32>) -> Option<Art> {
    if px.len() != (ART_SIDE*ART_SIDE) as usize || px.iter().any(|v| v>>24 != 255) {return None}
    let avg_ch = |shift: u32| (px.iter().map(|p| (p >> shift) & 255).sum::<u32>() / px.len() as u32) as u8;
    let avg = (avg_ch(16), avg_ch(8), avg_ch(0));
    let palette = crate::appearance::cover_colors(&px, avg);
    Some(Art { side: ART_SIDE, px, avg, palette })
}

/// "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify" / "Spotify.exe" / "chrome.exe" -> "Spotify" / "Chrome".
pub fn pretty_source(id: &str) -> String {
    let base = id.rsplit('!').next().unwrap_or(id);
    let base = base.rsplit(['\\', '/']).next().unwrap_or(base);
    let base = base.strip_suffix(".exe").or_else(|| base.strip_suffix(".EXE")).unwrap_or(base);
    let low = base.to_lowercase();
    // UWP ids end in "!App": the product name is in the part before the "!".
    if crate::dynamics::player_key(id) == "yandexmusic" {
        return crate::loc::tr("Яндекс Музыка").to_string();
    }
    let known = [
        ("spotify", "Spotify"),
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("firefox", "Firefox"),
        ("opera", "Opera"),
        ("brave", "Brave"),
        ("yandex", "Yandex"),
        ("vlc", "VLC"),
        ("itunes", "iTunes"),
        ("applemusic", "Apple Music"),
        ("foobar", "foobar2000"),
        ("tidal", "TIDAL"),
        ("deezer", "Deezer"),
        ("zune", "Media Player"),
        ("media.player", "Media Player"),
        ("telegram", "Telegram"),
        ("discord", "Discord"),
    ];
    for (needle, name) in known {
        if low.contains(needle) {
            return name.to_string();
        }
    }
    let mut c = base.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod music_tests {
    use super::*;

    #[test]
    #[ignore = "Checks the current Windows media session without changing playback"]
    fn live_media_clock_can_resync_while_playing() {
        let (commands, rx) = std::sync::mpsc::channel();
        let commands = Arc::new(commands);
        let (out, snapshots) = std::sync::mpsc::channel();
        spawn(rx, Arc::downgrade(&commands), move |s| { let _ = out.send(s); });
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut current = None;
        while let Ok(s) = snapshots.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            if s.playing && s.dur_ms > 0 && s.dur_ms - s.pos_ms > 5000 && s.captured_at.is_some() {
                current = Some(s);
                break;
            }
        }
        let Some(current) = current else { println!("No playing session at the time of this check"); return; };
        let before = current.captured_at.unwrap();
        commands.send(Cmd::Resync).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut verified = false;
        while let Ok(s) = snapshots.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            if s.title == current.title && s.artist == current.artist && s.source == current.source && s.playing
                && s.captured_at.is_some_and(|at| at.saturating_duration_since(before) >= Duration::from_millis(250)) {
                assert!(s.pos_ms.abs_diff(current.pos_ms) < 4000);
                verified = true;
                break;
            }
        }
        assert!(verified, "expected a new position while the same track continued playing");
        println!("Position refreshed while the music played");
    }

    #[test]
    fn repeated_samples_keep_time_without_counting_timestamp_age_twice() {
        let start = Instant::now();
        let first = synchronize(None, 1000, Some(1), 200, true, 1.5, start);
        assert_eq!(first.pos, 1300);
        let same = synchronize(Some(&first), 1000, Some(1), 600, true, 1.5, start + Duration::from_millis(400));
        assert_eq!(same.position(start + Duration::from_millis(400)), 1900);
        let absent = synchronize(None, 1000, None, 0, true, 1.0, start);
        let repeated = synchronize(Some(&absent), 1000, None, 0, true, 1.0, start + Duration::from_millis(400));
        assert_eq!(repeated.position(start + Duration::from_millis(400)), 1400);
        assert_eq!(advance(Duration::from_secs(2), f64::NAN), 2000);
        assert_eq!(advance(Duration::from_secs(2), 0.0), 2000);
    }

    #[test]
    fn pause_resume_and_speed_changes_do_not_include_paused_wall_time() {
        let at = Instant::now();
        let play = synchronize(None, 8000, Some(1), 0, true, 1.0, at);
        let pause = synchronize(Some(&play), 8000, Some(1), 500, false, 1.0, at + Duration::from_millis(500));
        let resume = synchronize(Some(&pause), 8000, Some(1), 5000, true, 0.5, at + Duration::from_secs(5));
        assert_eq!((pause.pos, resume.pos), (8500, 8500));
        let now = synchronize(Some(&resume), 8000, Some(1), 6000, true, 0.5, at + Duration::from_secs(6));
        assert_eq!(now.position(at + Duration::from_secs(6)), 9000);
    }

    #[test]
    fn polling_never_collects_rounding_lag_and_a_fresh_report_corrects_the_clock() {
        let at = Instant::now();
        let mut clock = synchronize(None, 1000, Some(1), 0, true, 1.0, at);
        for i in 1..=1000 {
            let now = at + Duration::from_micros(i * 180_480);
            clock = synchronize(Some(&clock), 1000, Some(1), 0, true, 1.0, now);
        }
        let now = at + Duration::from_micros(180_480_000);
        assert_eq!(clock.position(now), 181_480);
        let corrected = synchronize(Some(&clock), 181_700, Some(2), 0, true, 1.0, now);
        assert_eq!(corrected.position(now), 181_700);
        let moving_position_with_old_stamp = synchronize(Some(&corrected), 181_900, Some(2), 200, true, 1.0,
            now + Duration::from_millis(200));
        assert_eq!(moving_position_with_old_stamp.position(now + Duration::from_millis(200)), 181_900);
    }

    #[test]
    fn wake_skips_sleep_time_and_corrects_on_the_first_fresh_report() {
        let start = Instant::now();
        let initial = synchronize(None, 8000, Some(1), 0, true, 1.0, start);
        let later = start + Duration::from_millis(450);
        let polled = synchronize(Some(&initial), 8000, Some(1), 450, true, 1.0, later);
        let wake = start + Duration::from_secs(60);
        let after_suspend = polled.after_suspend(wake);
        let stale = synchronize(Some(&after_suspend), 8000, Some(1), 60_000, true, 1.0, wake);
        assert_eq!(stale.pos, 8450);
        let fresh = synchronize(Some(&stale), 8600, Some(2), 0, true, 1.0,
            wake + Duration::from_millis(180));
        assert_eq!(fresh.pos, 8600);
        assert!(!fresh.awaiting_fresh_timeline);
        let no_suspend = synchronize(Some(&polled), 8000, Some(1), 60_000, true, 1.0, wake);
        assert_eq!(no_suspend.position(wake), 68_000);
    }

    #[test]
    fn small_drift_is_filtered_but_seeks_take_effect_at_once() {
        let at = Instant::now();
        let play = synchronize(None, 10_000, Some(1), 0, true, 1.0, at);
        let drift = synchronize(Some(&play), 10340, Some(2), 0, true, 1.0, at + Duration::from_millis(400));
        assert!(drift.pos > 10340 && drift.pos < 10400);
        for seek in [500, 60_000] {
            let jumped = synchronize(Some(&drift), seek, Some(3), 0, true, 1.0, at + Duration::from_millis(800));
            assert_eq!(jumped.pos, seek);
        }
    }

    #[test]
    fn video_and_browsers_never_replace_music_even_when_mislabeled() {
        assert!(!music_source("chrome.exe", Some(MediaPlaybackType::Music)));
        assert!(!music_source("msedge.exe", None));
        assert!(!music_source("Spotify.exe", Some(MediaPlaybackType::Video)));
        assert!(!music_source("vlc.exe", Some(MediaPlaybackType::Video)));
        assert!(music_source("Spotify.exe", None));
        assert!(!music_source("foobar2000.exe", None));
        for id in ["vlc.exe","Unknown.exe","NotSpotify.exe","youtube.exe","VK Video","Microsoft.ZuneMusic_123!App"] {
            assert!(!music_source(id,Some(MediaPlaybackType::Music)), "{id}");
        }
        for id in ["SpotifyAB.SpotifyMusic_demo!Spotify","ru.yandex.music","AppleInc.AppleMusic_demo!App","VK Music.exe"]{
            assert!(music_source(id,None),"{id}");
        }
        assert!(!music_source("unknown.exe", None));
    }
}
