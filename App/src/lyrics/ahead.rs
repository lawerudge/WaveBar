//! Opt-in Spotify queue adapter. No credentials, web player internals, simulated
//! keys or playback commands. The queue is only a hint until GSMTC confirms it.
use super::*;
use windows::Win32::System::{Com::*, Variant::VARIANT};
use std::sync::{Mutex, MutexGuard};
use windows::Win32::UI::{Accessibility::*, Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO}, WindowsAndMessaging::{
    GetWindowThreadProcessId, IsIconic, IsWindowVisible,
}};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Next {
    title: String,
    artist: String,
}

fn heading(s: &str) -> bool {
    let s = s.to_lowercase();
    matches!(s.trim(), "далее" | "на очереди" | "следом" | "next")
        || [
            "następne w kolejce",
            "dalej z",
            "następne z",
            "наступні в черзі",
            "далі з",
            "далі в черзі",
            "als nächstes",
            "nächste titel",
            "接下来",
            "下一首",
            "कतार में अगला",
            "siguiente en la cola",
            "a continuación",
            "à suivre",
            "suivant dans la file",
            "التالي في",
            "التالي من",
            "далее в очереди",
            "дальше в очереди",
            "далее из",
            "далее от",
            "дальше из",
            "дальше от",
            "следующие треки",
            "next in queue",
            "next from",
            "next up",
            "up next",
            "следующие в очереди",
            "далее •",
            "далее:",
            "далее —",
            "далее в плейлисте",
            "следом из",
            "далее будет",
        ]
        .iter()
        .any(|prefix| s.starts_with(prefix))
}
fn parse(rows: &[(UIA_CONTROLTYPE_ID, String)], full_queue: bool) -> Option<Next> {
    let section = rows.iter().position(|(control, name)| {
        (*control == UIA_TextControlTypeId || *control == UIA_HeaderControlTypeId) && heading(name)
    })?;
    let is_track = |control: UIA_CONTROLTYPE_ID| {
        control == UIA_TreeItemControlTypeId
            || control == UIA_ListItemControlTypeId
            || (!full_queue && control == UIA_GroupControlTypeId)
    };
    // Full queue headings can contain a link to the playlist. The first
    // track starts at the first track row, after the heading and that link.
    let mut tracks = rows[section + 1..].iter();
    let (_, title) =
        tracks.find(|(control, name)| is_track(*control) && !name.trim().is_empty())?;
    let mut artists: Vec<&str> = Vec::new();
    for (control, name) in tracks.take(24) {
        let name = name.trim();
        if (is_track(*control) && !name.is_empty())
            || (*control == UIA_ButtonControlTypeId && !artists.is_empty())
        {
            break;
        }
        if *control == UIA_HyperlinkControlTypeId && !name.is_empty() && !artists.contains(&name) {
            artists.push(name);
        }
    }
    let artist = artists.join(", ");
    let title = title.trim();
    if artist.is_empty() || title.len() > 768 || artist.len() > 768 {
        return None;
    }
    Some(Next {
        title: title.into(),
        artist,
    })
}

fn queue_name(s: &str) -> bool {
    [
        "очеред",
        "queue",
        "kolejk",
        "черг",
        "warteschlange",
        "播放队列",
        "播放佇列",
        "कतार",
        "cola de reproducción",
        "file d’attente",
        "file d'attente",
        "قائمة الانتظار",
    ]
    .iter()
    .any(|label| s.to_lowercase().contains(label))
}

// A provider may retain its collapsed sidebar in the raw tree. Only a
// definitely visible, unambiguous panel is readable or may become owned.
// None means an unknown/ambiguous observation, Some(None) means absent/hidden.
unsafe fn visible_sidebar(
    uia: &IUIAutomation,
    root: &IUIAutomationElement,
) -> Option<Option<IUIAutomationElement>> {
    let filter = uia
        .CreatePropertyCondition(
            UIA_AutomationIdPropertyId,
            &VARIANT::from("Desktop_PanelContainer_Id"),
        )
        .ok()?;
    // FindAll distinguishes an empty successful result from a failed UIA call.
    let panels = root.FindAll(TreeScope_Descendants, &filter).ok()?;
    let mut visible = None;
    for i in 0..panels.Length().ok()? {
        let panel = panels.GetElement(i).ok()?;
        if !panel.CurrentIsOffscreen().ok()?.as_bool() {
            if visible.is_some() {
                return None;
            }
            visible = Some(panel);
        }
    }
    Some(visible)
}

unsafe fn queue_panel(
    uia: &IUIAutomation,
    root: &IUIAutomationElement,
) -> Option<IUIAutomationElement> {
    let panel = visible_sidebar(uia, root)??;
    queue_name(&panel.CurrentName().ok()?.to_string()).then_some(panel)
}

fn can_open(mode: u32, owned: bool, view: Option<(Option<Next>, bool)>) -> bool {
    mode == 2 && !owned && matches!(view, Some((None, false)))
}

// A read-only observation is useful even without the foreground focus. Never
// act on a minimized/hidden window, a stale element, or a reused HWND.
unsafe fn visible_window(
    hwnd: windows::Win32::Foundation::HWND,
    root: &IUIAutomationElement,
) -> bool {
    let mut pid = 0;
    IsWindowVisible(hwnd).as_bool()
        && !IsIconic(hwnd).as_bool()
        && GetWindowThreadProcessId(hwnd, Some(&mut pid)) != 0
        && pid != 0
        && root.CurrentNativeWindowHandle().ok() == Some(hwnd)
        && root.CurrentProcessId().ok() == Some(pid as i32)
        && root.CurrentIsOffscreen().is_ok_and(|off| !off.as_bool())
}

type WindowCheck = fn(windows::Win32::Foundation::HWND) -> bool;
type InputStamp = fn() -> Option<u32>;

