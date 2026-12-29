//! Taskbar discovery and monitor-local placement. All native rectangles use physical pixels;
//! user offsets use 96-DPI logical pixels and are converted once at the boundary.

use std::sync::Arc;
#[path="game_surface.rs"] mod game_windows;
pub(crate) use game_windows::{game_surface,restore_order,still_foreground,GameSurface,configure_game_focus,WM_GAME_FOREGROUND,take_game_focus_message};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Anchor {
    #[default]
    Tray = 0,
    Left = 1,
    Center = 2,
    Right = 3,
}

impl Anchor {
    pub fn from_u32(value: u32) -> Self {
        match value {
            1 => Self::Left,
            2 => Self::Center,
            3 => Self::Right,
            _ => Self::Tray,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    pub anchor: Anchor,
    /// Positive values move right; negative values move left, in logical pixels.
    pub offset_x: i32,
    /// Positive values move up; negative values move down, in logical pixels.
    pub offset_y: i32,
}

#[derive(Clone, Debug)]
pub struct Taskbar {
    pub hwnd: HWND,
    /// A registry-safe stable hash of the monitor device interface, with adapter-name fallback.
    pub id: String,
    pub primary: bool,
    pub rect: RECT,
    pub client: RECT,
    pub monitor: RECT,
    pub start_left: Option<i32>,
    pub tray_left: Option<i32>,
    // Visible shell controls in taskbar-client physical pixels. None = not
    // measured (Explorer is starting/restarting), never evidence of free space.
    pub occupied: Option<Arc<[(i32,i32)]>>,
    pub dpi: u32,
    pub refresh_hz: u32,
    pub visible: bool,
}

/// One verified contiguous lane in taskbar-client coordinates. No drawing or
/// hit-test region may extend beyond it, even while the old frame animates out.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct StripLane { pub x0:i32, pub x1:i32, pub y0:i32, pub y1:i32 }
impl StripLane {
    pub fn width(self)->i32 {self.x1-self.x0}
    pub fn height(self)->i32 {self.y1-self.y0}
    pub fn fit(self,p:POINT,w:i32,h:i32)->POINT {
        POINT{x:p.x.clamp(self.x0,(self.x1-w).max(self.x0)),y:p.y.clamp(self.y0,(self.y1-h).max(self.y0))}
    }
}

impl Taskbar {
    /// Select a gap by the saved anchor, never by lyric length. Within a gap a
    /// left/right anchor keeps its leading/trailing edge and grows *away*
    /// from it; a drag into a shell control snaps to its nearest free side.
    pub fn manual_lane(&self, placement:Placement)->Option<StripLane> {
        let spans=self.occupied.as_ref()?;
        let w=self.client.right-self.client.left;
        let h=self.client.bottom-self.client.top;
        if w<1||h<1||!self.horizontal(){return None;}
        let x0=(self.monitor.left-self.rect.left).clamp(0,w);
        let x1=(self.monitor.right-self.rect.left).clamp(0,w).min(self.tray_left.unwrap_or(w).clamp(0,w));
        let y0=(self.monitor.top-self.rect.top).clamp(0,h);
        let y1=(self.monitor.bottom-self.rect.top).clamp(0,h);
        if x1<=x0||y1<=y0{return None;}
        // Native snapshots are sorted, overlapping controls normalized. Keep
        // a small click margin around clickable shell elements, in physical px.
        let margin=logical_px(3,self.dpi);
        let mut start=x0;
        let mut best:Option<(i32,i32,i32,i32)>=None;
        let anchor_pixel=self.position(1,1,placement).x-self.client.left;
        let right=matches!(placement.anchor,Anchor::Tray|Anchor::Right);
        let pivot=anchor_pixel+i32::from(right); // a right anchor is exclusive.
        let min_space=logical_px(12,self.dpi); // don't settle between adjacent task buttons.
        let mut consider=|a:i32,b:i32| {
            if b-a<min_space{return;}
            let distance=(a-pivot).max(pivot-b).max(0);
            let tie=if right {-a}else{a};
            if best.is_none_or(|(d,t,_,_)|(distance,tie)<(d,t)) {best=Some((distance,tie,a,b));}
        };
        for &(lo,hi) in spans.iter() {
            if hi<=x0||lo>=x1||hi<=lo {continue;}
            let a=lo.saturating_sub(margin).clamp(x0,x1);
            let b=hi.saturating_add(margin).clamp(x0,x1);
            if start<a {consider(start,a);}
            start=start.max(b);
        }
        consider(start,x1);
        let (_,_,mut a,mut b)=best?;
        if a<pivot && pivot<b {
            if placement.anchor==Anchor::Left {a=pivot;}
            if right {b=pivot;}
        }
        (b>a).then_some(StripLane{x0:self.client.left+a,x1:self.client.left+b,
            y0:self.client.top+y0,y1:self.client.top+y1})
    }

    pub fn horizontal(&self) -> bool {
        self.rect.right - self.rect.left >= self.rect.bottom - self.rect.top
    }

    /// Convert a drag from client pixels to the nearest useful anchor. Keep
    /// the width at grab time so a lyric change cannot switch anchors mid-drag.
    pub fn dragged(&self, left: i32, width: i32) -> Placement {
        let w = (self.client.right - self.client.left).max(1);
        let edge = self.tray_left.filter(|x| (1..=w).contains(x)).unwrap_or(w);
        let width = width.clamp(1, edge);
        let x = left.clamp(0, edge - width);
        let margin = logical_px(2, self.dpi);
        let start = self.start_left.unwrap_or(w / 3);
        let (anchor, delta) = if x + width / 2 >= w / 2 || x + width == edge {
            (Anchor::Tray, x + width + margin - edge)
        } else if start > logical_px(48, self.dpi) && x + width > start - logical_px(10, self.dpi) {
            // The pointer is travelling across the pinned buttons. Do not
            // crop the moving strip against the now-behind Start boundary.
            (Anchor::Center, x - (w - width) / 2)
        } else {
            (Anchor::Left, x - margin)
        };
        Placement { anchor, offset_x: (delta as f64 * 96. / self.dpi.max(1) as f64).round() as i32, offset_y: 0 }
    }

    /// Keep a left-docked strip inside the empty lane, even while resizing.
    pub fn strip_limit(&self, placement: Placement) -> i32 {
        let w = (self.client.right - self.client.left).max(1);
        if placement.anchor == Anchor::Tray {
            let right = self.position(1, 1, placement).x - self.client.left + 1;
            let button_end=self.start_left.map(|left| {
                // Both edges come from the same existing asynchronous Start probe.
                // Use one button-height only when that cached rectangle has expired.
                start_button::right(self.hwnd,w,left).unwrap_or_else(||
                    left+(self.client.bottom-self.client.top).max(1))
            });
            return right_lane_limit(w,right,button_end,logical_px(10,self.dpi));
        }
        if placement.anchor != Anchor::Left { return (w * 3 / 4).max(1); }
        let x = self.position(1, 1, placement).x - self.client.left;
        let edge = match self.start_left {
            Some(left) if left > logical_px(48, self.dpi) => left,
            // Classic left-aligned shell has no empty lane before Start.
            Some(_) => return (w * 3 / 4).max(1),
            None => w / 3,
        };
        // An explicitly left-anchored widget can start to the right of Start:
        // its open lane ends at the tray, not at an icon behind it.
        if x>=edge && self.start_left.is_some(){
            return (self.tray_left.unwrap_or(w)-x-logical_px(2,self.dpi)).clamp(1,(w*3/4).max(1));
        }
        (edge - logical_px(10, self.dpi) - x).max(1)
    }

    pub fn position(&self, width: i32, height: i32, placement: Placement) -> POINT {
        let (x, y) = position_in_client(
            self.client.right - self.client.left,
            self.client.bottom - self.client.top,
            width,
            height,
            self.tray_left,
            self.dpi,
            placement,
        );
        POINT { x: self.client.left + x, y: self.client.top + y }
    }

    /// Reuse the horizontal anchor and keep the overlay inside the physical monitor.
    /// The small inward gap makes the widget readable above the game's screen edge.
    pub fn game_position(&self, width: i32, height: i32, placement: Placement) -> POINT {
        let w = self.monitor.right - self.monitor.left;
        let h = self.monitor.bottom - self.monitor.top;
        let margin = logical_px(8, self.dpi);
        let x = position_in_client(w, h, width, height, self.tray_left, self.dpi, placement).0;
        let bottom = self.rect.top >= (self.monitor.top + self.monitor.bottom) / 2;
        let y = if bottom { h - height - margin } else { margin };
        POINT {
            x: self.monitor.left + x,
            y: self.monitor.top + (y - logical_px(placement.offset_y, self.dpi)).clamp(0, (h - height).max(0)),
        }
    }

    pub fn card_position(&self, origin: POINT, width: i32, height: i32, placement: Placement) -> POINT {
        let margin = logical_px(8, self.dpi);
        let min_x = self.monitor.left + margin;
        let max_x = self.monitor.right - width - margin;
        let x = origin.x + self.position(width, 0, placement).x;
        let gap = logical_px(4, self.dpi);
        let above = self.rect.top >= (self.monitor.top + self.monitor.bottom) / 2;
        let y = if above { self.rect.top - height - gap } else { self.rect.bottom + gap };
        POINT {
            x: x.clamp(min_x, max_x.max(min_x)),
            y: y.clamp(self.monitor.top, (self.monitor.bottom - height).max(self.monitor.top)),
        }
    }
}

fn right_lane_limit(w:i32,right:i32,start_right:Option<i32>,gap:i32)->i32 {
    let free=start_right.filter(|end|right>*end+gap).map_or(right,|end|right-end-gap);
    free.min(w*3/4).max(1)
}

// X has a rebased display zero. Registry values, monitor geometry and drag
// results always use the original coordinate, so upgrades never move a strip.
pub(crate) const DEFAULT_X:i32=-2;
pub(crate) fn clamp_x(x:i32)->i32 { x.clamp(-32000,32000) }
pub(crate) fn display_x(stored:i32)->i32 { stored.saturating_sub(DEFAULT_X) }
pub(crate) fn stored_x(displayed:i32)->i32 { clamp_x(displayed.saturating_add(DEFAULT_X)) }
pub(crate) fn load_x(saved:Option<u32>,legacy:Option<u32>)->i32 {
    clamp_x(saved.map(|v|v as i32)
        .or_else(||legacy.map(|v|(v as i32).saturating_neg())).unwrap_or(DEFAULT_X))
}

#[test]
fn x_display_zero_is_rebased_without_moving_saved_offsets() {
    assert_eq!(load_x(None,None),DEFAULT_X);
    assert_eq!(display_x(DEFAULT_X),0);
    for raw in [-32000,-1750,-2,-1,0,1,2,27,1750,32000] {
        assert_eq!(load_x(Some(raw as u32),Some(123)),raw);
        assert_eq!(stored_x(display_x(raw)),raw);
    }
    assert_eq!(load_x(None,Some(0)),0);
    assert_eq!(load_x(None,Some(42)),-42);
    assert_eq!(load_x(None,Some(i32::MIN as u32)),32000);
    assert_eq!(stored_x(i32::MIN),-32000);
    assert_eq!(stored_x(i32::MAX),32000);
    for dpi in [96,120,144,192] {
        for anchor in [Anchor::Left,Anchor::Center,Anchor::Right,Anchor::Tray] {
            for raw in [-32000,-12,-2,0,27,32000] {
                let old=Placement{anchor,offset_x:raw,offset_y:0};
                let new=Placement{offset_x:stored_x(display_x(raw)),..old};
                assert_eq!(position_in_client(1920,48,230,40,Some(1640),dpi,old),
                           position_in_client(1920,48,230,40,Some(1640),dpi,new));
            }
        }
        let edge=Placement{anchor:Anchor::Left,offset_x:stored_x(0),offset_y:0};
        assert_eq!(position_in_client(1920,48,230,40,Some(1640),dpi,edge).0,0);
    }
}

pub fn logical_px(value: i32, dpi: u32) -> i32 {
    (value as f64 * dpi.max(1) as f64 / 96.0).round() as i32
}

/// Keep the full widget within its taskbar. A missing tray on a secondary display is normal:
/// the tray anchor then falls back to the right edge. Screen coordinates never enter this math.
pub fn position_in_client(
    client_width: i32,
    client_height: i32,
    width: i32,
    height: i32,
    tray_left: Option<i32>,
    dpi: u32,
    placement: Placement,
) -> (i32, i32) {
    let max_x = client_width.saturating_sub(width).max(0);
    let max_y = client_height.saturating_sub(height).max(0);
    let margin = logical_px(2, dpi);
    let anchor_x = match placement.anchor {
        Anchor::Tray => tray_left.unwrap_or(client_width) - width - margin,
        Anchor::Left => margin,
        Anchor::Center => max_x / 2,
        Anchor::Right => max_x - margin,
    };
    let x = anchor_x.saturating_add(logical_px(placement.offset_x, dpi)).clamp(0, max_x);
    let y = (max_y / 2).saturating_sub(logical_px(placement.offset_y, dpi)).clamp(0, max_y);
    (x, y)
}

// Only the worker touches UI Automation. Explorer may be busy or restarting.
mod start_button {
    use super::*;
    use std::sync::{Mutex, OnceLock, mpsc::{sync_channel, SyncSender}};
    use std::time::{Instant, Duration};
    use windows::Win32::System::{Com::*, Variant::VARIANT};
    use windows::Win32::UI::Accessibility::*;
    type Key = (isize, i32);
    // A shell/settings burst can ask about one taskbar many times while Explorer's
    // UIA thread is busy. Keep one queued/in-flight probe per exact HWND and
    // width so those duplicates cannot starve the other monitor.
    struct Probe(Key);
    static PENDING: Mutex<Vec<Key>> = Mutex::new(Vec::new());
    impl Drop for Probe {
        fn drop(&mut self) {
            let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(i) = pending.iter().position(|k| *k == self.0) {
                pending.swap_remove(i);
            }
        }
    }
    fn enqueue(tx: &SyncSender<Probe>, key: Key) {
        {
            let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
            if pending.contains(&key) { return; }
            pending.push(key);
        }
        // On a full/disconnected queue, dropping the unsent Probe enables a retry.
        let _ = tx.try_send(Probe(key));
    }

    #[cfg(test)]
    #[test]
    fn shell_probe_burst_preserves_other_display_and_retries_finished_or_full() {
        let (tx, rx) = sync_channel(2);
        let a = (-8081, 1200);
        let b = (-8082, 1920);
        let resized = (a.0, 1400);
        for _ in 0..250 { enqueue(&tx, a); }
        enqueue(&tx, b);
        enqueue(&tx, resized); // genuinely full; must be retryable
        let first = rx.try_recv().unwrap();
        assert_eq!(first.0, a);
        enqueue(&tx, a); // already executing, still coalesced
        let second = rx.try_recv().unwrap();
        assert_eq!(second.0, b);
        assert!(rx.try_recv().is_err());
        enqueue(&tx, resized);
        assert_eq!(rx.try_recv().unwrap().0, resized);
        drop(first);
        enqueue(&tx, a); // normal next periodic refresh still runs
        assert_eq!(rx.try_recv().unwrap().0, a);
        drop(second);
    }
    static PROBES: OnceLock<SyncSender<Probe>> = OnceLock::new();
    #[derive(Clone)]
    pub(super) struct Snapshot { pub(super) start:Option<(i32,i32)>, pub(super) occupied:Arc<[(i32,i32)]> }
    static RESULTS: Mutex<Vec<(Key, Snapshot, Instant)>> = Mutex::new(Vec::new());

    unsafe fn locate(automation: &IUIAutomation, hwnd: HWND, width:i32) -> windows::core::Result<Snapshot> {
        let bar=automation.ElementFromHandle(hwnd)?;
        let mut client=RECT::default();GetClientRect(hwnd,&mut client)?;
        let mut origin=POINT{x:client.left,y:client.top};
        if !ClientToScreen(hwnd,&mut origin).as_bool() || client.right-client.left!=width {
            return Err(windows::core::Error::empty());
        }
        let project=|r:RECT| {
            let a=(r.left-origin.x).clamp(0,width);let b=(r.right-origin.x).clamp(0,width);
            (a<b && r.bottom>origin.y && r.top<origin.y+(client.bottom-client.top)).then_some((a,b))
        };
        let start_condition=automation.CreatePropertyCondition(UIA_AutomationIdPropertyId,&VARIANT::from("StartButton"))?;
        let start=bar.FindFirst(TreeScope_Descendants,&start_condition).ok()
            .and_then(|b|b.CurrentBoundingRectangle().ok()).and_then(project);
        // Request geometry, not titles/app names. Include task-list buttons on
        // classic and XAML shells, search, widget launchers, and tray controls.
        // Query on the existing worker with one cached call, never on a frame tick.
        let mut condition=start_condition;
        for kind in [UIA_ButtonControlTypeId,UIA_ListItemControlTypeId,UIA_TabItemControlTypeId,
            UIA_SplitButtonControlTypeId,UIA_MenuItemControlTypeId,UIA_CheckBoxControlTypeId,
            UIA_RadioButtonControlTypeId,UIA_EditControlTypeId,UIA_TextControlTypeId,UIA_ImageControlTypeId] {
            let test=automation.CreatePropertyCondition(UIA_ControlTypePropertyId,&VARIANT::from(kind.0))?;
            condition=automation.CreateOrCondition(&condition,&test)?;
        }
        for prop in [UIA_IsInvokePatternAvailablePropertyId,UIA_IsTogglePatternAvailablePropertyId,
                     UIA_IsSelectionItemPatternAvailablePropertyId] {
            let test=automation.CreatePropertyCondition(prop,&VARIANT::from(true))?;
            condition=automation.CreateOrCondition(&condition,&test)?;
        }
        let cache=automation.CreateCacheRequest()?;
        for prop in [UIA_BoundingRectanglePropertyId,UIA_IsOffscreenPropertyId,UIA_ProcessIdPropertyId] {cache.AddProperty(prop)?;}
        let found=bar.FindAllBuildCache(TreeScope_Descendants,&condition,&cache)?;
        let n=found.Length()?;
        if !(1..=768).contains(&n){return Err(windows::core::Error::empty());}
        let mut spans=Vec::new();
        if let Some(s)=start {spans.push(s);}
        for i in 0..n {
            let e=found.GetElement(i)?;
            if e.CachedProcessId()? as u32==std::process::id() || e.CachedIsOffscreen()?.as_bool() {continue;}
            if let Some(span)=project(e.CachedBoundingRectangle()?) {spans.push(span);}
        }
        if spans.is_empty(){return Err(windows::core::Error::empty());}
        spans.sort_unstable(); let mut merged:Vec<(i32,i32)>=Vec::new();
        for (a,b) in spans {
            if let Some(last)=merged.last_mut().filter(|last|a<=last.1) {last.1=last.1.max(b);}
            else {merged.push((a,b));}
        }
        Ok(Snapshot{start,occupied:merged.into()})
    }
    pub(super) fn cached(hwnd: HWND, width: i32) -> Option<Snapshot> {
        let key = (hwnd.0 as isize, width);
        let tx = PROBES.get_or_init(|| {
            let (tx, rx) = sync_channel::<Probe>(16);
            std::thread::spawn(move || unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() { return; }
                let mut client: Option<IUIAutomation> = None;
                for probe in rx {
                    let key = probe.0;
                    if client.is_none() { client = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok(); }
                    let Some(uia) = client.as_ref() else {continue};
                    let Ok(snapshot) = locate(uia, HWND(key.0 as _),key.1) else {
                        // Never treat a failed refresh as a measurement of empty space.
                        if let Ok(mut cache)=RESULTS.lock(){cache.retain(|(k,_,_)|*k!=key);}
                        client=None;continue;
                    };
                    if let Ok(mut cache) = RESULTS.lock() {
                        cache.retain(|(k,_,at)| k.0 != key.0 && at.elapsed() < Duration::from_secs(8));
                        cache.push((key,snapshot,Instant::now()));
                    }
                }
                drop(client);
                CoUninitialize();
            });
            tx
        });
        enqueue(tx, key);
        RESULTS.lock().ok()?.iter().find(|(k,_,at)| *k == key && at.elapsed() < Duration::from_secs(8)).map(|(_,x,_)| x.clone())
    }
    pub fn right(hwnd:HWND,width:i32,left:i32)->Option<i32>{
        RESULTS.try_lock().ok()?.iter().find(|(k,r,at)|*k==(hwnd.0 as isize,width) &&
            r.start.is_some_and(|s|s.0==left) && at.elapsed()<Duration::from_secs(8)).and_then(|(_,r,_)|r.start.map(|s|s.1))
    }
}

/// Explorer owns one primary taskbar and zero or more secondary taskbars. Discover them afresh
/// after display changes or an Explorer restart; never retain a window handle as monitor identity.
pub fn enumerate() -> Vec<Taskbar> {
    let mut result = Vec::new();
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("Shell_TrayWnd"), None) {
            if let Some(bar) = inspect(hwnd) {
                result.push(bar);
            }
        }
        let mut after = None;
        while let Ok(hwnd) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), None) {
            if hwnd.0.is_null() || Some(hwnd) == after {
                break;
            }
            after = Some(hwnd);
            if let Some(bar) = inspect(hwnd) {
                if !result.iter().any(|existing| existing.hwnd == bar.hwnd) {
                    result.push(bar);
                }
            }
        }
    }
    result.sort_by(|a, b| (!a.primary, a.monitor.left, a.monitor.top, &a.id).cmp(&(!b.primary, b.monitor.left, b.monitor.top, &b.id)));
    result
}

