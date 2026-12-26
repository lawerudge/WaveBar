//! While Windows tracks a sizing border, present one coherent client image.
//! Real controls keep focus, selection and draft state until the final layout.
use super::*;

struct Drag {
    owner: HWND,
    layer: HWND,
    frame: Surface,
}

thread_local! {
    static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
}

fn layer(hwnd: HWND) -> Option<HWND> {
    DRAG.with(|d| {
        d.borrow()
            .as_ref()
            .filter(|v| v.owner == hwnd)
            .map(|v| v.layer)
    })
}

pub(super) fn active(hwnd: HWND) -> bool {
    layer(hwnd).is_some()
}

#[link(name = "user32")]
extern "system" {
    fn PrintWindow(hwnd: HWND, dc: HDC, flags: u32) -> i32;
}

// Only capture the editor itself. Never sample the screen, even for an
// occluded window. If resources are scarce, fall back to normal layout.
pub(super) unsafe fn begin(hwnd: HWND) {
    if active(hwnd)
        || !preview_ready()
        || !IsWindowVisible(hwnd).as_bool()
        || IsIconic(hwnd).as_bool()
    {
        return;
    }
    transition::cancel(hwnd);
    let mut r = RECT::default();
    if GetClientRect(hwnd, &mut r).is_err()
        || r.right < 1
        || r.bottom < 1
        || i64::from(r.right) * i64::from(r.bottom) > 16_000_000
    {
        return;
    }
    let Some(frame) = Surface::new(r.right, r.bottom) else {
        return;
    };
    if PrintWindow(hwnd, frame.dc, 3) == 0 {
        return;
    }
    let _ = GdiFlush();
    let Ok(layer) = CreateWindowExW(
        WS_EX_NOACTIVATE,
        w!("WaveBarResize"),
        w!(""),
        WS_CHILD | WS_CLIPSIBLINGS,
        0,
        0,
        r.right,
        r.bottom,
        Some(hwnd),
        None,
        GetModuleHandleW(None).ok().map(Into::into),
        None,
    ) else {
        return;
    };
    DRAG.with(|slot| {
        *slot.borrow_mut() = Some(Drag {
            owner: hwnd,
            layer,
            frame,
        })
    });
}

pub(super) unsafe fn resize(hwnd: HWND) -> bool {
    let Some(layer) = layer(hwnd) else {
        return false;
    };
    let mut r = RECT::default();
    if GetClientRect(hwnd, &mut r).is_err()
        || r.right < 1
        || r.bottom < 1
        || SetWindowPos(
            layer,
            Some(HWND_TOP),
            0,
            0,
            r.right,
            r.bottom,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOREDRAW | SWP_NOCOPYBITS,
        )
        .is_err()
    {
        end(hwnd);
        return false;
    }
    let _ = RedrawWindow(
        Some(layer),
        None,
        None,
        RDW_INVALIDATE | RDW_UPDATENOW | RDW_NOCHILDREN,
    );
    true
}

pub(super) unsafe fn end(hwnd: HWND) {
    if !active(hwnd) {
        return;
    }
    let drag = DRAG.with(|d| d.borrow_mut().take());
    if let Some(drag) = drag {
        let _ = DestroyWindow(drag.layer);
    }
}

// Use the same fit as the final native controls. Extra horizontal space
// is split evenly. Extra height stays between the form and its footer.
#[derive(Clone, Copy)]
struct Fit {
    scale: f32,
    inset: i32,
    width: i32,
    height: i32,
}
impl Fit {
    fn new(width: i32, height: i32) -> Self {
        let scale = (width as f32 / WIDTH).min(height as f32 / WH);
        let inset = (width - (WIDTH * scale).round() as i32) / 2;
        Self {
            scale,
            inset,
            width,
            height,
        }
    }
    fn px(self, n: i32) -> i32 {
        (n as f32 * self.scale).round() as i32
    }
    fn footer(self) -> i32 {
        self.height - (WH * self.scale).round() as i32 + self.px(FOOTER_Y)
    }
}

unsafe fn draw(dc: HDC, r: RECT, frame: &Surface) {
    let src = Fit::new(frame.w, frame.h);
    let dst = Fit::new(r.right, r.bottom);
    let p = ui_palette();
    let row = |a: RECT, b: RECT| {
        let _ = StretchBlt(
            dc,
            b.left,
            b.top,
            b.right - b.left,
            b.bottom - b.top,
            Some(frame.dc),
            a.left,
            a.top,
            a.right - a.left,
            a.bottom - a.top,
            SRCCOPY,
        );
    };
    let old = SetStretchBltMode(dc, HALFTONE);
    let _ = SetBrushOrgEx(dc, 0, 0, None);
    fill(dc, r, p.bg);
    fill(
        dc,
        RECT {
            right: dst.inset + dst.px(SIDE),
            ..r
        },
        p.surface,
    );
    fill(
        dc,
        RECT {
            bottom: dst.px(76),
            ..r
        },
        p.surface,
    );
    fill(
        dc,
        RECT {
            top: dst.footer(),
            ..r
        },
        p.surface,
    );
    fill(
        dc,
        RECT {
            left: dst.inset + dst.px(SIDE) - 1,
            right: dst.inset + dst.px(SIDE),
            ..r
        },
        p.border,
    );
    let body = |f: Fit| RECT {
        left: f.inset,
        top: f.px(76),
        right: f.inset + f.px(WIDTH as i32),
        bottom: f.px(FOOTER_Y),
    };
    let title = |f: Fit| RECT {
        left: f.inset,
        top: 0,
        right: f.inset + f.px(1100 + SIDE),
        bottom: f.px(76),
    };
    let chrome = |f: Fit| RECT {
        left: f.width - f.px(180),
        top: 0,
        right: f.width,
        bottom: f.px(76),
    };
    let foot = |f: Fit| RECT {
        left: f.inset,
        top: f.footer(),
        right: f.inset + f.px(WIDTH as i32),
        bottom: f.height,
    };
    row(title(src), title(dst));
    row(chrome(src), chrome(dst));
    row(body(src), body(dst));
    row(foot(src), foot(dst));
    if old != 0 {
        SetStretchBltMode(dc, STRETCH_BLT_MODE(old));
    }
}

pub(super) unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::diagnostics::dispatch(|| match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT | WM_PRINTCLIENT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = if msg == WM_PAINT {
                BeginPaint(hwnd, &mut ps)
            } else {
                HDC(wp.0 as *mut c_void)
            };
            let mut r = RECT::default();
            if !dc.is_invalid() && GetClientRect(hwnd, &mut r).is_ok() {
                DRAG.with(|v| {
                    if let Some(d) = v.borrow().as_ref().filter(|d| d.layer == hwnd) {
                        // Publish the background and all four regions in a single blit.
                        if msg == WM_PAINT && i64::from(r.right) * i64::from(r.bottom) <= 16_000_000
                        {
                            if let Some(back) = Surface::new(r.right, r.bottom) {
                                draw(back.dc, r, &d.frame);
                                if BitBlt(dc, 0, 0, r.right, r.bottom, Some(back.dc), 0, 0, SRCCOPY)
                                    .is_ok()
                                {
                                    return;
                                }
                            }
                        }
                        draw(dc, r, &d.frame);
                    }
                });
            }
            if msg == WM_PAINT {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    })
}