// Cancelled workers can still be in a provider. One non-blocking writer owns
// open/read/cleanup; an unverified action also imposes a short retry deadline.
static QUEUE_WRITER: Mutex<Option<Instant>> = Mutex::new(None);
struct WriterLease {
    guard: MutexGuard<'static, Option<Instant>>,
    attempted: bool,
    confirmed_closed: bool,
}
impl WriterLease {
    fn acquire() -> Option<Self> {
        let guard = QUEUE_WRITER.try_lock().ok()?;
        if guard.is_some_and(|until| until > Instant::now()) { return None; }
        Some(Self { guard, attempted: false, confirmed_closed: false })
    }
}
impl Drop for WriterLease {
    fn drop(&mut self) {
        if self.attempted {
            // Start the no-retry deadline at release, not before a potentially
            // slow provider action. Every unverified/early-return path uses it.
            *self.guard = (!self.confirmed_closed).then(|| Instant::now() + Duration::from_secs(3));
        }
    }
}

fn last_input_stamp() -> Option<u32> {
    // Ephemeral timestamp only; never capture a key, target or content.
    let mut stamp = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { GetLastInputInfo(&mut stamp).as_bool().then_some(stamp.dwTime) }
}
fn unchanged_input(initial: u32, current: Option<u32>) -> bool { current == Some(initial) }

#[derive(Clone, Copy)]
struct QueueWindow {
    hwnd: windows::Win32::Foundation::HWND,
    pid: i32,
    same_window: WindowCheck,
}
impl QueueWindow {
    unsafe fn current(self, uia: &IUIAutomation, root: &IUIAutomationElement) -> bool {
        (self.same_window)(self.hwnd) && visible_window(self.hwnd, root)
            && root.CurrentProcessId().ok() == Some(self.pid)
            && uia.ElementFromHandle(self.hwnd).is_ok_and(|fresh| {
                uia.CompareElements(root, &fresh).is_ok_and(|same| same.as_bool())
            })
    }
}
const OPEN_NAMES: &[&str] = &[
        "Очередь",
        "Queue",
        "Open queue",
        "Открыть очередь",
        "Показать очередь",
        "Show queue",
        "Kolejka",
        "Черга",
        "Warteschlange",
        "播放队列",
        "कतार",
        "Cola de reproducción",
        "File d’attente",
        "قائمة الانتظار",
    ];
const CLOSE_NAMES: &[&str] = &["Закрыть", "Close", "Закрыть очередь", "Close queue"];

// A single successful search across exact aliases. Unknown or multiple visible
// enabled candidates fail closed; duplicate identity is not a second candidate.
unsafe fn unique_button(uia: &IUIAutomation, scope: &IUIAutomationElement, names: &[&str])
    -> Option<Option<(IUIAutomationElement, String)>> {
    let mut iter = names.iter();
    let by_name = |name: &&str| uia.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(*name)).ok();
    let mut aliases = by_name(iter.next()?)?;
    for name in iter { aliases = uia.CreateOrCondition(&aliases, &by_name(name)?).ok()?; }
    let by_type = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0)).ok()?;
    let filter = uia.CreateAndCondition(&by_type, &aliases).ok()?;
    let buttons = scope.FindAll(TreeScope_Descendants, &filter).ok()?;
    let mut found: Option<(IUIAutomationElement, String)> = None;
    for i in 0..buttons.Length().ok()? {
        let button = buttons.GetElement(i).ok()?;
        if button.CurrentIsOffscreen().ok()?.as_bool() || !button.CurrentIsEnabled().ok()?.as_bool() { continue; }
        let name = button.CurrentName().ok()?.to_string();
        if !names.contains(&name.as_str()) { return None; }
        if let Some((existing, old_name)) = &found {
            if old_name != &name || !uia.CompareElements(existing, &button).ok()?.as_bool() { return None; }
        } else { found = Some((button, name)); }
    }
    Some(found)
}
unsafe fn same_button(uia: &IUIAutomation, scope: &IUIAutomationElement, names: &[&str], original: &IUIAutomationElement)
    -> Option<(IUIAutomationElement, String)> {
    let (fresh, name) = unique_button(uia, scope, names)??;
    uia.CompareElements(original, &fresh).ok()?.as_bool().then_some((fresh, name))
}

unsafe fn button_ready(button: &IUIAutomationElement, name: &str) -> bool {
    button.CurrentIsEnabled().is_ok_and(|enabled| enabled.as_bool())
        && button.CurrentIsOffscreen().is_ok_and(|off| !off.as_bool())
        && button.CurrentName().is_ok_and(|current| current.to_string() == name)
}

// Zero visible tabs is legitimate. With several tabs require one selected
// tab; never assume the first is still the user's current tab.
unsafe fn queue_anchor(uia: &IUIAutomation, panel: &IUIAutomationElement) -> Option<Option<IUIAutomationElement>> {
    let filter = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TabItemControlTypeId.0)).ok()?;
    let tabs = panel.FindAll(TreeScope_Descendants, &filter).ok()?;
    let mut visible = Vec::new();
    for i in 0..tabs.Length().ok()? {
        let tab = tabs.GetElement(i).ok()?;
        if !tab.CurrentIsOffscreen().ok()?.as_bool() { visible.push(tab); }
    }
    if visible.len() <= 1 { return Some(visible.pop()); }
    let mut selected = None;
    for tab in visible {
        let state: IUIAutomationSelectionItemPattern = tab.GetCurrentPatternAs(UIA_SelectionItemPatternId).ok()?;
        if state.CurrentIsSelected().ok()?.as_bool() {
            if selected.is_some() { return None; }
            selected = Some(tab);
        }
    }
    selected.map(Some)
}

// Acquired only on a successful action with a verified visible panel. UIA
// objects and the writer lease stay on this worker's COM apartment.
struct OpenedQueue<'a> {
    uia: IUIAutomation,
    root: IUIAutomationElement,
    window: QueueWindow,
    panel: IUIAutomationElement,
    button: IUIAutomationElement,
    toggle: bool,
    anchor: Option<IUIAutomationElement>,
    input_stamp: InputStamp,
    initial_input: u32,
    opened_at: Instant,
    relinquished: bool,
    q: &'a Queue,
    lease: WriterLease,
}
const OWNER_READ_BUDGET: Duration = Duration::from_millis(1100);
const OWNER_MAX_AGE: Duration = Duration::from_secs(2);

