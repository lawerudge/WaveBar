use std::sync::{
    atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::*;

const NONE: u32 = u32::MAX;

struct Shared {
    stopped: AtomicBool,
    current: AtomicU32,
    connected: AtomicBool,
    wheel: AtomicI32,
    requested: AtomicU32,
    step: AtomicU32,
    last_nonzero: AtomicU32,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            stopped: AtomicBool::new(false),
            current: AtomicU32::new(NONE),
            connected: AtomicBool::new(false),
            wheel: AtomicI32::new(0),
            requested: AtomicU32::new(NONE),
            step: AtomicU32::new(1),
            last_nonzero: AtomicU32::new(50),
        }
    }
}

/// Use a supported player's native slider when available, or its own audio session.
/// All platform calls stay off the window thread.
#[derive(Default)]
pub struct Controller {
    source: String,
    shared: Option<Arc<Shared>>,
    // The last confirmed value is a display hint, never a command to a new session.
    cached: Option<(String, u32, u32)>,
    wheel_remainder: i32,
}

impl Controller {
    /// Exercise the same request queue as the player without starting an audio worker.
    #[cfg(test)]
    pub(crate) fn simulated(percent: u32) -> Self {
        let shared = Shared::default();
        shared.current.store(percent.min(100), Ordering::Release);
        shared.connected.store(true, Ordering::Release);
        Self {
            shared: Some(Arc::new(shared)),
            source: String::new(),
            cached: None,
            wheel_remainder: 0,
        }
    }

    pub fn follow(&mut self, source: &str) {
        if self.source == source && (source.is_empty() || self.listening()) {
            return;
        }
        // Let the last action finish even if the pointer leaves the card.
        if source.is_empty() && self.pending() {
            return;
        }
        self.stop();
        self.source = source.to_owned();
        if source.is_empty() {
            return;
        }
        let shared = Arc::new(Shared::default());
        let worker = shared.clone();
        let name = crate::dynamics::player_key(source);
        if let Some((_, value, step)) = self.cached.as_ref().filter(|(key, _, _)| key == &name) {
            shared.current.store(*value, Ordering::Release);
            shared.step.store(*step, Ordering::Release);
            if *value > 0 {
                shared.last_nonzero.store(*value, Ordering::Release);
            }
        }
        if std::thread::Builder::new()
            .name("WaveBar volume".into())
            .spawn(move || {
                if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok() {
                    listen(&name, &worker);
                    unsafe {
                        RoUninitialize();
                    }
                }
                worker.stopped.store(true, Ordering::Release);
            })
            .is_ok()
        {
            self.shared = Some(shared);
        }
    }

    pub fn value(&self) -> Option<u32> {
        let shared = self.shared.as_ref()?;
        let requested = shared.requested.load(Ordering::Acquire);
        let value = if requested == NONE {
            shared.current.load(Ordering::Acquire)
        } else {
            requested
        };
        (value <= 100).then_some(value)
    }

    pub fn set(&self, value: u32) -> bool {
        let Some(shared) = &self.shared else {
            return false;
        };
        if shared.stopped.load(Ordering::Acquire) {
            return false;
        }
        shared.wheel.store(0, Ordering::Release);
        let step = shared.step.load(Ordering::Acquire).max(1);
        let value = ((value.min(100) + step / 2) / step * step).min(100);
        // Preserve the most recent request, including a reversal to the
        // previous reading while an earlier native write is in flight.
        if shared.connected.load(Ordering::Acquire)
            && shared.requested.load(Ordering::Acquire) == NONE
            && shared.current.load(Ordering::Acquire) == value
        {
            return true;
        }
        shared.requested.store(value, Ordering::Release);
        if value > 0 {
            shared.last_nonzero.store(value, Ordering::Release);
        }
        true
    }

    pub fn listening(&self) -> bool {
        self.shared
            .as_ref()
            .is_some_and(|s| !s.stopped.load(Ordering::Acquire))
    }

    pub fn pending(&self) -> bool {
        self.shared.as_ref().is_some_and(|s| {
            !s.stopped.load(Ordering::Acquire)
                && (s.requested.load(Ordering::Acquire) != NONE
                    || s.wheel.load(Ordering::Acquire) != 0)
        })
    }

