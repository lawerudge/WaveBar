//! Optional synchronized Spotify lyrics from LRCLIB, matched by track metadata.
//! Networking, parsing and the bounded cache live on their own worker thread.
//! No Spotify credentials or private endpoints. Optional queue access is in ahead.rs.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Data::Json::{JsonArray, JsonObject};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use crate::matching;
use crate::media::Snapshot;

// Every lyric provider, edition browser and queue preloader uses the
// same network gate. Local files still pass through the normal matcher.
#[cfg(test)]
static HTTP_SEND_COUNT: AtomicU64 = AtomicU64::new(0);
static SEND_GATE: Mutex<()> = Mutex::new(());
static LOCAL_ONLY:AtomicBool=AtomicBool::new(false);
pub fn local_only()->bool {LOCAL_ONLY.load(Ordering::Acquire)}
pub fn set_local_only(value:bool){
    // Serialize the change with the final handoff to asynchronous WinHTTP.
    {
        let _guard = SEND_GATE.lock().unwrap_or_else(|e| e.into_inner());
        LOCAL_ONLY.store(value,Ordering::Release);
    }
    if value { variants::stop(); }
}
mod ttml;
mod regional;
mod recording_alias;
mod word_sync;
mod display_words;
mod karaoke_tail;
#[cfg(test)]
mod historical_regression;
#[cfg(test)] mod source_priority_tests;
pub mod variants;
pub mod ahead;
pub(crate) mod lyricsfile;
pub(crate) mod obs_lrclib;

pub const TIMING: &[&str] = &[
    "Метки слов → расчёт по словам",
    "Метки слов → целая строка",
    "Только расчёт по словам",
    "Только целые строки",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_s: i64,
    pub priority: u32,
    // Keep the selected local LRC language, but do not feed a previously
    // translated LRCLIB edition to the source language detector.
    pub original_only: bool,
    pub precise: bool,
}

impl Track {
    pub(crate) fn only_timing_differs(&self,next:&Self)->bool {
        if self.precise==next.precise {return false;}
        // Use the entire key, including language/source policy. If more identity
        // fields are added, they automatically participate in this comparison.
        let mut candidate=self.clone();
        candidate.precise=next.precise;
        &candidate==next
    }

    pub fn from_snapshot(s: &Snapshot) -> Option<Self> {
        // Sources are already filtered to music players (Spotify, Yandex Music, ...) in media.rs.
        if !s.has_session || s.title.trim().is_empty()
            || s.artist.trim().is_empty() || !(1_000..=3_600_000).contains(&s.dur_ms) { return None; }
        Some(Self { title: s.title.trim().to_owned(), artist: s.artist.trim().to_owned(),
            album: s.album.trim().to_owned(), duration_s: (s.dur_ms + 500) / 1_000, priority: 0, original_only: false, precise: true })
    }
}

#[derive(Clone, Debug)]
pub struct LyricLine {
    pub at_ms: i64,
    pub text: String,
    // Enhanced LRC supplies absolute word times. GDI measures text in UTF-16 units.
    // A real, displayable interval may cover an entire phrase rather than
    // individual words. Keep its rendering separate from verified Word Sync.
    precise_word_marks: bool,
    words: Vec<(i64, usize)>,
    word_ends: Vec<i64>,
    end_ms: Option<i64>,
    estimated: Vec<Token>,
    section: Option<bool>,
    chorus: bool,
}

#[derive(Clone, Debug)]
struct Token { from: usize, to: usize, weight: i64 }

pub const ENTRANCE_LEAD_MS: i64 = 2000;
const SHORT_REST_MS: i64 = 2400;

fn estimated_span(weight: i64, recorded_span: i64) -> i64 {
    let normal_span = (weight * 280).clamp(2200, 16000);
    if recorded_span > 0 && recorded_span <= normal_span * 2 {
        recorded_span
    } else {
        normal_span
    }
}

fn estimated_word(cue:&mut Cue,tokens:&[Token],pos:i64,start:i64,recorded_span:i64) {
    let Some(last)=tokens.last() else{return};
    let stop=start+estimated_span(last.weight,recorded_span);
    if pos<start || pos>=stop{return}
    let at=|weight:i64|start+(stop-start)*weight/last.weight;
    let n=tokens.partition_point(|token|at(token.weight)<=pos);
    if let Some(token)=tokens.get(n){
        cue.word=Some((token.from,token.to));
        cue.word_start=if n==0{start}else{at(tokens[n-1].weight)};
        cue.word_end=Some(at(token.weight));
        cue.next=cue.word_end;
    }
}

impl LyricLine {
    fn has_word_marks(&self)->bool { self.precise_word_marks && !self.words.is_empty() }
    fn vocal_start(&self, mode: u32) -> i64 {
        if mode < 2 {
            if let Some(&(stamp, _)) = self.words.first() {
                return stamp.max(self.at_ms);
            }
        }
        self.at_ms
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cue {
    pub start: i64,
    pub end: Option<i64>,
    pub word: Option<(usize, usize)>,
    pub word_start: i64,
    pub word_end: Option<i64>,
    pub timed_words: bool,
    pub chorus: bool,
    pub next: Option<i64>,
}

impl Cue {
    /// Traverse an overflowing line once, leaving a short reading pause at either end.
    pub fn scroll(&self, pos: i64, duration: i64) -> f32 {
        let end = self.end.unwrap_or(duration);
        let length = (end - self.start).clamp(1, 10_000);
        let hold = (length / 6).min(350);
        ((pos - self.start - hold) as f32 / (length - 2 * hold) as f32).clamp(0.0, 1.0)
    }
}

/// Evidence carried by the returned text itself, not a guess about a language
/// pair, an installed pack or which provider is currently preferred.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TranslationEvidence { Unknown, Direct, Approximate }
#[derive(Clone, Debug)]
pub struct Lyrics {
    pub(crate) translation_evidence: TranslationEvidence,
    pub translated_by: Option<&'static str>,
    pub(crate) local_file: bool,
    // Selected catalog/imported language editions may have real marks, but they
    // cannot establish per-word timing for the original recording.
    pub(crate) alternate_edition: bool,
    word_origins: word_sync::Origins,
    pub lines: Vec<LyricLine>,
    pub variant: String,
}

impl Lyrics {
    /// Empty timed lines end the preceding lyric during an instrumental gap.
    #[cfg(test)]
    pub fn line_at(&self, pos_ms: i64) -> Option<&str> {
        self.cue_at(pos_ms).0
    }

    #[cfg(test)]
    pub fn cue_at(&self, pos_ms: i64) -> (Option<&str>, Cue) {
        self.cue_for_player(pos_ms, 0, false)
    }

    pub fn timing_label(&self, mode: u32) -> &'static str {
        match mode {
            0 | 1 if self.has_words() => self.word_origins.label(),
            0 | 2 => "Расчёт по словам",
            _ => "По строкам",
        }
    }

    // Fraction of nonempty lines with actual word boundaries, in thousandths.
    fn coverage(&self) -> usize {
        let total=self.lines.iter().filter(|l| !l.text.is_empty()).count();
        let timed=self.lines.iter().filter(|l| l.has_word_marks() && !l.text.is_empty()).count();
        if timed==0 {0} else {(timed*1000 / total.max(1)).max(1)}
    }

    /// Only the currently displayed row can establish active-word positions.
    /// A valid whole-phrase cue or estimated timing is not word timing.
    pub(crate) fn has_marks_for_display(&self, stamp:i64, shown:&str)->bool {
        let n=self.lines.partition_point(|l|l.at_ms<=stamp);
        let Some(last)=n.checked_sub(1) else{return false};
        // Equal timestamps are legal; use the actual row returned by display.
        let at=self.lines[last].at_ms;
        self.lines[..n].iter().rev().take_while(|row| row.at_ms==at)
            .any(|row|std::ptr::eq(row.text.as_str(),shown) && row.has_word_marks())
    }

    /// Display-only estimate for the actual row returned by display(), not a
    /// new source of Word Sync marks. A phrase wrapper supplies its sung
    /// interval but never the individual boundaries within it.
    pub(crate) fn approximate_word(&self,pos:i64,duration:i64,shown:&str,mark:Cue)->Option<Cue>{
        let n=self.lines.partition_point(|l|l.at_ms<=mark.start);
        let at=self.lines.get(n.checked_sub(1)?)?.at_ms;
        let line=self.lines[..n].iter().rev().take_while(|row|row.at_ms==at)
            .find(|row|std::ptr::eq(row.text.as_str(),shown))?;
        let fallback;
        let tokens=if line.estimated.is_empty() || display_words::needs_cjk(&line.text){
            fallback=display_words::cached(&line.text)?; fallback.as_ref()
        }else{line.estimated.as_slice()};
        if tokens.is_empty(){return None}
        let start=line.vocal_start(0);
        let next=self.lines.get(n).map(|row|row.at_ms);
        let terminal=line.words.last()
            .filter(|&&(_,end)|end>=line.text.encode_utf16().count())
            .map(|&(stamp,_)|stamp);
        let end=[next,line.end_ms,line.word_ends.last().copied(),terminal,
            (duration>start).then_some(duration)].into_iter().flatten().min();
        let mut cue=Cue{start,end,word:None,word_start:0,word_end:None,timed_words:false,
            chorus:line.chorus,next:if pos<start{Some(start)}else{next}};
        if end.is_none_or(|stop|stop>start) {
            estimated_word(&mut cue,tokens,pos,start,end.map_or(0,|stop|stop-start));
        }
        Some(cue)
    }

    /// During an instrumental rest, preserve the neighboring line's layout
    /// without inventing a word or treating an estimated interval as exact.
    pub(crate) fn word_layout_for_rest(&self,pos:i64)->Option<(&str,bool)> {
        let n=self.lines.partition_point(|line|line.at_ms<=pos);
        let usable=|line:&&LyricLine|line.has_word_marks() || line.text.chars().any(char::is_alphanumeric);
        self.lines[..n].iter().rev().find(|line|!line.text.is_empty())
            .filter(usable)
            .or_else(||self.lines[n..].iter().find(|line|!line.text.is_empty()).filter(usable))
            .map(|line|(line.text.as_str(),line.has_word_marks()))
    }

    pub fn has_words(&self) -> bool { self.lines.iter().any(LyricLine::has_word_marks) }
    pub fn is_original_text(&self)->bool { self.translated_by.is_none() && !self.alternate_edition }
    pub fn has_original_words(&self)->bool { self.is_original_text() && self.has_words() }
    fn text_rows(&self)->usize { self.lines.iter().filter(|l|!l.text.trim().is_empty()).count() }

    pub(crate) fn keep_word_refresh(&self,other:&Self)->bool {
        if !self.has_original_words(){return false;}
        if !other.has_original_words(){return true;}
        let (old,new)=(self.coverage(),other.coverage());
        let count=|l:&Lyrics|l.lines.iter().filter(|l|l.has_word_marks()).count();
        let (a,b)=(count(self),count(other));
        if a>b && self.text_rows()>other.text_rows().saturating_mul(2){return true;}
        old>new || (old==new && (self.word_origins.priority()<other.word_origins.priority() ||
            self.word_origins==other.word_origins && a>b))
    }

    #[cfg(test)]
    pub fn cue_for_player(&self, pos_ms: i64, duration: i64, estimate: bool) -> (Option<&str>, Cue) {
        self.cue_by_mode(pos_ms, duration, if estimate {0} else {1})
    }

    /// Locate the first sung word at the start of the track or after a break.
    /// If a line's timestamp precedes its words, retain the actual onset.
    fn entrance_preview(&self, pos: i64, duration: i64, mode: u32, after: usize) -> Option<(&str, Cue)> {
        let unspoken = after.checked_sub(1).filter(|&i| {
            let line = &self.lines[i];
            !line.text.is_empty() && line.vocal_start(mode) > pos
        });
        let index = unspoken.or_else(|| {
            self.lines[after..].iter().position(|line| !line.text.is_empty()).map(|i| after + i)
        })?;
        let line = &self.lines[index];
        let start = line.vocal_start(mode);
        let until = start - pos;
        if until <= 0 || (until > ENTRANCE_LEAD_MS && unspoken.is_none())
            || (duration > 0 && start >= duration)
        {
            return None;
        }
        if let Some(previous_index) = self.lines[..index].iter().rposition(|line| !line.text.is_empty()) {
            let previous = &self.lines[previous_index];
            let after_previous = &self.lines[previous_index + 1];
            let blank = after_previous.text.is_empty().then_some(after_previous.at_ms);
            // An enhanced LRC tag at the end of the text marks the end of the last word.
            let terminal_tag = previous.words.last()
                .filter(|&&(_, end)| end >= previous.text.encode_utf16().count())
                .map(|&(stamp, _)| stamp);
            let stop = [previous.end_ms, blank, previous.word_ends.last().copied(), terminal_tag]
                .into_iter().flatten().min()
                .or_else(|| {
                    if !(mode == 2 || (mode == 0 && previous.words.is_empty())) {
                        return None;
                    }
                    let weight = previous.estimated.last()?.weight;
                    Some(previous.at_ms + estimated_span(weight, after_previous.at_ms - previous.at_ms))
                })?;
            if pos < stop || start - stop <= SHORT_REST_MS {
                return None;
            }
        }
        Some((&line.text, Cue {
            start,
            end: None,
            word: None,
            word_start: 0,
            word_end: None,
            timed_words: true,
            chorus: false,
            next: Some(start),
        }))
    }

    /// Keep a preceding line across a short rest. Only the entrance preview
    /// replaces it after a longer break.
    pub fn display(
        &self, pos: i64, duration: i64, mode: u32, preview_next: bool, preview_entrance: bool,
    ) -> (Option<&str>, Cue, Option<(&str, i64)>) {
        let (mut text, mut cue) = self.cue_by_mode(pos, duration, mode);
        let i = self.lines.partition_point(|line| line.at_ms <= pos);
        if let Some((line, waiting)) = self.entrance_preview(pos, duration, mode, i) {
            if preview_entrance && waiting.start - pos <= ENTRANCE_LEAD_MS {
                return (Some(line), waiting, None);
            }
            // Avoid an undimmed line before its first word, or an ordinary
            // next-line hint over a break when the entrance option is off.
            if text.is_some_and(|active| std::ptr::eq(active, line)) {
                text = None;
                cue.next = Some(if preview_entrance { waiting.start - ENTRANCE_LEAD_MS } else { waiting.start });
            }
            return (text, cue, None);
        }
        let Some(next) = self.lines[i..].iter().find(|line| !line.text.is_empty()) else {
            return (text, cue, None);
        };
        let until = next.at_ms - pos;
        if text.is_none() {
            if let Some((j, previous)) = self.lines[..i].iter().enumerate().rev().find(|(_, line)| !line.text.is_empty()) {
                let stop = previous.end_ms.unwrap_or(i64::MAX).min(self.lines[j + 1].at_ms);
                if next.at_ms - stop <= SHORT_REST_MS {
                    text = Some(previous.text.as_str());
                    cue = Cue {
                        start: previous.at_ms, end: Some(next.at_ms), next: Some(next.at_ms),
                        word: None, word_start: 0, word_end: None, timed_words: true, chorus: previous.chorus,
                    };
                }
            }
        }
        let lead = ((next.at_ms - cue.start) / 2).clamp(280, 1600);
        let hint = if preview_next && text.is_some() && until <= lead && text != Some(next.text.as_str()) {
            Some((next.text.as_str(), next.at_ms))
        } else {
            None
        };
        (text, cue, hint)
    }

    pub fn following(&self,pos:i64)->Option<(&str,i64)> {
        let i=self.lines.partition_point(|l|l.at_ms<=pos);
        self.lines[i..].iter().find(|l|!l.text.is_empty()).map(|l|(l.text.as_str(),l.at_ms))
    }
    pub fn actual_words(&self,pos:i64)->bool {
        let i=self.lines.partition_point(|l|l.at_ms<=pos);
        self.lines[..i].iter().rev().find(|l|!l.text.is_empty()).is_some_and(LyricLine::has_word_marks)
    }
    pub fn flow_range(&self,pos:i64,cue:Cue)->(usize,usize){
        let idx=self.lines.partition_point(|l|l.at_ms<=cue.start);
        let Some(row)=self.lines[..idx].last() else{return (0,0);};
        let end=row.text.encode_utf16().count();
        if let Some((from,to))=cue.word {
            let next=if cue.timed_words {to} else {
                row.estimated.iter().find(|t|t.from>from).map_or(end,|t|t.from)
            };
            (from,next)
        }else if cue.timed_words && !row.words.is_empty(){
            let i=row.words.partition_point(|w|w.0<=pos);
            let at=row.words.get(i).map_or(end,|w|w.1);
            (at,at)
        }else{(0,end)}
    }
    pub fn cue_by_mode(&self, pos_ms: i64, duration: i64, mode: u32) -> (Option<&str>, Cue) {
        let i = self.lines.partition_point(|line| line.at_ms <= pos_ms);
        let end = self.lines.get(i).map(|l| l.at_ms);
        let mut cue = Cue { start: 0, end, word: None, word_start: 0, word_end: None, timed_words: false, chorus: false, next: end };
        if i == 0 { return (None, cue); }
        let line = &self.lines[i - 1];
        cue.start = line.at_ms;
        if line.text.is_empty() { return (None, cue); }
        if let Some(stop) = line.end_ms.filter(|&stop| pos_ms >= stop) {
            // Hold the text quietly across short rests instead of flashing the track title.
            if end.is_some_and(|next| next - stop <= 800) {
                cue.timed_words = true;
                cue.chorus = line.chorus;
                return (Some(&line.text), cue);
            }
            return (None, cue);
        }
        let end = match (end, line.end_ms) {
            (Some(next), Some(end)) => Some(next.min(end)),
            (next, end) => next.or(end),
        };
        cue.end = end;
        cue.next = end;
        cue.chorus = line.chorus;
        cue.timed_words = mode < 2 && !line.words.is_empty();
        if mode == 3 { return (Some(&line.text), cue); }
        if !cue.timed_words && (mode == 0 || mode == 2) && !line.estimated.is_empty() {
            // Use the entire timed interval for ordinary lines, including held notes.
            // Only cap unusually large gaps, which often include an instrumental break.
            estimated_word(&mut cue,&line.estimated,pos_ms,line.at_ms,end.unwrap_or(duration)-line.at_ms);
            return (Some(&line.text), cue);
        }
        if !cue.timed_words { return (Some(&line.text), cue); }
        let n = line.words.partition_point(|&(ms, _)| ms <= pos_ms);
        let next = line.words.get(n);
        if let Some(&(time, _)) = next { cue.next = Some(time.min(end.unwrap_or(i64::MAX))); }
        if n > 0 {
            let left = line.words[n - 1].1;
            let right = next.map(|w| w.1).unwrap_or_else(|| line.text.encode_utf16().count());
            let explicit_end = line.word_ends.get(n - 1).copied();
            if left < right && explicit_end.is_none_or(|stop| stop > pos_ms) {
                cue.word = Some((left, right));
                cue.word_start = line.words[n - 1].0;
                cue.word_end = explicit_end.map(|stop| cue.next.map_or(stop, |next| next.min(stop)))
                    .or(cue.next).or_else(|| (duration > cue.word_start).then_some(duration));
                cue.next = cue.word_end;
            }
        }
        (Some(&line.text), cue)
    }
}

#[derive(Clone, Debug)]
pub enum Lookup {
    Synced(Arc<Lyrics>),
    Unsynced,
    Instrumental,
    NotFound,
    Unavailable,
    RateLimited,
}

pub struct Reply {
    pub track: Track,
    pub result: Lookup,
    generation: u64,
}

#[derive(Clone)]
struct Pending {
    generation: u64,
    track: Track,
    // A user-requested word lookup may override line-only lookup for this
    // request, never the saved display mode or the identity of the reply.
    retry_words: bool,
}

struct Queue {
    pending: Mutex<Option<Pending>>,
    wake: Condvar,
    generation: AtomicU64,
    stopped: AtomicBool,
    paused: AtomicBool,
    reload: AtomicBool,
    // Nonzero only for an accepted, in-flight precise lookup; not while
    // waiting for an automatic retry deadline. Tagged to survive rapid skips.
    word_generation: AtomicU64,
}

impl Queue {
    fn stop(&self) {
        // Pair the shutdown predicate with the mutex used by both workers. Without
        // this lock, the only notification can land just before Condvar::wait.
        let _pending=self.pending.lock().unwrap_or_else(|e|e.into_inner());
        self.stopped.store(true,Ordering::Release);
        self.wake.notify_one();
    }
    fn auxiliary()->Self {
        Self{pending:Mutex::new(None),wake:Condvar::new(),generation:AtomicU64::new(0),
            stopped:AtomicBool::new(false),paused:AtomicBool::new(false),reload:AtomicBool::new(false),word_generation:AtomicU64::new(0)}
    }
}

pub struct Client {
    queue: Arc<Queue>,
    rx: Receiver<Reply>,
    current: Option<Track>,
    generation: u64,
}

impl Client {
    pub fn new() -> Self {
        let queue = Arc::new(Queue {
            pending: Mutex::new(None), wake: Condvar::new(),
            generation: AtomicU64::new(0), stopped: AtomicBool::new(false),
            paused: AtomicBool::new(false), reload: AtomicBool::new(false), word_generation: AtomicU64::new(0),
        });
        let (tx, rx) = channel();
        let worker_queue = queue.clone();
        std::thread::spawn(move || worker(worker_queue, tx));
        Self { queue, rx, current: None, generation: 0 }
    }