unsafe fn inspect(hwnd: HWND) -> Option<Taskbar> {
    let mut rect = RECT::default();
    let mut client = RECT::default();
    GetWindowRect(hwnd, &mut rect).ok()?;
    GetClientRect(hwnd, &mut client).ok()?;
    if client.right <= client.left || client.bottom <= client.top {
        return None;
    }
    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !GetMonitorInfoW(mon, &mut info.monitorInfo).as_bool() {
        return None;
    }
    let device = wide_string(&info.szDevice);
    let mut identity = device.clone();
    let mut display = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    // EDD_GET_DEVICE_INTERFACE_NAME = 1. Unlike DISPLAY1 / DISPLAY2, this interface identifies
    // the connected monitor and normally survives display reordering and primary-monitor changes.
    if EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), 0, &mut display, 1).as_bool() {
        let interface = wide_string(&display.DeviceID);
        if !interface.is_empty() {
            identity = interface;
        }
    }
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let refresh_hz = if EnumDisplaySettingsW(PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode).as_bool() && mode.dmDisplayFrequency > 1 {
        mode.dmDisplayFrequency.clamp(30, 1000)
    } else {
        60
    };
    let tray = FindWindowExW(Some(hwnd), None, w!("TrayNotifyWnd"), None).ok();
    let tray_left = tray.and_then(|tray| {
        let mut r = RECT::default();
        GetWindowRect(tray, &mut r).ok()?;
        let mut point = POINT { x: r.left, y: r.top };
        let _ = ScreenToClient(hwnd, &mut point);
        Some(point.x - client.left)
    });
    let monitor = info.monitorInfo.rcMonitor;
    let shell=start_button::cached(hwnd,client.right-client.left);
    Some(Taskbar {
        hwnd,
        id: stable_id(&identity),
        primary: info.monitorInfo.dwFlags & 1 != 0,
        rect,
        client,
        monitor,
        start_left:shell.as_ref().and_then(|s|s.start.map(|r|r.0)),
        occupied:shell.map(|s|s.occupied),
        tray_left,
        dpi: GetDpiForWindow(hwnd).max(96),
        refresh_hz,
        visible: IsWindowVisible(hwnd).as_bool(),
    })
}