// Diagnostics are compiled into the test binary only and include no names,
// addresses, input timestamps or real music metadata.
macro_rules! ownership_note {
    ($owner:expr, $reason:expr) => {{
        #[cfg(test)]
        eprintln!("queue ownership: {} (age {}ms)", $reason, $owner.opened_at.elapsed().as_millis());
    }};
}
macro_rules! ownership_reject {
    ($owner:expr, $reason:expr) => {{
        ownership_note!($owner, $reason);
        return None;
    }};
}

impl OpenedQueue<'_> {
    unsafe fn current_panel(&self) -> Option<IUIAutomationElement> {
        // Input or cancellation means the same persistent panel is no longer
        // proof of ownership. Unknown or changed state relinquishes it.
        if self.relinquished { ownership_reject!(self, "relinquished"); }
        if cancelled(self.q, 0) { ownership_reject!(self, "cancelled"); }
        if self.opened_at.elapsed() > OWNER_MAX_AGE { ownership_reject!(self, "owner age expired"); }
        if !unchanged_input(self.initial_input, (self.input_stamp)()) { ownership_reject!(self, "input changed/unknown"); }
        if !self.window.current(&self.uia, &self.root) { ownership_reject!(self, "window invalid"); }
        let Some(panel) = queue_panel(&self.uia, &self.root) else { ownership_reject!(self, "panel absent/unknown"); };
        if !self.uia.CompareElements(&self.panel, &panel).is_ok_and(|same| same.as_bool()) {
            ownership_reject!(self, "panel identity changed/unknown");
        }
        let Some(anchor) = queue_anchor(&self.uia, &panel) else { ownership_reject!(self, "anchor unknown"); };
        match (&self.anchor, anchor) {
            (None, None) => (),
            (Some(old), Some(now)) if self.uia.CompareElements(old, &now).is_ok_and(|same| same.as_bool()) => (),
            _ => ownership_reject!(self, "anchor changed"),
        }
        Some(panel)
    }
    unsafe fn close_own(&self) -> Option<()> {
        let panel = self.current_panel()?;
        if self.toggle {
            let mut names = OPEN_NAMES.to_vec();
            // Some providers rename a toggle when open. Never search generic
            // Close in the entire window: that could be the window close button.
            names.extend(CLOSE_NAMES.iter().copied().filter(|name| !matches!(*name, "Close" | "Закрыть")));
            let Some((button, name)) = same_button(&self.uia, &self.root, &names, &self.button) else { ownership_reject!(self, "toggle ambiguous/changed"); };
            let Ok(toggle) = button.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) else { ownership_reject!(self, "toggle pattern unavailable"); };
            self.current_panel()?;
            if !button_ready(&button, &name) || toggle.CurrentToggleState().ok()? != ToggleState_On || cancelled(self.q, 0)
                || !unchanged_input(self.initial_input, (self.input_stamp)()) { ownership_reject!(self, "toggle final guard"); }
            ownership_note!(self, "attempting close toggle");
            return toggle.Toggle().ok();
        }
        let Some(Some((close, _))) = unique_button(&self.uia, &panel, CLOSE_NAMES) else { ownership_reject!(self, "close button absent/ambiguous"); };
        let fresh_panel = self.current_panel()?;
        let Some((fresh, name)) = same_button(&self.uia, &fresh_panel, CLOSE_NAMES, &close) else { ownership_reject!(self, "close identity changed/unknown"); };
        let Ok(pattern) = fresh.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) else { ownership_reject!(self, "close pattern unavailable"); };
        self.current_panel()?;
        if !button_ready(&fresh, &name) || cancelled(self.q, 0)
            || !unchanged_input(self.initial_input, (self.input_stamp)()) { ownership_reject!(self, "close final guard"); }
        ownership_note!(self, "attempting close invoke");
        pattern.Invoke().ok()
    }
}
impl Drop for OpenedQueue<'_> {
    fn drop(&mut self) {
        unsafe {
            // One attempted close, with the writer guard held until verified.
            if self.close_own().is_some() {
                for _ in 0..6 {
                    std::thread::sleep(Duration::from_millis(50));
                    if cancelled(self.q, 0) || !unchanged_input(self.initial_input, (self.input_stamp)())
                        || !self.window.current(&self.uia, &self.root) { break; }
                    if matches!(visible_sidebar(&self.uia, &self.root), Some(None))
                        && self.window.current(&self.uia, &self.root) && !cancelled(self.q, 0)
                        && unchanged_input(self.initial_input, (self.input_stamp)()) {
                        self.lease.confirmed_closed = true;
                        ownership_note!(self, "confirmed closed");
                        break;
                    }
                }
            }
        }
    }
}

unsafe fn inspect(
    uia: &IUIAutomation,
    root: &IUIAutomationElement,
) -> Option<(Option<Next>, bool)> {
    let Some(panel) = visible_sidebar(uia, root)? else {
        return Some((None, false));
    };
    let name = panel.CurrentName().ok()?.to_string().to_lowercase();
    let cache = uia.CreateCacheRequest().ok()?;
    cache.AddProperty(UIA_NamePropertyId).ok()?;
    cache.AddProperty(UIA_ControlTypePropertyId).ok()?;
    let items = panel
        .FindAllBuildCache(
            TreeScope_Descendants,
            &uia.CreateTrueCondition().ok()?,
            &cache,
        )
        .ok()?;
    let mut rows = Vec::new();
    for i in 0..items.Length().ok()?.min(160) {
        let item = items.GetElement(i).ok()?;
        let ty = item.CachedControlType().ok()?;
        let label = item.CachedName().ok()?.to_string();
        rows.push((ty, label));
    }
    let full_queue = queue_name(&name);
    Some((parse(&rows, full_queue), full_queue))
}