    /// Re-requesting word precision for the exact same track does not make
    /// the already displayed line invalid. A privacy reset clears current.
    pub(crate) fn timing_only_request(&self,next:Option<&Track>)->bool {
        self.current.as_ref().zip(next).is_some_and(|(old,next)|old.only_timing_differs(next))
    }

    /// Coalesce rapid skips instead of building a request backlog. None disables lookup.
    pub fn request(&mut self, track: Option<Track>) -> bool {
        if self.current == track { return false; }
        self.current = track.clone();
        self.generation = self.queue.generation.fetch_add(1, Ordering::AcqRel) + 1;
        if let Ok(mut pending) = self.queue.pending.lock() {
            let words = track.as_ref().is_some_and(|t| t.precise);
            self.queue.word_generation.store(if words { self.generation } else { 0 }, Ordering::Release);
            *pending = track.map(|track| Pending { generation: self.generation, track, retry_words: false });
            self.queue.wake.notify_one();
        }
        true
    }

    pub fn searching_words(&self) -> bool {
        self.generation != 0 && self.queue.word_generation.load(Ordering::Acquire) == self.generation
    }

    /// Keep the current view visible. Bypass only this recording's cache and
    /// retain generation checks, local-file policy and provider cooldowns.
    pub fn retry_words(&mut self, track: &Track) -> bool {
        if self.current.as_ref() != Some(track) { return false; }
        let Ok(mut pending) = self.queue.pending.lock() else { return false; };
        if self.searching_words() { return false; }
        self.generation = self.queue.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.queue.word_generation.store(self.generation, Ordering::Release);
        *pending = Some(Pending { generation: self.generation, track: track.clone(), retry_words: true });
        self.queue.wake.notify_one();
        true
    }

    /// Low-level cancellation hook used by network tests.
    #[cfg(test)]
    pub fn set_paused(&mut self, paused: bool) {
        if self.queue.paused.swap(paused, Ordering::AcqRel) == paused { return; }
        self.generation = self.queue.generation.fetch_add(1, Ordering::AcqRel) + 1;
        if let Ok(mut pending) = self.queue.pending.lock() {
            *pending = if paused { None } else {
                self.current.clone().map(|track| Pending { generation: self.generation, track, retry_words: false })
            };
            self.queue.wake.notify_one();
        }
    }

    pub fn invalidate(&mut self) {
        self.queue.reload.store(true, Ordering::Release);
        self.current = None;
        self.generation = self.queue.generation.fetch_add(1, Ordering::AcqRel) + 1;
    }

    /// Replies for older tracks/generations never reach the display.
    pub fn poll(&self) -> Option<Reply> {
        let mut latest = None;
        while let Ok(reply) = self.rx.try_recv() {
            if reply.generation == self.generation && self.current.as_ref() == Some(&reply.track) {
                latest = Some(reply);
            }
        }
        latest
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.queue.stop();
    }
}

struct CacheEntry {
    track: Track,
    result: Lookup,
    expires: Instant,
    bytes: usize,
}

fn cache_bytes(result: &Lookup) -> usize {
    use std::mem::size_of;
    let Lookup::Synced(l) = result else { return 0 };
    l.variant.capacity() + l.lines.capacity() * size_of::<LyricLine>() +
        l.lines.iter().map(|line| line.text.capacity()
            + line.words.capacity() * size_of::<(i64, usize)>()
            + line.word_ends.capacity() * size_of::<i64>()
            + line.estimated.capacity() * size_of::<Token>()
        ).sum::<usize>()
}

fn cache_result(cache: &mut VecDeque<CacheEntry>, track: &Track, result: &Lookup, ttl: Duration) {
    const LIMIT: usize = 24 * 1024 * 1024;
    let bytes = cache_bytes(result) + track.title.capacity() + track.artist.capacity() + track.album.capacity();
    if bytes > LIMIT { return; }
    cache.push_back(CacheEntry { track: track.clone(), result: result.clone(), bytes, expires: Instant::now()+ttl });
    let mut total = cache.iter().map(|e| e.bytes).sum::<usize>();
    while cache.len() > 32 || total > LIMIT {
        if let Some(old) = cache.pop_front() { total -= old.bytes; } else { break; }
    }
}

fn worker(queue: Arc<Queue>, tx: Sender<Reply>) {
    let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
    let mut cache: VecDeque<CacheEntry> = VecDeque::new();
    let mut next_request = Instant::now();
    let mut retry: Option<(Pending, Instant)> = None;
    loop {
        let mut pending = match queue.pending.lock() { Ok(p) => p, Err(_) => break };
        while (pending.is_none() || queue.paused.load(Ordering::Acquire)) && !queue.stopped.load(Ordering::Acquire) {
            if !queue.paused.load(Ordering::Acquire) {
                if let Some((_, at)) = &retry {
                    let delay = at.saturating_duration_since(Instant::now());
                    if delay.is_zero() { *pending = retry.take().map(|(work, _)| work); break; }
                    pending = match queue.wake.wait_timeout(pending, delay) { Ok((p, _)) => p, Err(_) => return };
                    continue;
                }
            }
            pending = match queue.wake.wait(pending) { Ok(p) => p, Err(_) => return };
        }
        if queue.stopped.load(Ordering::Acquire) { break; }
        let Some(work) = pending.take() else { continue };
        retry = None;
        // Update the activity marker under the submission lock. An old
        // attempt finishing must not clear a newer queued generation.
        let words = work.track.precise || work.retry_words;
        if words && !cancelled(&queue, work.generation) {
            queue.word_generation.store(work.generation, Ordering::Release);
        }
        struct Attempt<'a>(&'a AtomicU64, u64);
        impl Drop for Attempt<'_> {
            fn drop(&mut self) {
                let _ = self.0.compare_exchange(self.1, 0, Ordering::AcqRel, Ordering::Acquire);
            }
        }
        let _attempt = Attempt(&queue.word_generation, work.generation);
        drop(pending);
        // Debounce also gives the player's duration metadata a moment to settle.
        std::thread::sleep(Duration::from_millis(300));
        if cancelled(&queue, work.generation) { continue; }
        if queue.reload.swap(false, Ordering::AcqRel) { cache.clear(); }
        let now = Instant::now();
        cache.retain(|entry| entry.expires > now);
        let cached = cache.iter().find(|entry| !work.retry_words && entry.track == work.track)
            .map(|entry| (entry.result.clone(), entry.expires));
        let local = crate::lyric_languages::local(&work.track).map(Arc::new);
        let mut query = work.track.clone();
        query.precise = words;
        let result=if local_only(){
            local.map_or(Lookup::NotFound,Lookup::Synced)
        }else if let Some(picked)=variants::preferred(&query,&queue,work.generation,work.retry_words){
            Lookup::Synced(picked)
        }else if let Some(lyrics) = local.as_ref().filter(|l| !words || l.has_words()) {
            Lookup::Synced(lyrics.clone())
        } else if let Some((result, expires)) = cached {
            if matches!(result, Lookup::NotFound | Lookup::Unsynced) {
                retry = Some((work.clone(), expires));
            }
            result
        } else if now < next_request {
            if next_request.duration_since(now) > Duration::from_secs(1) {
                let _ = tx.send(Reply { track: work.track.clone(), result: Lookup::RateLimited, generation: work.generation });
            }
            retry = Some((work, next_request));
            continue;
        } else {
            if !work.retry_words {
                if let Some(l) = &local {
                    let _ = tx.send(Reply {track: work.track.clone(), result: Lookup::Synced(l.clone()), generation:work.generation});
                }
            }
            let updates = if local.is_none() && !work.retry_words { Some(&tx) } else { None };
            let (mut result, retry_after) = fetch(&query, &queue, work.generation, updates);
            if let Some(l) = local {
                if !matches!(&result, Lookup::Synced(r) if r.has_words()) {result = Lookup::Synced(l);}
            }
            if cancelled(&queue, work.generation) { continue; }
            // Per-host limits are enforced in the HTTP layer. Changing song
            // must not postpone requests to independent available providers.
            next_request = Instant::now() + Duration::from_millis(350);
            match result {
                // A manual refresh is one attempt. Don't replace the last
                // good cache entry with a transient miss or queue repeat work.
                _ if work.retry_words => {
                    if matches!(&result, Lookup::Synced(l) if l.has_words()) {
                        cache.retain(|entry| entry.track != work.track);
                        cache_result(&mut cache, &work.track, &result, Duration::from_secs(6 * 3600));
                    }
                }
                Lookup::Unavailable => {
                    let at = Instant::now() + retry_after.unwrap_or(Duration::from_secs(60)).max(Duration::from_secs(60));
                    retry = Some((work.clone(), at));
                }
                Lookup::RateLimited => retry = Some((work.clone(), Instant::now() + retry_after.unwrap_or(Duration::from_secs(60)))),
                _ => {
                    let needs_words=work.track.precise && !matches!(&result,Lookup::Synced(l) if l.coverage()==1000);
                    let missing = matches!(result, Lookup::NotFound | Lookup::Unsynced);
                    let ttl = if missing { Duration::from_secs(5 * 60) } else if needs_words {Duration::from_secs(60)} else { Duration::from_secs(6 * 3600) };
                    if missing || (needs_words && retry_after.is_some()) {
                        retry=Some((work.clone(), Instant::now()+ttl.max(retry_after.unwrap_or_default())));
                    }
                    cache_result(&mut cache, &work.track, &result, ttl);
                }
            }
            result
        };
        if !cancelled(&queue, work.generation)
            && tx.send(Reply { track: work.track, result, generation: work.generation }).is_err() { break; }
    }
    if initialized { unsafe { RoUninitialize() }; }
}

