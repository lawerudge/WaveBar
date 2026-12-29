//! Targeted shuffle controls. Read actual state; never activate a window, send keys,
//! or interpret "request accepted" as "shuffle enabled".
use super::*;
use std::sync::Mutex;
use windows::Win32::System::{Com::*, Variant::VARIANT};
use windows::Win32::UI::Accessibility::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode { Off, On, OnWithSmart, Smart }
impl Mode {
    fn active(self) -> bool { self != Self::Off }
}

// The accessible label is often an ACTION rather than a description of current state.
// Spotify's "Enable Smart Shuffle" is the middle of Off -> On -> Smart -> Off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Label { Generic, State(Mode) }

fn label(name: &str) -> Option<Label> {
    use Label::{Generic, State};
    use Mode::{Off, On, OnWithSmart, Smart};
    let name = name.trim().to_lowercase();
    let parse = |s: &str| Some(match s.trim() {
        "shuffle" | "shuffle play" | "перемешать" | "перемешивание" | "в случайном порядке" => Generic,
        "enable shuffle" | "turn on shuffle" | "shuffle off" | "shuffle: off" |
        "включить перемешивание" | "включить случайный порядок" => State(Off),
        "disable shuffle" | "turn off shuffle" | "shuffle on" | "shuffle: on" |
        "отключить перемешивание" | "выключить перемешивание" |
        "отключить случайный порядок" | "выключить случайный порядок" => State(On),
        "enable smart shuffle" | "turn on smart shuffle" |
        "включить умное перемешивание" => State(OnWithSmart),
        "disable smart shuffle" | "turn off smart shuffle" | "shuffle: smart" |
        "отключить умное перемешивание" | "выключить умное перемешивание" => State(Smart),
        _ => return None,
    });
    parse(&name).or_else(|| name.rsplit_once(": ").and_then(|(_, s)| parse(s)))
}

fn mode(label: Label, pressed: Option<bool>) -> Option<Mode> {
    match label {
        // An explicitly contradictory observation is not permission to guess.
        Label::State(v) if pressed.is_none_or(|p| p == v.active()) => Some(v),
        Label::Generic => pressed.map(|v| if v { Mode::On } else { Mode::Off }),
        _ => None,
    }
}

// Only the specifically supported Spotify transport advertises a third click
// position. Unrelated players retain their existing two-state behavior.
fn source_mode(observed: Mode, spotify: bool) -> Mode {
    if matches!(observed, Mode::OnWithSmart | Mode::Smart) && !spotify { Mode::On } else { observed }
}

fn same(s: &Session, track: &ShuffleTrack) -> bool {
    if track.title.is_empty() || !s.SourceAppUserModelId().is_ok_and(|v| v.to_string() == track.source) {
        return false;
    }
    let Some(p) = s.TryGetMediaPropertiesAsync().ok().and_then(bounded) else { return false; };
    let title = p.Title().map(|t| display_metadata(&t)).unwrap_or_default();
    let artist = p.Artist().map(|t| display_metadata(&t)).unwrap_or_default();
    let album = p.AlbumTitle().map(|t| display_metadata(&t)).unwrap_or_default();
    track.title == title && track.artist == artist && track.album == album
}

struct Ui { automation: IUIAutomation, root: IUIAutomationElement, hwnd: windows::Win32::Foundation::HWND, spotify: bool, yandex: bool }
fn eligible_ui(source: &str) -> bool {
    matches!(crate::dynamics::player_key(source).as_str(), "spotify" | "yandexmusic" | "applemusic" | "itunes")
}
// No generic active flag or 'radio'/autoplay label implies a third state.
fn smart_capable_source(source: &str) -> bool {
    crate::dynamics::player_key(source) == "spotify"
}

fn only_matching_session<T: PartialEq>(s: &T, sessions: impl IntoIterator<Item = T>,
    exact_source: impl FnMut(&T) -> bool) -> bool
{
    let mut candidates = sessions.into_iter().filter(exact_source);
    candidates.next().as_ref() == Some(s) && candidates.next().is_none()
}
fn only_session(manager: &Manager, s: &Session, track: &ShuffleTrack) -> Option<()> {
    // COM session identity is stable within its owning manager, not across
    // independent RequestAsync managers. Re-query the very same manager at the
    // point of action, while still rejecting replacements and ambiguity.
    let sessions = manager.GetSessions().ok()?;
    only_matching_session(s, sessions, |v| v.SourceAppUserModelId()
        .is_ok_and(|id| id.to_string() == track.source)).then_some(())
}
impl Ui {
    unsafe fn open(manager: &Manager, s: &Session, track: &ShuffleTrack) -> Option<Self> {
        let key = crate::dynamics::player_key(&track.source);
        if !eligible_ui(&track.source) { return None; }
        // A window-wide transport is unsafe if the same app published more than one session.
        // GSMTC's explicit setter remains available for an individual session in that case.
        only_session(manager, s, track)?;
        let hwnd = crate::player_window::find_unique(&track.source)?;
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let root = automation.ElementFromHandle(hwnd).ok()?;
        Some(Self { automation, root, hwnd, spotify: key == "spotify", yandex: key == "yandexmusic" })
    }

    /// Reacquire the button on each observation: Spotify can replace its element when its label changes.
    unsafe fn button(&self) -> Option<(IUIAutomationElement, Mode)> {
        let button = find_button(&self.automation, &self.root, self.spotify, self.yandex)?;
        let name = button.CurrentName().ok()?.to_string();
        let pressed = button.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            .ok().and_then(|p| p.CurrentToggleState().ok()).and_then(|value| {
                if value == ToggleState_On { Some(true) } else if value == ToggleState_Off { Some(false) } else { None }
            });
        let observed = mode(transport_label(&name, self.yandex)?, pressed)?;
        Some((button, source_mode(observed, self.spotify)))
    }
}

// Only the desktop player may contribute its localized transport names.
fn transport_anchor(name: &str, yandex: bool) -> bool {
    matches!(name.trim(), "next" | "next track" | "skip forward" | "следующий" | "следующий трек" |
            "далее" | "вперёд" | "вперед" | "предыдущий трек" | "previous track" | "previous")
        || yandex && matches!(name.trim(),
            "следующая песня" | "предыдущая песня" | "next song" | "previous song" |
            "keyingi tarona" | "avvalgi tarona" | "келесі ән" | "алдыңғы ән")
}
fn transport_label(name: &str, yandex: bool) -> Option<Label> {
    label(name).or_else(|| (yandex && matches!(name.trim().to_lowercase().as_str(),
        "tasodifiy tartibda" | "кездейсоқ тәртіпте")).then_some(Label::Generic))
}