unsafe fn read_next<'a>(mode: u32, q: &'a Queue, opened: &mut Option<OpenedQueue<'a>>) -> Option<Next> {
    if mode == 0 || cancelled(q, 0) {
        return None;
    }
    let hwnd = crate::player_window::find("Spotify.exe")?;
    read_window(hwnd, mode, q, opened, |window| {
        crate::player_window::find_unique("Spotify.exe") == Some(window)
    }, last_input_stamp)
}

unsafe fn read_window<'a>(
    hwnd: windows::Win32::Foundation::HWND,
    mode: u32,
    q: &'a Queue,
    opened: &mut Option<OpenedQueue<'a>>,
    same_window: WindowCheck,
    input_stamp: InputStamp,
) -> Option<Next> {
    let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
    let root = uia.ElementFromHandle(hwnd).ok()?;
    let view = inspect(&uia, &root);
    if !can_open(mode, opened.is_some(), view.clone()) {
        return view.and_then(|(item, _)| item);
    }
    let window = QueueWindow { hwnd, pid: root.CurrentProcessId().ok()?, same_window };
    if !window.current(&uia, &root) || cancelled(q, 0) { return None; }
    let mut lease = WriterLease::acquire()?;
    let initial_input = input_stamp()?;
    if !can_open(mode, false, inspect(&uia, &root)) { return None; }
    let (candidate, name) = unique_button(&uia, &root, OPEN_NAMES)??;
    // Refresh all evidence under the lease. A user-opened sidebar always wins.
    if cancelled(q, 0) || !can_open(mode, false, inspect(&uia, &root))
        || !window.current(&uia, &root) { return None; }
    let (button, fresh_name) = same_button(&uia, &root, OPEN_NAMES, &candidate)?;
    if fresh_name != name { return None; }
    let toggle = button.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId).ok();
    let is_toggle = toggle.is_some();
    let sent = if let Some(toggle) = toggle {
        if !window.current(&uia, &root) || !button_ready(&button, &name)
            || toggle.CurrentToggleState().ok()? != ToggleState_Off || cancelled(q, 0)
            || !unchanged_input(initial_input, input_stamp()) { return None; }
        lease.attempted = true;
        toggle.Toggle().is_ok()
    } else {
        if !matches!(name.as_str(), "Open queue" | "Открыть очередь" | "Показать очередь" | "Show queue") { return None; }
        let invoke: IUIAutomationInvokePattern = button.GetCurrentPatternAs(UIA_InvokePatternId).ok()?;
        if !window.current(&uia, &root) || !button_ready(&button, &name)
            || cancelled(q, 0) || !unchanged_input(initial_input, input_stamp()) { return None; }
        lease.attempted = true;
        invoke.Invoke().is_ok()
    };
    // No retry after an uncertain action. Hold the lease through verification;
    // only successful actions can create ownership, even if a panel now exists.
    let mut lease = Some(lease);
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(125));
        if cancelled(q, 0) || !unchanged_input(initial_input, input_stamp()) || !window.current(&uia, &root) {
            if let Some(owner) = opened.as_mut() { owner.relinquished = true; }
            return None;
        }
        if let Some(owner) = opened.as_mut() {
            // Stop reading before the age proof expires. Leave a bounded
            // reserve for close verification, even if an empty queue has no
            // parseable metadata or the provider's UIA calls are expensive.
            if owner.opened_at.elapsed() >= OWNER_READ_BUDGET {
                ownership_note!(owner, "read budget exhausted; cleanup now");
                return None;
            }
            if owner.current_panel().is_none() {
                owner.relinquished = true;
                return None;
            }
        } else if let Some(panel) = queue_panel(&uia, &root) {
            if !sent { return None; }
            let anchor = queue_anchor(&uia, &panel)?;
            *opened = Some(OpenedQueue {
                uia: uia.clone(), root: root.clone(), window, anchor, panel,
                button: button.clone(), toggle: is_toggle, input_stamp, initial_input,
                // Age starts only when we have actually verified the visible
                // panel, not before a potentially slow provider invocation.
                opened_at: Instant::now(), relinquished: false, q, lease: lease.take()?,
            });
        }
        if let Some(owner) = opened.as_ref() {
            if owner.opened_at.elapsed() >= OWNER_READ_BUDGET {
                ownership_note!(owner, "read budget exhausted; cleanup now");
                return None;
            }
            let observation = inspect(&uia, &root);
            if let Some((Some(next), true)) = observation {
                ownership_note!(owner, "next item read; cleanup now");
                return Some(next);
            }
            #[cfg(test)]
            ownership_note!(owner, "no readable item yet");
        }
    }
    None
}

enum Event {
    Title(Option<Next>),
    Data(Next, Vec<variants::Edition>),
    Opened,
}
struct Job {
    queue: Arc<Queue>,
    rx: Receiver<Event>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.queue.stopped.store(true, Ordering::Release);
    }
}
fn launch(mode: u32, previous: Option<Next>, lyrics: bool) -> Job {
    let (tx, rx) = channel();
    let queue = Arc::new(Queue::auxiliary());
    let q = queue.clone();
    std::thread::spawn(move || {
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            return;
        }
        let mut opened = None;
        let mut task = || -> Option<()> {
            let next = unsafe { read_next(mode, &q, &mut opened) };
            let was_opened = opened.is_some();
            // Never retain an open sidebar or UI write lease across network IO.
            drop(opened.take());
            if was_opened { tx.send(Event::Opened).ok()?; }
            tx.send(Event::Title(next.clone())).ok()?;
            if !lyrics || previous == next || cancelled(&q, 0) {
                return None;
            }
            let n = next?;
            let artist = matching::first_artist(&n.artist);
            let title = matching::clean_title(&n.title);
            let path = format!(
                "/api/search?track_name={}&artist_name={}",
                encode(&title),
                encode(&artist)
            );
            log("queue: requesting next track lyrics");
            let res = http_get_path(Site::Lrclib, path, &q, 0).ok()?;
            if res.code != 200 {
                return None;
            }
            let rows = JsonArray::Parse(&HSTRING::from(res.body.as_str())).ok()?;
            let mut list = Vec::new();
            for i in 0..rows.Size().ok()?.min(20) {
                if cancelled(&q, 0) {
                    return None;
                }
                if let Ok(row) = rows.GetObjectAt(i) {
                    if let Some(e) = variants::edition(&row, &n.title, &n.artist, None, false) {
                        list.push(e);
                    }
                }
            }
            log(&format!(
                "queue: prefetched {} matching synchronized edition(s), {} Word Sync",
                list.len(),
                list.iter().filter(|e| e.lyrics.has_words()).count()
            ));
            tx.send(Event::Data(n, list)).ok()
        };
        let _ = task();
        drop(opened);
        unsafe {
            RoUninitialize();
        }
    });
    Job { queue, rx }
}