fn cancelled(queue: &Queue, generation: u64) -> bool {
    queue.stopped.load(Ordering::Acquire) || queue.paused.load(Ordering::Acquire)
        || queue.generation.load(Ordering::Acquire) != generation
}

struct Internet(*mut c_void);
impl Internet {
    fn new(handle: *mut c_void) -> Result<Self, ()> {
        if handle.is_null() {
            #[cfg(test)] eprintln!("WinHTTP handle creation failed: {:?}", unsafe { windows::Win32::Foundation::GetLastError() });
            Err(())
        } else { Ok(Self(handle)) }
    }
}
impl Drop for Internet {
    fn drop(&mut self) { unsafe { let _ = WinHttpCloseHandle(self.0); } }
}

enum HttpEvent { Sent, Headers, Read(Vec<u8>), Error }

struct HttpContext {
    tx: Sender<HttpEvent>,
    // Receive buffer and request headers outlive cancellation and late callbacks.
    buffer: Mutex<Box<[u8; 8192]>>,
    headers: Vec<u16>,
}

unsafe extern "system" fn http_callback(_: *mut c_void, context: usize, status: u32, info: *mut c_void, len: u32) {
    if context == 0 { return; }
    let context_ptr = context as *const HttpContext;
    if status == WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING {
        // Closing is the final callback: release the callback's Arc reference here.
        drop(Arc::from_raw(context_ptr));
        return;
    }
    let state = &*context_ptr;
    let event = match status {
        WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE => Some(HttpEvent::Sent),
        WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE => Some(HttpEvent::Headers),
        WINHTTP_CALLBACK_STATUS_READ_COMPLETE => {
            let bytes = if len == 0 { Vec::new() }
                else if info.is_null() || len>8192 {let _=state.tx.send(HttpEvent::Error);return;}
                else { std::slice::from_raw_parts(info.cast::<u8>(), len as usize).to_vec() };
            Some(HttpEvent::Read(bytes))
        }
        WINHTTP_CALLBACK_STATUS_REQUEST_ERROR => {
            #[cfg(test)] if !info.is_null() && len as usize >= std::mem::size_of::<WINHTTP_ASYNC_RESULT>() {
                let error = &*info.cast::<WINHTTP_ASYNC_RESULT>();
                eprintln!("WinHTTP asynchronous error: {}", error.dwError);
            }
            Some(HttpEvent::Error)
        }
        _ => None,
    };
    if let Some(event) = event { let _ = state.tx.send(event); }
}

fn wait_http(rx: &Receiver<HttpEvent>, queue: &Queue, generation: u64, deadline: Instant) -> Result<HttpEvent, ()> {
    loop {
        if local_only() || cancelled(queue, generation) || Instant::now() >= deadline { return Err(()); }
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(HttpEvent::Error) => return Err(()),
            Ok(event) => return Ok(event),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {},
            Err(_) => return Err(()),
        }
    }
}

struct HttpReply { code: u32, body: String, retry_after: Option<Duration> }

/// LRCLIB stays first. If exact timings are missing, try the regional
/// catalogues through the documented Better Lyrics API, then NetEase.
fn fetch(track: &Track, queue: &Queue, generation: u64, updates: Option<&Sender<Reply>>) -> (Lookup, Option<Duration>) {
    let first=fetch_lrclib(track,queue,generation,updates);
    log(&format!("lrclib lookup result = {}",kind(&first.0)));
    choose_original(first,track.precise,||!local_only() && !cancelled(queue,generation),
        |result|{if let Some(tx)=updates {let _=tx.send(Reply{track:track.clone(),result:result.clone(),generation});}},
        |provider,existing|{let response=fetch_better(provider,track,existing,queue,generation);
            std::thread::sleep(Duration::from_millis(350));response},
        ||netease(track,queue,generation))
}

// Pure orchestration shared by the foreground fetch and synthetic integration
// tests. NetEase is a last original-text fallback, never an extra parallel request.
fn choose_original(
    (mut result,mut retry):(Lookup,Option<Duration>),precise:bool,allowed:impl Fn()->bool,
    mut publish:impl FnMut(&Lookup),mut regional:impl FnMut(BetterProvider,Option<&Lyrics>)->(Option<Lyrics>,Option<Duration>),
    mut last:impl FnMut()->Option<Lyrics>
)->(Lookup,Option<Duration>){
    for provider in [BetterProvider::Ttml,BetterProvider::Qq,BetterProvider::Kugou] {
        let done=matches!(result,Lookup::Instrumental) ||
            matches!(&result,Lookup::Synced(l) if !precise || l.coverage()==1000);
        if done || !allowed(){break;}
        let existing=match &result{Lookup::Synced(l)=>Some(l.as_ref()),_=>None};
        if existing.is_some(){publish(&result);}
        let (candidate,pause)=regional(provider,existing);
        retry=retry.max(pause);
        if let Some(candidate)=candidate {
            if existing.is_none_or(|old|candidate.coverage()>old.coverage()){
                result=Lookup::Synced(Arc::new(candidate));
            }
        }
    }
    if !matches!(result,Lookup::Synced(_)|Lookup::Instrumental) && allowed(){
        if let Some(l)=last(){result=Lookup::Synced(Arc::new(l));}
    }
    if matches!(result,Lookup::NotFound|Lookup::Unsynced) && retry.is_some(){result=Lookup::Unavailable;}
    log(&format!("  -> final: {}",kind(&result)));
    (result,retry)
}

fn fetch_lrclib(track: &Track, queue: &Queue, generation: u64, updates: Option<&Sender<Reply>>) -> (Lookup, Option<Duration>) {
    let mut result = match http_get(track,queue,generation) {
        Ok(r) => match r.code {
            200 => decode(&r.body,track),
            404 => Lookup::NotFound,
            429 => return (Lookup::RateLimited,Some(r.retry_after.unwrap_or(Duration::from_secs(60)))),
            503 => return (Lookup::Unavailable,r.retry_after.or(Some(Duration::from_secs(60)))),
            _ => Lookup::Unavailable,
        },
        Err(_) => Lookup::Unavailable
    };
    let mut sent=false;
    let mut retry=None;
    let mut seen=std::collections::HashSet::new();
    for (index,path) in search_paths(track).into_iter().enumerate() {
        let complete=matches!(&result, Lookup::Synced(l) if !track.precise || l.coverage()==1000);
        if complete && (track.original_only || track.priority==0 || index>0) {break;}
        if matches!(result, Lookup::Instrumental) && !track.precise {break;}
        if !sent && matches!(&result,Lookup::Synced(_)) {
            if let Some(tx)=updates {let _=tx.send(Reply{track:track.clone(),result:result.clone(),generation});}
            sent=true;
        }
        if cancelled(queue,generation) {break;}
        std::thread::sleep(Duration::from_millis(350));
        if cancelled(queue,generation) {break;}
        let Ok(response)=http_get_path(Site::Lrclib,path,queue,generation) else {
            if index>0 {retry=Some(Duration::from_secs(60)); break;}
            continue;
        };
        if matches!(response.code,429|503) {
            retry=Some(response.retry_after.unwrap_or(Duration::from_secs(60)));
            break;
        }
        if response.code!=200 {continue;}
        consider_results(&mut result,track,&response.body,&mut seen);
    }
    if let Lookup::Synced(lyrics)=&mut result {
        if !track.original_only && track.priority!=0 && lyrics.variant=="Оригинал" {
            Arc::make_mut(lyrics).variant=format!("Оригинал · приоритет {}",crate::lyric_languages::label(track.priority));
        }
    }
    (result,retry)
}

