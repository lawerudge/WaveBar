//! Animation clock independent of WM_TIMER's coarse cadence. Only one frame may be queued.
//! A high-resolution waitable timer follows the chosen monitor, including mixed-refresh setups.
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[link(name = "kernel32")]
extern "system" {
    fn CreateWaitableTimerExW(attributes: *const c_void, name: *const u16, flags: u32, access: u32) -> *mut c_void;
    fn SetWaitableTimerEx(timer: *mut c_void, due: *const i64, period: i32, callback: *const c_void, argument: *const c_void, context: *const c_void, tolerance: u32) -> i32;
    fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    fn CloseHandle(handle: *mut c_void) -> i32;
}

pub(super) const RATES: &[u32] = &[0, 60, 144, 240, 360];

/// Removed presets and unknown persisted values migrate to monitor Auto.
pub(super) fn saved_rate(v:u32)->u32 {if RATES.contains(&v) {v} else {0}}

struct State { active: bool, stopping: bool, hz: u32 }
struct Shared { state: Mutex<State>, wake: Condvar, pending: AtomicBool }

pub struct FrameClock { shared: Arc<Shared>, worker: Option<JoinHandle<()>> }

impl FrameClock {
    pub fn new(hwnd: HWND, message: u32) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State { active: false, stopping: false, hz: 240 }),
            wake: Condvar::new(), pending: AtomicBool::new(false),
        });
        let worker_shared = shared.clone();
        let target = hwnd.0 as isize;
        let worker = thread::spawn(move || unsafe {
            // TIMER_ALL_ACCESS and CREATE_WAITABLE_TIMER_HIGH_RESOLUTION (Windows 10 1803+).
            let mut timer = CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), 2, 0x001F0003);
            if timer.is_null() {
                timer = CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), 0, 0x001F0003);
            }
            let mut deadline = Instant::now();
            loop {
                let mut state = worker_shared.state.lock().unwrap_or_else(|e| e.into_inner());
                while !state.active && !state.stopping {
                    state = worker_shared.wake.wait(state).unwrap_or_else(|e| e.into_inner());
                    deadline = Instant::now();
                }
                if state.stopping { break; }
                let period = Duration::from_secs_f64(1.0 / state.hz.clamp(30, 500) as f64);
                drop(state);
                deadline += period;
                let now = Instant::now();
                if deadline < now { deadline = now; }
                let delay = deadline.saturating_duration_since(now);
                if !timer.is_null() && !delay.is_zero() {
                    let ticks = -((delay.as_nanos() / 100).max(1) as i64);
                    if SetWaitableTimerEx(timer, &ticks, 0, std::ptr::null(), std::ptr::null(), std::ptr::null(), 0) != 0 {
                        if WaitForSingleObject(timer, 100)==u32::MAX {thread::sleep(delay);}
                    } else {thread::sleep(delay);}
                } else if timer.is_null() && !delay.is_zero() {
                    // Relative sleep fallback never deliberately synchronizes a
                    // manual render target to DWM. No spin or timer-period change.
                    thread::sleep(delay);
                }
                let state = worker_shared.state.lock().unwrap_or_else(|e| e.into_inner());
                if state.stopping { break; }
                if !state.active { continue; }
                drop(state);
                if !worker_shared.pending.swap(true, Ordering::AcqRel)
                    && PostMessageW(Some(HWND(target as *mut c_void)), message, WPARAM(0), LPARAM(0)).is_err() {
                        worker_shared.pending.store(false, Ordering::Release);
                        break;
                    }
            }
            if !timer.is_null() { CloseHandle(timer); }
        });
        Self { shared, worker: Some(worker) }
    }

    pub fn set_active(&self, active: bool, refresh_hz: u32) {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        let hz = refresh_hz.clamp(30, 500);
        if state.active == active && state.hz == hz { return; }
        state.active = active;
        state.hz = hz;
        self.shared.wake.notify_one();
    }

    /// Call before rendering a delivered frame, allowing the worker to queue the next one.
    pub fn acknowledge(&self) { self.shared.pending.store(false, Ordering::Release); }
}

impl Drop for FrameClock {
    fn drop(&mut self) {
        {
            let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            state.stopping = true;
            self.shared.wake.notify_one();
        }
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}


