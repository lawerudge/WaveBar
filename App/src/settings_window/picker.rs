//! Palette matched to WaveBar. HSV is edited at full precision; the hex field
//! is both a keyboard alternative and a way to paste an exact brand colour.
use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus};
const W: i32 = 424;
const H: i32 = 480;
const SWATCHES: [u32; 10] = [
    0xffffff, 0x151926, 0x41eacb, 0x51b5ff, 0x8074fc, 0xc890ff, 0xff76ad, 0xff756b, 0xffc258,
    0xabe86c,
];
const FIELD: i32 = 42;

pub(super) fn unpack(n: u32) -> Rgb {
    ((n >> 16) as u8, (n >> 8) as u8, n as u8)
}
fn pack((r, g, b): Rgb) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}
fn hex(text: &str) -> Option<u32> {
    let s = text.trim().trim_start_matches('#');
    if s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit()) {
        u32::from_str_radix(s, 16).ok()
    } else {
        None
    }
}

#[derive(Clone, Copy)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
}
impl Hsv {
    fn new((r, g, b): Rgb) -> Self {
        let [r, g, b] = [r, g, b].map(|v| v as f32 / 255.);
        let v = r.max(g).max(b);
        let d = v - r.min(g).min(b);
        let h = if d == 0. {
            0.
        } else if v == r {
            (g - b) / d
        } else if v == g {
            2. + (b - r) / d
        } else {
            4. + (r - g) / d
        };
        Self {
            h: h.rem_euclid(6.) / 6.,
            s: if v > 0. { d / v } else { 0. },
            v,
        }
    }
    fn rgb(self) -> Rgb {
        let f = |i: f32| {
            let k = (i + self.h * 6.) % 6.;
            (255. * self.v * (1. - self.s * k.min(4. - k).clamp(0., 1.))).round() as u8
        };
        (f(5.), f(3.), f(1.))
    }
}
#[derive(Clone, Copy)]
struct Picker {
    base: u32,
    color: Hsv,
    scale: f32,
    drag: u8,
    valid: bool,
    result: Option<u32>,
    done: bool,
}
impl Picker {
    fn px(self, n: i32) -> i32 {
        (n as f32 * self.scale).round() as i32
    }
    fn rect(self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + w),
            bottom: self.px(y + h),
        }
    }
    fn update(&mut self, x: i32, y: i32, down: bool) -> bool {
        if down {
            self.drag = 0;
            match (x, y) {
                (19..=405, 59..=251) => self.drag = 1,
                (17..=407, 257..=287) => self.drag = 2,
                (18..=405, 295..=331) => {
                    let index = ((x - 18) / 39) as usize;
                    if let Some(value) = SWATCHES.get(index) {
                        self.color = Hsv::new(unpack(*value));
                    }
                }
                (22..=76, 345..=391) => self.color = Hsv::new(unpack(self.base)),
                (22..=201, 411..=460) => {
                    self.done = true;
                    return false;
                }
                (214..=402, 411..=460) if self.valid => {
                    self.result = Some(pack(self.color.rgb()));
                    self.done = true;
                    return false;
                }
                _ => return false,
            }
        }
        match self.drag {
            1 => {
                self.color.s = ((x - 22) as f32 / 379.).clamp(0., 1.);
                self.color.v = 1. - ((y - 62) as f32 / 185.).clamp(0., 1.);
            }
            2 => self.color.h = ((x - 22) as f32 / 379.).clamp(0., 1.),
            _ if !down => return false,
            _ => {}
        }
        self.valid = true;
        true
    }

    unsafe fn draw(self, dc: HDC) {
        let Some(buf) = Surface::new(self.px(W), self.px(H)) else {
            return;
        };
        let p = ui_palette();
        let b = buf.dc;
        let r = |x, y, w, h| self.rect(x, y, w, h);
        let px = |n| self.px(n);
        fill(b, r(0, 0, W, H), p.surface);
        rounded(b, r(0, 0, W, H), p.surface, p.border, 0);
        let line = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
        design::styled(
            b,
            "Выбрать цвет",
            r(22, 12, 380, 36),
            p.text,
            line,
            px(21),
            700,
        );
        let _ = GdiFlush();
        for (area, hue) in [(r(22, 62, 380, 186), false), (r(22, 264, 380, 16), true)] {
            let width = area.right - area.left;
            let height = area.bottom - area.top;
            let radius = px(8).min(height / 2);
            for y in 0..height {
                let v = 1. - y as f32 / (height - 1).max(1) as f32;
                for x in 0..width {
                    let dx = (radius - x.min(width - 1 - x)).max(0);
                    let dy = (radius - y.min(height - 1 - y)).max(0);
                    if dx * dx + dy * dy > radius * radius {
                        continue;
                    }
                    let t = x as f32 / (width - 1).max(1) as f32;
                    let hsv = if hue {
                        Hsv { h: t, s: 1., v: 1. }
                    } else {
                        Hsv {
                            h: self.color.h,
                            s: t,
                            v,
                        }
                    };
                    *buf.bits
                        .add(((area.top + y) * buf.w + area.left + x) as usize) = pack(hsv.rgb());
                }
            }
        }
        for (x, y, c) in [
            (
                22 + (379. * self.color.s).round() as i32,
                62 + (185. * (1. - self.color.v)).round() as i32,
                self.color.rgb(),
            ),
            (
                22 + (379. * self.color.h).round() as i32,
                272,
                Hsv {
                    h: self.color.h,
                    s: 1.,
                    v: 1.,
                }
                .rgb(),
            ),
        ] {
            for (size, ink, border) in
                [(10, (255, 255, 255), (43, 46, 59)), (7, c, (255, 255, 255))]
            {
                rounded(
                    b,
                    r(x - size, y - size, size * 2, size * 2),
                    ink,
                    border,
                    px(2 * size),
                );
            }
        }
        for (i, &n) in SWATCHES.iter().enumerate() {
            design::box_bg(
                b,
                r(22 + 39 * i as i32, 298, 29, 29),
                unpack(n),
                p.border,
                px(9),
            );
        }
        design::box_bg(b, r(22, 346, 52, 44), unpack(self.base), p.border, px(9));
        design::box_bg(b, r(82, 346, 52, 44), self.color.rgb(), p.border, px(9));
        design::styled(
            b,
            "HEX",
            r(155, 346, 55, 44),
            p.muted,
            line | DT_CENTER,
            px(14),
            600,
        );
        design::box_bg(
            b,
            r(215, 346, 187, 44),
            p.bg,
            if self.valid { p.border } else { (235, 95, 101) },
            px(10),
        );
        for (x, w, label, primary) in [(22, 180, "Отмена", false), (214, 188, "Выбрать", true)]
        {
            let area = r(x, 412, w, 46);
            let active = primary && self.valid;
            let ink = if active {
                if p.light {
                    (255, 255, 255)
                } else {
                    (13, 16, 24)
                }
            } else if primary {
                p.muted
            } else {
                p.text
            };
            design::box_bg(
                b,
                area,
                if active { p.accent } else { p.bg },
                if active { p.accent } else { p.border },
                px(10),
            );
            design::styled(b, label, area, ink, line | DT_CENTER, px(16), 600);
        }
        let _ = BitBlt(dc, 0, 0, buf.w, buf.h, Some(b), 0, 0, SRCCOPY);
    }
}
thread_local! {static STATE:std::cell::Cell<Option<Picker>>=const{std::cell::Cell::new(None)};}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::diagnostics::dispatch(|| {
        let Some(mut s) = STATE.get() else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                s.draw(dc);
                let _ = EndPaint(hwnd, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_CTLCOLOREDIT => {
                let p = ui_palette();
                let dc = HDC(wp.0 as *mut _);
                SetTextColor(dc, color(p.text));
                SetBkColor(dc, color(p.bg));
                SetDCBrushColor(dc, color(p.bg));
                return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
            }
            WM_LBUTTONDOWN | WM_MOUSEMOVE if msg == WM_LBUTTONDOWN || s.drag != 0 => {
                let pos = |n: i16| (n as f32 / s.scale).round() as i32;
                let changed = s.update(
                    pos(lp.0 as i16),
                    pos((lp.0 >> 16) as i16),
                    msg == WM_LBUTTONDOWN,
                );
                STATE.set(Some(s));
                if msg == WM_LBUTTONDOWN && s.drag != 0 {
                    let _ = SetCapture(hwnd);
                }
                if changed {
                    if let Ok(edit) = GetDlgItem(Some(hwnd), FIELD) {
                        let _ = SetWindowTextW(
                            edit,
                            &HSTRING::from(format!("#{:06X}", pack(s.color.rgb()))),
                        );
                    }
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            WM_CAPTURECHANGED | WM_CANCELMODE | WM_LBUTTONUP => {
                let release = s.drag != 0 && msg != WM_CAPTURECHANGED;
                s.drag = 0;
                STATE.set(Some(s));
                if release {
                    let _ = ReleaseCapture();
                }
            }
            WM_COMMAND if (wp.0 >> 16) == EN_CHANGE as usize && s.drag == 0 => {
                let text = window_text(HWND(lp.0 as *mut _));
                let n = hex(&text);
                s.valid = n.is_some();
                if let Some(n) = n {
                    if n != pack(s.color.rgb()) {
                        s.color = Hsv::new(unpack(n));
                    }
                }
                STATE.set(Some(s));
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            WM_CLOSE | WM_DESTROY => {
                s.done = true;
                STATE.set(Some(s));
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    })
}
pub(super) fn open(parent: HWND, initial: u32) -> Option<u32> {
    unsafe {
        if STATE.get().is_some() {
            return None;
        }
        let mut frame = RECT::default();
        GetWindowRect(parent, &mut frame).ok()?;
        let scale = PANEL
            .with(|p| p.borrow().as_ref().map(|p| p.scale))
            .unwrap_or(1.)
            .clamp(0.55, 2.);
        let state = Picker {
            base: initial,
            color: Hsv::new(unpack(initial)),
            scale,
            drag: 0,
            valid: true,
            result: None,
            done: false,
        };
        let instance = GetModuleHandleW(None).ok()?;
        let class = w!("WaveBarPalette");
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            hInstance: instance.into(),
            lpszClassName: class,
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        });
        let (w, h) = (state.px(W), state.px(H));
        let win = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            &HSTRING::from(loc::tr("Выбрать цвет")),
            WS_POPUP | WS_CLIPCHILDREN,
            (frame.left + frame.right - w) / 2,
            (frame.top + frame.bottom - h) / 2,
            w,
            h,
            Some(parent),
            None,
            Some(instance.into()),
            None,
        )
        .ok()?;
        STATE.set(Some(state));
        let font = design::font(state.px(17), 500);
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            &HSTRING::from(format!("#{initial:06X}")),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(ES_CENTER as u32),
            state.px(226),
            state.px(357),
            state.px(165),
            state.px(24),
            Some(win),
            Some(HMENU(FIELD as usize as *mut _)),
            None,
            None,
        )
        .unwrap_or_default();
        send(edit, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(0));
        send(edit, 0x00c5, WPARAM(7), LPARAM(0)); // EM_SETLIMITTEXT
        let _ = EnableWindow(parent, false);
        let _ = ShowWindow(win, SW_SHOW);
        let _ = SetFocus(Some(edit));
        send(edit, 0x00b1, WPARAM(0), LPARAM(-1)); // EM_SETSEL
        let mut msg = MSG::default();
        while let Some(mut s) = STATE.get() {
            if s.done || !IsWindow(Some(win)).as_bool() {
                break;
            }
            let status = GetMessageW(&mut msg, None, 0, 0).0;
            if status <= 0 {
                if status == 0 {
                    PostQuitMessage(msg.wParam.0 as i32)
                }
                break;
            }
            if msg.message == WM_KEYDOWN && (msg.hwnd == win || msg.hwnd == edit) {
                if msg.wParam.0 == 27 {
                    break;
                }
                if msg.wParam.0 == 13 {
                    if s.valid {
                        s.result = Some(pack(s.color.rgb()));
                        STATE.set(Some(s));
                        break;
                    }
                    continue;
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let result = STATE.take().and_then(|s| s.result);
        if IsWindow(Some(parent)).as_bool() {
            let _ = EnableWindow(parent, true);
            let _ = SetActiveWindow(parent);
        }
        let _ = DestroyWindow(win);
        del_font(font);
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_roundtrip_and_bounds() {
        for n in SWATCHES
            .into_iter()
            .chain([0, 0x101010, 0x7234ab, 0xff0012, 0xffff00, 0x0180ff])
        {
            assert_eq!(pack(Hsv::new(unpack(n)).rgb()), n);
        }
        assert_eq!(hex("#00abF2"), Some(0xabf2));
        assert_eq!(hex("00xyzz"), None);
        let mut s = Picker {
            base: 0,
            color: Hsv::new((255, 0, 0)),
            scale: 1.,
            drag: 0,
            valid: true,
            result: None,
            done: false,
        };
        s.update(100, 90, true);
        s.update(-600, -700, false);
        assert_eq!(pack(s.color.rgb()), 0xffffff);
        s.update(900, 700, false);
        assert_eq!(pack(s.color.rgb()), 0);
        s.update(125, 438, true);
        assert!(s.done && s.result.is_none());
    }
    #[test]
    #[ignore = "Creates an offscreen native palette, types a colour, accepts or cancels"]
    fn native_picker_accepts_hex_and_cancels() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, IsWindowEnabled};
        unsafe extern "system" fn drive(_: HWND, _: u32, timer: usize, _: u32) {
            let _ = KillTimer(None, timer);
            let win = GetActiveWindow();
            if let Ok(edit) = GetDlgItem(Some(win), FIELD) {
                let _ = SetWindowTextW(edit, &HSTRING::from("#5120cA"));
                let accept = STATE.get().is_some_and(|s| s.base != 0);
                let _ = PostMessageW(
                    Some(edit),
                    WM_KEYDOWN,
                    WPARAM(if accept { 13 } else { 27 }),
                    LPARAM(0),
                );
            } else {
                STATE.set(STATE.get().map(|mut p| {
                    p.done = true;
                    p
                }));
            }
        }
        unsafe {
            let parent = create_panel(HWND::default()).unwrap();
            SetWindowPos(
                parent,
                None,
                -28000,
                -28000,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
            .unwrap();
            for (base, expect) in [(0x123456, Some(0x5120ca)), (0, None)] {
                assert_ne!(SetTimer(None, 0, 80, Some(drive)), 0);
                assert_eq!(open(parent, base), expect);
                assert!(IsWindowEnabled(parent).as_bool());
            }
            DestroyWindow(parent).unwrap();
        }
    }

    #[test]
    #[ignore = "Exports palette for visual verification"]
    fn export_picker() {
        LANG.store(2, Ordering::Relaxed);
        UI_THEME.with(|v| v.set(1));
        unsafe {
            let frame = Surface::new(W, H).unwrap();
            let s = Picker {
                base: 0x7355dc,
                color: Hsv::new(unpack(0x35d7b2)),
                scale: 1.,
                drag: 0,
                valid: true,
                result: None,
                done: false,
            };
            s.draw(frame.dc);
            let _ = GdiFlush();
            let mut out = Buf::new(W, H, 0);
            for (i, p) in out.px.iter_mut().enumerate() {
                *p = 0xff000000 | *frame.bits.add(i)
            }
            crate::app_tests::save(
                std::path::PathBuf::from(std::env::var("WAVEBAR_QA_DIR").unwrap())
                    .join("picker.bmp"),
                &out,
            );
        }
    }
}
