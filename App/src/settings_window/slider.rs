//! The native trackbar holds the accessible value. One buffered paint owns
//! the whole track, including the animated handle, for every input method.
use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, SetFocus, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RIGHT, VK_UP,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

const TBM_GETPOS: u32 = WM_USER;
const TIMER: usize = 0x5742;
const STEPS: f32 = 9.0;
fn position(value: i32) -> f32 {
    (value.clamp(1, 10) - 1) as f32 / STEPS
}
fn value(fraction: f32) -> i32 {
    1 + (fraction.clamp(0., 1.) * STEPS).round() as i32
}

use crate::drop_motion::DropMotion;

// Only the size selector snaps to ten discrete stops.
fn aim_size(m: &mut DropMotion, pos: f32, held: bool) {
    m.aim(if held { pos } else { position(value(pos)) }, held);
}

struct State {
    motion: DropMotion,
    last: Option<Instant>,
    wheel: i32,
}

// One settings window per UI thread. No borrow survives a Windows callback.
thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn motion() -> DropMotion {
    STATE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|s| s.motion)
            .unwrap_or_else(|| DropMotion::new(0.))
    })
}

pub(super) unsafe fn attach(hwnd: HWND) {
    STATE.with(|slot| {
        *slot.borrow_mut() = Some(State {
            motion: DropMotion::new(0.),
            last: None,
            wheel: 0,
        })
    });
    let _ = SetWindowSubclass(hwnd, Some(slider_proc), 2, 0);
}

fn limits(w: i32, scale: f32) -> (f32, f32) {
    let edge = (14. * scale).round().max(1.).min(w as f32 / 2.);
    (edge, (w as f32 - 2. * edge).max(1.))
}

fn draw(b: &mut Buf, m: DropMotion, scale: f32, p: appearance::Palette, focused: bool) {
    let (left, len) = limits(b.w, scale);
    let x = left + len * m.head;
    let cy = (14.5 * scale).min(b.h as f32 * 0.42);
    let bar = (scale * 5.).round().max(2.) as i32;
    let top = (cy - bar as f32 / 2.).round() as i32;
    b.fill_rr(0, 0, b.w, b.h, 0., p.bg, 255);
    b.fill_rr(
        left as i32,
        top,
        len as i32,
        bar,
        bar as f32 / 2.,
        p.border,
        255,
    );
    let played = (x - left).round() as i32;
    if played > 0 {
        b.fill_rr(
            left as i32,
            top,
            played,
            bar,
            bar as f32 / 2.,
            p.accent,
            255,
        );
    }
    for i in 0..=9 {
        let tick = (left + len * position(i + 1)).round() as i32;
        b.fill_rr(
            tick,
            b.h - (6. * scale).round() as i32,
            scale.round().max(1.) as i32,
            (4. * scale).round().max(1.) as i32,
            0.,
            p.muted,
            210,
        );
    }
    let r = scale * (8. + 1.8 * m.pressure);
    m.paint(b, x, cy, len, r, scale, p.accent, focused);
}

unsafe fn reset(hwnd: HWND, size: i32) {
    stop_motion(hwnd,TIMER);
    let _ = KillTimer(Some(hwnd), TIMER);
    STATE.with(|slot| {
        if let Some(s) = slot.borrow_mut().as_mut() {
            s.motion = DropMotion::new(position(size));
            s.last = None;
            s.wheel = 0;
        }
    });
    let _ = InvalidateRect(Some(hwnd), None, false);
}

unsafe fn aim(hwnd: HWND, pos: f32, held: bool) {
    let start = STATE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(s) = slot.as_mut() else { return false };
        // Integrate the previous pointer position before changing target.
        // WM_TIMER has low priority during a stream of mouse messages.
        if let Some(last)=s.last {
            let now=Instant::now();
            s.motion.advance(now.duration_since(last).as_secs_f32());
            s.last=Some(now);
        }
        aim_size(&mut s.motion, pos, held);
        if s.last.is_some() {
            return false;
        }
        s.last = Some(Instant::now());
        true
    });
    let _=InvalidateRect(Some(hwnd),None,false);
    let size = value(pos);
    if start {animate(hwnd,TIMER);}
    if start && SetTimer(Some(hwnd), TIMER, 32, None) == 0 {
        reset(hwnd, size);
    }
    if send(hwnd, TBM_GETPOS, WPARAM(0), LPARAM(0)).0 != size as isize {
        // The native value changes immediately, independently of the trailing animation.
        DefSubclassProc(hwnd, TBM_SETPOS, WPARAM(0), LPARAM(size as isize));
        if let Ok(parent) = GetParent(hwnd) {
            send(parent, WM_HSCROLL, WPARAM(0), LPARAM(hwnd.0 as isize));
        }
    }
}