fn wide_string(value: &[u16]) -> String {
    let end = value.iter().position(|c| *c == 0).unwrap_or(value.len());
    String::from_utf16_lossy(&value[..end])
}

fn stable_id(identity: &str) -> String {
    let hash = identity.to_lowercase().bytes().fold(0xcbf29ce484222325u64, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x100000001b3));
    format!("Monitor_{hash:016x}")
}

fn covers_monitor(window: RECT, monitor: RECT) -> bool {
    // Allow a thin border in windowed fullscreen, including on monitors left of the primary.
    window.left <= monitor.left + 2 && window.top <= monitor.top + 2
        && window.right >= monitor.right - 2 && window.bottom >= monitor.bottom - 2
}

/// Exclude Explorer's desktop and our own windows from fullscreen recognition.
unsafe fn foreground_content(bar: &Taskbar) -> Option<HWND> {
    let front = GetForegroundWindow();
    if front.0.is_null() || front == bar.hwnd || front == GetShellWindow() || front == GetDesktopWindow()
        || !IsWindowVisible(front).as_bool() || IsIconic(front).as_bool() { return None; }
    let mut pid = 0;
    GetWindowThreadProcessId(front, Some(&mut pid));
    if pid == std::process::id() { return None; }
    let mut class = [0u16; 64];
    GetClassNameW(front, &mut class);
    if matches!(wide_string(&class).as_str(), "WorkerW" | "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
        return None;
    }
    Some(front)
}

