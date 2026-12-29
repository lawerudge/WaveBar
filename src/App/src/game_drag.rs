//! Game placement is monitor-local. No global input hook or focus changes.
use super::*;

pub(super) fn chord() -> bool {
    unsafe { GetAsyncKeyState(0x11) < 0 && GetAsyncKeyState(0x12) < 0 }
}

fn encode(bounds: RECT, w: i32, h: i32, p: POINT) -> u32 {
    let fraction = |x: i32, start: i32, end: i32, size: i32| {
        let span = (end - start).max(1);
        let x = (x - start).clamp(0, (span - size).max(0)) as i64;
        ((x * 65534 + span as i64 / 2) / span as i64) as u32
    };
    fraction(p.x, bounds.left, bounds.right, w)
        | (fraction(p.y, bounds.top, bounds.bottom, h) << 16)
}

pub(super) fn decode(bounds: RECT, w: i32, h: i32, position: u32) -> POINT {
    let pixel = |frac: u32, start: i32, end: i32, size: i32| {
        let span = (end - start).max(0);
        start
            + (((frac as i64 * span as i64 + 32767) / 65534) as i32).clamp(0, (span - size).max(0))
    };
    POINT {
        x: pixel(position & 65535, bounds.left, bounds.right, w),
        y: pixel(position >> 16, bounds.top, bounds.bottom, h),
    }
}

pub(super) fn cover_on_right(bounds: RECT, w:i32, h:i32, position:u32)->bool {
    let span=(bounds.right-bounds.left).max(1);
    let width=w.clamp(1,span);
    let at=decode(bounds,width,h,position);
    2*(i64::from(at.x)-i64::from(bounds.left))+i64::from(width)>i64::from(span)
}

pub(super) unsafe fn hit_mode(hwnd: HWND, interactive: bool) -> bool {
    let old = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    let new = if interactive {
        old & !WS_EX_TRANSPARENT.0
    } else {
        old | WS_EX_TRANSPARENT.0
    };
    if old == new {
        return false;
    }
    SetWindowLongW(hwnd, GWL_EXSTYLE, new as i32);
    true
}

impl App {
    pub(super) fn save_game_position(&self) {
        if let Some(bar) = &self.taskbar {
            set_dword(
                &format!("{SKEY}\\Displays\\{}", bar.id),
                "GamePosition",
                self.set.layout.game_pos.unwrap_or(u32::MAX),
            );
        }
    }

    pub(super) unsafe fn finish_game_drag(&mut self, release: bool) {
        if self.game_grab.take().is_none() {
            return;
        }
        let _ = KillTimer(Some(self.game_strip), 1);
        self.save_game_position();
        if release && windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == self.game_strip {
            let _ = ReleaseCapture();
        }
    }

    pub(super) fn set_game_drag_position(&mut self,w:i32,h:i32,p:POINT)->Option<(POINT,bool)> {
        let bounds=self.game_target.map_or(self.taskbar.as_ref()?.monitor,|s|s.bounds);
        let before=self.cover_on_right_for_strip(true,w,h);
        let value=encode(bounds,w,h,p);
        self.set.layout.game_pos=Some(value);
        let repaint=before!=self.cover_on_right_for_strip(true,w,h);
        if repaint {self.transition=None;}
        Some((decode(bounds,w,h,value),repaint))
    }

    unsafe fn move_game(&mut self) {
        let Some(grab) = self.game_grab else { return };
        let mut r = RECT::default();
        let mut p = POINT::default();
        if GetWindowRect(self.game_strip, &mut r).is_err() || GetCursorPos(&mut p).is_err() {
            return;
        }
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let Some((at,repaint))=self.set_game_drag_position(w,h,POINT{x:p.x-grab.x,y:p.y-grab.y}) else {return;};
        if repaint {
            // Repaint at the new position even when the paused widget has no frame clock.
            self.place();
        } else if r.left != at.x || r.top != at.y {
            let _ = SetWindowPos(
                self.game_strip,
                None,
                at.x,
                at.y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
    }
}

pub(super) unsafe fn mouse(hwnd: HWND, msg: u32, lp: LPARAM) -> LRESULT {
    with_all(|a| {
        if a.game_strip != hwnd || !a.game_visible {
            return;
        }
        match msg {
            WM_LBUTTONDOWN if chord() => {
                a.game_grab = Some(POINT {
                    x: lp.0 as i16 as i32,
                    y: (lp.0 >> 16) as i16 as i32,
                });
                let _ = SetCapture(hwnd);
                // Background windows may only receive captured messages within
                // their own bounds. Poll just while dragging, never while idle.
                SetTimer(Some(hwnd), 1, 16, None);
            }
            WM_MOUSEMOVE | WM_TIMER | WM_LBUTTONUP if a.game_grab.is_some() => {
                a.move_game();
                if msg == WM_LBUTTONUP || GetAsyncKeyState(1) >= 0 || !chord() {
                    a.finish_game_drag(true)
                }
            }
            WM_CANCELMODE | WM_CAPTURECHANGED => a.finish_game_drag(msg == WM_CANCELMODE),
            _ => {}
        }
    });
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn game_drag_roundtrips_and_clamps_on_negative_desktops() {
        let r = RECT {
            left: -2560,
            top: -600,
            right: 0,
            bottom: 840,
        };
        for x in [-2600, -2240, -1234, -500, 0] {
            for y in [-700, -500, 220, 840] {
                let stored = encode(r, 420, 48, POINT { x, y });
                assert_ne!(stored, u32::MAX);
                let pt = decode(r, 420, 48, stored);
                assert_eq!((pt.x, pt.y), (x.clamp(-2560, -420), y.clamp(-600, 792)));
                let wide = decode(r, 900, 48, stored);
                assert_eq!(wide.x, pt.x.min(-900));
            }
        }
        let r2 = RECT {
            left: 10,
            top: 40,
            right: 1290,
            bottom: 760,
        };
        let half = decode(r2, 150, 30, encode(r, 420, 48, POINT { x: -1280, y: 120 }));
        assert_eq!((half.x, half.y), (650, 400));
    }
}