    pub fn turn(&mut self, delta: i16) -> bool {
        let Some(shared) = &self.shared else {
            return false;
        };
        self.wheel_remainder += i32::from(delta);
        let ticks = self.wheel_remainder / 120;
        self.wheel_remainder %= 120;
        if ticks == 0 {
            return false;
        }
        if let Some(volume) = self.value() {
            let step = shared.step.load(Ordering::Acquire).max(2) as i32;
            return self.set((volume as i32 + ticks * step).clamp(0, 100) as u32);
        }
        // Never guess a system or starting volume. Resolve relative steps on the first read.
        shared.wheel.fetch_add(ticks, Ordering::AcqRel);
        true
    }

    pub fn toggle_mute(&self) -> bool {
        let Some(value) = self.value() else {
            return false;
        };
        if value != 0 {
            return self.set(0);
        }
        let Some(shared) = &self.shared else {
            return false;
        };
        self.set(shared.last_nonzero.load(Ordering::Acquire).max(1))
    }

    pub fn stop(&mut self) {
        if let Some(shared) = self.shared.take() {
            shared.stopped.store(true, Ordering::Release);
            let value = shared.current.load(Ordering::Acquire);
            if value <= 100 && !self.source.is_empty() {
                self.cached = Some((
                    crate::dynamics::player_key(&self.source),
                    value,
                    shared.step.load(Ordering::Acquire),
                ));
            }
        }
        self.source.clear();
        self.wheel_remainder = 0;
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.stop();
    }
}

fn supports_native(name: &str) -> bool {
    matches!(name, "spotify" | "yandexmusic")
}

fn volume_label(name: &str) -> bool {
    matches!(
        name.trim().to_lowercase().trim_end_matches(
            |c: char| c.is_numeric() || matches!(c, '%' | ' ' | ':' | ',' | '٫' | '٪')
        ),
        "change volume"
            | "volume"
            | "volume slider"
            | "volume control"
            | "adjust volume"
            | "изменение громкости"
            | "громкость"
            | "изменить громкость"
            | "уровень громкости"
            | "регулятор громкости"
            | "громкость воспроизведения"
            | "изменить уровень громкости"
            | "настройка громкости"
            | "регулировка громкости"
            | "ползунок громкости"
            | "громкость плеера"
            | "zmień głośność"
            | "głośność"
            | "зміна гучності"
            | "гучність"
            | "lautstärke ändern"
            | "lautstärke"
            | "调整音量"
            | "更改音量"
            | "音量"
            | "वॉल्यूम बदलें"
            | "वॉल्यूम"
            | "cambiar volumen"
            | "cambiar el volumen"
            | "volumen"
            | "modifier le volume"
            | "volume sonore"
            | "تغيير مستوى الصوت"
            | "مستوى الصوت"
    )
}

struct Range {
    min: f64,
    max: f64,
}

impl Range {
    fn new(min: f64, max: f64) -> Option<Self> {
        (min.is_finite() && max.is_finite() && max > min && (max - min).is_finite())
            .then_some(Self { min, max })
    }
    fn value(&self, raw: f64) -> Option<u32> {
        raw.is_finite().then(|| {
            (((raw - self.min) / (self.max - self.min)).clamp(0.0, 1.0) * 100.0).round() as u32
        })
    }
    fn raw(&self, percent: u32) -> f64 {
        self.min + (self.max - self.min) * percent.min(100) as f64 / 100.0
    }
    fn step(&self, raw: f64) -> u32 {
        if raw.is_finite() && raw > 0.0 {
            (100.0 * raw / (self.max - self.min))
                .round()
                .clamp(1.0, 100.0) as u32
        } else {
            1
        }
    }
}

struct NativeSlider {
    control: IUIAutomationRangeValuePattern,
    range: Range,
    step: u32,
}

impl NativeSlider {
    unsafe fn value(&self) -> Option<u32> {
        self.range.value(self.control.CurrentValue().ok()?)
    }