#[derive(Default)]
pub struct Plan {
    mode: u32,
    current: Option<Track>,
    job: Option<Job>,
    next: Option<Next>,
    editions: Vec<variants::Edition>,
    warm: translate::Translator,
    started: bool,
    checked: bool,
    opened: bool,
    awaiting_metadata: Option<Instant>,
    last_position: i64,
}
#[derive(Default)]
pub struct Update {
    pub label: Option<String>,
    pub prepared: Option<Arc<Lyrics>>,
    pub translation: Option<translate::Translator>,
    pub recheck: bool,
}
impl Plan {
    fn candidate(&self, t: &Track) -> Option<Arc<Lyrics>> {
        let n = self.next.as_ref()?;
        if !lyricsfile::same_title(&t.title, &n.title)
            || !lyricsfile::same_artist(&t.artist, &n.artist)
        {
            return None;
        }
        let choice = if t.precise { variants::selected(t) } else { 0 };
        self.editions
            .iter()
            .filter(|e| (e.seconds - t.duration_s).abs() <= 2 && (choice == 0 || choice == e.id))
            .max_by_key(|e| {
                (
                    e.lyrics.coverage(),
                    std::cmp::Reverse((e.seconds - t.duration_s).abs()),
                )
            })
            .map(|e| e.lyrics.clone())
    }
    fn drain(&mut self) {
        if let Some(job) = &self.job {
            while let Ok(event) = job.rx.try_recv() {
                match event {
                    Event::Opened => self.opened = true,
                    // A read-only second look cannot see a queue we already closed.
                    Event::Title(None) if self.opened => (),
                    Event::Title(n) => {
                        if n != self.next {
                            self.warm.clear();
                            self.editions.clear();
                            self.next = n;
                        }
                    }
                    Event::Data(n, editions) => {
                        if self.next.as_ref() == Some(&n) {
                            self.editions = editions;
                        }
                    }
                }
            }
        }
    }
    pub fn tick(&mut self, s: &Snapshot, settings: &crate::Settings) -> Update {
        let mode = settings.queue_mode;
        let mut out = Update::default();
        if !matches!(mode, 1 | 2)
            || crate::dynamics::player_key(&s.source) != "spotify"
            || !settings.show_text
        {
            *self = Self::default();
            return out;
        }
        let Some(mut track) = Track::from_snapshot(s) else {
            *self = Self::default();
            return out;
        };
        track.precise = settings.lyric_timing() < 2;
        track.original_only = settings.translation.mode != 0 && !settings.local_only;
        track.priority = crate::preferred_text(&settings);
        self.drain();
        let music = settings.text_mode == 3 && !settings.local_only;
        // GSMTC can publish the next position/duration before its title.
        // Retain the prefetch during that short gap, including Spotify crossfade.
        let previous_name = self
            .current
            .as_ref()
            .is_some_and(|t| t.title == track.title && t.artist == track.artist);
        if self.mode == mode
            && self.started
            && previous_name
            && s.pos_ms < 2000
            && self.last_position > s.pos_ms + 2500
            && self
                .awaiting_metadata
                .get_or_insert_with(Instant::now)
                .elapsed()
                < Duration::from_secs(2)
        {
            return out;
        }
        self.awaiting_metadata = None;
        let reset = self.mode != mode
            || Some(&track) != self.current.as_ref()
            || (self.last_position > s.dur_ms - 3500
                && s.pos_ms < 1500
                && self.last_position - s.pos_ms > 2500);
        if reset {
            if self.mode == mode && self.started && music {
                out.recheck = true;
                out.prepared = self.candidate(&track);
                if out.prepared.as_ref().is_some_and(|l| self.warm.matches(l, settings.translation)) {
                    out.translation = Some(std::mem::take(&mut self.warm));
                }
            }
            *self = Self {
                mode,
                current: Some(track),
                ..Default::default()
            };
        }
        self.last_position = s.pos_ms;
        let remaining = s.dur_ms - s.pos_ms;
        if remaining > 12500 && self.started {
            self.job = None;
            self.next = None;
            self.editions.clear();
            self.started = false;
            self.checked = false;
            self.opened = false;
        }
        if s.playing
            && (music || settings.next_label)
            && (1..=10000).contains(&remaining)
            && !self.started
        {
            self.job = Some(launch(mode, None, music));
            self.started = true;
            self.checked = remaining <= 4500;
        } else if s.playing && self.started && !self.checked && !self.opened && remaining <= 4000 {
            // A user may have reordered the queue. Re-read only, never click again.
            let previous = if self.editions.is_empty() {
                None
            } else {
                self.next.clone()
            };
            self.job = Some(launch(1, previous, music));
            self.checked = true;
        }
        let warm = music && settings.translation.mode != 0 && self.started &&
            self.next.is_some() && !local_only();
        if let Some(edition) = warm.then(|| self.editions.iter().max_by_key(|e| e.lyrics.coverage())).flatten() {
            self.warm.recording=self.next.as_ref().map(|n|translate::Recording::new(&n.artist,&n.title,edition.seconds));
            self.warm.prefetch(&edition.lyrics, settings.translation);
        } else {
            self.warm.clear();
        }
        if settings.next_label && (1..=3000).contains(&remaining) {
            out.label = self
                .next
                .as_ref()
                .map(|n| format!("{} · {} — {}", crate::loc::tr("Далее"), n.artist, n.title));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_mode_does_not_preload_online_lyrics(){
        let s=Snapshot{has_session:true,playing:true,source:"Spotify.exe".into(),title:"One".into(),artist:"Band".into(),dur_ms:150000,pos_ms:141000,..Default::default()};
        let settings=crate::Settings{show_text:true,text_mode:3,queue_mode:2,next_label:false,local_only:true,..Default::default()};
        let mut plan=Plan::default();
        plan.tick(&s,&settings);
        assert!(plan.job.is_none());
    }
    #[test]
    fn closing_our_queue_retains_next_label_and_waits_for_metadata() {
        let mut s = Snapshot {
            has_session: true,
            source: "Spotify.exe".into(),
            title: "One".into(),
            artist: "Band".into(),
            dur_ms: 150000,
            pos_ms: 148000,
            ..Default::default()
        };
        let cfg = crate::Settings {
            show_text: true,
            text_mode: 3,
            next_label: true,
            queue_mode: 2,
            ..Default::default()
        };
        let mut t = Track::from_snapshot(&s).unwrap();
        t.priority = crate::preferred_text(&cfg);
        let (tx, rx) = channel();
        tx.send(Event::Opened).unwrap();
        tx.send(Event::Title(Some(Next {
            title: "Two".into(),
            artist: "Band".into(),
        })))
        .unwrap();
        tx.send(Event::Title(None)).unwrap();
        let mut p = Plan {
            mode: 2,
            current: Some(t),
            started: true,
            job: Some(Job {
                queue: Arc::new(Queue::auxiliary()),
                rx,
            }),
            ..Default::default()
        };
        assert!(p.tick(&s, &cfg).label.unwrap().contains("Two"));
        s.pos_ms = 0;
        s.dur_ms = 130000;
        assert!(p.tick(&s, &cfg).label.is_none());
        assert!(p.next.is_some());
        s.title = "Two".into();
        assert!(p.tick(&s, &cfg).recheck);
        assert!(p.next.is_none());
    }
    #[test]
    fn only_reads_first_song_after_queue_header() {
        let rows = [
            (UIA_TextControlTypeId, "Далее в очереди"),
            (UIA_ButtonControlTypeId, "Показать очередь"),
            (UIA_GroupControlTypeId, "Первый трек"),
            (UIA_ButtonControlTypeId, "Слушать"),
            (UIA_HyperlinkControlTypeId, "Музыкант"),
            (UIA_HyperlinkControlTypeId, "Гость"),
            (UIA_GroupControlTypeId, "Лишнее"),
            (UIA_HyperlinkControlTypeId, "Другой"),
        ]
        .map(|(k, s)| (k, s.into()));
        let n = parse(&rows, false).unwrap();
        assert_eq!(n.title, "Первый трек");
        assert_eq!(n.artist, "Музыкант, Гость");
        assert_eq!(parse(&rows[2..], false), None);
    }
    #[test]
    fn full_queue_ignores_the_playlist_link_before_the_first_track() {
        let rows = [
            (UIA_TextControlTypeId, "Далее из: Любимые треки"),
            (UIA_HyperlinkControlTypeId, "Любимые треки"),
            (UIA_DataGridControlTypeId, "Далее"),
            (UIA_TreeItemControlTypeId, "Первая песня"),
            (UIA_GroupControlTypeId, "Первая песня"),
            (UIA_ButtonControlTypeId, "Первая песня Группа"),
            (UIA_HyperlinkControlTypeId, "Группа"),
            (UIA_TreeItemControlTypeId, "Вторая песня"),
            (UIA_HyperlinkControlTypeId, "Другой исполнитель"),
        ]
        .map(|(control, name)| (control, name.into()));
        assert_eq!(
            parse(&rows, true),
            Some(Next {
                title: "Первая песня".into(),
                artist: "Группа".into()
            })
        );
        assert_eq!(parse(&rows[..3], true), None);
    }
    #[test]
    fn translation_is_ready_before_first_frame_and_follows_live_word_sync() {
        let mut s = Snapshot {
            has_session: true, source: "Spotify.exe".into(), artist:"Band".into(), title:"Previous".into(),
            dur_ms:180000, pos_ms:171000, ..Default::default()
        };
        let mut cfg = crate::Settings { show_text:true, text_mode:3, queue_mode:1, local_only:false, ..Default::default() };
        cfg.translation = translate::Options { mode:2, target:0, sources:6, online:true };
        let data=r#"{"id":74219,"duration":180,"trackName":"New","artistName":"Band","syncedLyrics":"[00:01]We can see the ocean from our window"}"#;
        let row=JsonObject::Parse(&HSTRING::from(data)).unwrap();
        let edition=variants::edition(&row,"New","Band",None,false).unwrap();
        let text="Из нашего окна видно океан";
        translate::seed_test_translation(&edition.lyrics,cfg.translation,text,&translate::Recording::new("Band","New",180));
        let mut p=Plan::default();
        p.tick(&s,&cfg);
        p.started=true;
        p.next=Some(Next{title:"New".into(),artist:"Band".into()});
        p.editions.push(edition.clone());
        let sends=HTTP_SEND_COUNT.load(Ordering::Relaxed);
        assert!(p.tick(&s,&cfg).prepared.is_none());
        assert!(p.warm.matches(&edition.lyrics,cfg.translation));
        // Simulate a translation that has arrived before the track boundary.
        p.warm.wait_for_worker();
        s.title="New".into();
        s.pos_ms=0;
        let update=p.tick(&s,&cfg);
        let mut foreground=update.translation.expect("missing translation job");
        let current=Lookup::Synced(update.prepared.unwrap());
        let Some(Lookup::Synced(shown))=foreground.poll(Some(&current),cfg.translation) else { panic!("first frame is untranslated") };
        assert_eq!(shown.line_at(1000),Some(text));
        let next=Arc::new(parse_lrc("[00:02.30]<00:02.30>We can see <00:03.40>the ocean from our window"));
        assert!(next.has_words());
        let live=Lookup::Synced(next.clone());
        let Some(Lookup::Synced(corrected))=foreground.poll(Some(&live),cfg.translation) else { panic!("lost translation on live update") };
        assert_eq!(corrected.lines[0].at_ms,2300);
        assert_eq!(corrected.line_at(2300),Some(text));
        assert!(!corrected.has_words());
        assert!(foreground.poll(Some(&live),cfg.translation).is_none());
        cfg.translation.mode=0;
        let Some(Lookup::Synced(original))=foreground.poll(Some(&live),cfg.translation) else { panic!("original missing") };
        assert!(Arc::ptr_eq(&original,&next));
        assert_eq!(HTTP_SEND_COUNT.load(Ordering::Relaxed),sends);
    }
    #[test]
    fn prefetched_words_are_only_used_for_the_actual_recording() {
        let mut snap = Snapshot::default();
        snap.has_session = true;
        snap.source = "Spotify.exe".into();
        snap.artist = "Band".into();
        snap.title = "Track".into();
        snap.dur_ms = 180000;
        let mut cfg = crate::Settings::default();
        cfg.text_mode = 3;
        cfg.queue_mode = 1;
        cfg.show_text = true;
        let row=JsonObject::Parse(&HSTRING::from(r#"{"id":123,"duration":180,"trackName":"Track","artistName":"Band","syncedLyrics":"[00:01]<00:01>Hello <00:02>there"}"#)).unwrap();
        let preload = || Plan {
            mode: 1,
            started: true,
            next: Some(Next {
                title: "Track".into(),
                artist: "Band".into(),
            }),
            editions: vec![variants::edition(&row, "Track", "Band", None, true).unwrap()],
            ..Default::default()
        };
        let result = preload().tick(&snap, &cfg);
        assert!(result.recheck && result.prepared.unwrap().has_words());
        snap.dur_ms = 185000;
        assert!(preload().tick(&snap, &cfg).prepared.is_none());
        snap.dur_ms = 180000;
        snap.artist = "Other".into();
        assert!(preload().tick(&snap, &cfg).prepared.is_none());
        snap.artist = "Band".into();
        cfg.queue_mode = 0;
        assert!(preload().tick(&snap, &cfg).prepared.is_none());
    }
    #[test]
    fn opt_in_required_and_mismatches_discarded() {
        let mut p = Plan::default();
        let mut s = Snapshot::default();
        s.title = "T".into();
        s.artist = "A".into();
        s.source = "Spotify.exe".into();
        s.dur_ms = 120000;
        s.pos_ms = 117600;
        s.playing = true;
        s.has_session = true;
        let off = crate::Settings::default();
        p.tick(&s, &off);
        assert!(p.job.is_none());
        let mut on = off;
        on.queue_mode = 1;
        on.text_mode = 3;
        on.show_text = true;
        let mut t = Track::from_snapshot(&s).unwrap();
        t.priority = crate::preferred_text(&on);
        p.current = Some(t);
        p.mode = 1;
        p.started = true;
        p.checked = true;
        p.next = Some(Next {
            artist: "A".into(),
            title: "B".into(),
        });
        assert!(p.tick(&s, &on).label.unwrap().contains("A — B"));
        s.title = "Other".into();
        s.pos_ms = 0;
        let update = p.tick(&s, &on);
        assert!(update.recheck && update.prepared.is_none() && update.label.is_none());
        p.tick(&s, &off);
        assert!(p.current.is_none());
    }
    #[test]
    fn queue_open_requires_explicit_mode_and_known_closed_unowned_sidebar() {
        let next = Next { title: "Synthetic track".into(), artist: "Synthetic artist".into() };
        for mode in [0, 1, 2] {
            for owned in [false, true] {
                assert_eq!(can_open(mode, owned, Some((None, false))), mode == 2 && !owned);
                assert!(!can_open(mode, owned, None));
                assert!(!can_open(mode, owned, Some((None, true))));
                assert!(!can_open(mode, owned, Some((Some(next.clone()), false))));
                assert!(!can_open(mode, owned, Some((Some(next.clone()), true))));
            }
        }
    }
    #[test]
    fn queue_writer_is_exclusive_and_unknown_input_relinquishes_ownership() {
        assert!(unchanged_input(3, Some(3)));
        assert!(!unchanged_input(3, Some(4)));
        assert!(!unchanged_input(3, None));
        let lease = QUEUE_WRITER.try_lock().unwrap();
        assert!(QUEUE_WRITER.try_lock().is_err());
        drop(lease);
        assert!(QUEUE_WRITER.try_lock().is_ok());
    }
    #[test]
    fn uncertain_queue_action_cooldown_starts_on_lease_release() {
        static TEST_WRITER: Mutex<Option<Instant>> = Mutex::new(None);
        let stale_deadline = Instant::now() - Duration::from_secs(1);
        let mut guard = TEST_WRITER.lock().unwrap();
        *guard = Some(stale_deadline);
        let lease = WriterLease { guard, attempted: true, confirmed_closed: false };
        let released = Instant::now();
        drop(lease);
        assert!(TEST_WRITER.lock().unwrap().unwrap() >= released + Duration::from_secs(3));
        let lease = WriterLease { guard: TEST_WRITER.lock().unwrap(), attempted: true, confirmed_closed: true };
        drop(lease);
        assert!(TEST_WRITER.lock().unwrap().is_none());
    }
    #[test]
    #[ignore = "UI automation integration check against a dedicated local test window only"]
    fn queue_duplicate_controls_fixture() {
        use windows::{core::w, Win32::UI::WindowsAndMessaging::FindWindowW};
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            let hwnd = FindWindowW(None, w!("WaveBar queue ownership test fixture")).unwrap();
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            let root = uia.ElementFromHandle(hwnd).unwrap();
            assert!(visible_window(hwnd, &root));
            assert!(queue_panel(&uia, &root).is_none());
            assert!(unique_button(&uia, &root, OPEN_NAMES).is_none(), "duplicate aliases are ambiguous");
            let q = Queue::auxiliary();
            let mut opened = None;
            let _ = read_window(hwnd, 2, &q, &mut opened, |_| true, || Some(0));
            assert!(opened.is_none());
            assert!(queue_panel(&uia, &root).is_none());
            drop((uia, root));
            RoUninitialize();
        }
    }
    // Simulate user input/cancellation with an isolated time token; no real
    // input, player, media, or system sounds are needed for these fixtures.
    fn relinquish_fixture(cancel: bool) {
        use windows::{core::w, Win32::UI::WindowsAndMessaging::FindWindowW};
        static INPUT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        fn stamp() -> Option<u32> { Some(INPUT.load(Ordering::Relaxed)) }
        INPUT.store(1, Ordering::Relaxed);
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            let hwnd = FindWindowW(None, w!("WaveBar queue ownership test fixture")).unwrap();
            let q = Queue::auxiliary();
            let mut opened = None;
            let _ = read_window(hwnd, 2, &q, &mut opened, |_| true, stamp);
            let old = opened.as_ref().expect("fixture did not acquire queue");
            let (uia, root) = (old.uia.clone(), old.root.clone());
            assert!(queue_panel(&uia, &root).is_some());
            assert!(old.current_panel().is_some(), "ownership must still be valid before simulated user input/cancel");
            if cancel { q.stopped.store(true, Ordering::Release); }
            else { INPUT.store(2, Ordering::Relaxed); }
            assert!(old.current_panel().is_none(), "changed input or cancellation must invalidate ownership");
            drop(opened);
            std::thread::sleep(Duration::from_millis(330));
            assert!(queue_panel(&uia, &root).is_some(), "uncertain/user-controlled queue must not be closed");
            drop((uia, root));
            RoUninitialize();
        }
    }
    #[test]
    #[ignore = "UI automation integration check against a dedicated local test window only"]
    fn queue_relinquishes_on_input_fixture() { relinquish_fixture(false); }
    #[test]
    #[ignore = "UI automation integration check against a dedicated local test window only"]
    fn queue_relinquishes_on_cancel_fixture() { relinquish_fixture(true); }
    #[test]
    #[ignore = "UI automation integration check against a dedicated local test window only"]
    fn queue_user_owned_fixture() {
        use windows::{core::w, Win32::UI::WindowsAndMessaging::FindWindowW};
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            let hwnd = FindWindowW(None, w!("WaveBar queue ownership test fixture")).unwrap();
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            let root = uia.ElementFromHandle(hwnd).unwrap();
            assert!(queue_panel(&uia, &root).is_some(), "fixture must start open");
            let q = Queue::auxiliary();
            let mut opened = None;
            let _ = read_window(hwnd, 2, &q, &mut opened, |_| true, || Some(0));
            assert!(opened.is_none());
            assert!(queue_panel(&uia, &root).is_some(), "user-owned queue must stay open");
            drop((uia, root));
            RoUninitialize();
        }
    }
    #[test]
    #[ignore = "UI automation integration check against a dedicated local test window only"]
    fn queue_unverified_or_minimized_fixture() {
        use windows::{core::w, Win32::UI::WindowsAndMessaging::{FindWindowW, ShowWindowAsync, SW_MINIMIZE}};
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            let hwnd = FindWindowW(None, w!("WaveBar queue ownership test fixture")).unwrap();
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            let root = uia.ElementFromHandle(hwnd).unwrap();
            assert!(visible_window(hwnd, &root), "fixture must start visible");
            assert!(queue_panel(&uia, &root).is_none());
            let q = Queue::auxiliary();
            let mut opened = None;
            let _ = read_window(hwnd, 2, &q, &mut opened, |_| false, || Some(0));
            assert!(opened.is_none());
            assert!(queue_panel(&uia, &root).is_none());
            let _ = ShowWindowAsync(hwnd, SW_MINIMIZE);
            for _ in 0..30 {
                if IsIconic(hwnd).as_bool() { break; }
                std::thread::sleep(Duration::from_millis(50));
            }
            assert!(IsIconic(hwnd).as_bool(), "fixture must be minimized");
            assert!(!visible_window(hwnd, &root));
            let _ = read_window(hwnd, 2, &q, &mut opened, |_| true, || Some(0));
            assert!(opened.is_none());
            drop((uia, root));
            RoUninitialize();
        }
    }
    #[test]
    #[ignore = "UI automation integration check against a dedicated local test window only"]
    fn queue_ownership_fixture() {
        use windows::{core::w, Win32::UI::WindowsAndMessaging::FindWindowW};
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            let hwnd = FindWindowW(None, w!("WaveBar queue ownership test fixture")).unwrap();
            let q = Queue::auxiliary();
            let mut opened = None;
            let _ = read_window(hwnd, 1, &q, &mut opened, |_| true, || Some(0));
            assert!(opened.is_none());
            let lease = QUEUE_WRITER.try_lock().unwrap();
            let _ = read_window(hwnd, 2, &q, &mut opened, |_| true, || Some(0));
            assert!(opened.is_none(), "competing writer must be read only");
            drop(lease);
            let _ = read_window(hwnd, 2, &q, &mut opened, |_| true, || Some(0));
            assert!(opened.is_some(), "no owned panel");
            // Another read of an already open panel must not acquire it.
            let mut other = None;
            let _ = read_window(hwnd, 2, &q, &mut other, |_| true, || Some(0));
            assert!(other.is_none());
            let old = opened.as_ref().unwrap();
            assert!(queue_panel(&old.uia, &old.root).is_some());
            assert!(old.current_panel().is_some(), "ownership must remain valid before cleanup");
            let (uia, root) = (old.uia.clone(), old.root.clone());
            drop(opened);
            std::thread::sleep(Duration::from_millis(330));
            assert!(
                queue_panel(&uia, &root).is_none(),
                "self-opened panel left open"
            );
            drop((uia, root));
            RoUninitialize();
        }
    }

    #[test]
    #[ignore = "Read-only Spotify UI check. No network request and no clicks."]
    fn live_visible_queue() {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            let next = read_next(1, &Queue::auxiliary(), &mut None);
            RoUninitialize();
            assert!(next.is_some(), "No readable next track in open sidebar");
        }
    }
}