fn http_get(track: &Track, queue: &Queue, generation: u64) -> Result<HttpReply, ()> {
    use Site::Lrclib;
    let path = format!("/api/get?track_name={}&artist_name={}&album_name={}&duration={}",
        encode(&track.title), encode(&track.artist), encode(&track.album), track.duration_s);
    http_get_path(Lrclib, path, queue, generation)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Site { Lrclib, Netease, BetterLyrics, MyMemory }
pub mod translate;
mod translation_quota;

const SITE_COUNT: usize = Site::MyMemory as usize + 1;
static PROVIDER_COOLDOWNS: Mutex<[Option<Instant>; SITE_COUNT]> = Mutex::new([None; SITE_COUNT]);

impl Site {
    // The host, port and TLS policy are not taken from a key, payload, config or reply.
    fn destination(self) -> (&'static str, u16, bool) {
        match self {
            Self::Lrclib => ("lrclib.net", 443, true),
            Self::Netease => ("music.163.com", 443, true),
            Self::BetterLyrics => ("api.betterlyrics.org", 443, true),
            Self::MyMemory => ("api.mymemory.translated.net", 443, true),
        }
    }

    fn retry_after_secs(self, seconds: u64) -> Duration {
        let delay = match self {
            // These services supply quota windows, not polling intervals.
            Self::MyMemory => seconds,
            _ => seconds.saturating_add(seconds / 5).saturating_add(1),
        };
        Duration::from_secs(delay.clamp(1, 7 * 86_400))
    }

    fn restore_translation_quota(self){
        if self!=Self::MyMemory{return;}
        static LOAD:std::sync::Once=std::sync::Once::new();
        LOAD.call_once(||{if let Some(delay)=translation_quota::restore(){
            PROVIDER_COOLDOWNS.lock().unwrap_or_else(|e|e.into_inner())[Self::MyMemory as usize]=Instant::now().checked_add(delay);
        }});
    }
    fn cooldown(self)->Option<Duration>{
        self.restore_translation_quota();let now=Instant::now();PROVIDER_COOLDOWNS.lock().unwrap_or_else(|e|e.into_inner())[self as usize]
            .filter(|&until|until>now).map(|until|until-now)
    }
    fn backoff(self,delay:Duration){
        self.restore_translation_quota();let now=Instant::now();let Some(until)=now.checked_add(delay)else{return;};
        let until={let mut state=PROVIDER_COOLDOWNS.lock().unwrap_or_else(|e|e.into_inner());let slot=&mut state[self as usize];
            let end=slot.map_or(until,|p|p.max(until));*slot=Some(end);end};
        if self==Self::MyMemory{translation_quota::persist(until.saturating_duration_since(now));}
    }
}

#[derive(Clone, Copy, PartialEq, Eq,Debug)]
enum BetterProvider { Ttml, Qq, Kugou }

fn fetch_better(provider: BetterProvider, track: &Track, existing: Option<&Lyrics>, queue: &Queue, generation: u64) -> (Option<Lyrics>, Option<Duration>) {
    let route = match provider {
        BetterProvider::Ttml => "/getLyrics",
        BetterProvider::Qq => "/qq/getLyrics",
        BetterProvider::Kugou => "/kugou/getLyrics",
    };
    let path = format!("{route}?s={}&a={}&al={}&d={}",
        encode(&track.title), encode(&track.artist), encode(&track.album), track.duration_s);
    let Ok(reply) = http_get_path(Site::BetterLyrics, path, queue, generation) else {
        return (None, Some(Duration::from_secs(60)));
    };
    if reply.code != 200 {
        return (None, if matches!(reply.code, 429 | 500..=599) { Some(reply.retry_after.unwrap_or(Duration::from_secs(60))) } else { None });
    }
    (regional_candidate(provider, &reply.body, track, existing), None)
}

// Same matching rules regardless of transport/cache status. A lower-priority
// result can supply missing word marks, never replace unrelated original text.
fn regional_candidate(provider:BetterProvider,body:&str,track:&Track,existing:Option<&Lyrics>)->Option<Lyrics>{
    let json=JsonObject::Parse(&HSTRING::from(body)).ok()?;
    // Fresh Better Lyrics matches may carry a score; cache responses omit it.
    if matches!(provider,BetterProvider::Ttml) && json.GetNamedValue(windows::core::h!("score")).is_ok() {
        let score=json.GetNamedNumber(windows::core::h!("score")).ok()?;
        if !(0.85..=1.0).contains(&score) {return None;}
    }
    let duration=track.duration_s*1000;
    let candidate=match provider {
        BetterProvider::Ttml=>{
            let xml=json.GetNamedString(windows::core::h!("ttml")).ok()?.to_string();
            regional::finish(ttml::parse(&xml,duration)?,"Оригинал · Better Lyrics · TTML",word_sync::Origins::TTML,track)?
        }
        BetterProvider::Qq=>regional::qq(&json.GetNamedString(windows::core::h!("lyrics")).ok()?.to_string(),track)?,
        BetterProvider::Kugou=>regional::kugou(&json.GetNamedString(windows::core::h!("lyrics")).ok()?.to_string(),track)?,
    };
    if let Some(old)=existing {
        if !old.is_original_text() || !candidate.has_original_words() {return None;}
        ttml::refine_lines(old,&candidate.lines,duration,&candidate.variant,candidate.word_origins)
    }else{Some(candidate)}
}

#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
enum WordTimingCheckError {
    NotOriginal,
    Cancelled,
    Transport,
    RateLimited,
    Http(u32),
    InvalidJson,
    MissingTtml,
    InvalidScore,
    NoCorroboratedWordTiming,
    InsufficientCoverage(usize),
}

#[cfg(test)]
fn word_lines_with_ends(lyrics: &Lyrics) -> usize {
    lyrics.lines.iter().filter(|line| line.has_word_marks() && !line.word_ends.is_empty()
        && line.word_ends.len() == line.words.len()).count()
}

#[cfg(test)]
fn verify_ttml_reply(track: &Track, existing: &Lyrics, reply: HttpReply) -> Result<Lyrics, WordTimingCheckError> {
    use WordTimingCheckError::*;
    if !existing.is_original_text() || existing.text_rows() == 0 { return Err(NotOriginal); }
    match reply.code {
        200 => {},
        429 => return Err(RateLimited),
        code => return Err(Http(code)),
    }
    let json = JsonObject::Parse(&HSTRING::from(reply.body.as_str())).map_err(|_| InvalidJson)?;
    if !json.GetNamedString(windows::core::h!("ttml")).is_ok_and(|s| !s.to_string_lossy().trim().is_empty()) {
        return Err(MissingTtml);
    }
    if json.GetNamedValue(windows::core::h!("score")).is_ok()
        && !json.GetNamedNumber(windows::core::h!("score")).is_ok_and(|score| (0.85..=1.0).contains(&score)) {
        return Err(InvalidScore);
    }
    // Test the independent provider even if the verified LRCLIB lines already
    // have real marks. Production intentionally preserves those marks on retry.
    let mut line_only = existing.clone();
    for line in &mut line_only.lines {
        line.words.clear();
        line.word_ends.clear();
        line.precise_word_marks = false;
    }
    let precise = regional_candidate(BetterProvider::Ttml, &reply.body, track, Some(&line_only))
        .ok_or(NoCorroboratedWordTiming)?;
    let count = word_lines_with_ends(&precise);
    if count < 4 { return Err(InsufficientCoverage(count)); }
    Ok(precise)
}

#[cfg(test)]
fn fetch_word_timing(track: &Track, existing: &Lyrics, queue: &Queue, generation: u64) -> Result<Lyrics, WordTimingCheckError> {
    if cancelled(queue, generation) { return Err(WordTimingCheckError::Cancelled); }
    let path = format!("/getLyrics?s={}&a={}&al={}&d={}",
        encode(&track.title), encode(&track.artist), encode(&track.album), track.duration_s);
    let reply = http_get_path(Site::BetterLyrics, path, queue, generation)
        .map_err(|_| WordTimingCheckError::Transport)?;
    verify_ttml_reply(track, existing, reply)
}

fn http_get_path(site: Site, path: String, queue: &Queue, generation: u64) -> Result<HttpReply, ()> {
    http_bounded(site,path,queue,generation,if matches!(site, Site::BetterLyrics | Site::MyMemory) { 5 } else { 20 })
}
fn lrclib_user_agent(lookup: impl Fn(&str) -> Result<String,std::env::VarError>) -> String {
    lookup("WAVEBAR_LRCLIB_USER_AGENT").or_else(|_| lookup("NOWPLAYING_LRCLIB_USER_AGENT")).ok()
        .filter(|s| !s.trim().is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
        .unwrap_or_else(|| format!("WaveBar/{} (https://github.com/lawerudge/WaveBar)", env!("WAVEBAR_RELEASE_DISPLAY")))
}

fn http_bounded(site: Site, path: String, queue: &Queue, generation: u64,timeout:u64) -> Result<HttpReply, ()> {
    if local_only() || cancelled(queue,generation) || (site==Site::MyMemory&&!translate::online_allowed()){return Err(());}
    let headers=request_headers(site,&path)?;
    if let Some(delay) = site.cooldown() {
        return Ok(HttpReply { code: 429, body: String::new(), retry_after: Some(delay) });
    }
    // Public distributions can identify their project/contact without embedding credentials.
    let agent = match site {
        Site::Lrclib => lrclib_user_agent(|key| std::env::var(key)),
        Site::BetterLyrics | Site::MyMemory => format!("WaveBar/{}", env!("WAVEBAR_RELEASE_DISPLAY")),
        // NetEase's public endpoints expect a browser-like agent.
        Site::Netease => "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36".to_string(),
    };
    let (host, port, secure) = site.destination();
    let proxy = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
    let verb = w!("GET");
    let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS::default() };
    unsafe {
        let session = Internet::new(WinHttpOpen(&HSTRING::from(agent), proxy, PCWSTR::null(), PCWSTR::null(), WINHTTP_FLAG_ASYNC))?;
        WinHttpSetTimeouts(session.0, 4_000, 4_000, 4_000, 6_000).map_err(|e| { #[cfg(test)] eprintln!("WinHttpSetTimeouts: {e:?}"); let _ = e; })?;
        let connection = Internet::new(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
        let request = Internet::new(WinHttpOpenRequest(connection.0, verb, &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags))?;
        // Restrict requests to their intended service. Do not follow redirects.
        WinHttpSetOption(Some(request.0.cast_const()), WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes())).map_err(|_| ())?;
        let (tx, rx) = channel();
        let state = Arc::new(HttpContext { tx, buffer: Mutex::new(Box::new([0; 8192])), headers });
        let context = Arc::into_raw(state.clone()) as usize;
        // Set context before installing the callback, so closing always releases the Arc.
        if WinHttpSetOption(Some(request.0.cast_const()), WINHTTP_OPTION_CONTEXT_VALUE, Some(&context.to_ne_bytes())).is_err() {
            #[cfg(test)] eprintln!("WinHttpSetOption failed: {:?}", windows::Win32::Foundation::GetLastError());
            drop(Arc::from_raw(context as *const HttpContext));
            return Err(());
        }
        let notifications = WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE | WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE
            | WINHTTP_CALLBACK_STATUS_READ_COMPLETE | WINHTTP_CALLBACK_STATUS_REQUEST_ERROR | WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING;
        let previous = WinHttpSetStatusCallback(request.0, Some(http_callback), notifications, 0);
        if previous.is_some_and(|f| f as usize == usize::MAX) {
            #[cfg(test)] eprintln!("WinHttpSetStatusCallback failed: {:?}", windows::Win32::Foundation::GetLastError());
            drop(Arc::from_raw(context as *const HttpContext));
            return Err(());
        }
        if cancelled(queue, generation) { return Err(()); }
        let deadline = Instant::now() + Duration::from_secs(timeout);
        let gate = SEND_GATE.lock().unwrap_or_else(|e| e.into_inner());
        if local_only() || cancelled(queue,generation) || (site==Site::MyMemory&&!translate::online_allowed()){return Err(())}
        if let Some(delay) = site.cooldown() {
            return Ok(HttpReply { code: 429, body: String::new(), retry_after: Some(delay) });
        }
        #[cfg(test)]
        HTTP_SEND_COUNT.fetch_add(1, Ordering::Relaxed);
        WinHttpSendRequest(request.0, Some(&state.headers), None, 0, 0, context).map_err(|e| { #[cfg(test)] eprintln!("WinHttpSendRequest: {e:?}"); let _ = e; })?;
        drop(gate);
        if !matches!(wait_http(&rx, queue, generation, deadline)?, HttpEvent::Sent) { return Err(()); }
        if cancelled(queue, generation) { return Err(()); }
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(|_| ())?;
        if !matches!(wait_http(&rx, queue, generation, deadline)?, HttpEvent::Headers) { return Err(()); }
        if cancelled(queue, generation) { return Err(()); }
        let mut code = 0u32;
        let mut size = 4u32;
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(), Some((&mut code as *mut u32).cast()), &mut size, std::ptr::null_mut()).map_err(|_| ())?;
        let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
        let mut retry_after=header(request.0,WINHTTP_QUERY_RETRY_AFTER).and_then(|v|retry_seconds(&v,now)).map(|n|site.retry_after_secs(n));
        if matches!(code,429|503){let fallback=if code==429 && site==Site::MyMemory{86_400}else{60};
            site.backoff(*retry_after.get_or_insert(Duration::from_secs(fallback)));}
        if code != 200 { return Ok(HttpReply { code, body: String::new(), retry_after }); }
        // NetEase sends JSON as text/plain.
        if !matches!(site, Site::Netease) && !header(request.0, WINHTTP_QUERY_CONTENT_TYPE).is_some_and(|s| json_type(&s)) { return Err(()); }
        let mut body = Vec::new();
        loop {
            if cancelled(queue, generation) { return Err(()); }
            let pointer = state.buffer.lock().map_err(|_| ())?.as_mut_ptr();
            WinHttpReadData(request.0, pointer.cast(), 8192, std::ptr::null_mut()).map_err(|_| ())?;
            let HttpEvent::Read(bytes) = wait_http(&rx, queue, generation, deadline)? else { return Err(()); };
            if bytes.is_empty() { break; }
            if body.len() + bytes.len() > if matches!(site, Site::Lrclib) { 6_291_456 } else { 1_048_576 } { return Err(()); }
            body.extend_from_slice(&bytes);
        }
        Ok(HttpReply { code, body: String::from_utf8(body).map_err(|_| ())?, retry_after })
    }
}

// A known host/GET only. Anonymous MT accepts exactly encoded text and the
// language pair, not an arbitrary query, email, credential or redirect URL.
fn request_headers(site:Site,path:&str)->Result<Vec<u16>,()>{
    if !valid_path(path){return Err(());}
    if site==Site::MyMemory{
        let (text,pair)=path.strip_prefix("/get?q=").and_then(|s|s.split_once("&langpair=")).ok_or(())?;
        let (from,to)=pair.split_once("%7C").ok_or(())?;
        let code=|s:&str|s.len()==2&&s.bytes().all(|b|b.is_ascii_lowercase());
        if text.is_empty()||text.len()>1500||text.bytes().any(|b|!b.is_ascii_alphanumeric()&&!b"-_.~%".contains(&b))
            || !code(from)||!code(to)||from==to {return Err(());}
    }
    let header=if site==Site::Netease {"Accept: application/json, text/plain, */*\r\nReferer: https://music.163.com/\r\n"}else{"Accept: application/json\r\n"};
    Ok(header.encode_utf16().collect())
}
// Retry-After accepts seconds or an RFC 9110 IMF-fixdate (UTC). No network
// time or locale-dependent parsing, and Site applies the common safety cap.
fn retry_seconds(value:&str,now:u64)->Option<u64>{
    let s=value.trim();if !s.is_empty()&&s.bytes().all(|b|b.is_ascii_digit()){return s.parse().ok();}
    let p:Vec<_>=s.split_ascii_whitespace().collect();if p.len()!=6||!p[0].ends_with(',')||p[5]!="GMT"{return None;}
    let day=p[1].parse::<i64>().ok()?;let m=["Jan","Feb","Mar","Apr","May","Jun","Jul","Aug","Sep","Oct","Nov","Dec"].iter().position(|v|*v==p[2])? as i64+1;
    let mut y=p[3].parse::<i64>().ok()?;let h:Vec<_>=p[4].split(':').map(str::parse::<i64>).collect::<Result<_,_>>().ok()?;
    if !(1970..=9999).contains(&y)||h.len()!=3||!(0..24).contains(&h[0])||!(0..60).contains(&h[1])||!(0..60).contains(&h[2]){return None;}
    let leap=y%4==0&&(y%100!=0||y%400==0);let length=match m{2=>if leap{29}else{28},4|6|9|11=>30,_=>31};if !(1..=length).contains(&day){return None;}
    y-=i64::from(m<=2);let era=y.div_euclid(400);let yr=y-era*400;let mm=if m>2{m-3}else{m+9};
    let days=era*146097+yr*365+yr/4-yr/100+(153*mm+2)/5+day-1-719468;
    let when=u64::try_from(days*86400+h[0]*3600+h[1]*60+h[2]).ok()?;Some(when.saturating_sub(now))
}

fn valid_path(path:&str)->bool{
    path.starts_with('/') && !path.starts_with("//") && path.len()<=16*1024
        && !path.chars().any(|c|c.is_control() || c=='\\')
}

fn json_type(value:&str)->bool {
    value.split(';').next().is_some_and(|s|s.trim().eq_ignore_ascii_case("application/json"))
}

unsafe fn header(request: *mut c_void, name: u32) -> Option<String> {
    let mut buffer = [0u16; 256];
    let mut bytes = (buffer.len() * 2) as u32;
    WinHttpQueryHeaders(request, name, PCWSTR::null(), Some(buffer.as_mut_ptr().cast()), &mut bytes, std::ptr::null_mut()).ok()?;
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..end]))
}

/// Appends a line to %LOCALAPPDATA%\WaveBar\lyrics.log (local only, trimmed at 256 KB),
/// so a missed lookup can be explained: which provider answered and why candidates were rejected.
pub(crate) fn log(line: &str) {
    if std::env::var("WAVEBAR_LYRICS_DEBUG").as_deref() != Ok("1") {return;}
    use std::io::Write;
    let dir = crate::lyric_languages::directory();
    let dir = dir.parent().map(|p| p.to_path_buf()).unwrap_or(dir);
    let path = dir.join("lyrics.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 262_144) { let _ = std::fs::remove_file(&path); }
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "[{secs}] {line}");
    }
}