    unsafe fn set(&self, percent: u32, shared: &Shared) -> Option<u32> {
        adjust_native(
            percent,
            self.step,
            || self.value(),
            || self.control.SetValue(self.range.raw(percent)).is_ok(),
            || {
                !shared.stopped.load(Ordering::Acquire)
                    && shared.requested.load(Ordering::Acquire) == percent
            },
            || std::thread::sleep(Duration::from_millis(55)),
        )
    }
}

/// Some Chromium sliders interpret SetValue as one increment or decrement,
/// with a delayed acknowledgement. Continue toward the requested value using
/// confirmed readings. A valid but quantized value is never a disconnection.
fn adjust_native(
    percent: u32,
    step: u32,
    mut read: impl FnMut() -> Option<u32>,
    mut write: impl FnMut() -> bool,
    mut still_requested: impl FnMut() -> bool,
    mut wait: impl FnMut(),
) -> Option<u32> {
    let mut actual = read()?;
    let tolerance = if percent == 0 || percent == 100 {
        0
    } else {
        (step / 2).max(1)
    };
    let mut stalled = 0;
    // The usual Spotify step is ten percentage points. Bound the total
    // number of writes in case a provider continuously misreports its state.
    for _ in 0..12 {
        if actual.abs_diff(percent) <= tolerance || !still_requested() {
            return Some(actual);
        }
        let previous = actual;
        if !write() {
            return read();
        }
        let mut last = None;
        for _ in 0..18 {
            wait();
            let value = read();
            // The accessibility provider may republish intermediate values.
            // Wait for two matching readings after it first moves.
            if value.is_some_and(|v| v != previous) && value == last {
                last = value;
                break;
            }
            last = value;
        }
        actual = last?;
        if actual.abs_diff(percent) >= previous.abs_diff(percent) {
            // Chromium can acknowledge an action without moving the slider.
            // Retry once, unless the requested value lies between two steps.
            if (previous > percent && actual < percent) || (previous < percent && actual > percent)
            {
                return Some(actual);
            }
            stalled += 1;
            if stalled >= 2 {
                return Some(actual);
            }
        } else {
            stalled = 0;
        }
    }
    Some(actual)
}

/// Search the running player's own window, and only a writable volume slider.
/// The progress slider and controls belonging to other processes are excluded.
unsafe fn native_slider(name: &str) -> Option<NativeSlider> {
    let hwnd = crate::player_window::find(name)?;
    let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
    let root = uia.ElementFromHandle(hwnd).ok()?;
    let condition = uia
        .CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_SliderControlTypeId.0),
        )
        .ok()?;
    let sliders = root.FindAll(TreeScope_Descendants, &condition).ok()?;
    for index in 0..sliders.Length().ok()? {
        let Ok(slider) = sliders.GetElement(index) else {
            continue;
        };
        let label = slider
            .CurrentName()
            .map(|name| name.to_string())
            .unwrap_or_default();
        let automation_id = slider
            .CurrentAutomationId()
            .map(|id| id.to_string().to_lowercase())
            .unwrap_or_default();
        if !volume_label(&label)
            && !matches!(
                automation_id.as_str(),
                "volume"
                    | "volume-slider"
                    | "volumeslider"
                    | "playerbar_volume_slider"
                    | "volume-range"
                    | "volume-control"
                    | "player-volume"
                    | "volume-bar"
            )
        {
            continue;
        }
        if slider
            .CurrentIsEnabled()
            .map(|v| !v.as_bool())
            .unwrap_or(true)
        {
            continue;
        }
        let Ok(control) =
            slider.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId)
        else {
            continue;
        };
        if control
            .CurrentIsReadOnly()
            .map(|v| v.as_bool())
            .unwrap_or(true)
        {
            continue;
        }
        let Some(range) = control
            .CurrentMinimum()
            .ok()
            .zip(control.CurrentMaximum().ok())
            .and_then(|(min, max)| Range::new(min, max))
        else {
            continue;
        };
        let step = range.step(control.CurrentSmallChange().unwrap_or(0.0));
        let item = NativeSlider {
            control,
            range,
            step,
        };
        if item.value().is_some() {
            return Some(item);
        }
    }
    None
}

struct Session {
    control: ISimpleAudioVolume,
    active: bool,
    #[cfg(test)]
    pid: u32,
}