unsafe fn pointer(hwnd: HWND, lp: LPARAM, held: bool) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let (left, len) = limits(rc.right, UI_SCALE.with(|v| v.get()));
    let x = lp.0 as i16 as f32;
    aim(hwnd, (x - left) / len, held);
}

unsafe fn finish(hwnd: HWND) {
    let m = motion();
    if m.held {
        aim(hwnd, m.target, false);
    }
    if GetCapture() == hwnd {
        let _ = ReleaseCapture();
    }
}

unsafe extern "system" fn slider_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    crate::diagnostics::dispatch(|| {
        let size = || send(hwnd, TBM_GETPOS, WPARAM(0), LPARAM(0)).0 as i32;
        match msg {
            WM_NCDESTROY => {
                stop_motion(hwnd,TIMER);
                let _ = KillTimer(Some(hwnd), TIMER);
                STATE.with(|slot| *slot.borrow_mut() = None);
                let _ = RemoveWindowSubclass(hwnd, Some(slider_proc), id);
                return DefSubclassProc(hwnd, msg, wp, lp);
            }
            // DeferWindowPos hides a tab without necessarily sending WM_SHOWWINDOW.
            WM_SHOWWINDOW | WM_WINDOWPOSCHANGED
                if (msg == WM_SHOWWINDOW && wp.0 == 0)
                    || (msg == WM_WINDOWPOSCHANGED && lp.0 != 0
                        && (*(lp.0 as *const WINDOWPOS)).flags.contains(SWP_HIDEWINDOW)) => {
                reset(hwnd, size());
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                return DefSubclassProc(hwnd, msg, wp, lp);
            }
            TBM_SETPOS => {
                let result = DefSubclassProc(hwnd, msg, WPARAM(0), lp);
                reset(hwnd, size());
                return result;
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let _ = SetFocus(Some(hwnd));
                let _ = SetCapture(hwnd);
                pointer(hwnd, lp, true);
            }
            WM_MOUSEMOVE => {
                if motion().held {
                    if wp.0 & 1 != 0 && GetCapture() == hwnd {
                        pointer(hwnd, lp, true);
                    } else {
                        finish(hwnd);
                    }
                }
            }
            WM_LBUTTONUP => {
                if motion().held {
                    pointer(hwnd, lp, false);
                }
                finish(hwnd);
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => finish(hwnd),
            WM_SETFOCUS | WM_KILLFOCUS => {
                if msg == WM_KILLFOCUS {
                    finish(hwnd);
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            WM_KEYDOWN => {
                let next = match wp.0 as u16 {
                    k if k == VK_LEFT.0 || k == VK_DOWN.0 => size() - 1,
                    k if k == VK_RIGHT.0 || k == VK_UP.0 => size() + 1,
                    k if k == VK_HOME.0 => 1,
                    k if k == VK_END.0 => 10,
                    k if k == VK_PRIOR.0 => size() + 2,
                    k if k == VK_NEXT.0 => size() - 2,
                    _ => return DefSubclassProc(hwnd, msg, wp, lp),
                };
                finish(hwnd);
                aim(hwnd, position(next), false);
            }
            WM_MOUSEWHEEL => {
                if !motion().held {
                    let delta = (wp.0 >> 16) as i16 as i32;
                    let steps = STATE.with(|slot| {
                        let mut slot = slot.borrow_mut();
                        let Some(s) = slot.as_mut() else {
                            return 0;
                        };
                        s.wheel += delta;
                        let n = s.wheel / 120;
                        s.wheel %= 120;
                        n
                    });
                    if steps != 0 {
                        aim(hwnd, position(size() + steps), false);
                    }
                }
            }
            WM_TIMER if wp.0 == TIMER => {
                let running = STATE.with(|slot| {
                    let mut slot = slot.borrow_mut();
                    let Some(s) = slot.as_mut() else {
                        return false;
                    };
                    let Some(last) = s.last.take() else {
                        return false;
                    };
                    let now = Instant::now();
                    let more = s.motion.advance(now.duration_since(last).as_secs_f32());
                    if more {
                        s.last = Some(now);
                    }
                    more
                });
                if !running {
                    stop_motion(hwnd,TIMER);
                    let _ = KillTimer(Some(hwnd), TIMER);
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT | WM_PRINTCLIENT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = if msg == WM_PAINT {
                    BeginPaint(hwnd, &mut ps)
                } else {
                    HDC(wp.0 as *mut c_void)
                };
                if !dc.is_invalid() {
                    let mut rc = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);
                    let m = motion();
                    let focused = GetFocus() == hwnd;
                    let scale = UI_SCALE.with(|v| v.get());
                    let p = ui_palette();
                    design::surface(dc, rc, |b| draw(b, m, scale, p, focused));
                }
                if msg == WM_PAINT {
                    let _ = EndPaint(hwnd, &ps);
                }
            }
            _ => return DefSubclassProc(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_trails_in_both_directions_then_settles_without_a_ghost() {
        for scale in [0.6, 0.75, 1., 1.25, 1.5, 2.] {
            let frame = |m| {
                let mut b = Buf::new((398. * scale) as i32, (37. * scale) as i32, 0);
                draw(&mut b, m, scale, appearance::palette(2), false);
                b
            };
            let mut m = DropMotion::new(position(7));
            let mut repeated = frame(m);
            for (dest, sign) in [(1.2, 1.), (-0.2, -1.), (0.65, 1.)] {
                aim_size(&mut m, dest, true);
                for _ in 0..3 {
                    assert!(m.advance(0.016));
                }
                assert!(sign * (m.head - m.tail) > 0.);
                assert!(sign * (m.target - m.head) > 0.);
                assert!(m.pressure > 0.5);
                draw(&mut repeated, m, scale, appearance::palette(2), false);
                assert_eq!(frame(m).px, repeated.px);
                let target = m.target;
                aim_size(&mut m, target, false);
                for _ in 0..60 {
                    if !m.advance(0.016) {
                        break;
                    }
                }
                assert_eq!(m.head, position(value(dest)));
                assert_eq!(m.tail, m.head);
                assert_eq!(m.pressure, 0.);
                draw(&mut repeated, m, scale, appearance::palette(2), false);
                assert_eq!(frame(DropMotion::new(m.head)).px, repeated.px);
            }
        }
    }

    #[test]
    fn native_drag_release_capture_and_keyboard_keep_the_draft_in_sync() {
        let mut app = App::new();
        app.set.text_size = 7;
        APPS.with(|v| v.borrow_mut().push(app));
        let panel = create_panel(HWND::default()).unwrap();
        transition::switch(2);
        unsafe {
            let hwnd = GetDlgItem(Some(panel), TEXT_SLIDER).unwrap();
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc).unwrap();
            let point = |x: i32| LPARAM((x as u16 as isize) | (12 << 16));
            let check = |expected: i32| {
                assert_eq!(
                    send(hwnd, TBM_GETPOS, WPARAM(0), LPARAM(0)).0,
                    expected as isize
                );
                assert_eq!(draft_values().0.text_size, expected as u32);
                assert_eq!(values().0.text_size, 7);
            };
            let pixels = || {
                let frame = Surface::new(rc.right, rc.bottom).unwrap();
                send(hwnd, WM_PRINTCLIENT, WPARAM(frame.dc.0 as usize), LPARAM(0));
                let _ = GdiFlush();
                std::slice::from_raw_parts(frame.bits, (frame.w * frame.h) as usize).to_vec()
            };
            check(7);
            let start = pixels();
            let tick = || {
                STATE.with(|slot| {
                    let mut state = slot.borrow_mut();
                    state.as_mut().unwrap().last = Some(Instant::now() - Duration::from_millis(16));
                });
                send(hwnd, WM_TIMER, WPARAM(TIMER), LPARAM(0));
            };
            send(hwnd, WM_LBUTTONDOWN, WPARAM(1), point(rc.right - 1));
            check(10);
            assert!(motion().held);
            assert_eq!(GetCapture(), hwnd);
            tick();
            assert!(motion().head > motion().tail);
            assert!(pixels() != start);
            send(hwnd, WM_MOUSEMOVE, WPARAM(1), point(-30));
            check(1);
            tick();
            assert!(motion().head < motion().tail);
            send(hwnd, WM_LBUTTONUP, WPARAM(0), point(rc.right + 10));
            check(10);
            assert!(!motion().held);
            assert_ne!(GetCapture(), hwnd);
            for _ in 0..60 {
                if STATE.with(|slot| slot.borrow().as_ref().unwrap().last.is_none()) {
                    break;
                }
                tick();
            }
            assert!(STATE.with(|slot| slot.borrow().as_ref().unwrap().last.is_none()));
            assert_eq!(motion().head, 1.);
            assert_eq!(motion().tail, 1.);
            send(hwnd, WM_LBUTTONDOWN, WPARAM(1), point(1));
            send(hwnd, WM_CANCELMODE, WPARAM(0), LPARAM(0));
            check(1);
            assert!(!motion().held);
            send(hwnd, WM_KEYDOWN, WPARAM(VK_RIGHT.0 as usize), LPARAM(0));
            check(2);
            send(hwnd, WM_KEYDOWN, WPARAM(VK_END.0 as usize), LPARAM(0));
            check(10);
            send(hwnd, WM_KEYDOWN, WPARAM(VK_HOME.0 as usize), LPARAM(0));
            check(1);
            send(hwnd, WM_MOUSEWHEEL, WPARAM(60 << 16), LPARAM(0));
            check(1);
            send(hwnd, WM_MOUSEWHEEL, WPARAM(60 << 16), LPARAM(0));
            check(2);
            send(hwnd, WM_LBUTTONDOWN, WPARAM(1), point(rc.right - 1));
            transition::switch(0);
            assert!(!motion().held);
            assert_ne!(GetCapture(), hwnd);
            transition::switch(2);
            check(10);
            assert_ne!(start, pixels());
            send(hwnd, TBM_SETPOS, WPARAM(1), LPARAM(7));
            send(panel, WM_HSCROLL, WPARAM(0), LPARAM(hwnd.0 as isize));
            check(7);
            assert!(STATE.with(|s| s.borrow().as_ref().unwrap().last.is_none()));
            assert!(start == pixels(), "a previous handle is still visible");
            DestroyWindow(panel).unwrap();
            assert!(STATE.with(|s| s.borrow().is_none()));
        }
    }

    #[test]
    #[ignore = "Export a simulated gesture using the production size slider renderer"]
    fn export_slider_gesture() {
        let path = std::path::PathBuf::from(std::env::var_os("WAVEBAR_QA_DIR").unwrap());
        let mut m = DropMotion::new(position(7));
        for n in 0..100 {
            for j in 0..4 {
                let t = (n * 4 + j) as f32 * 0.01;
                let x = match t {
                    x if x < 0.24 => position(7),
                    x if x < 0.55 => position(7) + (0.98 - position(7)) * (x - 0.24) / 0.31,
                    x if x < 0.87 => 0.98,
                    x if x < 1.6 => 0.98 - 0.93 * (x - 0.87) / 0.73,
                    x if x < 2.1 => 0.05,
                    x if x < 2.75 => 0.05 + 0.65 * (x - 2.1) / 0.65,
                    _ => 0.70,
                };
                aim_size(&mut m, x, (0.2..2.75).contains(&t));
                m.advance(0.01);
            }
            let mut b = Buf::new(796, 74, 0);
            draw(&mut b, m, 2., appearance::palette(2), false);
            crate::app_tests::save(path.join(format!("slider-{n:03}.bmp")), &b);
        }
    }
}