fn kind(l: &Lookup) -> &'static str {
    match l {
        Lookup::Synced(_) => "synced", Lookup::Unsynced => "only plain text", Lookup::Instrumental => "instrumental",
        Lookup::NotFound => "not found", Lookup::Unavailable => "unavailable", Lookup::RateLimited => "rate limited",
    }
}

/// LRCLIB search: finds the same recording when the exact lookup missed (spelling, album or a
/// duration that differs by a few seconds). Candidates are ranked, not just filtered: a record
/// whose artist matches and whose length is closest wins.
/// How far (seconds) a candidate's length may differ from the playing track; set from settings.
pub static TOLERANCE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(12);
fn tolerance() -> f64 { TOLERANCE.load(std::sync::atomic::Ordering::Relaxed).clamp(3, 60) as f64 }

// Each search endpoint has a result cap. Ask distinct questions, never stop at
// a line-only hit when exact word timing was requested.
fn search_paths(track:&Track)->Vec<String> {
    let title=matching::clean_title(&track.title);
    let artist=matching::first_artist(&track.artist);
    let structured=|t:&str,a:&str|format!("/api/search?track_name={}&artist_name={}",encode(t),encode(a));
    let mut paths=vec![structured(&track.title,&track.artist)];
    let clean=structured(&title,&artist);
    if paths[0]!=clean { paths.push(clean.clone()); }
    if !track.album.is_empty() {paths.push(format!("{clean}&album_name={}",encode(&track.album)));}
    // Try both explicitly supplied script forms with the artist. Never generate
    // speculative transliterations or drop a live/language/version suffix.
    let artists=recording_alias::pair(&artist);
    if let Some((a,b))=recording_alias::pair(&track.title) {
        for (i,t) in [a,b].iter().enumerate() {
            let artist=artists.map_or(artist.as_str(),|(x,y)|if i==0{x}else{y});
            let p=structured(t,artist);if !paths.contains(&p){paths.push(p);}
        }
    } else if let Some((a,b))=artists {
        for who in [a,b] {let p=structured(&track.title,who);if !paths.contains(&p){paths.push(p);}}
    }
    paths.push(format!("/api/search?q={}",encode(&format!("{artist} {title}"))));
    paths.push(format!("/api/search?q={}",encode(&title)));
    paths
}

fn consider_results(result:&mut Lookup, track:&Track, body:&str, seen:&mut std::collections::HashSet<u64>) {
    let Ok(records)=JsonArray::Parse(&HSTRING::from(body)) else {return;};
    let prefer = |result:&mut Lookup, mut lyrics:Lyrics| {
        let rank=|l:&Lyrics| (if track.precise {l.coverage()} else {0}, l.alternate_edition);
        if let Lookup::Synced(old)=result {
            // A word-timed excerpt does not displace a full original. Use just its
            // corroborated rows. An alternate language is explicitly selected, never merged.
            if track.precise && old.is_original_text() && lyrics.has_original_words()
                && old.text_rows()>lyrics.text_rows().saturating_mul(2) {
                let Some(enriched)=ttml::refine_lines(old,&lyrics.lines,track.duration_s*1000,&lyrics.variant,lyrics.word_origins) else{return;};
                lyrics=enriched;
            }
            if rank(old)>=rank(&lyrics) {return;}
        }
        *result=Lookup::Synced(Arc::new(lyrics));
    };
    if track.original_only {translate::collect_editions(track,&records);}
    if !track.original_only && track.priority!=0 {
        if let Some(l)=crate::lyric_languages::select_search(body,track) {prefer(result,l);}
    }
    if let Some(l)=lyricsfile::best_match(&records,track) {prefer(result,l);}
    if matches!(result,Lookup::Synced(l) if !track.precise || l.coverage()==1000) {return;}
    let mut best:Option<((bool,u32),Lyrics)>=None;
    for i in 0..records.Size().unwrap_or_default().min(50) {
        let Ok(row)=records.GetObjectAt(i) else {continue;};
        if let Ok(id)=row.GetNamedNumber(windows::core::h!("id")) {
            if !seen.insert(id as u64) {continue;}
        }
        let get=|key:&str| row.GetNamedString(&HSTRING::from(key)).unwrap_or_default().to_string_lossy();
        let name=get("trackName");
        let diff=(row.GetNamedNumber(windows::core::h!("duration")).unwrap_or(f64::MAX)-track.duration_s as f64).abs();
        if !diff.is_finite() || diff>tolerance() || !lyricsfile::same_artist(&get("artistName"),&track.artist) {continue;}
        let exact=lyricsfile::same_title(&name,&track.title);
        if !exact && (diff>3.0 || recording_alias::qualifier(&name) || recording_alias::qualifier(&track.title) || !matching::title_ok(&name,&track.title) ||
            matching::title_exact(&name,&track.title)) {continue;}
        let mut l=parse_catalog_lrc(&get("syncedLyrics"),track);
        if l.lines.iter().all(|l|l.text.is_empty()) {continue;}
        if track.precise && l.has_words() {
            if exact && diff<=5.0 {l.variant="Оригинал · Word Sync LRCLIB".into(); prefer(result,l);}
            continue;
        }
        let rank=(!exact,(diff*1000.) as u32);
        if best.as_ref().is_none_or(|(old,_)|rank<*old) {
            l.variant="Оригинал · LRCLIB".into();
            best=Some((rank,l));
        }
    }
    if let Some((_,l))=best {prefer(result,l);}
}

/// NetEase Cloud Music (music.163.com): large catalogue with timed lyrics for many tracks that
/// LRCLIB lacks. Public web endpoints, no account; the answer is only used when title, artist
/// and duration agree with the playing track.
fn netease(track: &Track, queue: &Queue, generation: u64) -> Option<Lyrics> {
    let query = format!("{} {}", matching::clean_title(&track.title), matching::first_artist(&track.artist));
    let path = format!("/api/search/get?s={}&type=1&limit=10&offset=0", encode(&query));
    let response = http_get_path(Site::Netease, path, queue, generation).ok()?;
    if response.code != 200 { log(&format!("netease: HTTP {}", response.code)); return None; }
    let json = JsonObject::Parse(&HSTRING::from(response.body.as_str())).ok()?;
    let Some(songs) = json.GetNamedObject(&HSTRING::from("result")).ok().and_then(|r| r.GetNamedArray(&HSTRING::from("songs")).ok()) else { log("netease: no songs in answer"); return None };
    log(&format!("netease: {} candidates", songs.Size().unwrap_or(0)));
    let mut id = None;
    for n in 0..songs.Size().ok()?.min(10) {
        let Ok(song) = songs.GetObjectAt(n) else { continue };
        let name = song.GetNamedString(&HSTRING::from("name")).map(|s| s.to_string()).unwrap_or_default();
        if !lyricsfile::same_title(&name,&track.title) { continue; }
        let mut artist_match = false;
        if let Ok(artists) = song.GetNamedArray(&HSTRING::from("artists")) {
            for a in 0..artists.Size().unwrap_or(0).min(8) {
                let who = artists.GetObjectAt(a).ok().and_then(|o| o.GetNamedString(&HSTRING::from("name")).ok()).map(|s| s.to_string()).unwrap_or_default();
                artist_match |= lyricsfile::same_artist(&who,&track.artist);
            }
        }
        if !artist_match { continue; }
        // A catalog namesake must not become the original just because the
        // duration was missing. Both documented response fields are milliseconds.
        let ms=song.GetNamedNumber(windows::core::h!("duration")).or_else(|_|song.GetNamedNumber(windows::core::h!("dt"))).ok();
        if !ms.is_some_and(|v|v>0.0 && matching::duration_ok(track.duration_s,v/1000.,tolerance().min(5.0))) {continue;}
        id=song.GetNamedNumber(windows::core::h!("id")).ok().filter(|v|v.is_finite() && *v>=1. && v.fract()==0.).map(|v|v as i64);
        if id.is_some() { break; }
    }
    let Some(id) = id else { log("netease: no candidate matched title/artist/duration"); return None };
    std::thread::sleep(Duration::from_millis(350));
    if cancelled(queue, generation) { return None; }
    let response = http_get_path(Site::Netease, format!("/api/song/lyric?id={id}&lv=1"), queue, generation).ok()?;
    if response.code != 200 { return None; }
    let json = JsonObject::Parse(&HSTRING::from(response.body.as_str())).ok()?;
    let text = json.GetNamedObject(&HSTRING::from("lrc")).ok()?.GetNamedString(&HSTRING::from("lyric")).ok()?.to_string();
    let mut lyrics = word_sync::lrc(&text,track.duration_s*1000+1000);
    lyrics.lines.retain(|l| !matching::is_credit_line(&l.text));
    if lyrics.lines.iter().all(|l| l.text.is_empty()) { return None; }
    lyrics.word_origins=word_sync::Origins::NETEASE;
    lyrics.variant = "Оригинал · NetEase".to_string();
    Some(lyrics)
}

fn decode(body: &str, track: &Track) -> Lookup {
    let Ok(json) = JsonObject::Parse(&HSTRING::from(body)) else { return Lookup::Unavailable };
    let string = |name: &str| json.GetNamedString(&HSTRING::from(name)).map(|s| s.to_string()).unwrap_or_default();
    if !lyricsfile::same_title(&string("trackName"),&track.title)
        || !lyricsfile::same_artist(&string("artistName"),&track.artist)
        || !json.GetNamedNumber(&HSTRING::from("duration")).is_ok_and(|d| (d - track.duration_s as f64).abs() <= 2.0)
    { return Lookup::NotFound; }
    if json.GetNamedBoolean(&HSTRING::from("instrumental")).unwrap_or(false) { return Lookup::Instrumental; }
    let lyrics = lyricsfile::from_record(&json, track).unwrap_or_else(|| {
        let mut l=parse_catalog_lrc(&string("syncedLyrics"),track);
        l.variant=if l.has_words(){"Оригинал · Word Sync LRCLIB"}else{"Оригинал · LRCLIB"}.into(); l
    });
    if lyrics.lines.iter().any(|line| !line.text.is_empty()) { Lookup::Synced(Arc::new(lyrics)) }
    else if !string("plainLyrics").trim().is_empty() { Lookup::Unsynced }
    else { Lookup::NotFound }
}

fn encode(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => output.push(b as char),
            _ => { use std::fmt::Write; let _ = write!(output, "%{b:02X}"); }
        }
    }
    output
}