unsafe fn sessions_for(name: &str) -> Option<Vec<Session>> {
    let enumerator: IMMDeviceEnumerator =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
    let outputs = enumerator
        .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
        .ok()?;
    let mut matched = Vec::new();
    for i in 0..outputs.GetCount().ok()? {
        let Ok(device) = outputs.Item(i) else {
            continue;
        };
        let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            continue;
        };
        let Ok(sessions) = manager.GetSessionEnumerator() else {
            continue;
        };
        for j in 0..sessions.GetCount().unwrap_or(0) {
            let Ok(session) = sessions.GetSession(j) else {
                continue;
            };
            let Ok(state) = session.GetState() else {
                continue;
            };
            if state == AudioSessionStateExpired {
                continue;
            }
            let Ok(control) = session.cast::<IAudioSessionControl2>() else {
                continue;
            };
            // S_OK means it is a system-sounds session; reject those explicitly.
            if control.IsSystemSoundsSession() == windows::Win32::Foundation::S_OK {
                continue;
            }
            let Ok(pid) = control.GetProcessId() else {
                continue;
            };
            if !crate::dynamics::matches_player(pid, name) {
                continue;
            }
            if let Ok(control) = session.cast::<ISimpleAudioVolume>() {
                matched.push(Session {
                    control,
                    active: state == AudioSessionStateActive,
                    #[cfg(test)]
                    pid,
                });
            }
        }
    }
    matched.sort_by_key(|session| !session.active);
    Some(matched)
}

enum Target {
    Native(NativeSlider),
    Sessions(Vec<Session>),
}

impl Target {
    unsafe fn value(&self) -> Option<u32> {
        match self {
            Self::Native(slider) => slider.value(),
            Self::Sessions(sessions) => sessions.iter().find_map(|session| {
                let master = session.control.GetMasterVolume().ok()?;
                let muted = session.control.GetMute().ok()?.as_bool();
                if !master.is_finite() {
                    return None;
                }
                Some(if muted {
                    0
                } else {
                    (master.clamp(0.0, 1.0) * 100.0).round() as u32
                })
            }),
        }
    }

    unsafe fn set(&self, value: u32, shared: &Shared) -> Option<u32> {
        match self {
            Self::Native(slider) => slider.set(value, shared),
            Self::Sessions(sessions) => {
                let mut applied = false;
                for session in sessions {
                    if shared.stopped.load(Ordering::Acquire) {
                        break;
                    }
                    if session
                        .control
                        .SetMasterVolume(value as f32 / 100.0, std::ptr::null())
                        .is_ok()
                    {
                        applied = true;
                        if value > 0 {
                            let _ = session.control.SetMute(false, std::ptr::null());
                        }
                    }
                }
                if applied {
                    self.value()
                } else {
                    None
                }
            }
        }
    }
}

// No master endpoint fallback. A missing provider means retry the same player.
fn find_target(name: &str, native: bool) -> Option<Target> {
    if native && supports_native(name) {
        if let Some(slider) = unsafe { native_slider(name) } {
            return Some(Target::Native(slider));
        }
    }
    if name == "spotify" {
        return None;
    }
    unsafe { sessions_for(name) }
        .filter(|sessions| !sessions.is_empty())
        .map(Target::Sessions)
}