unsafe fn covers_bar_monitor(front: HWND, bar: &Taskbar) -> bool {
    let mut bounds = RECT::default();
    GetWindowRect(front, &mut bounds).is_ok() && covers_monitor(bounds, bar.monitor)
}

pub fn fullscreen(bar: &Taskbar) -> bool {
    unsafe { foreground_content(bar).is_some_and(|front| covers_bar_monitor(front, bar)) }
}

pub fn taskbar_at(point: POINT, strip: HWND, bar: HWND) -> bool {
    unsafe {
        let hit = WindowFromPoint(point);
        hit == strip || (!hit.0.is_null() && GetAncestor(hit, GA_ROOT) == bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore="Uses the current Windows taskbar(s)"]
    fn live_start_rectangles(){
        let bars=enumerate();
        assert!(!bars.is_empty());
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(150));
            let bars=enumerate();
            if !bars.is_empty() && bars.iter().all(|b|b.start_left.is_some()) {
                for b in bars {println!("client {} Start {:?} limit {}",b.client.right,b.start_left,
                    b.strip_limit(Placement{anchor:Anchor::Left,offset_x:0,offset_y:0}));}
                return;
            }
        }
        panic!("no Start geometry");
    }

    #[test]
    fn tray_growth_stops_to_the_right_of_start_at_all_dpis() {
        for dpi in [96,120,144,192] {
            let px=|n|logical_px(n,dpi);
            let available=right_lane_limit(px(1920),px(1740),Some(px(948)),px(10));
            assert_eq!(available,px(1740)-px(948)-px(10));
            assert!(px(1740)-available>=px(948)+px(10));
        }
    }

    #[test]
    fn manual_anchor_uses_a_contiguous_free_region_on_each_monitor_and_dpi() {
        for dpi in [96,120,144,192] {
            let px=|n|logical_px(n,dpi);
            let client=RECT{left:0,top:0,right:px(1920),bottom:px(48)};
            let bar=Taskbar{hwnd:HWND::default(),id:String::new(),primary:false,dpi,
                rect:RECT{left:-px(1930),top:-px(48),right:-px(10),bottom:0},client,
                monitor:RECT{left:-px(1920),top:-px(1080),right:0,bottom:0},
                start_left:Some(px(730)),tray_left:Some(px(1730)),refresh_hz:60,visible:true,
                occupied:Some(vec![(px(100),px(180)),(px(730),px(780)),(px(780),px(1180))].into())};
            for anchor in [Anchor::Left,Anchor::Center,Anchor::Right,Anchor::Tray] {
                for offset_x in [-3000,-800,-200,0,100,475,900,2000] {
                    let p=Placement{anchor,offset_x,offset_y:0};
                    let lane=bar.manual_lane(p).unwrap();
                    for logical in [150,250,500,600,700,800,900,1000] {
                        let w=(px(logical)+px(80)).min(lane.width());
                        let h=px(48).min(lane.height());
                        let at=lane.fit(bar.position(w,h,p),w,h);
                        assert!(at.x>=px(10) && at.x+w<=px(1730));
                        assert!(at.y>=0&&at.y+h<=px(48));
                        for &(lo,hi) in bar.occupied.as_ref().unwrap().iter() {
                            assert!(at.x+w<=lo-px(3) || at.x>=hi+px(3),"{dpi}: {p:?}, {lane:?}");
                        }
                    }
                }
            }
            let mut other=bar.clone();other.tray_left=None;other.occupied=Some(vec![(0,px(500))].into());
            let p=Placement::default();let lane=other.manual_lane(p).unwrap();let at=lane.fit(other.position(px(700),px(48),p),px(700),px(48));
            assert_eq!(at.x+px(700),px(1920)-px(2));
        }
    }

    #[test]
    fn maximized_work_area_allows_hover_but_fullscreen_blocks_it() {
        for scale in [1, 2] {
            let monitor = RECT { left: 0, top: 0, right: 1920 * scale, bottom: 1080 * scale };
            // Include the invisible resize margins of a maximized browser.
            let maximized = RECT { left: -8*scale, top: -8*scale, right: 1928*scale, bottom: 1040*scale };
            assert!(!covers_monitor(maximized, monitor));
            assert!(covers_monitor(monitor, monitor));
        }
    }

    #[test]
    fn fullscreen_is_local_to_the_covered_monitor() {
        let left = RECT { left: -1920, top: -200, right: 0, bottom: 880 };
        assert!(covers_monitor(left, left));
        assert!(covers_monitor(RECT { left: -1919, right: 1, ..left }, left));
        assert!(covers_monitor(RECT { right: 1920, ..left }, left));
        assert!(!covers_monitor(RECT { bottom: 832, ..left }, left));
        assert!(!covers_monitor(RECT { left: 0, right: 1920, ..left }, left));
    }

    #[test]
    fn game_overlay_uses_monitor_coordinates_and_a_safe_inset() {
        let bar = Taskbar {
            hwnd: HWND::default(), id: String::new(), primary: false,
            rect: RECT { left: -1920, top: -48, right: 0, bottom: 0 },
            client: RECT { left: 0, top: 0, right: 1920, bottom: 48 },
            monitor: RECT { left: -1920, top: -1080, right: 0, bottom: 0 },
            occupied: None, start_left: None, tray_left: Some(1700), dpi: 96, refresh_hz: 60, visible: false,
        };
        let p = bar.game_position(320, 48, Placement { anchor: Anchor::Left, ..Placement::default() });
        assert_eq!((p.x,p.y),(-1918,-56));
        let p = bar.game_position(320, 48, Placement { offset_y: 10000, ..Placement::default() });
        assert_eq!(p.y,-1080);
    }

    #[test]
    fn secondary_without_tray_uses_right_edge() {
        assert_eq!(position_in_client(1920, 48, 230, 40, None, 96, Placement::default()), (1688, 4));
    }

    #[test]
    fn mixed_dpi_offsets_are_scaled_exactly_once() {
        let p = Placement { anchor: Anchor::Center, offset_x: 20, offset_y: 2 };
        assert_eq!(position_in_client(2560, 72, 345, 60, None, 144, p), (1137, 3));
    }

    #[test]
    fn signed_offsets_clamp_at_both_edges() {
        let mut p = Placement { anchor: Anchor::Tray, offset_x: -5000, offset_y: 5000 };
        assert_eq!(position_in_client(1920, 48, 230, 40, Some(1700), 96, p), (0, 0));
        p.offset_x = 5000;
        p.offset_y = -5000;
        assert_eq!(position_in_client(1920, 48, 230, 40, Some(1700), 96, p), (1690, 8));
    }

    #[test]
    fn popup_uses_its_own_width_for_the_anchor_on_secondary_monitors() {
        let bar = Taskbar {
            hwnd: HWND::default(), id: String::new(), primary: false,
            rect: RECT { left: -1920, top: -48, right: 0, bottom: 0 },
            client: RECT { left: 0, top: 0, right: 1920, bottom: 48 },
            monitor: RECT { left: -1920, top: -1080, right: 0, bottom: 0 },
            occupied: None, start_left: None, tray_left: Some(1700), dpi: 96, refresh_hz: 60, visible: true,
        };
        let origin = POINT { x: -1920, y: -48 };
        let anchor = Placement { offset_x: 20, ..Placement::default() };
        let card = bar.card_position(origin, 340, 200, anchor);
        assert_eq!((card.x, card.y), (-542, -252));
        let mut top_bar = bar.clone();
        top_bar.rect = RECT { top:-1080, bottom:-1020, ..bar.rect };
        top_bar.dpi=144;
        assert_eq!(top_bar.card_position(origin,340,200,anchor).y, -1014);
        assert_ne!(bar.position(90, 48, anchor).x, bar.position(850, 48, anchor).x);
        let left = bar.card_position(origin, 340, 200, Placement { anchor: Anchor::Left, offset_x: -9999, offset_y: 0 });
        assert_eq!(left.x, -1912);
    }

    #[test]
    fn negative_screen_coordinates_do_not_affect_monitor_local_center() {
        let bar = Taskbar {
            hwnd: HWND::default(), id: String::new(), primary: false,
            rect: RECT { left: -1920, top: -1080, right: 0, bottom: -1032 },
            client: RECT { left: 0, top: 0, right: 1920, bottom: 48 },
            monitor: RECT { left: -1920, top: -1080, right: 0, bottom: 0 },
            occupied: None, start_left: None, tray_left: None, dpi: 96, refresh_hz: 240, visible: true,
        };
        let p = bar.position(230, 40, Placement { anchor: Anchor::Center, ..Default::default() });
        assert_eq!((p.x, p.y), (845, 4));
    }

    #[test]
    fn narrow_taskbars_never_produce_negative_placement() {
        assert_eq!(position_in_client(180, 32, 230, 40, None, 96, Placement::default()), (0, 0));
    }

    #[test]
    fn monitor_identity_is_registry_safe_and_case_insensitive() {
        assert_eq!(stable_id("\\\\?\\DISPLAY#ABC"), stable_id("\\\\?\\display#abc"));
        assert!(stable_id("\\\\?\\DISPLAY#ABC").chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    }

}