fn timestamp(tag: &str) -> Option<i64> {
    let (minutes, seconds) = tag.split_once(':')?;
    if minutes.is_empty() || !minutes.bytes().all(|b| b.is_ascii_digit()) { return None; }
    let minutes = minutes.parse::<i64>().ok()?;
    let (seconds, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    if seconds.is_empty() || !seconds.bytes().all(|b| b.is_ascii_digit()) || !fraction.bytes().all(|b| b.is_ascii_digit()) { return None; }
    let seconds = seconds.parse::<i64>().ok()?;
    if !(0..60).contains(&seconds) || minutes > 360 { return None; }
    let millis = fraction.bytes().take(3).enumerate().fold(0i64, |n, (i, b)| n + (b - b'0') as i64 * [100, 10, 1][i]);
    Some(minutes * 60_000 + seconds * 1_000 + millis)
}

fn word_tags(mut rest: &str) -> (String, Vec<(i64, usize)>) {
    let mut text = String::new();
    let mut words = Vec::new();
    let mut ordered=true;
    let mut units = 0;
    while !rest.is_empty() && units < 512 {
        if let Some(tag) = rest.strip_prefix('<').and_then(|s| {
            let end = s.as_bytes().iter().take(20).position(|&b| b == b'>')?;
            Some(&s[..end])
        }) {
            if let Some(at) = timestamp(tag) {
                if words.last().is_some_and(|&(prev,offset)|at<prev || (at==prev && offset!=units)) {ordered=false;}
                if words.len()<512 {words.push((at,units));}else{ordered=false;}
                rest = &rest[2 + tag.len()..];
                continue;
            }
        }
        let c = rest.chars().next().unwrap();
        text.push(c);
        units += c.len_utf16();
        rest = &rest[c.len_utf8()..];
    }
    if !ordered || !rest.is_empty() {words.clear();}
    (text, words)
}

// Store cumulative syllable weights once. UTF-16 offsets share the renderer's GDI boundaries.
fn token_weight(token:&str)->i64 {
    let syllables=token.to_lowercase().chars().filter(|&c| "аеёиоуыэюяіїєaeiouy".contains(c)).count();
    let length=token.chars().filter(|c|c.is_alphanumeric()).count();
    (2+syllables.max(length/4).min(7)*2+usize::from(token.ends_with([',','!','?',':','…']))) as i64
}
fn estimate_tokens(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let (mut units, mut weight) = (0, 0);
    for chunk in text.split_inclusive(char::is_whitespace) {
        let token = chunk.trim_end();
        let from = units;
        units += chunk.encode_utf16().count();
        if token.is_empty() || !token.chars().any(char::is_alphanumeric) { continue; }
        weight += token_weight(token);
        tokens.push(Token { from, to: from + token.encode_utf16().count(), weight });
    }
    tokens
}

// Some enhanced LRC files mark syllables inside a word. Keep the first onset for
// space-delimited words, so color and motion always cover the complete word.
fn merge_syllables(text: &str, tags: &mut Vec<(i64, usize)>) {
    if tags.is_empty() { return; }
    let joins = |c: char| {
        c.is_ascii_alphanumeric() || ('\u{00c0}'..='\u{052f}').contains(&c)
            || matches!(c, '\'' | '’' | '-')
    };
    let mut word_starts = Vec::new();
    let mut run_start = None;
    for c in text.chars() {
        let offset = word_starts.len();
        if joins(c) { run_start.get_or_insert(offset); } else { run_start = None; }
        word_starts.extend(std::iter::repeat_n(run_start.unwrap_or(offset), c.len_utf16()));
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let text_len = wide.len();
    let mut previous = None;
    for (_, units) in tags.iter_mut() {
        let start = word_starts.get(*units).copied().unwrap_or(*units);
        // A time marker before the space already includes the word that follows it.
        if let Some(from) = previous {
            if from < start && start < text_len && wide[from..start].iter()
                .all(|&u| char::from_u32(u as u32).is_some_and(char::is_whitespace)) {
                *units = from;
            } else {
                *units = start;
            }
        } else {
            *units = start;
        }
        previous = Some(*units);
    }
    // Keep an explicit end marker even if the remaining characters are spaces.
    let mut previous = None;
    tags.retain(|&(_, units)| {
        if previous == Some(units) && units < text_len { return false; }
        previous = Some(units);
        true
    });
}

fn section_marker(text: &str) -> Option<(bool, &str)> {
    let (label, rest) = text.strip_prefix('[')?.split_once(']')?;
    let normalized = label.split(':').next()?.trim().to_lowercase();
    let key = normalized.trim_end_matches(|c: char| c.is_ascii_digit() || c.is_whitespace());
    let chorus = match key {
        "припев" | "рефрен" | "хук" | "chorus" | "refrain" | "hook" | "припев x" | "chorus x" => true,
        "куплет" | "бридж" | "интро" | "аутро" | "предприпев" | "проигрыш" | "verse" |
        "intro" | "outro" | "bridge" | "pre-chorus" | "post-chorus" | "instrumental" => false,
        _ => return None,
    };
    Some((chorus, rest.trim_start()))
}

fn mark_refrains(lines: &mut [LyricLine]) {
    // Match whole pairs, not isolated repeated filler words. Skip SRT's empty end markers.
    let rows: Vec<_> = lines.iter().enumerate().filter_map(|(i, line)| {
        let key: String = line.text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        (!key.is_empty()).then_some((i, key))
    }).collect();
    // Some hooks consist of one long line repeated across three separate passages.
    let mut singles = std::collections::HashMap::new();
    for (i,key) in &rows {
        if key.chars().count() < 12 { continue; }
        let repeats: &mut Vec<usize> = singles.entry(key.as_str()).or_default();
        if repeats.last().is_none_or(|&prev| lines[*i].at_ms - lines[prev].at_ms >= 10_000) {
            repeats.push(*i);
        }
    }
    for (i,key) in &rows {
        if lines[*i].section.is_none() && singles.get(key.as_str()).is_some_and(|group| group.len() >= 3) {
            lines[*i].chorus = true;
        }
    }
    let mut seen = std::collections::HashMap::new();
    for pair in rows.windows(2) {
        let [(a, x), (b, y)] = pair else { continue };
        let (a,b) = (*a,*b);
        if lines[b].at_ms - lines[a].at_ms > 12_000 || x.chars().count() + y.chars().count() < 9 { continue; }
        let (first, second) = *seen.entry((x.as_str(), y.as_str())).or_insert((a,b));
        if a <= second || lines[a].at_ms - lines[first].at_ms < 6000 { continue; }
        for i in [first, second, a, b] {
            if lines[i].section.is_none() { lines[i].chorus = true; }
        }
    }
}

pub(crate) fn parse_track_lrc(text:&str,track:&Track)->Lyrics {word_sync::lrc(text,track.duration_s*1000+1000)}

pub(crate) fn parse_catalog_lrc(text:&str,track:&Track)->Lyrics {
    let mut l=parse_track_lrc(text,track);l.word_origins=word_sync::Origins::LRCLIB;l
}

pub fn parse_lrc(text: &str) -> Lyrics {
    let offset = text.lines().find_map(|line| {
        let (key, value) = line.trim_start_matches('\u{feff}').trim().strip_prefix('[')?.strip_suffix(']')?.split_once(':')?;
        if !key.eq_ignore_ascii_case("offset") { return None; }
        value.trim().parse::<i64>().ok()
    }).unwrap_or(0).clamp(-60_000, 60_000);
    let mut lines = Vec::new();
    let mut section = None;
    // The compressed form can contain many timestamps for one token-rich line.
    // Charge for the expanded data as well as limiting the input body.
    let mut budget=8*1024*1024usize;
    for raw in text.lines().take(10_000) {
        if lines.len()>=10000 {break;}
        let mut rest = raw.trim_start_matches('\u{feff}').trim();
        let mut stamps = Vec::new();
        while let Some(after) = rest.strip_prefix('[') {
            let Some((tag, tail)) = after.split_once(']') else { break };
            let Some(at) = timestamp(tag) else { break };
            if stamps.len()<128 {stamps.push(at);}
            rest = tail;
        }
        if let Some((is_chorus, tail)) = section_marker(rest.trim()) {
            section = Some(is_chorus);
            rest = tail;
        }
        let Some(&first) = stamps.first() else { continue };
        let (lyric, mut tags) = word_tags(rest.trim());
        merge_syllables(&lyric, &mut tags);
        let estimated = estimate_tokens(&lyric);
        let cost=std::mem::size_of::<LyricLine>()+lyric.len()
            +std::mem::size_of_val(tags.as_slice())+std::mem::size_of_val(estimated.as_slice());
        for at in stamps {
            if lines.len() >= 10_000 { break; }
            let Some(left)=budget.checked_sub(cost) else {return Lyrics{translation_evidence:TranslationEvidence::Unknown, translated_by:None, local_file:false,alternate_edition:false,word_origins:word_sync::Origins::LRC,lines:Vec::new(),variant:"Оригинал".into()}};
            budget=left;
            // Positive LRC offsets advance lyrics relative to the audio.
            let words = tags.iter().map(|&(ms, units)| ((ms + at - first - offset).max(0), units)).collect();
            lines.push(LyricLine { at_ms: (at - offset).max(0), text: lyric.clone(), precise_word_marks:false,words,
                word_ends: Vec::new(), end_ms: None, estimated: estimated.clone(), section, chorus: section == Some(true) });
        }
    }
    lines.sort_by_key(|line| (line.at_ms, !line.text.is_empty()));
    word_sync::validate(&mut lines,None);
    mark_refrains(&mut lines);
    Lyrics { translation_evidence:TranslationEvidence::Unknown, translated_by:None, local_file:false, alternate_edition:false, word_origins:word_sync::Origins::LRC, lines, variant: "Оригинал".to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anonymous_translation_has_only_one_tls_get_and_no_personal_parameters(){
        assert_eq!(Site::MyMemory.destination(),("api.mymemory.translated.net",443,true));
        let ok="/get?q=one%20synthetic%20line&langpair=en%7Cru";
        let hdr=String::from_utf16(&request_headers(Site::MyMemory,ok).unwrap()).unwrap();assert_eq!(hdr,"Accept: application/json\r\n");
        for bad in ["/translate","/languages","//example.invalid/get?q=x&langpair=en%7Cru","/get?q=x&de=a&langpair=en%7Cru","/get?q=x&langpair=en%7Cru&key=x"]{
            assert!(request_headers(Site::MyMemory,bad).is_err());}
    }
    #[test]
    fn lrclib_user_agent_identifies_project_and_preserves_overrides(){
        let choose=|primary:Option<&str>,legacy:Option<&str>|lrclib_user_agent(|key|{
            match key{
                "WAVEBAR_LRCLIB_USER_AGENT"=>primary,
                "NOWPLAYING_LRCLIB_USER_AGENT"=>legacy,
                _=>panic!("unexpected environment lookup"),
            }.map(str::to_owned).ok_or(std::env::VarError::NotPresent)
        });
        let expected=format!("WaveBar/{} (https://github.com/lawerudge/WaveBar)",env!("WAVEBAR_RELEASE_DISPLAY"));
        assert_eq!(choose(None,None),expected);
        assert_eq!(choose(Some("Custom/1.0"),Some("Legacy/1.0")),"Custom/1.0");
        assert_eq!(choose(None,Some("Legacy/1.0")),"Legacy/1.0");
        assert_eq!(choose(Some("  "),Some("Legacy/1.0")),expected);
        assert_eq!(choose(None,Some("invalid\nagent")),expected);
        assert_eq!(choose(Some(&"a".repeat(513)),None),expected);
        assert_eq!(choose(Some(&"a".repeat(512)),None),"a".repeat(512));
    }

    #[test]
    fn translation_quota_wait_is_provider_specific_and_bounded(){
        assert_eq!(Site::MyMemory.retry_after_secs(86400),Duration::from_secs(86400));
        assert_eq!(Site::MyMemory.retry_after_secs(0),Duration::from_secs(1));assert_eq!(Site::MyMemory.retry_after_secs(u64::MAX),Duration::from_secs(7*86400));
        assert!(Site::Lrclib.retry_after_secs(30)>Duration::from_secs(30));
        assert_eq!(retry_seconds("86400",1),Some(86400));
        assert_eq!(retry_seconds("Thu, 01 Jan 1970 00:01:03 GMT",60),Some(3));
        assert_eq!(retry_seconds("Sun, 06 Nov 1994 08:49:37 GMT",784111777),Some(0));
        assert_eq!(retry_seconds("Mon, 30 Feb 2020 10:00:00 GMT",1),None);
    }

    #[test]
    fn response_types_and_expansion_are_bounded(){
        assert!(json_type("Application/JSON; charset=UTF-8"));
        assert!(!json_type("application/jsonp"));
        assert!(!valid_path("//example.invalid"));
        assert!(!valid_path("/a\r\n"));
        assert!(valid_path("/api/search?track_name=test"));
        let block=format!("{}{}\n","[00:02]".repeat(128),"la ".repeat(160));
        assert!(parse_lrc(&block.repeat(32)).lines.is_empty());
        assert_eq!(parse_lrc("[00:01][00:03]two").lines.len(),2);
    }

    #[test]
    fn syllable_tags_keep_whole_words_and_exact_onsets() {
        let lyrics = parse_lrc("[00:05]<00:05>you ain<00:05.25>'t <00:06>la<00:06.18>st <00:07>that <00:08.5>long<00:10>");
        // A marker inside "ain't" selects the whole word.
        assert_eq!(lyrics.cue_at(5200).1.word, Some((0, 4)));
        assert_eq!(lyrics.cue_at(5590).1.word, Some((4, 10)));
        assert_eq!(lyrics.cue_at(6180).1.word, Some((10, 15)));
        assert_eq!(lyrics.cue_at(6180).1.word_start, 6000);
        assert_eq!(lyrics.cue_at(6180).1.word_end, Some(7000));
        assert_eq!(lyrics.cue_at(9990).1.word, Some((20, 24)));
        assert_eq!(lyrics.cue_at(10000).1.word, None);
        let starting_inside = parse_lrc("[00:01]lo<00:01.20>ng");
        assert_eq!(starting_inside.cue_at(1200).1.word, Some((0, 4)));
        let no_spaces = parse_lrc("[00:01]<00:01>你<00:02>好");
        assert_eq!(no_spaces.cue_at(1000).1.word, Some((0, 1)));
    }

    #[test]
    fn timing_mode_uses_line_boundaries_and_limits_long_gaps() {
        let lyrics = parse_lrc("[00:01]Stay here\n[00:07.5]For now\n[00:28]\n[00:28]Back");
        assert_eq!(lyrics.cue_for_player(3000, 32_000, false).1.word, None);
        let first = lyrics.cue_for_player(3000, 32_000, true).1;
        assert_eq!(first.word, Some((0, 4)));
        assert!(first.next.unwrap() > 3500);
        let end = lyrics.cue_for_player(7499, 32_000, true).1;
        assert_eq!(end.word, Some((5, 9)));
        assert_eq!(end.word_end, Some(7500));
        assert_eq!(lyrics.cue_for_player(19_000, 32_000, true).1.word, None);
        assert_eq!(lyrics.cue_for_player(28_000, 32_000, true).0, Some("Back"));
    }

    // Let windows-core keep the test process's MTA alive for its cached JSON factories.
    // Tearing it down between serial tests invalidates the next test's factory pointer.

    fn track(title: &str) -> Track {
        Track { title: title.to_owned(), artist: "Example Artist".to_owned(), album: "Example Album".to_owned(), duration_s: 180, priority: 0, original_only: false, precise: true }
    }

    #[test]
    fn display_holds_across_short_empty_markers() {
        let mut l = parse_lrc("[00:01]First\n[00:03]\n[00:03.6]\n[00:04]Second\n[00:05]\n[00:13]Last");
        assert_eq!(l.display(2400, 16000, 0, true, true).2, None);
        assert_eq!(l.display(2600, 16000, 0, true, true).2, Some(("Second", 4000)));
        for mode in 0..=3 {
            for preview in [false, true] {
                let (line, cue, _) = l.display(3750, 16000, mode, true, preview);
                assert_eq!(line, Some("First"));
                assert!(cue.word.is_none() && cue.timed_words);
                assert_eq!(l.display(4000, 16000, mode, true, preview).0, Some("Second"));
            }
        }
        l.lines.remove(1);
        l.lines.remove(1);
        l.lines[0].end_ms = Some(2700);
        assert_eq!(l.display(3000, 16000, 0, false, true).0, Some("First"));
        assert_eq!(l.display(1800, 16000, 0, true, true).0, Some("First"));
    }

    #[test]
    fn entrance_uses_the_first_word_and_keeps_a_two_second_window_after_a_break() {
        let l = parse_lrc("[00:10]<00:10.40>First <00:11>word<00:12>\n\
                           [00:22]<00:22.10>Next <00:23>phrase<00:24>");
        let at = |pos, enabled| l.display(pos, 30000, 0, false, enabled);
        assert!(at(8399, true).0.is_none());
        assert!(at(8400, false).0.is_none());
        for pos in [8400, 9999, 10000, 10399] {
            let (line, cue, next) = at(pos, true);
            assert_eq!(line, Some("First word"));
            assert_eq!(cue.start, 10400);
            assert_eq!(cue.next, Some(10400));
            assert!(cue.word.is_none() && next.is_none());
        }
        assert_eq!(at(10400, true).1.word, Some((0, 6)));
        assert_eq!(at(20099, true).0, Some("First word"));
        assert_eq!(at(20100, true).0, Some("Next phrase"));
        assert!(at(22099, true).1.word.is_none());
        assert!(at(22100, true).1.word.is_some());
        assert_eq!(at(21500, false).0, Some("First word"));
        assert_eq!(l.display(21600, 30000, 0, true, false).2, None);
        assert!(at(3000, true).0.is_none()); // seeking back leaves no stale preview
        let early = parse_lrc("[00:01]<00:05>First <00:06>word");
        assert_eq!(early.display(2999, 9000, 0, true, true).0, None);
        assert_eq!(early.display(3000, 9000, 0, true, true).0, Some("First word"));
        assert_eq!(early.display(4900, 9000, 0, true, false).0, None);
        assert!(early.display(5000, 9000, 0, true, false).1.word.is_some());
    }

    #[test]
    fn entrance_after_a_blank_line_works_with_ordinary_lrc() {
        let l = parse_lrc("[00:01]Verse\n[00:03]\n[00:08]Chorus starts\n[00:10]");
        let at = |pos, enabled| l.display(pos, 16000, 0, false, enabled);
        assert_eq!(at(5999, true).0, None);
        assert_eq!(at(6000, false).0, None);
        assert_eq!(at(6000, true).0, Some("Chorus starts"));
        assert_eq!(at(7999, true).1.word, None);
        assert!(at(8000, true).1.word.is_some());
        assert_eq!(at(11500, true).0, None);
    }

    #[test]
    fn word_sync_across_searches_beats_lines_and_survives_later_hits() {
        let t=Track{title:"Test (feat. Guest)".into(),artist:"Singer, Guest".into(),album:"A".into(),duration_s:60,priority:1,original_only: false, precise: true};
        let queries=search_paths(&t);
        assert!(queries.len()>=4 && queries.iter().any(|q|q.contains("track_name=Test&artist_name=Singer")));
        let mut result=Lookup::NotFound;
        let mut seen=std::collections::HashSet::new();
        let plain=r#"[{"trackName":"Test","artistName":"Singer","duration":60,"syncedLyrics":"[00:01]Line"}]"#;
        let real=r#"[{"trackName":"Test","artistName":"Singer","duration":63,"hasWordSync":true,"lyricsfile":"lines:\n- text: 'Hello, there!'\n  start_ms: 1000\n  words: [{text: hello, start_ms: 1000}, {text: there, start_ms: 1600}]"}]"#;
        consider_results(&mut result,&t,plain,&mut seen);
        assert!(matches!(&result,Lookup::Synced(l) if !l.has_words()));
        consider_results(&mut result,&t,&real.replace("Test","Test (Live)"),&mut seen);
        assert!(matches!(&result,Lookup::Synced(l) if !l.has_words()));
        consider_results(&mut result,&t,real,&mut seen);
        consider_results(&mut result,&t,plain,&mut seen);
        assert!(matches!(result,Lookup::Synced(l) if l.coverage()==1000 && l.cue_at(1750).1.word_start==1600));
    }

    #[test]
    #[ignore="Checks broader query with deliberately different feat. metadata"]
    fn live_finds_word_sync_after_a_miss(){
        let t=Track{title:"Blinding Lights (feat. Guest)".into(),artist:"The Weeknd".into(),album:"After Hours".into(),duration_s:200,priority:1,original_only: false, precise: true};
        let (result,_)=fetch(&t,&test_queue(),0,None);
        let Lookup::Synced(l)=result else {panic!("No match");};
        println!("Broader lookup: {}: {} of {} timed",l.variant,l.lines.iter().filter(|l| !l.words.is_empty()).count(),l.lines.len());
        assert!(l.variant.contains("Word Sync LRCLIB") && l.coverage()>900);
    }

    #[test]
    fn large_lyrics_are_evicted_before_the_track_count_limit() {
        let mut track = Track{title:"Example".into(), artist:"Artist".into(), album:String::new(),duration_s:200,priority:0,original_only: false, precise: true};
        let input=format!("[00:01]{}\n", "la ".repeat(120)).repeat(420);
        let result=Lookup::Synced(Arc::new(parse_lrc(&input)));
        assert!(cache_bytes(&result)>1024*1024);
        let mut cache=VecDeque::new();
        for i in 0..35 {
            track.duration_s=i;
            cache_result(&mut cache,&track,&result,Duration::from_secs(60));
        }
        assert!(cache.len()<32);
        assert_eq!(cache.back().unwrap().track.duration_s,34);
        assert!(cache.iter().map(|c|c.bytes).sum::<usize>()<=24*1024*1024);
    }

    #[test]
    #[ignore="Uses process-wide local mode and an isolated lyrics directory"]
    fn local_mode_worker_import_and_reload_without_http() {
        fn receive(client:&Client) -> Lookup {
            let start=Instant::now();
            loop {
                if let Some(reply)=client.poll(){return reply.result;}
                assert!(start.elapsed()<Duration::from_secs(4),"local worker timed out");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let dir=std::env::temp_dir().join(format!("wb-local-{}",std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let old=std::env::var_os("WAVEBAR_LYRICS_DIR");
        std::env::set_var("WAVEBAR_LYRICS_DIR",&dir);
        let track=Track{title:"Test".into(),artist:"Test".into(),album:String::new(),duration_s:120,priority:0,original_only: false, precise: true};
        let prev=local_only();
        set_local_only(true);
        let before=HTTP_SEND_COUNT.load(Ordering::Relaxed);
        let mut client=Client::new();
        assert!(client.request(Some(track.clone())));
        assert!(matches!(receive(&client), Lookup::NotFound));
        let path=dir.join("input.lrc");
        std::fs::write(&path,"[00:00]<00:00.00>Hello <00:01.00>World\n[00:03]End").unwrap();
        crate::lyric_languages::import(&track,&path).unwrap();
        client.invalidate();
        assert!(client.request(Some(track)));
        let Lookup::Synced(l)=receive(&client) else {panic!("import not loaded")};
        assert_eq!(l.line_at(500),Some("Hello World"));
        assert!(l.has_words());
        assert!(http_get_path(Site::Lrclib, "/api/search?q=test".into(),&test_queue(),0).is_err());
        let q = test_queue();
        assert!(http_bounded(Site::MyMemory,"/get?q=fixture&langpair=en%7Cru".into(),&q,0,1).is_err());
        assert_eq!(HTTP_SEND_COUNT.load(Ordering::Relaxed),before);
        drop(client);
        set_local_only(prev);
        if let Some(old)=old{std::env::set_var("WAVEBAR_LYRICS_DIR",old)}else{std::env::remove_var("WAVEBAR_LYRICS_DIR")}
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn test_queue() -> Arc<Queue> {
        Arc::new(Queue { pending: Mutex::new(None), wake: Condvar::new(), generation: AtomicU64::new(0), stopped: AtomicBool::new(false), paused: AtomicBool::new(false), reload: AtomicBool::new(false), word_generation: AtomicU64::new(0) })
    }

    #[test]
    #[ignore = "Requires internet; verifies exact lookup plus language search and original fallback"]
    fn live_lrclib_language_search_falls_back_to_the_verified_recording() {
        let sample=Track {title:"I Want to Live".into(),artist:"Borislav Slavov".into(),
            album:"Baldur's Gate 3 (Original Game Soundtrack)".into(),duration_s:233,priority: 1, original_only: false, precise: true };
        let queue=test_queue();
        let (result,_)=fetch(&sample,&queue,0,None);
        let Lookup::Synced(lyrics)=result else {panic!("Verified track and language-search fallback were unavailable");};
        assert!(!lyrics.lines.is_empty());
        assert!(lyrics.variant.contains("Оригинал")||lyrics.variant.contains("EN"));
    }

    #[test]
    #[ignore = "Live LRCLIB Word Sync lookup on a popular track"]
    fn live_word_sync_lrclib() {
        let track = Track {title:"Blinding Lights".into(), artist:"The Weeknd".into(), album:"After Hours".into(),
            duration_s:200, priority:1, original_only: false, precise: true};
        let (result, _) = fetch(&track, &test_queue(), 0, None);
        let Lookup::Synced(l) = result else { panic!("no verified recording") };
        let timed = l.lines.iter().filter(|l| !l.words.is_empty()).count();
        println!("{}: {timed}/{} lines timed by word", l.variant, l.lines.len());
        assert!(l.variant.contains("Word Sync LRCLIB") && timed > 10);
    }

    // Four distinct lines, actual per-token start/end timestamps, no network.
    fn word_timing_check_fixture() -> (Track, Lyrics, String) {
        let sample = track("Corroboration fixture");
        let line = parse_catalog_lrc("[00:01]First glow\n[00:04]Second path\n[00:07]Third echo\n[00:10]Fourth night", &sample);
        let xml = concat!(
            "<tt xmlns='http://www.w3.org/ns/ttml'><body><div>",
            "<p begin='1s' end='3s'><span begin='1.1s' end='1.5s'>First</span> <span begin='2s' end='2.8s'>glow</span></p>",
            "<p begin='4s' end='6s'><span begin='4.1s' end='4.5s'>Second</span> <span begin='5s' end='5.8s'>path</span></p>",
            "<p begin='7s' end='9s'><span begin='7.1s' end='7.5s'>Third</span> <span begin='8s' end='8.8s'>echo</span></p>",
            "<p begin='10s' end='12s'><span begin='10.1s' end='10.5s'>Fourth</span> <span begin='11s' end='11.8s'>night</span></p>",
            "</div></body></tt>"
        );
        (sample, line, xml.into())
    }

    fn word_timing_check_reply(body: String, code: u32) -> HttpReply {
        HttpReply { code, body, retry_after: None }
    }

    #[test]
    fn word_timing_smoke_rechecks_an_already_verified_recording() {
        let (sample, original, xml) = word_timing_check_fixture();
        let body = format!(r#"{{"ttml":"{xml}","score":0.95}}"#);
        let verified = regional_candidate(BetterProvider::Ttml, &body, &sample, Some(&original)).expect("first precise lookup");
        assert_eq!(verified.coverage(), 1000);
        assert_eq!(word_lines_with_ends(&verified), 4);
        // Old smoke's second request returned None, because there was nothing
        // new to fill. Verify that exact baseline, without changing production.
        assert!(ttml::refine(&verified, &xml, sample.duration_s * 1000).is_none());
        let marks: Vec<_> = verified.lines.iter().map(|l| (l.words.clone(), l.word_ends.clone())).collect();
        let checked = verify_ttml_reply(&sample, &verified, word_timing_check_reply(body, 200)).unwrap();
        assert_eq!(word_lines_with_ends(&checked), 4);
        assert_eq!(checked.lines.iter().map(|l| (l.words.clone(), l.word_ends.clone())).collect::<Vec<_>>(), marks);
        assert_eq!(verified.lines.iter().map(|l| (l.words.clone(), l.word_ends.clone())).collect::<Vec<_>>(), marks);
    }

    #[test]
    fn word_timing_smoke_refines_line_only_and_rejects_bad_evidence() {
        use WordTimingCheckError::*;
        let (sample, original, xml) = word_timing_check_fixture();
        assert_eq!(word_lines_with_ends(&original), 0);
        let body = format!(r#"{{"ttml":"{xml}","score":0.95}}"#);
        let checked = verify_ttml_reply(&sample, &original, word_timing_check_reply(body.clone(), 200)).unwrap();
        assert_eq!(word_lines_with_ends(&checked), 4);
        assert_eq!(checked.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            original.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>());
        assert_eq!(checked.lines[0].words, vec![(1100, 0), (2000, 6)]);
        assert_eq!(checked.lines[0].word_ends, vec![1500, 2800]);
        assert_eq!(word_lines_with_ends(&original), 0);

        let other = parse_catalog_lrc("[00:21]First glow\n[00:24]Second path\n[00:27]Third echo\n[00:30]Fourth night", &sample);
        assert_eq!(verify_ttml_reply(&sample, &other, word_timing_check_reply(body.clone(), 200)).unwrap_err(),
            NoCorroboratedWordTiming);
        assert_eq!(verify_ttml_reply(&sample, &original, word_timing_check_reply(body.replace("0.95", "0.30"), 200)).unwrap_err(),
            InvalidScore);
        assert_eq!(verify_ttml_reply(&sample, &original, word_timing_check_reply("{}".into(), 429)).unwrap_err(), RateLimited);
        assert_eq!(verify_ttml_reply(&sample, &original, word_timing_check_reply("{}".into(), 503)).unwrap_err(), Http(503));
        assert_eq!(verify_ttml_reply(&sample, &original, word_timing_check_reply("{}".into(), 200)).unwrap_err(), MissingTtml);
        assert_eq!(verify_ttml_reply(&sample, &original, word_timing_check_reply("not JSON".into(), 200)).unwrap_err(), InvalidJson);
    }

    #[test]
    #[ignore = "Checks the two public lyric sources for the same recording"]
    fn live_word_timing_refines_a_verified_recording() {
        // Obtain the canonical LRCLIB lines without asking lower providers first.
        let sample = Track { title: "Blinding Lights".into(), artist: "The Weeknd".into(),
            album: "After Hours".into(), duration_s: 200, priority: 0, original_only: true, precise: false };
        let queue = test_queue();
        let (original, retry) = fetch_lrclib(&sample, &queue, 0, None);
        let Lookup::Synced(original) = original else {
            panic!("LRCLIB: no verified line lyrics ({}, retry={retry:?})", kind(&original));
        };
        println!("LRCLIB: {} verified text rows, {} already word-timed ({} with explicit word ends)",
            original.text_rows(), original.lines.iter().filter(|l| l.has_word_marks()).count(), word_lines_with_ends(&original));
        let precise = fetch_word_timing(&sample, original.as_ref(), &queue, 0).expect("independent TTML corroboration failed");
        println!("Better Lyrics TTML: {} independently corroborated rows with real word ends", word_lines_with_ends(&precise));
    }

    #[test]
    #[ignore = "Checks documented public regional providers using known songs"]
    fn live_regional_word_and_line_timing() {
        let queue = test_queue();
        let japan = Track { title: "アイドル".into(), artist: "YOASOBI".into(), album: "アイドル".into(),
            duration_s: 213, priority: 2, original_only: false, precise: true };
        let west = Track { title: "Blinding Lights".into(), artist: "The Weeknd".into(), album: "After Hours".into(),
            duration_s: 200, priority: 0, original_only: false, precise: true };
        let japanese = fetch_better(BetterProvider::Qq, &japan, None, &queue, 0).0.expect("Japanese QQ lyrics");
        assert!(japanese.lines.iter().filter(|line| !line.word_ends.is_empty()).count() > 5);
        std::thread::sleep(Duration::from_millis(350));
        let western = fetch_better(BetterProvider::Qq, &west, None, &queue, 0).0.expect("Western QQ lyrics");
        assert!(western.lines.iter().filter(|line| !line.word_ends.is_empty()).count() > 5);
        std::thread::sleep(Duration::from_millis(350));
        let japanese_line = fetch_better(BetterProvider::Kugou, &japan, None, &queue, 0).0.expect("Japanese KuGou lyrics");
        assert!(japanese_line.lines.len() > 5);
        println!("Japanese and Western word timing and Japanese line timing verified.");
    }

    #[test]
    fn word_retry_is_current_single_and_independent_of_the_display_mode() {
        // No worker: inspect submissions without touching a provider.
        let (_tx, rx) = channel();
        let mut client = Client { queue: test_queue(), rx, current: None, generation: 0 };
        let mut a = track("Retry example A");
        a.precise = true;
        assert!(client.request(Some(a.clone())));
        assert!(client.searching_words());
        assert!(!client.retry_words(&a));
        let old = client.generation;
        let mut b = track("Retry example B");
        b.precise = false;
        assert!(client.request(Some(b.clone())));
        assert!(!client.searching_words());
        assert!(!client.retry_words(&a));
        assert!(client.retry_words(&b));
        assert!(client.searching_words());
        assert!(!client.retry_words(&b));
        let queue = client.queue.clone();
        let pending = queue.pending.lock().unwrap();
        let job = pending.as_ref().unwrap();
        assert_eq!(job.track, b);
        assert!(job.retry_words && !job.track.precise);
        assert!(queue.word_generation.compare_exchange(old, 0, Ordering::AcqRel, Ordering::Acquire).is_err());
        assert_eq!(queue.word_generation.load(Ordering::Acquire), job.generation);
        drop(pending);
        assert!(client.request(None));
        assert!(!client.searching_words());
    }

    #[test]
    fn replies_from_previous_tracks_and_generations_are_discarded() {
        let (tx, rx) = channel();
        let current = track("Current");
        let client = Client { queue: test_queue(), rx, current: Some(current.clone()), generation: 3 };
        tx.send(Reply { track: track("Previous"), result: Lookup::NotFound, generation: 3 }).unwrap();
        tx.send(Reply { track: current.clone(), result: Lookup::NotFound, generation: 2 }).unwrap();
        assert!(client.poll().is_none());
        tx.send(Reply { track: current, result: Lookup::Instrumental, generation: 3 }).unwrap();
        assert!(matches!(client.poll().map(|r| r.result), Some(Lookup::Instrumental)));
    }

    #[test]
    fn fullscreen_pause_preserves_desired_track_and_requeues_on_resume() {
        let (_tx, rx) = channel();
        let queue = test_queue();
        let mut client = Client { queue: queue.clone(), rx, current: None, generation: 0 };
        assert!(client.request(Some(track("Current"))));
        client.set_paused(true);
        assert!(queue.paused.load(Ordering::Acquire));
        assert!(queue.pending.lock().unwrap().is_none());
        client.set_paused(false);
        let pending = queue.pending.lock().unwrap();
        assert_eq!(pending.as_ref().unwrap().track, track("Current"));
        assert_eq!(pending.as_ref().unwrap().generation, client.generation);
    }

    #[test]
    fn pending_http_wait_cancels_without_waiting_for_a_server_callback() {
        let (_tx, rx) = channel();
        let queue = test_queue();
        let worker_queue = queue.clone();
        let timer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            worker_queue.paused.store(true, Ordering::Release);
        });
        let start = Instant::now();
        assert!(wait_http(&rx, &queue, 0, start + Duration::from_secs(20)).is_err());
        assert!(start.elapsed() < Duration::from_millis(500));
        timer.join().unwrap();
    }

    #[test]
    fn json_match_requires_correct_recording_and_keeps_instrumental_distinct() {
        let record = r#"{"trackName":"Current","artistName":"Example Artist","duration":180,"instrumental":false,"syncedLyrics":"[00:01.00] Line"}"#;
        assert!(matches!(decode(record, &track("Current")), Lookup::Synced(_)));
        assert!(matches!(decode(record, &track("Different")), Lookup::NotFound));
        let instrumental = r#"{"trackName":"Current","artistName":"Example Artist","duration":180,"instrumental":true}"#;
        assert!(matches!(decode(instrumental, &track("Current")), Lookup::Instrumental));
        assert!(matches!(decode("invalid", &track("Current")), Lookup::Unavailable));
    }

    #[test]
    #[ignore = "Requires an internet connection; checks the documented LRCLIB public sample"]
    fn live_lrclib_async_request() {
        let sample = Track { title: "I Want to Live".to_owned(), artist: "Borislav Slavov".to_owned(), album: "Baldur's Gate 3 (Original Game Soundtrack)".to_owned(), duration_s: 233, priority: 0, original_only: false, precise: true };
        let queue = test_queue();
        let response = http_get(&sample, &queue, 0).expect("WinHTTP request failed");
        assert_eq!(response.code, 200);
        assert!(matches!(decode(&response.body, &sample), Lookup::Synced(_)));
    }

    #[test]
    fn chorus_markers_and_repeated_pairs_work_from_the_first_refrain() {
        let l = parse_lrc("[00:00]Ветер сменил маршрут\n[00:04]Только вперёд!\n[00:06]\n[00:07]Город поёт\n[00:11]Завтра придёт весна\n[00:20]ТОЛЬКО ВПЕРЁД\n[00:23]Город поёт.");
        for ms in [4100, 7100, 20000, 23500] { assert!(l.cue_at(ms).1.chorus); }
        for ms in [0, 6050, 13000] { assert!(!l.cue_at(ms).1.chorus); }
        let l = parse_lrc("[00:00][Припев: Хор]\n[00:01]Громче\n[Куплет 2]\n[00:05]Тише\n[00:08][Chorus] Again\n[00:11][Verse 3] Finish");
        assert_eq!(l.line_at(0), None);
        assert!(l.cue_at(1400).1.chorus);
        assert!(!l.cue_at(5000).1.chorus);
        assert_eq!(l.line_at(8000), Some("Again"));
        assert!(l.cue_at(8500).1.chorus);
        assert!(!l.cue_at(11000).1.chorus);
        let hook = parse_lrc("[00:01][00:21][00:41]Загораются звёзды");
        assert!(hook.lines.iter().all(|l| l.chorus));
    }

    #[test]
    fn estimated_words_follow_utf16_offsets_and_do_not_spill_into_gaps() {
        let l = parse_lrc("[00:01]🎵 Ты  и я\n[00:02.5]\n[00:03]Свет");
        let at = |ms| l.cue_for_player(ms, 4000, true).1;
        assert_eq!(at(999).word, None);
        assert_eq!(at(1000).word, Some((3, 5)));
        assert_eq!(at(1000).next, Some(1500));
        assert_eq!(at(1500).word, Some((7, 8)));
        assert_eq!(at(2200).word, Some((9, 10)));
        assert_eq!(at(2500).word, None);
        assert_eq!(at(3000).next, Some(4000));
        assert_eq!(at(4000).word, None);
        assert_eq!(l.cue_for_player(1250, 4000, false).1.word, None);
        let tagged = parse_lrc("[00:01]<00:01>Мы <00:01.20>здесь<00:01.75>\n[00:03]Дальше");
        assert_eq!(tagged.cue_for_player(1200, 4000, true).1.word, Some((3, 8)));
        assert_eq!(tagged.cue_for_player(1900, 4000, true).1.word, None);
    }

    #[test]
    fn enhanced_lrc_tracks_utf16_words_offsets_repeats_and_empty_gaps() {
        let lyrics = parse_lrc("[OFFSET: +100]\n[00:02][00:12]<00:02>🎵 <00:02.40>Привет <00:03>мир<00:03.8>\n[00:04]");
        assert_eq!(lyrics.cue_at(1790).1.next, Some(1900));
        assert_eq!(lyrics.line_at(1900), Some("🎵 Привет мир"));
        assert_eq!(lyrics.cue_at(2200).1.word, Some((0, 3)));
        assert_eq!(lyrics.cue_at(2300).1.word, Some((3, 10)));
        assert_eq!(lyrics.cue_at(2300).1.next, Some(2900));
        assert_eq!(lyrics.cue_at(3000).1.word, Some((10, 13)));
        assert_eq!(lyrics.cue_at(3800).1.word, None);
        assert_eq!(lyrics.line_at(3900), None);
        assert_eq!(lyrics.cue_at(12300).1.word, Some((3, 10)));
        assert_eq!(lyrics.cue_at(1900).1.word, Some((0, 3)));
    }

    #[test]
    fn overflow_scroll_follows_short_lines_and_seeking_in_both_directions() {
        let lyrics = parse_lrc("[00:01]a long subtitle\n[00:02]next");
        let cue = lyrics.cue_at(1000).1;
        assert_eq!(cue.scroll(1000, 90000), 0.0);
        assert_eq!(cue.scroll(1950, 90000), 1.0);
        assert_eq!(cue.scroll(1500, 90000), 0.5);
    }

    #[test]
    fn timed_lines_use_actual_position_and_clear_at_empty_markers() {
        let lyrics = parse_lrc("[ar:Example]\n[00:01.25] First\n[00:03.000]\n[00:05.5] Second");
        assert_eq!(lyrics.line_at(1249), None);
        assert_eq!(lyrics.line_at(1250), Some("First"));
        assert_eq!(lyrics.line_at(3000), None);
        assert_eq!(lyrics.line_at(5500), Some("Second"));
        assert_eq!(lyrics.line_at(2000), Some("First"));
    }

    #[test]
    fn repeated_timestamps_sort_and_apply_global_offset() {
        let lyrics = parse_lrc("[00:10.00][00:20.00] Refrain\n[00:04.000] Verse\n[offset:500]");
        assert_eq!(lyrics.lines.iter().map(|l| l.at_ms).collect::<Vec<_>>(), vec![3500, 9500, 19500]);
        assert_eq!(lyrics.line_at(9500), Some("Refrain"));
    }

    #[test]
    fn strict_word_sync_does_not_promote_a_real_line_wrapper_to_word_marks() {
        let data=parse_lrc("[00:00]<00:00>Unit phrase<00:02.30>\n[00:03]<00:03>Next <00:04>word<00:05>\n[00:06]");
        assert_eq!(data.cue_by_mode(1000,6000,0).1.word,Some((0,11)));
        assert!(!data.actual_words(1000));
        assert!(data.actual_words(4500));
    }
    #[test]
    fn idle_lyric_worker_shutdown_notification_cannot_overtake_wait() {
        let q=Arc::new(Queue::auxiliary());
        // Hold the predicate mutex after exactly the check that an idle worker uses.
        let pending=q.pending.lock().unwrap();
        assert!(pending.is_none() && !q.stopped.load(Ordering::Acquire));
        let other=q.clone();
        let (ready_tx,ready_rx)=std::sync::mpsc::sync_channel(0);
        let (done_tx,done_rx)=std::sync::mpsc::channel();
        let thread=std::thread::spawn(move||{
            ready_tx.send(()).unwrap();
            other.stop();
            done_tx.send(()).unwrap();
        });
        ready_rx.recv().unwrap();
        // Old shutdown would already have returned and lost the sole wakeup.
        assert!(done_rx.recv_timeout(Duration::from_millis(40)).is_err());
        let (_pending,timed)=q.wake.wait_timeout_while(pending,Duration::from_secs(2),
            |_|!q.stopped.load(Ordering::Acquire)).unwrap();
        assert!(!timed.timed_out() && q.stopped.load(Ordering::Acquire));
        thread.join().unwrap();
    }
    #[test]
    fn malformed_timestamps_are_ignored_without_panics() {
        let lyrics = parse_lrc("[99:99.99] no\n[-1:03] no\n[00:01.x] no\n[00:02.1] Да 🎵\n[broken");
        assert_eq!(lyrics.lines.len(), 1);
        assert_eq!(lyrics.line_at(2100), Some("Да 🎵"));
        assert_eq!(encode("A & Я"), "A%20%26%20%D0%AF");
    }
}