fn publish(shared: &Shared, reading: Option<u32>, request: u32, confirmed: bool) {
    shared.connected.store(reading.is_some(), Ordering::Release);
    if let Some(value) = reading {
        shared.current.store(value, Ordering::Release);
        if value > 0 {
            shared.last_nonzero.store(value, Ordering::Release);
        }
        let ticks = shared.wheel.swap(0, Ordering::AcqRel);
        if ticks != 0 && request == NONE {
            let step = shared.step.load(Ordering::Acquire).max(2) as i32;
            let goal = (value as i32 + ticks.saturating_mul(step).clamp(-100, 100)).clamp(0, 100);
            let _ = shared.requested.compare_exchange(
                NONE,
                goal as u32,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }
    if confirmed && request <= 100 {
        let _ =
            shared
                .requested
                .compare_exchange(request, NONE, Ordering::AcqRel, Ordering::Acquire);
    }
}

fn listen(name: &str, shared: &Shared) {
    let mut target: Option<Target> = None;
    let mut refresh = Instant::now();
    let mut native_retry = refresh;
    let mut pending_since = None;
    let mut previous = NONE;
    while !shared.stopped.load(Ordering::Acquire) {
        let request = shared.requested.load(Ordering::Acquire);
        let now = Instant::now();
        if request != previous {
            if target.is_none() {
                refresh = now;
            }
            pending_since = None;
            previous = request;
        }
        if request <= 100 || shared.wheel.load(Ordering::Acquire) != 0 {
            if pending_since.get_or_insert(now).elapsed() >= Duration::from_secs(30) {
                // Do not replay a stale command much later, e.g. after sleep.
                let _ = shared.requested.compare_exchange(
                    request,
                    NONE,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
                shared.wheel.store(0, Ordering::Release);
                pending_since = None;
                continue;
            }
        } else {
            pending_since = None;
        }
        if now >= refresh {
            // A temporary enumeration failure must not discard a healthy handle.
            // Do not jump between the app and mixer scales during one gesture.
            let probe_native = now >= native_retry && !matches!(target, Some(Target::Sessions(_)));
            if let Some(fresh) = find_target(name, probe_native) {
                let step = match &fresh {
                    Target::Native(s) => s.step,
                    _ => 1,
                };
                shared.step.store(step, Ordering::Release);
                target = Some(fresh);
            }
            refresh = Instant::now()
                + if target.is_some() {
                    Duration::from_secs(3)
                } else {
                    Duration::from_millis(450)
                };
        }
        let current = target.as_ref().and_then(|t| unsafe {
            if request <= 100 && !shared.stopped.load(Ordering::Acquire) {
                t.set(request, shared)
            } else {
                t.value()
            }
        });
        let tolerance = if request == 0 || request == 100 {
            0
        } else {
            (shared.step.load(Ordering::Acquire) / 2).max(1)
        };
        let confirmed =
            request == NONE || current.is_some_and(|v| v.abs_diff(request) <= tolerance);
        publish(shared, current, request, confirmed);
        if target.is_some()
            && (current.is_none()
                || (!confirmed && shared.requested.load(Ordering::Acquire) == request))
        {
            // Reacquire a replaced control, even if the track has not changed.
            if name != "spotify" && matches!(target, Some(Target::Native(_))) {
                native_retry = Instant::now() + Duration::from_secs(6);
            }
            target = None;
            refresh = Instant::now() + Duration::from_millis(180);
        }
        std::thread::sleep(Duration::from_millis(75));
    }
}

pub fn slider_value(x: i32, left: i32, width: i32) -> u32 {
    (((x - left) as f32 / width.max(1) as f32).clamp(0.0, 1.0) * 100.0).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_clamps_and_scales_to_percentage() {
        assert_eq!(slider_value(-100, 25, 100), 0);
        assert_eq!(slider_value(75, 25, 100), 50);
        assert_eq!(slider_value(500, 25, 100), 100);
    }
    #[test]
    fn supported_player_range_and_matching_are_scoped() {
        for name in ["spotify", "yandexmusic"] {
            assert!(supports_native(name));
        }
        for name in ["chrome", "system", "vlc"] {
            assert!(!supports_native(name));
        }
        assert!(volume_label("Изменить громкость"));
        assert!(volume_label("Volume slider"));
        assert!(!volume_label("Playback position"));
        assert!(!volume_label("Изменение позиции трека"));
        for max in [1.0, 100.0] {
            let range = Range::new(0.0, max).unwrap();
            assert_eq!(range.value(range.raw(47)), Some(47));
            assert_eq!(range.step(max / 10.0), 10);
        }
        assert!(Range::new(1.0, 1.0).is_none());
    }
    #[test]
    fn native_incremental_slider_keeps_working_after_quantized_write() {
        use std::cell::Cell;
        let position = Cell::new(40u32);
        let pending = Cell::new(None::<u32>);
        let writes = Cell::new(0);
        let adjust = |goal| {
            adjust_native(
                goal,
                10,
                || Some(position.get()),
                || {
                    // Chromium acknowledges one native step after a delay.
                    writes.set(writes.get() + 1);
                    pending.set(Some(if goal > position.get() {
                        (position.get() + 10).min(100)
                    } else {
                        position.get().saturating_sub(10)
                    }));
                    true
                },
                || true,
                || {
                    if let Some(value) = pending.take() {
                        position.set(value);
                    }
                },
            )
        };
        assert_eq!(adjust(65), Some(60));
        assert_eq!(adjust(20), Some(20));
        let before = writes.get();
        assert_eq!(adjust(20), Some(20));
        assert_eq!(writes.get(), before);
        // A provider that reports a valid unchanged value is still connected.
        assert_eq!(
            adjust_native(75, 10, || Some(20), || true, || true, || {}),
            Some(20)
        );
    }

    #[test]
    fn native_drag_reversal_and_duplicate_release_do_not_repeat_old_writes() {
        use std::cell::Cell;
        let volume = Controller::simulated(40);
        let shared = volume.shared.as_ref().unwrap();
        assert!(volume.set(40));
        assert_eq!(shared.requested.load(Ordering::Acquire), NONE);
        assert!(volume.set(80));
        assert!(volume.set(40)); // reverse while 80 is still in flight
        assert_eq!(shared.requested.load(Ordering::Acquire), 40);
        let writes = Cell::new(0);
        let pos = Cell::new(40u32);
        let actual = adjust_native(
            80,
            10,
            || Some(pos.get()),
            || {
                writes.set(writes.get() + 1);
                pos.set(50);
                true
            },
            || writes.get() == 0,
            || {},
        );
        assert_eq!(actual, Some(50));
        assert_eq!(writes.get(), 1);
    }

    #[test]
    fn regression32_pause_allows_a_request_during_reconnection() {
        let volume = Controller::simulated(42);
        let shared = volume.shared.as_ref().unwrap();
        shared.current.store(NONE, Ordering::Release);
        assert!(volume.set(27));
        assert_eq!(volume.value(), Some(27));
        assert!(volume.set(64));
        assert_eq!(volume.value(), Some(64));
    }

    #[test]
    fn reconnect_keeps_display_and_last_request_only() {
        let mut v = Controller::simulated(40);
        let s = v.shared.as_ref().unwrap().clone();
        publish(&s, None, NONE, false);
        assert_eq!(v.value(), Some(40));
        assert!(v.set(60));
        assert!(v.set(35));
        publish(&s, None, 60, false);
        publish(&s, Some(60), 60, true);
        assert_eq!(v.value(), Some(35));
        publish(&s, Some(35), 35, true);
        assert!(!v.pending());
        s.current.store(NONE, Ordering::Release);
        assert!(v.turn(-120));
        publish(&s, Some(35), NONE, true);
        assert_eq!(v.value(), Some(33));
        v.stop();
        assert_eq!(v.value(), None);
    }

    #[test]
    fn unavailable_mixer_has_no_fallback() {
        let volume = Controller::default();
        assert_eq!(volume.value(), None);
        assert!(!volume.set(30));
    }

    #[test]
    #[ignore = "Checks the running Spotify slider and restores its starting volume"]
    fn spotify_volume_round_trip() {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            struct Apartment;
            impl Drop for Apartment {
                fn drop(&mut self) {
                    unsafe {
                        RoUninitialize();
                    }
                }
            }
            let _apartment = Apartment;
            let native = native_slider("spotify").expect("Spotify slider unavailable");
            let original = native.value().expect("Spotify value unavailable");
            let mut controller = Controller::default();
            controller.follow("Spotify.exe");
            let wait_for = |condition: &dyn Fn() -> bool| {
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(8) {
                    if condition() {
                        return true;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                false
            };
            assert!(wait_for(&|| controller.value() == Some(original)));
            let shared = controller.shared.as_ref().unwrap();
            let step = shared.step.load(Ordering::Acquire);
            let start = original;
            let mut results = Vec::new();
            let lower = original.saturating_sub(20);
            let intermediate = original.saturating_sub(10);
            for goal in [lower, intermediate, start] {
                assert!(controller.set(goal));
                let ok = wait_for(&|| shared.requested.load(Ordering::Acquire) == NONE);
                let value = controller.value();
                let actual = native_slider("spotify").and_then(|s| s.value());
                println!("asked {goal}, card {value:?}, Spotify {actual:?}, confirmed {ok}");
                std::thread::sleep(Duration::from_millis(300));
                results.push(
                    ok && value.is_some_and(|v| v.abs_diff(goal) <= (step / 2).max(1))
                        && actual == value,
                );
            }
            controller.stop();
            controller.follow("Spotify.exe");
            assert!(wait_for(&|| controller
                .shared
                .as_ref()
                .unwrap()
                .connected
                .load(Ordering::Acquire)));
            assert_eq!(controller.value(), Some(original));
            controller.stop();
            assert!(results.into_iter().all(|ok| ok));
        }
    }

    #[test]
    #[ignore = "Run a copy of the test executable named Yandex Music.exe to verify its isolated Windows audio session"]
    fn yandex_compatible_session_volume_round_trip() {
        use windows::core::GUID;
        use windows::Win32::System::Com::CoTaskMemFree;

        assert_eq!(
            crate::dynamics::player_key(std::env::current_exe().unwrap().to_str().unwrap()),
            "yandexmusic"
        );
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            struct Apartment;
            impl Drop for Apartment {
                fn drop(&mut self) {
                    unsafe {
                        RoUninitialize();
                    }
                }
            }
            let _apartment = Apartment;
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let device = devices
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .unwrap();
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).unwrap();
            let format = client.GetMixFormat().unwrap();
            let guid = GUID::from_u128(
                0x696b58a6_6be5_4fac_96b2_000000000000u128 | std::process::id() as u128,
            );
            let initialized = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_NOPERSIST,
                1_000_000,
                0,
                format,
                Some(&guid),
            );
            CoTaskMemFree(Some(format.cast()));
            initialized.unwrap();
            let render: IAudioRenderClient = client.GetService().unwrap();
            let frames = client.GetBufferSize().unwrap();
            let _ = render.GetBuffer(frames).unwrap();
            render
                .ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)
                .unwrap();
            client.Start().unwrap();
            struct Running(IAudioClient);
            impl Drop for Running {
                fn drop(&mut self) {
                    unsafe {
                        let _ = self.0.Stop();
                    }
                }
            }
            let _running = Running(client.clone());
            let volume: ISimpleAudioVolume = client.GetService().unwrap();
            volume.SetMasterVolume(0.40, std::ptr::null()).unwrap();
            let wait_until = |condition: &dyn Fn() -> bool| {
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(5) {
                    if condition() {
                        return true;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                false
            };
            // If another matching real player is present, exit before using its volume.
            assert!(
                wait_until(&|| sessions_for("yandexmusic").is_some_and(|sessions| {
                    !sessions.is_empty()
                        && sessions
                            .iter()
                            .all(|session| session.pid == std::process::id())
                })),
                "isolated Yandex-compatible audio session unavailable"
            );
            let mut controller = Controller::default();
            controller.follow("com.squirrel.YandexMusic.YandexMusic");
            assert!(wait_until(&|| controller.value() == Some(40)));
            client.Stop().unwrap();
            assert!(controller.turn(120));
            assert!(wait_until(&|| volume
                .GetMasterVolume()
                .is_ok_and(|v| (v - 0.42).abs() < 0.01)));
            for goal in [13, 77, 5, 85, 22, 55] {
                assert!(controller.set(goal));
            }
            assert!(wait_until(&|| volume
                .GetMasterVolume()
                .is_ok_and(|v| (v - 0.55).abs() < 0.01)));
            assert!(controller.toggle_mute());
            assert!(wait_until(&|| volume
                .GetMasterVolume()
                .is_ok_and(|v| v < 0.01)));
            assert!(controller.toggle_mute());
            assert!(wait_until(&|| volume
                .GetMasterVolume()
                .is_ok_and(|v| (v - 0.55).abs() < 0.01)));
            assert!(controller.set(40));
            assert!(wait_until(&|| volume
                .GetMasterVolume()
                .is_ok_and(|v| (v - 0.40).abs() < 0.01)));
            controller.stop();
        }
    }
}