unsafe fn find_button(uia: &IUIAutomation, root: &IUIAutomationElement, spotify: bool, yandex: bool) -> Option<IUIAutomationElement> {
    let mut scope = None;
    if spotify {
        for name in ["Панель «Сейчас играет»", "Now playing bar", "Now Playing Bar"] {
            let filter = uia.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(name)).ok()?;
            if let Ok(bars) = root.FindAll(TreeScope_Descendants, &filter) {
                match bars.Length().ok()? {
                    0 => {},
                    1 => { scope = Some(bars.GetElement(0).ok()?); break; },
                    _ => return None,
                }
            }
        }
    }
    let condition = uia.CreatePropertyCondition(UIA_ControlTypePropertyId,
        &VARIANT::from(UIA_ButtonControlTypeId.0)).ok()?;
    let buttons = scope.as_ref().unwrap_or(root).FindAll(TreeScope_Descendants, &condition).ok()?;
    let count = buttons.Length().ok()?;
    // A truncated enumeration could hide a second candidate; do not act.
    if count > 600 { return None; }
    let mut candidates = Vec::new();
    let mut transports = Vec::new();
    for i in 0..count {
        let Ok(b) = buttons.GetElement(i) else { continue; };
        let name = b.CurrentName().unwrap_or_default().to_string().to_lowercase();
        let xy = b.CurrentBoundingRectangle().ok().filter(|r| r.right > r.left && r.bottom > r.top)
            .map(|r| ((r.left as i64 + r.right as i64) / 2, (r.top as i64 + r.bottom as i64) / 2));
        if transport_anchor(&name, yandex) {
            if let Some(xy) = xy { transports.push(xy); }
        }
        if transport_label(&name, yandex).is_some() && b.CurrentIsEnabled().is_ok_and(|v| v.as_bool()) {
            candidates.push((xy, b));
        }
    }
    if scope.is_none() {
        candidates.retain(|(pos, _)| pos.is_some_and(|(x, y)| transports.iter()
            .any(|&(tx, ty)| (ty - y).abs() <= 45 && (tx - x).abs() <= 680)));
    }
    if candidates.len() != 1 { return None; }
    Some(candidates.pop()?.1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Write { Sent, Unsupported, Stale }

// For Spotify, an already-created async operation is one provider request,
// even when its completion returns false. Never follow it with a relative
// press; only observe. Other players retain the existing false fallback.
fn native_write_result(spotify: bool, result: Option<bool>) -> Write {
    if !spotify && result == Some(false) { Write::Unsupported } else { Write::Sent }
}

trait Backend {
    /// Check the session and track before acting or reporting a result.
    fn valid(&mut self) -> bool;
    fn valid_smart(&mut self) -> bool { self.valid() }
    fn ui(&mut self) -> Option<Mode>;
    fn press(&mut self, expected: Mode) -> Write;
    fn native(&mut self) -> Option<bool>;
    fn set_native(&mut self, expected: bool, want: bool, ui_guard: Option<Mode>) -> Write;
    fn reconsider_ui(&mut self) -> Option<Mode> { self.ui() }
    fn wait(&mut self,sample:usize);
}

const SAMPLES: usize = 12;
// A quick first acknowledgement costs no idle polling. Preserve the previous overall
// observation window for slower players, without sending a second ambiguous write.
const CONFIRM_DELAYS_MS:[u64;SAMPLES-1]=[16,24,40,60,80,95,110,120,125,130,135];

/// A write may return an uncertain result. Once issued, observe it; never make
/// a second relative press. One confirmed On -> Smart step is success only
/// for the uniquely guarded supported transport, even with a generic label.
// None means no supported UI action was issued, so the existing absolute
// two-state setter may be tried. Some(false) is terminal: stale or sent but
// unconfirmed. A native bool must never be used to retry a possibly sent click.
fn advance_smart(b: &mut impl Backend) -> Option<bool> {
    match b.press(Mode::OnWithSmart) {
        Write::Unsupported => return None,
        Write::Stale => return Some(false),
        Write::Sent => {}
    }
    for i in 0..SAMPLES {
        if b.ui() == Some(Mode::Smart) { return Some(b.valid_smart()); }
        if i+1<SAMPLES { b.wait(i); }
    }
    Some(false)
}

fn change(b: &mut impl Backend) -> bool {
    if !b.valid() { return false; }
    let first_ui = b.ui();
    let tried_smart = first_ui == Some(Mode::OnWithSmart);
    if tried_smart {
        if let Some(result) = advance_smart(b) { return result; }
        // The label alone is not actionable capability; Invoke/Toggle was
        // unavailable. Continue with the same guarded binary OFF fallback.
    }
    let Some(initial) = first_ui.map(Mode::active).or_else(|| b.native()) else { return false; };
    let want = !initial;
    let mut used_ui = false;
    let mut ui_start = first_ui;
    if let Some(first) = first_ui.filter(|_| !tried_smart) {
        match b.press(first) {
            Write::Sent => used_ui = true,
            Write::Stale => return false,
            Write::Unsupported => {}
        }
    }
    if !used_ui {
        // Only fall back when no relative UI action was issued. An absolute
        // GSMTC setter may also use a fresh, physical UI reading to guard an
        // absolute write when its own reported flag is stale.
        if first_ui.is_none() && b.native() != Some(initial) { return false; }
        match b.set_native(initial, want, first_ui) {
            Write::Sent => {}
            Write::Stale => return false,
            Write::Unsupported => {
                // A definite native rejection (not a timeout) may precede the
                // transport becoming accessible. Spotify may reach this branch
                // only if no async request was created. Check nothing changed.
                let Some(state) = b.reconsider_ui().filter(|m| m.active() == initial) else { return false; };
                if state == Mode::OnWithSmart {
                    // Both routes definitively unsupported is a failure, not a
                    // reason to retry the same unexecutable control. A fresh
                    // Smart capability after a native-only rejection is allowed.
                    return !tried_smart && advance_smart(b).unwrap_or(false);
                }
                if b.press(state) != Write::Sent { return false; }
                used_ui = true;
                ui_start = Some(state);
            }
        }
    }
    for i in 0..SAMPLES {
        let ui = if used_ui || first_ui.is_some() { b.ui() } else { None };
        let actual = if used_ui || first_ui.is_some() { ui.map(Mode::active) } else { b.native() };
        if actual == Some(want) { return b.valid(); }
        // A generic ordinary label can actually advance to Smart. Acknowledge
        // that one guarded step; never skip it with another provider action.
        if used_ui && ui_start == Some(Mode::On) && ui == Some(Mode::Smart) {
            return b.valid_smart();
        }
        if i+1<SAMPLES { b.wait(i); }
    }
    false
}

// The reader and action workers share only verified, time-bounded observations for one
// selected track. A revision makes late action/probe results harmless after any change.
const PROBE_EVERY: Duration = Duration::from_secs(2);
const UI_TTL: Duration = Duration::from_secs(5);
#[derive(Default)]
struct State {
    key: Option<ShuffleTrack>,
    selected_at: Option<Instant>,
    rev: u64,
    busy: bool,
    completed: Option<Instant>,
    clicked: Option<Instant>,
    last_native:Option<bool>,
    native_changed_at: Option<Instant>,
    follow_ui: bool,
    native_conflict: bool,
    // Keep active and Smart as one observation of the same transport button.
    evidence: Option<(Mode, Instant)>,
    probe_at: Option<Instant>,
    probing: bool,
}
impl State {
    fn select(&mut self, key: Option<ShuffleTrack>) {
        if self.key != key {
            // Carry the choice of evidence source to the next song in the same session,
            // never the old song's value, pending action, or timestamp.
            let follow_ui = self.follow_ui && self.key.as_ref().zip(key.as_ref())
                .is_some_and(|(a,b)| a.session == b.session && a.source == b.source);
            *self = Self { key, selected_at: Some(Instant::now()), follow_ui,
                native_conflict: follow_ui && self.native_conflict,
                rev: self.rev.wrapping_add(1), ..Self::default() };
        }
    }
    fn begin(&mut self, track: &ShuffleTrack, clicked: Instant, now: Instant) -> Option<u64> {
        if self.key.as_ref() != Some(track) || self.busy || track.session == 0 || track.title.is_empty()
            || self.selected_at.is_some_and(|selected| clicked < selected)
            || self.completed.is_some_and(|finish| clicked <= finish)
            || self.clicked.is_some_and(|start|clicked.saturating_duration_since(start)<Duration::from_millis(180))
            || now.saturating_duration_since(clicked) > Duration::from_secs(2) { return None; }
        self.rev = self.rev.wrapping_add(1);
        self.clicked=Some(clicked);
        self.busy = true;
        // Hold the last verified mode until a newer observation or its TTL.
        // Starting a request does not turn Smart into ordinary shuffle.
        self.probing = false;
        Some(self.rev)
    }
    fn shown(&self, native: Option<bool>, now: Instant) -> Option<bool> {
        if !self.follow_ui { return native; }
        // An expired accessibility read is UNKNOWN, not a forever-on optimistic badge.
        self.evidence.filter(|(_, t)| now.saturating_duration_since(*t) <= UI_TTL).map(|(m, _)| m.active())
    }
    fn probe_due(&self, now: Instant) -> bool {
        // Spotify may change ordinary -> Smart externally without a native bool change.
        if self.follow_ui || self.key.as_ref().is_some_and(|k| smart_capable_source(&k.source)) {
            self.probe_at.is_none_or(|t| now.saturating_duration_since(t) >= PROBE_EVERY)
        } else { self.probe_at.is_none() }
    }
    fn smart_shown(&self, active: Option<bool>, now: Instant) -> bool {
        self.follow_ui && active == Some(true)
            && self.key.as_ref().is_some_and(|k| k.session != 0 && !k.title.is_empty() && smart_capable_source(&k.source))
            && self.evidence.is_some_and(|(m,t)| m == Mode::Smart && now.saturating_duration_since(t) <= UI_TTL)
    }
    fn observe_native(&mut self, native: Option<bool>, now: Instant) {
        let Some(key) = self.key.as_ref() else { return; };
        let spotify = smart_capable_source(&key.source);
        if eligible_ui(&key.source) &&
            (if spotify { self.last_native != native } else { self.last_native.zip(native).is_some_and(|(a,b)|a!=b) }) {
            self.probe_at=None;
            if spotify { self.native_changed_at=Some(now); }
        }
        self.last_native=native;
    }
    fn fresh_ui(&self, sampled_at: Instant) -> bool {
        self.evidence.is_none_or(|(_,at)| sampled_at >= at)
            && (!self.key.as_ref().is_some_and(|k| smart_capable_source(&k.source))
                || self.native_changed_at.is_none_or(|at| sampled_at >= at))
    }
    fn note_ui(&mut self, observation: Option<(Mode, Instant)>) {
        if let Some(sample) = observation.filter(|(_,at)| self.fresh_ui(*at)) {
            self.evidence = Some(sample);
            self.follow_ui = true;
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Controller(Arc<Mutex<State>>, Weak<Sender<Cmd>>,Arc<AtomicBool>,Arc<AtomicBool>);
impl Controller {
    pub(super) fn new(tx:Weak<Sender<Cmd>>, pending:Arc<AtomicBool>)->Self{Self(Default::default(),tx,pending,Default::default())}
    fn refresh(&self){wake(&self.1,&self.2);}
    pub(super) fn clear(&self) { self.0.lock().unwrap().select(None); }

    pub(super) fn observe(&self, manager: &Manager, s: &Session, snap: &mut Snapshot) {
        let now = Instant::now();
        let native = snap.shuffle;
        let task = {
            let mut state = self.0.lock().unwrap();
            if !state.key.as_ref().is_some_and(|k| k.matches(snap)) {
                state.select(Some(ShuffleTrack::from_snapshot(snap)));
                if !eligible_ui(&snap.source) { state.probe_at = Some(now); }
            }
            // A native transition requests a fresh UIA observation. An older
            // Smart/ordinary sample must not reappear after this transition.
            state.observe_native(native, now);
            if state.evidence.is_some_and(|(m, t)| now.saturating_duration_since(t) <= UI_TTL &&
                state.fresh_ui(t) && native.is_some_and(|v| v != m.active())) { state.native_conflict = true; }
            snap.shuffle = state.shown(snap.shuffle, now);
            snap.shuffle_smart = state.smart_shown(snap.shuffle, now);
            let due = state.probe_due(now);
            // Keep at most one passive accessibility enumeration in flight across rapid
            // track changes. The active click route is independent of this read-only job.
            if due && !state.busy && !state.probing && state.key.is_some() && !self.3.swap(true,Ordering::AcqRel) {
                state.probing = true;
                state.probe_at = Some(now);
                state.key.clone().map(|key| (key, state.rev))
            } else { None }
        };
        if let Some((track, rev)) = task {
            let manager = manager.clone();
            let s = s.clone();
            let controller = self.clone();
            std::thread::spawn(move || {
                let sample = in_apartment(|| {
                    // Release both WinRT references before uninitializing this apartment.
                    let manager = manager;
                    let s = s;
                    let mut b = Player::new(&manager, &s, &track, &controller, rev);
                    if !b.valid() { return None; }
                    b.ui()?;
                    b.verified_ui()
                }).flatten();
                let mut state = controller.0.lock().unwrap();
                if state.rev == rev {
                    state.probing = false;
                    // Spotify's three states cannot be reconstructed from a
                    // native bool. Prefer the whole verified UI observation
                    // even when its active flag happens to match GSMTC.
                    if smart_capable_source(&track.source) || state.follow_ui
                        || sample.is_some_and(|(m, _)| Some(m.active()) != native) {
                        state.note_ui(sample);
                    }
                }
                controller.3.store(false,Ordering::Release);
                drop(state);controller.refresh();
            });
        }
    }

    pub(super) fn dispatch(&self, manager: &Manager, s: Session, track: ShuffleTrack, clicked: Instant) {
        let Some(rev) = self.0.lock().unwrap().begin(&track, clicked, Instant::now()) else { return; };
        let manager = manager.clone();
        let controller = self.clone();
        std::thread::spawn(move || {
            let (ok, sample) = in_apartment(|| {
                let manager = manager;
                let s = s;
                let mut b = Player::new(&manager, &s, &track, &controller, rev);
                let ok = change(&mut b);
                let sample = b.verified_ui();
                (ok, sample)
            }).unwrap_or((false, None));
            let mut state = controller.0.lock().unwrap();
            if state.rev == rev {
                state.note_ui(sample);
                state.busy = false;
                state.completed = Some(Instant::now());
                // After any click, ask the passive reader for fresh third-mode evidence.
                state.probe_at = if smart_capable_source(&track.source) { None } else { state.completed };
                crate::ACTION_RESULT.store(if ok { 1 } else { 2 }, Ordering::Release);
                drop(state);controller.refresh();
            }
        });
    }
}
fn in_apartment<T>(work: impl FnOnce() -> T) -> Option<T> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).ok()?; }
    struct Apartment;
    impl Drop for Apartment { fn drop(&mut self) { unsafe { RoUninitialize(); } } }
    let _apartment = Apartment;
    Some(work())
}

struct Player<'a> {
    manager: &'a Manager, s: &'a Session, track: &'a ShuffleTrack, controller: &'a Controller, rev: u64,
    access: Option<Ui>, tried_access: bool, last_ui: Option<(Mode, Instant)>,
}
impl<'a> Player<'a> {
    fn new(manager: &'a Manager, s: &'a Session, track: &'a ShuffleTrack, controller: &'a Controller, rev: u64) -> Self {
        Self { manager, s, track, controller, rev, access: None, tried_access: false, last_ui: None }
    }
    fn current(&self) -> bool {
        let state = self.controller.0.lock().unwrap();
        state.rev == self.rev && state.key.as_ref() == Some(self.track)
    }
    // Use the same unique-session and unique-window checks as the action path.
    // `mode` came from the single guarded transport button, never from GSMTC.
    fn smart_scope_is_current(&self) -> bool {
        smart_capable_source(&self.track.source) && self.current()
            && only_session(self.manager, self.s, self.track).is_some()
            && self.access.as_ref().filter(|u| u.spotify).map(|u| u.hwnd)
                .zip(crate::player_window::find_unique(&self.track.source)).is_some_and(|(a,b)| a == b)
            && self.current()
    }
    fn verified_ui(&mut self) -> Option<(Mode, Instant)> {
        let sample = self.last_ui?;
        if !self.valid() || (sample.0 == Mode::Smart && !self.smart_scope_is_current()) { return None; }
        Some(sample)
    }
    fn raw(&self) -> Option<bool> {
        let info = self.s.GetPlaybackInfo().ok()?;
        if !info.Controls().and_then(|c| c.IsShuffleEnabled()).unwrap_or(false) { return None; }
        info.IsShuffleActive().and_then(|v| v.Value()).ok()
    }
    fn button(&mut self) -> Option<(IUIAutomationElement, Mode)> {
        if !self.current() { return None; }
        if !self.tried_access {
            self.access = unsafe { Ui::open(self.manager, self.s, self.track) };
            self.tried_access = true;
        }
        unsafe { self.access.as_ref()?.button() }
    }
}
impl Backend for Player<'_> {
    fn valid(&mut self) -> bool { self.current() && same(self.s, self.track) && self.current() }
    fn valid_smart(&mut self) -> bool { self.valid() && self.smart_scope_is_current() }
    fn ui(&mut self) -> Option<Mode> {
        // A provider read spans multiple COM calls. Time stamp before them
        // so an intervening native transition can invalidate the result.
        let sampled_at=Instant::now();
        let (_, m) = self.button()?;
        self.last_ui = Some((m, sampled_at));
        Some(m)
    }
    fn reconsider_ui(&mut self) -> Option<Mode> {
        if self.access.is_none() { self.tried_access = false; }
        self.ui()
    }
    fn press(&mut self, expected: Mode) -> Write {
        if !self.valid() || only_session(self.manager, self.s, self.track).is_none() ||
            self.access.as_ref().map(|u| u.hwnd) != crate::player_window::find_unique(&self.track.source) {
            return Write::Stale;
        }
        let Some((button, m)) = self.button() else { return Write::Stale; };
        if m != expected || !self.current() { return Write::Stale; }
        unsafe {
            if let Ok(invoke) = button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                // Even a COM error after invocation is ambiguous. Observe only.
                let _ = invoke.Invoke();
                Write::Sent
            } else if let Ok(toggle) = button.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                let _ = toggle.Toggle();
                Write::Sent
            } else { Write::Unsupported }
        }
    }
    fn native(&mut self) -> Option<bool> {
        if !self.current() || self.controller.0.lock().unwrap().native_conflict { return None; }
        self.raw()
    }
    fn set_native(&mut self, expected: bool, want: bool, ui_guard: Option<Mode>) -> Write {
        if let Some(ui) = ui_guard {
            if self.ui() != Some(ui) { return Write::Stale; }
            if !self.s.GetPlaybackInfo().and_then(|i| i.Controls())
                .and_then(|c| c.IsShuffleEnabled()).unwrap_or(false) { return Write::Unsupported; }
        } else if self.native() != Some(expected) { return Write::Stale; }
        if !self.valid() { return Write::Stale; }
        let result = match self.s.TryChangeShuffleActiveAsync(want) {
            Ok(op) => bounded(op),
            // E_NOTIMPL, E_NOINTERFACE, HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED).
            Err(e) if matches!(e.code().0 as u32, 0x80004001 | 0x80004002 | 0x80070032) => return Write::Unsupported,
            Err(_) => None,
        };
        // Once issued, a Spotify request cannot safely be followed by a
        // relative click. A timeout/error may already have applied as well.
        native_write_result(smart_capable_source(&self.track.source), result)
    }
    fn wait(&mut self,step:usize) { if self.current() { std::thread::sleep(Duration::from_millis(CONFIRM_DELAYS_MS[step])); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::Mode::{Off, On, OnWithSmart, Smart};

    #[derive(Default)]
    struct Sim {
        ui: Option<Mode>, native: Option<bool>, triple: bool, explicit_smart: bool, stuck: bool,
        invalid: bool, replace_on_write: bool, presses: Vec<Mode>, sets: Vec<bool>,
        pending: Option<(usize, Mode)>, delay: usize, reject: bool, ui_after_reject: Option<Mode>,
        no_ui_action: bool, stale_ui_press: bool, deny_smart_guard: bool, spotify: bool,
    }
    impl Backend for Sim {
        fn valid(&mut self) -> bool { !self.invalid }
        fn valid_smart(&mut self) -> bool { self.valid() && self.triple && !self.deny_smart_guard }
        fn ui(&mut self) -> Option<Mode> { self.ui }
        fn native(&mut self) -> Option<bool> { self.native }
        fn press(&mut self, expected: Mode) -> Write {
            if self.invalid || self.stale_ui_press || self.ui != Some(expected) { return Write::Stale; }
            if self.no_ui_action { return Write::Unsupported; }
            self.presses.push(expected);
            self.invalid = self.replace_on_write;
            let next = match expected { Off if self.triple && self.explicit_smart => OnWithSmart, Off => On, On | OnWithSmart if self.triple => Smart, _ => Off };
            if !self.stuck {
                if self.delay == 0 { self.ui = Some(next); } else { self.pending = Some((self.delay, next)); }
            }
            Write::Sent
        }
        fn set_native(&mut self, expected: bool, want: bool, ui_guard: Option<Mode>) -> Write {
            if self.invalid || ui_guard.map_or(self.native != Some(expected), |m| self.ui != Some(m)) { return Write::Stale; }
            self.sets.push(want);
            if self.reject {
                self.ui = self.ui_after_reject;
                return native_write_result(self.spotify, Some(false));
            }
            self.invalid = self.replace_on_write;
            if !self.stuck {
                self.native = Some(want);
                if self.ui.is_some() { self.ui = Some(if want { On } else { Off }); }
            }
            Write::Sent
        }
        fn wait(&mut self,_step:usize) {
            if let Some((ticks, next)) = self.pending.take() {
                if ticks == 1 { self.ui = Some(next); } else { self.pending = Some((ticks - 1, next)); }
            }
        }
    }

    // Accessibility strings from the official Windows desktop app, 5.133.2.
    const YANDEX_TOOLBAR: [(&str, &str, &str); 4] = [
        ("В случайном порядке", "Следующая песня", "Предыдущая песня"),
        ("Shuffle", "Next song", "Previous song"),
        ("Tasodifiy tartibda", "Keyingi tarona", "Avvalgi tarona"),
        ("Кездейсоқ тәртіпте", "Келесі ән", "Алдыңғы ән"),
    ];
    #[test]
    fn yandex_toolbar_locales_confirm_off_on_off_and_preserve_scope() {
        for (toggle, next, prev) in YANDEX_TOOLBAR {
            for anchor in [next, prev] {
                assert!(transport_anchor(&anchor.to_lowercase(),true), "unrecognized Yandex transport: {anchor}");
                assert!(!transport_anchor(&anchor.to_lowercase(),false), "unrelated transport broadened");
            }
            let l=transport_label(toggle,true).expect("desktop shuffle label");
            assert_eq!(l,Label::Generic);
            assert_eq!(mode(l,None),None);
            let mut b=Sim{ui:mode(l,Some(false)), ..Default::default()};
            assert!(change(&mut b)); assert_eq!(b.ui,mode(l,Some(true)));
            assert!(change(&mut b)); assert_eq!(b.ui,Some(Off));
            assert_eq!(b.presses,[Off,On]); assert!(b.sets.is_empty());
        }
    }
    #[test]
    fn yandex_toolbar_rejects_nontransport_and_does_not_leak_localized_names() {
        for (n,next,_) in YANDEX_TOOLBAR {
            assert!(!transport_anchor(&format!("search {next}").to_lowercase(),true));
            assert_eq!(transport_label(&format!("{n} this playlist"),true),None);
        }
        for n in ["Tasodifiy tartibda","Кездейсоқ тәртіпте"] {assert_eq!(transport_label(n,false),None);}
    }

    #[test]
    #[ignore="Needs the private Windows desktop and the local synthetic toolbar fixture"]
    fn yandex_native_automation_reads_the_one_enabled_nearby_toggle() {
        use std::{io::{BufRead,BufReader}, process::{Command, Stdio}};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
        let fixture=std::env::var("WAVEBAR_YANDEX_FIXTURE").expect("private native toolbar fixture");
        struct Child(std::process::Child);
        impl Drop for Child { fn drop(&mut self) { let _=self.0.kill();let _=self.0.wait(); } }
        for (locale,(shuffle,next,prev)) in YANDEX_TOOLBAR.iter().enumerate() {
            for scenario in if locale==0 { &["one","ambiguous","disabled","far"][..] } else { &["one"][..] } {
                let mut child=Child(Command::new(&fixture).arg(format!("{shuffle}|{next}|{prev}")).arg(*scenario)
                    .stdout(Stdio::piped()).spawn().expect("launch private fixture"));
                let mut line=String::new();
                BufReader::new(child.0.stdout.take().unwrap()).read_line(&mut line).unwrap();
                let hwnd=HWND(line.trim().parse::<usize>().unwrap() as *mut std::ffi::c_void);
                let mut pid=0; unsafe {GetWindowThreadProcessId(hwnd,Some(&mut pid));}
                assert_eq!(pid,child.0.id(),"fixture window must belong to our child");
                in_apartment(|| unsafe {
                    let automation:IUIAutomation=CoCreateInstance(&CUIAutomation,None,CLSCTX_INPROC_SERVER).unwrap();
                    let root=automation.ElementFromHandle(hwnd).unwrap();
                    assert_eq!(root.CurrentName().unwrap().to_string(),"WaveBar private synthetic transport QA");
                    let ui=Ui{automation,root,hwnd,spotify:false,yandex:true};
                    if *scenario!="one" { assert!(ui.button().is_none(),"unexpected match: {scenario}");return; }
                    assert!(find_button(&ui.automation,&ui.root,false,false).is_none());
                    for (before,after) in [(Off,On),(On,Off)] {
                        let (button,state)=ui.button().expect("unique nearby Yandex toggle"); assert_eq!(state,before);
                        if let Ok(invoke)=button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                            invoke.Invoke().unwrap();
                        } else {
                            button.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId).unwrap().Toggle().unwrap();
                        }
                        let until=Instant::now()+Duration::from_secs(2);
                        loop { if ui.button().is_some_and(|(_,v)|v==after){break;}
                            assert!(Instant::now()<until,"missing confirmed state change");std::thread::sleep(Duration::from_millis(15)); }
                    }
                }).unwrap();
            }
        }
    }

    #[test]
    fn only_specific_player_actions() {
        assert_eq!(label("Player: Enable shuffle"), Some(Label::State(Off)));
        assert_eq!(label("Enable Smart Shuffle"), Some(Label::State(OnWithSmart)));
        assert_eq!(label("Отключить умное перемешивание"), Some(Label::State(Smart)));
        assert_eq!(label("Shuffle: Off"), Some(Label::State(Off)));
        assert_eq!(label("Play"), None);
        assert_eq!(label("Shuffle this playlist"), None);
        assert_eq!(mode(Label::Generic, None), None);
        assert_eq!(mode(Label::Generic, Some(false)), Some(Off));
        assert_eq!(mode(Label::State(Off), Some(true)), None);
    }

    #[test]
    fn native_and_two_state_accessibility_both_toggle_off_on_off() {
        let mut native = Sim { native: Some(false), ..Sim::default() };
        assert!(change(&mut native) && native.native == Some(true));
        assert!(change(&mut native) && native.native == Some(false));
        assert_eq!(native.sets, [true, false]);
        assert!(native.presses.is_empty());

        let mut ui = Sim { ui: Some(Off), ..Sim::default() };
        assert!(change(&mut ui) && ui.ui == Some(On));
        assert!(change(&mut ui) && ui.ui == Some(Off));
        assert_eq!(ui.presses, [Off, On]);
        assert!(ui.sets.is_empty());
    }

    #[test]
    fn confirmed_spotify_three_state_cycle_uses_exactly_one_press_per_click() {
        let mut b=Sim {ui:Some(Off),native:Some(false),triple:true,explicit_smart:true,delay:2,..Sim::default()};
        assert!(change(&mut b));assert_eq!(b.ui,Some(OnWithSmart));
        assert!(change(&mut b));assert_eq!(b.ui,Some(Smart));
        assert!(change(&mut b));assert_eq!(b.ui,Some(Off));
        assert_eq!(b.presses,[Off,OnWithSmart,Smart]);assert!(b.sets.is_empty());
    }

    #[test]
    fn explicit_smart_requires_confirmed_result_and_never_uses_bool_setter_or_duplicate() {
        let mut stale=Sim {ui:Some(OnWithSmart),native:Some(true),stale_ui_press:true,..Sim::default()};
        assert!(!change(&mut stale));assert!(stale.presses.is_empty() && stale.sets.is_empty());
        let mut stuck=Sim {ui:Some(OnWithSmart),native:Some(true),triple:true,stuck:true,..Sim::default()};
        assert!(!change(&mut stuck));assert_eq!(stuck.presses,[OnWithSmart]);assert!(stuck.sets.is_empty());
        let mut replaced=Sim {ui:Some(OnWithSmart),triple:true,replace_on_write:true,..Sim::default()};
        assert!(!change(&mut replaced));assert_eq!(replaced.presses,[OnWithSmart]);assert!(replaced.sets.is_empty());
        let mut wrong=Sim {ui:Some(OnWithSmart),native:Some(true),triple:false,..Sim::default()};
        assert!(!change(&mut wrong));assert_eq!(wrong.presses,[OnWithSmart]);assert!(wrong.sets.is_empty());
        let mut fallback=Sim {native:Some(true),reject:true,ui_after_reject:Some(OnWithSmart),triple:true,..Sim::default()};
        assert!(change(&mut fallback));assert_eq!(fallback.ui,Some(Smart));
        assert_eq!(fallback.sets,[false]);assert_eq!(fallback.presses,[OnWithSmart]);
        assert_eq!(source_mode(OnWithSmart,false),On);
        assert_eq!(source_mode(OnWithSmart,true),OnWithSmart);
        assert_eq!(mode(label("Enable Smart Shuffle").unwrap(),Some(false)),None);
        assert_eq!(mode(label("Enable Smart Shuffle").unwrap(),Some(true)),Some(OnWithSmart));
        assert_eq!(mode(label("Disable Shuffle").unwrap(),Some(true)),Some(On));
    }

    #[test]
    fn nonactionable_smart_label_falls_back_to_confirmed_binary_off_only() {
        let mut unsupported=Sim {ui:Some(OnWithSmart),native:Some(true),no_ui_action:true,..Sim::default()};
        assert!(change(&mut unsupported));assert_eq!(unsupported.ui,Some(Off));
        assert_eq!(unsupported.sets,[false]);assert!(unsupported.presses.is_empty());
        // Fresh UI state is the guard even when the native flag is stale.
        let mut stale_flag=Sim {ui:Some(OnWithSmart),native:Some(false),no_ui_action:true,..Sim::default()};
        assert!(change(&mut stale_flag));assert_eq!(stale_flag.ui,Some(Off));
        assert_eq!(stale_flag.sets,[false]);assert!(stale_flag.presses.is_empty());
        let mut stuck=Sim {ui:Some(OnWithSmart),native:Some(true),no_ui_action:true,stuck:true,..Sim::default()};
        assert!(!change(&mut stuck));assert_eq!(stuck.sets,[false]);assert!(stuck.presses.is_empty());
        let mut replaced=Sim {ui:Some(OnWithSmart),native:Some(true),no_ui_action:true,replace_on_write:true,..Sim::default()};
        assert!(!change(&mut replaced));assert_eq!(replaced.sets,[false]);assert!(replaced.presses.is_empty());
        let mut rejected=Sim {ui:Some(OnWithSmart),native:Some(true),no_ui_action:true,reject:true,ui_after_reject:Some(OnWithSmart),..Sim::default()};
        assert!(!change(&mut rejected));assert_eq!(rejected.sets,[false]);assert!(rejected.presses.is_empty());
    }

    #[test]
    fn smart_cycle_turns_fully_off_even_with_a_stuck_false_gsmtc_flag() {
        let mut b = Sim { ui: Some(Off), native: Some(false), triple: true, delay: 3, ..Sim::default() };
        assert!(change(&mut b) && b.ui == Some(On));
        assert!(change(&mut b));
        assert_eq!(b.presses, [Off, On], "one generic On click must never issue a second relative press");
        assert_eq!(b.ui, Some(Smart), "one click advances to Smart, not Off");
        assert!(change(&mut b) && b.ui == Some(Off));
        assert_eq!(b.presses, [Off, On, Smart]);
        assert!(b.sets.is_empty());
        b.ui = Some(Smart);
        b.presses.clear();
        assert!(change(&mut b) && b.ui == Some(Off));
        assert_eq!(b.presses, [Smart]);
    }

    #[test]
    fn unknown_stale_and_unconfirmed_writes_never_claim_success_or_toggle_twice() {
        let mut unknown = Sim::default();
        assert!(!change(&mut unknown));
        assert!(unknown.presses.is_empty() && unknown.sets.is_empty());
        let mut stale = Sim { ui: Some(Off), invalid: true, ..Sim::default() };
        assert!(!change(&mut stale) && stale.presses.is_empty());
        let mut ui = Sim { ui: Some(On), native: Some(false), triple: true, stuck: true, ..Sim::default() };
        assert!(!change(&mut ui));
        assert_eq!(ui.presses, [On]);
        assert!(ui.sets.is_empty());
        let mut native = Sim { native: Some(false), stuck: true, ..Sim::default() };
        assert!(!change(&mut native));
        assert_eq!(native.sets, [true]);
        let mut changed_track = Sim { ui: Some(Off), replace_on_write: true, ..Sim::default() };
        assert!(!change(&mut changed_track)); // correct state on the wrong track is not an acknowledgement
    }

    #[test]
    fn only_definite_rejections_or_an_unsupported_pattern_can_change_routes() {
        let mut switch = Sim { native: Some(true), reject: true, ui_after_reject: Some(On), triple: true, ..Sim::default() };
        assert!(change(&mut switch));
        assert_eq!(switch.sets, [false]); // definitive rejection, not an accepted native write
        assert_eq!(switch.presses, [On], "one accepted relative press after a rejected route");
        assert_eq!(switch.ui, Some(Smart));
        let mut disagree = Sim { native: Some(true), reject: true, ui_after_reject: Some(Off), ..Sim::default() };
        assert!(!change(&mut disagree) && disagree.presses.is_empty());
        let mut native_only = Sim { native: Some(false), ui: Some(Off), no_ui_action: true, ..Sim::default() };
        assert!(change(&mut native_only));
        assert_eq!(native_only.sets, [true]);
        assert!(native_only.presses.is_empty());
        let mut stale_flag = Sim { native: Some(false), ui: Some(On), no_ui_action: true, ..Sim::default() };
        assert!(change(&mut stale_flag) && stale_flag.ui == Some(Off));
        assert_eq!(stale_flag.sets, [false]); // explicit OFF, not !stale_false
        assert!(stale_flag.presses.is_empty());
    }

    #[test]
    fn generic_smart_observation_requires_guard_and_never_issues_second_press() {
        let mut b=Sim {ui:Some(On),native:Some(false),triple:true,deny_smart_guard:true,delay:1,..Sim::default()};
        let accepted=change(&mut b);
        assert_eq!(b.presses,[On],"failed Smart guard must never trigger a second press");
        assert_eq!(b.ui,Some(Smart));
        assert!(!accepted,"unverified Smart must not report success");
        assert!(b.sets.is_empty());
    }

    #[test]
    fn unsupported_source_normalizes_observed_smart_to_binary() {
        assert_eq!(source_mode(OnWithSmart,false),On);
        assert_eq!(source_mode(Smart,false),On,"no third-state claim for unsupported source");
        assert_eq!(source_mode(OnWithSmart,true),OnWithSmart);
        assert_eq!(source_mode(Smart,true),Smart);
    }

    #[test]
    fn queued_click_from_previous_selection_is_rejected_after_a_b_a() {
        let key=track();let other=ShuffleTrack {album:"Other recording".into(),..key.clone()};
        let mut state=State::default();state.select(Some(key.clone()));
        let clicked=Instant::now();let rev=state.begin(&key,clicked,clicked).unwrap();
        state.busy=false;state.completed=Some(clicked);
        state.select(Some(other));
        // Force a strictly later selection timestamp without relying on QPC resolution.
        std::thread::sleep(Duration::from_millis(1));
        state.select(Some(key.clone()));
        assert_ne!(state.rev,rev);
        let now=Instant::now();
        assert!(state.begin(&key,clicked,now).is_none(),"old queued click must not revive when same track returns");
        let fresh=now+Duration::from_millis(1);
        assert!(state.begin(&key,fresh,fresh).is_some(),"new legitimate click after selection must work");
    }

    fn track() -> ShuffleTrack {
        ShuffleTrack { session: 8, source: "Spotify.exe".into(), title: "First Light".into(),
            artist: "Coastal".into(), album: "Original".into() }
    }

    #[test]
    fn coalesces_rapid_clicks_but_accepts_next_click_after_confirmation() {
        let key = track();
        let d = Duration::from_millis;
        let mut state = State::default();
        state.select(Some(key.clone()));
        let now = Instant::now();
        let rev = state.begin(&key, now, now).unwrap();
        assert!(state.begin(&key, now + d(1), now + d(1)).is_none());
        state.busy = false;
        state.completed = Some(now + d(25));
        assert!(state.begin(&key, now + d(2), now + d(30)).is_none());
        assert!(state.begin(&key,now+d(26),now+d(30)).is_none(),"a fast acknowledgement must not turn a double-click into two Spotify writes");
        assert!(state.begin(&key,now+d(181),now+d(181)).is_some_and(|next|next!=rev));
        assert!(state.busy);
    }

    #[test]
    fn stale_session_or_same_title_different_recording_drops_command_and_observation() {
        let key = track();
        let mut state = State::default();
        state.select(Some(key.clone()));
        for next in [
            ShuffleTrack { session: 9, ..key.clone() },
            ShuffleTrack { artist: "Other".into(), ..key.clone() },
            ShuffleTrack { album: "Live".into(), ..key.clone() },
            ShuffleTrack { source: "AppleMusic.exe".into(), ..key.clone() },
        ] {
            let now = Instant::now();
            let rev = state.begin(&key, now, now).unwrap();
            state.note_ui(Some((On, now)));
            state.select(Some(next));
            assert_ne!(state.rev, rev);
            assert!(state.begin(&key, now, now).is_none());
            assert_eq!(state.shown(None, now), None);
            state.select(Some(key.clone()));
        }
        let now=Instant::now();
        assert!(state.begin(&key, now, now + Duration::from_secs(3)).is_none());
    }

    #[test]
    fn display_uses_fresh_observations_never_an_expired_optimistic_flag() {
        let now = Instant::now();
        let mut s = State::default();
        s.select(Some(track()));
        assert_eq!(s.shown(Some(false), now), Some(false));
        s.note_ui(Some((On, now)));
        assert_eq!(s.shown(Some(false), now), Some(true));
        assert_eq!(s.shown(Some(false), now + UI_TTL + Duration::from_millis(1)), None);
        s.note_ui(Some((Off, now + UI_TTL)));
        assert_eq!(s.shown(Some(true), now + UI_TTL), Some(false));
        s.select(None);
        assert_eq!(s.shown(None, now + UI_TTL), None);
    }

    #[test]
    fn spotify_mode_is_atomic_across_click_confirmation_and_expiry() {
        let d = Duration::from_millis;
        let key=track(); let mut state=State::default();
        state.select(Some(key.clone()));
        let t=Instant::now();
        let view=|s:&State,n,at| (s.shown(n,at),s.smart_shown(s.shown(n,at),at));
        assert_eq!(view(&state,Some(true),t),(Some(true),false)); // native active alone has no third state
        state.note_ui(Some((Smart,t)));
        assert_eq!(view(&state,Some(true),t),(Some(true),true));
        let click=t+d(200);
        assert!(state.begin(&key,click,click).is_some());
        // Not a single ordinary-mode frame while a Smart -> Off click is pending.
        assert_eq!(view(&state,Some(true),click),(Some(true),true));
        state.note_ui(Some((Off,click+d(80))));
        state.busy=false;
        assert_eq!(view(&state,Some(true),click+d(80)),(Some(false),false));
        // Next click: On -> Smart is published in one observation, not one
        // binary sample followed by a separate Smart badge probe.
        state.note_ui(Some((On,click+d(300))));
        state.note_ui(Some((Smart,click+d(380))));
        assert_eq!(view(&state,Some(false),click+d(380)),(Some(true),true));
        assert_eq!(view(&state,Some(false),click+d(380)+UI_TTL+d(1)),(None,false));
        state.select(Some(ShuffleTrack {album:"another".into(),..key.clone()}));
        assert_eq!(view(&state,Some(true),click+d(400)),(None,false));
        state.select(Some(ShuffleTrack {source:"AppleMusic.exe".into(),..key}));
        assert!(!state.smart_shown(Some(true),click+d(500)));
    }

    #[test]
    fn spotify_external_native_transition_discards_older_probe_result() {
        let key=track(); let mut state=State::default(); state.select(Some(key));
        let d=Duration::from_millis; let t=Instant::now();
        state.observe_native(Some(true),t);
        state.note_ui(Some((Smart,t+d(10))));
        // The slow probe sampled Smart, then a different native state arrived.
        state.probe_at=Some(t+d(12));
        state.observe_native(Some(false),t+d(20));
        assert!(state.probe_at.is_none());
        state.note_ui(Some((On,t+d(15))));
        assert_eq!(state.evidence,Some((Smart,t+d(10))));
        // Confirm off with a fresh sample, then reject an older Smart sample.
        state.note_ui(Some((Off,t+d(30))));
        state.note_ui(Some((Smart,t+d(18))));
        assert_eq!(state.shown(Some(true),t+d(32)),Some(false));
        assert!(!state.smart_shown(Some(false),t+d(32)));
        // A native-only coarse report must not manufacture Smart or ordinary on.
        state.observe_native(Some(true),t+d(35));
        assert_eq!(state.shown(Some(true),t+d(35)),Some(false));
        state.note_ui(Some((OnWithSmart,t+d(40))));
        assert_eq!(state.shown(Some(false),t+d(41)),Some(true));
        assert!(!state.smart_shown(Some(true),t+d(41)));
    }

    #[test]
    fn spotify_issued_native_false_does_not_send_a_second_relative_press() {
        // Accessibility appeared after an async native operation returned false.
        // A provider can still apply the earlier operation; don't send both.
        let mut b=Sim{spotify:true, native:Some(true), reject:true, ui_after_reject:Some(OnWithSmart),triple:true,..Sim::default()};
        assert!(!change(&mut b));
        assert_eq!(b.sets,[false]);
        assert!(b.presses.is_empty());
        for result in [Some(false),Some(true),None] {
            assert_eq!(native_write_result(true,result),Write::Sent);
        }
        assert_eq!(native_write_result(false,Some(false)),Write::Unsupported);
        // Explicit normal Spotify UIA cycle still uses one press per command.
        let mut b=Sim{spotify:true,ui:Some(Off),native:Some(false),triple:true,explicit_smart:true,delay:2,..Sim::default()};
        assert!(change(&mut b)); assert!(change(&mut b)); assert!(change(&mut b));
        assert_eq!(b.presses,[Off,OnWithSmart,Smart]); assert!(b.sets.is_empty());
    }

    #[test]
    fn smart_capability_is_read_only_spotify_and_periodic_even_when_native_bool_matches() {
        for source in ["Spotify.exe","SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"] {assert!(smart_capable_source(source));}
        for source in ["AppleMusic.exe","iTunes.exe","YandexMusic.exe","Spotify Web Player", "chrome.exe", "FakeSpotify.exe"] {assert!(!smart_capable_source(source));}
        for name in ["shuffle","autoplay","radio","Enable Smart Shuffle","Shuffle: on"] {
            assert_ne!(label(name).and_then(|l| mode(l,Some(true))),Some(Smart));
        }
        assert_eq!(mode(label("Disable Smart Shuffle").unwrap(),Some(false)),None);
        assert_eq!(mode(label("Disable Smart Shuffle").unwrap(),Some(true)),Some(Smart));
        let t=Instant::now();let mut state=State::default(); state.select(Some(track()));state.probe_at=Some(t);
        assert!(!state.follow_ui);assert!(!state.probe_due(t));assert!(state.probe_due(t+PROBE_EVERY));
        state.select(Some(ShuffleTrack {source:"AppleMusic.exe".into(),..track()}));state.probe_at=Some(t);
        assert!(!state.probe_due(t+Duration::from_secs(60)));
    }

    #[test]
    fn shuffle_session_guard_accepts_only_original_unique_exact_source() {
        let selected = ("Spotify.exe", 42);
        let matches = |list: &[(&str, u64)]| only_matching_session(&selected,
            list.iter().copied(), |s| s.0 == selected.0);
        assert!(matches(&[selected]));
        assert!(matches(&[("AnotherPlayer.exe", 42), selected, ("spotify.exe", 43)]));
        assert!(!matches(&[("spotify.exe", 42)]));
    }

    #[test]
    fn shuffle_session_guard_rejects_replaced_missing_or_ambiguous_session() {
        let selected = ("Spotify.exe", 42);
        let matches = |list: &[(&str, u64)]| only_matching_session(&selected,
            list.iter().copied(), |s| s.0 == selected.0);
        assert!(!matches(&[]));
        assert!(!matches(&[("AnotherPlayer.exe", 42)]));
        assert!(!matches(&[("Spotify.exe", 43)])); // same AUMID, different identity
        assert!(!matches(&[selected, ("Spotify.exe", 43)]));
        assert!(!matches(&[("Spotify.exe", 43), selected]));
        assert!(!matches(&[selected, selected])); // no guessing even for duplicate identity
    }

    #[test]
    #[ignore = "Read-only Windows UIA probe. Never invokes a button."]
    fn spotify_controls_available() {
        in_apartment(|| unsafe {
            let manager = Manager::RequestAsync().unwrap().join().unwrap();
            let session = manager.GetSessions().unwrap().into_iter().find(|s| s.SourceAppUserModelId()
                .is_ok_and(|id| crate::dynamics::player_key(&id.to_string()) == "spotify"))
                .expect("active Spotify media session");
            let p = session.TryGetMediaPropertiesAsync().unwrap().join().unwrap();
            let key = ShuffleTrack {
                session: 1, source: session.SourceAppUserModelId().unwrap().to_string(),
                title: display_metadata(&p.Title().unwrap()), artist: p.Artist().map(|t| display_metadata(&t)).unwrap_or_default(),
                album: p.AlbumTitle().map(|t| display_metadata(&t)).unwrap_or_default(),
            };
            assert!(same(&session, &key));
            // Exercise the same cross-MTA ownership as the reader handing the
            // original manager/session to the passive UIA worker.
            std::thread::spawn(move || {
                in_apartment(|| unsafe {
                    let manager = manager;
                    let session = session;
                    assert!(same(&session, &key), "same track in worker");
                    assert!(only_session(&manager, &session, &key).is_some(),
                        "one identical session on the original manager");
                    let ui = Ui::open(&manager, &session, &key).expect("one Spotify session and window");
                    assert!(ui.button().is_some(), "one readable transport-row shuffle control");
                }).expect("initialize worker apartment");
            }).join().unwrap();
        }).unwrap();
    }
}
