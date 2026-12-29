//! Now Playing Taskbar: the current track right on the Windows taskbar, next to the tray, drawn the
//! way BatteryHub draws its battery strip (layered child window of Shell_TrayWnd, Segoe Fluent icon +
//! Segoe UI Variable text, hover card, Windows 11 style menu).
//!
//! The look and the placement technique follow ferloom's BatteryHub (GPL-3.0); this program is
//! licensed GPL-3.0-or-later too.
#![windows_subsystem = "windows"]

mod media;
mod player_window;
mod dynamics;
mod obs;
mod volume;
mod card;
mod drop_motion;
mod word_effect;
mod glyph_glow;
mod lyric_layout;
mod game_drag;
mod lyrics;
mod translation_consent;
mod matching;
mod textfx;
mod placement;
mod frame_clock;
#[cfg(test)] mod qa_frame_bench;
#[cfg(test)] mod qa_frame_policy;
mod motion;
mod behavior;
mod startup;
mod settings_window;
mod lyric_languages;
mod appearance;
mod word_gradient;
mod ambient;
mod cover_motion;
mod timing;
mod holidays;
mod effects;
mod text_fonts;
mod clipboard;

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::{w, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Registry::{REG_DWORD, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, SetCapture, ReleaseCapture};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::Win32::UI::Shell::{Shell_NotifyIconW, NOTIFYICONDATAW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE};

use media::{Cmd, Snapshot};

static MEDIA_UPDATE: std::sync::Mutex<Option<Snapshot>> = std::sync::Mutex::new(None);
const WM_TRACK: u32 = WM_APP + 1;
const TIMER_PLACE: usize = 1;
const TIMER_HOVER: usize = 2;
const TIMER_DATA: usize = 3;
const TIMER_RESUME_TRACK:usize=4;
const PREVIEW_ENTRANCE: u32 = 9;
const WM_FRAME: u32 = WM_APP + 2;
const WM_TRAY: u32 = WM_APP + 3;
const WM_SETTINGS: u32 = WM_APP + 4;
const RELEASE_NAME: &str = concat!("WaveBar ", env!("WAVEBAR_RELEASE_DISPLAY"));
const DISPLAY_RELEASE_NAME: &str = RELEASE_NAME;
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

// ---- tiny i18n ------------------------------------------------------------------------------------

mod loc;
static LANG:AtomicU32=AtomicU32::new(0);

fn t(en: &'static str, ru: &'static str) -> &'static str {
    if loc::current()==1 {en} else {loc::tr(ru)}
}

// ---- colours / pixels -----------------------------------------------------------------------------

type Rgb = (u8, u8, u8);

fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round().clamp(0.0, 255.0) as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

fn lum(c: Rgb) -> f32 {
    0.2126 * c.0 as f32 + 0.7152 * c.1 as f32 + 0.0722 * c.2 as f32
}

/// `src` (straight colour, alpha 0..=255) over a premultiplied pixel.
fn over(d: &mut u32, c: Rgb, a: u32) {
    if a == 0 {
        return;
    }
    let (pr, pg, pb) = (c.0 as u32 * a / 255, c.1 as u32 * a / 255, c.2 as u32 * a / 255);
    let inv = 255 - a;
    let (da, dr, dg, db) = (*d >> 24, (*d >> 16) & 255, (*d >> 8) & 255, *d & 255);
    let oa = a + da * inv / 255;
    let or = pr + dr * inv / 255;
    let og = pg + dg * inv / 255;
    let ob = pb + db * inv / 255;
    *d = oa.min(255) << 24 | or.min(255) << 16 | og.min(255) << 8 | ob.min(255);
}

/// Coverage (0..1) of a rounded rectangle `w`x`h` with radius `r` at the pixel centre (px, py).
fn rr_cov(px: f32, py: f32, w: f32, h: f32, r: f32) -> f32 {
    if (px >= r && px <= w - r) || (py >= r && py <= h - r) { return 1.0; }
    let (cx, cy) = (px - w / 2.0, py - h / 2.0);
    let (qx, qy) = (cx.abs() - (w / 2.0 - r), cy.abs() - (h / 2.0 - r));
    let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
    (0.5 - d).clamp(0.0, 1.0)
}

/// Paint an opaque horizontal gradient once per column. All rows have the same
/// opaque centre; only the four corner squares need coverage and alpha blending.
fn strip_plate(b: &mut Buf, start: Rgb, end: Rgb, gradient: bool, radius: f32) {
    let (w,h)=(b.w,b.h);
    let stride=w as usize;
    let opaque=|(r,g,b):Rgb| 0xff00_0000 | u32::from(r)<<16 | u32::from(g)<<8 | u32::from(b);
    let (row,rest)=b.px.split_at_mut(stride);
    if gradient {
        for (x,p) in row.iter_mut().enumerate() {
            *p=opaque(mix(start,end,x as f32/(w-1).max(1) as f32));
        }
    } else {row.fill(opaque(start));}
    for dst in rest.chunks_exact_mut(stride) {dst.copy_from_slice(row);}
    let n=radius.ceil().max(0.0) as i32;
    let (cx,cy)=(n.min(w),n.min(h));
    for y in (0..cy).chain((h-cy).max(cy)..h) {
        for x in (0..cx).chain((w-cx).max(cx)..w) {
            let a=(255.*rr_cov(x as f32+0.5,y as f32+0.5,w as f32,h as f32,radius)).round() as u32;
            if a<255 {
                let p=&mut b.px[(y*w+x) as usize];
                let c=((*p>>16) as u8,(*p>>8) as u8,*p as u8);
                *p=0x0100_0000; // same alpha-1 hit-test field as an unpainted strip
                over(p,c,a);
            }
        }
    }
}

#[derive(Clone)]
struct Buf {
    px: Vec<u32>,
    w: i32,
    h: i32,
}

impl Buf {
    fn new(w: i32, h: i32, fill: u32) -> Buf {
        Buf { px: vec![fill; (w.max(1) * h.max(1)) as usize], w: w.max(1), h: h.max(1) }
    }

    fn fill_rr(&mut self, x: i32, y: i32, w: i32, h: i32, r: f32, c: Rgb, alpha: u32) {
        for yy in y.max(0)..(y + h).min(self.h) {
            for xx in x.max(0)..(x + w).min(self.w) {
                let cov = rr_cov((xx - x) as f32 + 0.5, (yy - y) as f32 + 0.5, w as f32, h as f32, r);
                let a = (cov * alpha as f32) as u32;
                over(&mut self.px[(yy * self.w + xx) as usize], c, a);
            }
        }
    }

    /// Composites a text coverage mask at (x, y).
    fn text(&mut self, cov: &[u8], cw: i32, ch: i32, x: i32, y: i32, c: Rgb, alpha: u32) {
        for cy in 0..ch {
            let yy = y + cy;
            if yy < 0 || yy >= self.h {
                continue;
            }
            for cx in 0..cw {
                let xx = x + cx;
                if xx < 0 || xx >= self.w {
                    continue;
                }
                let a = cov[(cy * cw + cx) as usize] as u32 * alpha / 255;
                over(&mut self.px[(yy * self.w + xx) as usize], c, a);
            }
        }
    }

    /// Album art scaled to `side`, rounded corners.
    fn art(&mut self, art: &media::Art, x: i32, y: i32, side: i32, r: f32) {
        let k = art.side as f32 / side as f32;
        let at = |ix: i32, iy: i32| -> (f32, f32, f32) {
            let p = art.px[(iy.clamp(0, art.side - 1) * art.side + ix.clamp(0, art.side - 1)) as usize];
            (((p >> 16) & 255) as f32, ((p >> 8) & 255) as f32, (p & 255) as f32)
        };
        for dy in 0..side {
            for dx in 0..side {
                let (xx, yy) = (x + dx, y + dy);
                if xx < 0 || yy < 0 || xx >= self.w || yy >= self.h {
                    continue;
                }
                let cov = rr_cov(dx as f32 + 0.5, dy as f32 + 0.5, side as f32, side as f32, r);
                if cov <= 0.0 {
                    continue;
                }
                let (u, v) = ((dx as f32 + 0.5) * k - 0.5, (dy as f32 + 0.5) * k - 0.5);
                let (x0, y0) = (u.floor() as i32, v.floor() as i32);
                let (fx, fy) = (u - x0 as f32, v - y0 as f32);
                let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
                let l = |p: f32, q: f32, r_: f32, s: f32| (p * (1.0 - fx) + q * fx) * (1.0 - fy) + (r_ * (1.0 - fx) + s * fx) * fy;
                let col = (l(a.0, b.0, c.0, d.0) as u8, l(a.1, b.1, c.1, d.1) as u8, l(a.2, b.2, c.2, d.2) as u8);
                over(&mut self.px[(yy * self.w + xx) as usize], col, (cov * 255.0) as u32);
            }
        }
    }
}

// ---- GDI text -------------------------------------------------------------------------------------

fn make_font(px: i32, weight: i32, face: &str) -> HFONT {
    unsafe {
        CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, &HSTRING::from(face))
    }
}

fn del_font(f: HFONT) {
    unsafe {
        let _ = DeleteObject(HGDIOBJ(f.0));
    }
}

fn face_exists(face: &str) -> bool {
    unsafe {
        let f = make_font(16, 400, face);
        let dc = CreateCompatibleDC(None);
        let old = SelectObject(dc, HGDIOBJ(f.0));
        let mut buf = [0u16; 64];
        let n = GetTextFaceW(dc, Some(&mut buf)) as usize;
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        del_font(f);
        String::from_utf16_lossy(&buf[..n.saturating_sub(1).min(63)]).eq_ignore_ascii_case(face)
    }
}

fn text_face() -> &'static str {
    static F: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    F.get_or_init(|| if face_exists("Segoe UI Variable Text") { "Segoe UI Variable Text" } else { "Segoe UI" })
}

fn icon_face() -> &'static str {
    static F: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    F.get_or_init(|| if face_exists("Segoe Fluent Icons") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" })
}

// Keep the Win32 pixel layout explicit: the signed height selects row order,
// BI_RGB needs no image-size override, and one 32-bit pixel occupies one u32.
// https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-bitmapinfoheader
fn dib_info(width: i32, height: i32) -> BITMAPINFO {
    let mut info = BITMAPINFO::default();
    let header = &mut info.bmiHeader;
    header.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    header.biWidth = width;
    header.biHeight = -height;
    header.biPlanes = 1;
    header.biBitCount = u32::BITS as u16;
    header.biCompression = BI_RGB.0;
    info
}

unsafe fn make_dib(dc: HDC, w: i32, h: i32) -> Option<(HBITMAP, *mut u32)> {
    let bmi = dib_info(w, h);
    let mut bits: *mut c_void = std::ptr::null_mut();
    let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
    (!bits.is_null()).then_some((bmp, bits as *mut u32))
}

#[cfg(test)]
mod dib_contract_tests {
    use super::*;

    #[test]
    fn header_layout_and_signed_dimensions_match_the_existing_contract() {
        assert_eq!(size_of::<BITMAPINFOHEADER>(), 40);
        assert_eq!(size_of::<BITMAPINFO>(), 44);
        assert_eq!(std::mem::offset_of!(BITMAPINFO, bmiColors), 40);
        for (width, height) in [(0, 0), (1, 1), (64, 32), (1000, 96), (2, -3),
                                (-7, 9), (i32::MAX, i32::MAX), (i32::MIN, -i32::MAX)] {
            let info = dib_info(width, height);
            let h = &info.bmiHeader;
            assert_eq!((h.biSize, h.biWidth, h.biHeight, h.biPlanes, h.biBitCount),
                       (40, width, -height, 1, 32));
            assert_eq!((h.biCompression, h.biSizeImage, h.biXPelsPerMeter, h.biYPelsPerMeter,
                        h.biClrUsed, h.biClrImportant), (0, 0, 0, 0, 0, 0));
            let c = &info.bmiColors[0];
            assert_eq!((c.rgbBlue, c.rgbGreen, c.rgbRed, c.rgbReserved), (0, 0, 0, 0));
        }
    }

    #[test]
    fn native_dib_rows_have_the_expected_orientation_and_colour() {
        // A 2x2 bitmap in a memory-only DC, not a physical window or screen.
        // COLORREF uses R,G,B order; DIB words written below use B,G,R order.
        for height in [2, -2] {
            unsafe {
                let dc = CreateCompatibleDC(None);
                assert!(!dc.is_invalid());
                let Some((bmp, bits)) = make_dib(dc, 2, height) else {
                    let _ = DeleteDC(dc);
                    panic!("CreateDIBSection failed for height {height}");
                };
                let previous = SelectObject(dc, HGDIOBJ(bmp.0));
                std::ptr::copy_nonoverlapping([0x000000ff, 0x000000ff, 0x0000ff00, 0x0000ff00].as_ptr(),
                                              bits, 4);
                let _ = GdiFlush();
                let top = GetPixel(dc, 0, 0).0;
                let bottom = GetPixel(dc, 0, 1).0;
                let _ = SelectObject(dc, previous);
                let _ = DeleteObject(HGDIOBJ(bmp.0));
                let _ = DeleteDC(dc);
                assert_eq!((top, bottom), if height > 0 { (0x00ff0000, 0x0000ff00) }
                                        else { (0x0000ff00, 0x00ff0000) });
            }
        }
    }
}

fn text_width(font: HFONT, text: &str) -> i32 {
    if text.is_empty() { return 0; }
    unsafe {
        let dc = CreateCompatibleDC(None);
        let old = SelectObject(dc, HGDIOBJ(font.0));
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut sz = SIZE::default();
        if let Some(plan)=text_fonts::mixed::layout(dc,font,&wide){sz.cx=plan.width;} else {
            let _ = GetTextExtentPoint32W(dc, &wide, &mut sz);
        }
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        sz.cx
    }
}

// Render small type at double resolution and average the gray coverage. GDI
// sometimes suppresses native anti-aliasing below a family's minimum size,
// which otherwise produces hard, broken-looking edges on short taskbars.
const MASK_SCALE: i32 = 2;

fn scaled_mask_font(font: HFONT) -> Option<HFONT> {
    mask_font_at(font, MASK_SCALE)
}

fn mask_font_at(font: HFONT, factor: i32) -> Option<HFONT> {
    unsafe {
        let mut logical = LOGFONTW::default();
        if GetObjectW(HGDIOBJ(font.0), size_of::<LOGFONTW>() as i32,
            Some((&mut logical as *mut LOGFONTW).cast())) == 0 { return None; }
        logical.lfHeight = logical.lfHeight.checked_mul(factor)?;
        logical.lfWidth = logical.lfWidth.checked_mul(factor)?;
        logical.lfQuality = ANTIALIASED_QUALITY;
        let scaled = CreateFontIndirectW(&logical);
        (!scaled.0.is_null()).then_some(scaled)
    }
}

fn mask_text_width(font: HFONT, text: &str) -> i32 {
    let Some(scaled) = scaled_mask_font(font) else { return text_width(font, text); };
    let width = text_width(scaled, text);
    del_font(scaled);
    (width + MASK_SCALE - 1) / MASK_SCALE
}

/// Draw text to a gray mask and downsample its coverage, preserving fractional
/// edge pixels without subpixel RGB fringes on the transparent widget.
fn cover(font: HFONT, text: &str, w: i32, h: i32, flags: DRAW_TEXT_FORMAT) -> Vec<u8> {
    let (w, h) = (w.max(1), h.max(1));
    if text.is_empty() { return vec![0; (w * h) as usize]; }
    let Some(scaled) = scaled_mask_font(font) else { return native_cover(font, text, w, h, flags); };
    // Keep an oversized line from allocating unbounded temporary bitmaps.
    // The usual widget/card requests are comfortably below this maximum.
    if i64::from(w) * i64::from(h) > 4_000_000 {
        del_font(scaled);
        return native_cover(font, text, w, h, flags);
    }
    let native_w = w * MASK_SCALE;
    let raw = native_cover(scaled, text, native_w, h * MASK_SCALE, flags);
    del_font(scaled);
    let mut result = Vec::with_capacity((w * h) as usize);
    for pair in raw.chunks_exact((native_w * MASK_SCALE) as usize) {
        let (upper, lower) = pair.split_at(native_w as usize);
        for (u, l) in upper.chunks_exact(2).zip(lower.chunks_exact(2)) {
            let sum = u16::from(u[0]) + u16::from(u[1]) + u16::from(l[0]) + u16::from(l[1]);
            result.push(((sum + 2) / 4) as u8);
        }
    }
    result
}

/// GDI paints white-on-black. The grayscale channel supplies alpha.
fn native_cover(font: HFONT, text: &str, w: i32, h: i32, flags: DRAW_TEXT_FORMAT) -> Vec<u8> {
    let (w, h) = (w.max(1), h.max(1));
    if text.is_empty() { return vec![0; (w * h) as usize]; }
    unsafe {
        let dc = CreateCompatibleDC(None);
        let Some((bmp, bits)) = make_dib(dc, w, h) else {
            let _ = DeleteDC(dc);
            return vec![0; (w * h) as usize];
        };
        let ob = SelectObject(dc, HGDIOBJ(bmp.0));
        let of = SelectObject(dc, HGDIOBJ(font.0));
        // DIB memory is not guaranteed to start black; stale coverage causes sparkling text.
        std::ptr::write_bytes(bits, 0, (w * h) as usize);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        let mut rc = RECT { left: 0, top: 0, right: w, bottom: h };
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        if !text_fonts::mixed::draw(dc,font,&wide,w,h,flags){
            DrawTextW(dc, &mut wide, &mut rc, flags | DT_NOPREFIX);
        }
        let _ = GdiFlush();
        let px = std::slice::from_raw_parts(bits, (w * h) as usize);
        let out = px.iter().map(|p| (p & 0xFF) as u8).collect();
        SelectObject(dc, of);
        SelectObject(dc, ob);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        let _ = DeleteDC(dc);
        out
    }
}

struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Surface {
    unsafe fn new(w: i32, h: i32) -> Option<Self> {
        let dc = CreateCompatibleDC(None);
        let Some((bmp, bits)) = make_dib(dc, w, h) else { let _ = DeleteDC(dc); return None; };
        let old = SelectObject(dc, HGDIOBJ(bmp.0));
        Some(Self { dc, bmp, old, bits, w, h })
    }
}

impl Drop for Surface {
    fn drop(&mut self) { unsafe {
        SelectObject(self.dc, self.old);
        let _ = DeleteObject(HGDIOBJ(self.bmp.0));
        let _ = DeleteDC(self.dc);
    } }
}

thread_local! {
    static SURFACES: RefCell<std::collections::HashMap<isize, Surface>> = RefCell::new(std::collections::HashMap::new());
}

/// Persistent DIBs avoid reallocating GDI objects for every frame.
unsafe fn present(hwnd: HWND, px: &[u32], w: i32, h: i32, at: Option<POINT>, alpha: u8) {
    SURFACES.with(|surfaces| {
        let mut surfaces = surfaces.borrow_mut();
        let id = hwnd.0 as isize;
        if surfaces.get(&id).is_none_or(|s| s.w != w || s.h != h) {
            surfaces.remove(&id);
            let Some(s) = Surface::new(w, h) else { return };
            surfaces.insert(id, s);
        }
        let s = &surfaces[&id];
        std::ptr::copy_nonoverlapping(px.as_ptr(), s.bits, px.len().min((w * h) as usize));
        let size = SIZE { cx: w, cy: h };
        let src = POINT::default();
        let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _upload = UpdateLayeredWindow(hwnd, None, at.as_ref().map(|p| p as *const POINT), Some(&size), Some(s.dc), Some(&src), COLORREF(0), Some(&bf), ULW_ALPHA);
        #[cfg(test)] qa_frame_bench::note_present(hwnd,_upload.is_ok());
    });
}

#[cfg(test)]
mod render_hotpath_regression {
    use super::*;
    #[test] fn plate_is_pixel_exact_for_solid_gradient_narrow_and_fractional_dpi() {
        for (w,h) in [(1,1),(3,7),(9,17),(25,16),(143,48),(497,72)] {
            for radius in [0.,1.5,7.,8.75,10.5,14.,28.] {
                for (start,end,gradient) in [((0,0,0),(255,255,255),false),((255,255,255),(0,0,0),false),((17,18,24),(27,29,39),true),((215,42,99),(12,185,225),true)] {
                    let mut expect=Buf::new(w,h,0x0100_0000);
                    for x in 0..w {
                        let k=if gradient{x as f32/(w-1).max(1) as f32}else{0.};
                        for y in 0..h {
                            let a=(255.*rr_cov(x as f32+0.5,y as f32+0.5,w as f32,h as f32,radius)).round() as u32;
                            over(&mut expect.px[(y*w+x) as usize],mix(start,end,k),a);
                        }
                    }
                    let mut out=Buf::new(w,h,0x0100_0000);strip_plate(&mut out,start,end,gradient,radius);
                    assert_eq!(out.px,expect.px,"{w}x{h} r={radius}");
                }
            }
        }
    }
    #[test] fn theme_read_is_bounded_and_native_notifications_refresh_immediately() {
        let start=Instant::now();let count=std::cell::Cell::new(0);
        SYSTEM_THEME.with(|slot| {
            slot.set(None);
            let get=|now,val| cached_taskbar_theme(slot,now,||{count.set(count.get()+1);val});
            for i in 0..720 {assert!(!get(start+Duration::from_micros(1_000_000*i/720),false));}
            assert_eq!(count.get(),1);
            let next=start+Duration::from_secs(1);
            assert!(get(next,true));assert_eq!(count.get(),2);
            for msg in [WM_SETTINGCHANGE,WM_THEMECHANGED,WM_SYSCOLORCHANGE,WM_DWMCOLORIZATIONCOLORCHANGED] {
                invalidate_system_theme(msg);assert!(!get(next,false));assert!(slot.get().is_some());
            }
            assert_eq!(count.get(),6);slot.set(None);
        });
    }
}

// ---- system theme ---------------------------------------------------------------------------------

fn reg_dword(sub: &str, name: &str) -> Option<u32> {
    let mut v: u32 = 0;
    let mut size = 4u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(sub), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut c_void), Some(&mut size)) };
    r.is_ok().then_some(v)
}

fn default_anchor(build:u32)->u32 {if (10240..22000).contains(&build){2}else{1}}
fn windows_anchor()->u32 {
    static ANCHOR: std::sync::OnceLock<u32>=std::sync::OnceLock::new();
    *ANCHOR.get_or_init(||unsafe{
        let mut buf=[0u16;24]; let mut n=48;
        let _=RegGetValueW(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),w!("CurrentBuildNumber"),RRF_RT_REG_SZ,None,Some(buf.as_mut_ptr().cast()),Some(&mut n));
        default_anchor(String::from_utf16_lossy(&buf).trim_matches('\0').parse().unwrap_or(0))
    })
}
thread_local! {
    static SYSTEM_THEME: std::cell::Cell<Option<(Instant,bool)>>=const{std::cell::Cell::new(None)};
}

fn cached_taskbar_theme(slot:&std::cell::Cell<Option<(Instant,bool)>>,now:Instant,load:impl FnOnce()->bool)->bool {
    if let Some((time,light))=slot.get() {
        if now.saturating_duration_since(time)<Duration::from_secs(1) {return light;}
    }
    let light=load();slot.set(Some((now,light)));light
}

fn invalidate_system_theme(msg:u32) {
    if matches!(msg, WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED) {
        SYSTEM_THEME.with(|v|v.set(None));
    }
}

fn taskbar_is_light() -> bool {
    SYSTEM_THEME.with(|slot|cached_taskbar_theme(slot,Instant::now(),||
        reg_dword("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", "SystemUsesLightTheme").is_some_and(|v|v!=0)))
}

/// The settings window and tray menu share one process-lifetime loader
/// reference. Reopening the context menu must not acquire another reference.
fn theme_module() -> Option<windows::Win32::Foundation::HMODULE> {
    static MODULE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let raw=*MODULE.get_or_init(|| unsafe {
        LoadLibraryExW(w!("uxtheme.dll"),None,LOAD_LIBRARY_SEARCH_SYSTEM32)
            .map(|m|m.0 as usize).unwrap_or(0)
    });
    (raw!=0).then_some(windows::Win32::Foundation::HMODULE(raw as *mut c_void))
}

/// uxtheme's unnamed exports 135 / 136 (what Explorer uses for dark context menus).
fn set_menu_theme(dark: bool) {
    unsafe {
        let Some(m)=theme_module() else { return };
        let ord = |n: usize| GetProcAddress(m, PCSTR(n as *const u8));
        if let Some(f) = ord(135) {
            let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            f(if dark { 2 } else { 3 });
        }
        if let Some(f) = ord(136) {
            let f: unsafe extern "system" fn() = std::mem::transmute(f);
            f();
        }
    }
}

/// Last value written per registry value: saving the whole settings block on every click would
/// otherwise hit the registry ~40 times for a single change.
static WRITTEN: std::sync::Mutex<Option<std::collections::HashMap<String, u32>>> = std::sync::Mutex::new(None);

fn persist_dword(sub:&str,name:&str,v:u32)->bool{
    unsafe{RegSetKeyValueW(HKEY_CURRENT_USER,&HSTRING::from(sub),&HSTRING::from(name),REG_DWORD.0,Some(&v as *const u32 as *const c_void),4).is_ok()}
}

fn set_dword(sub: &str, name: &str, v: u32) {
    let key=format!("{sub}\\{name}");
    if WRITTEN.lock().unwrap_or_else(|e|e.into_inner()).as_ref().is_some_and(|m|m.get(&key)==Some(&v)){return;}
    // A failed registry write must be retried on the next save.
    if persist_dword(sub,name,v){
        WRITTEN.lock().unwrap_or_else(|e|e.into_inner()).get_or_insert_with(Default::default).insert(key,v);
    }
}

/// Box-filters album art down to `side` px (the strip shows it small; plain sampling would shimmer).
fn downscale(art: &media::Art, side: i32) -> media::Art {
    let k = art.side as f32 / side as f32;
    let mut px = Vec::with_capacity((side * side) as usize);
    for y in 0..side {
        for x in 0..side {
            let (x0, x1) = ((x as f32 * k).floor() as i32, (((x + 1) as f32 * k).ceil() as i32).min(art.side).max(1));
            let (y0, y1) = ((y as f32 * k).floor() as i32, (((y + 1) as f32 * k).ceil() as i32).min(art.side).max(1));
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            for yy in y0..y1.max(y0 + 1) {
                for xx in x0..x1.max(x0 + 1) {
                    let p = art.px[(yy.min(art.side - 1) * art.side + xx.min(art.side - 1)) as usize];
                    r += (p >> 16) & 255;
                    g += (p >> 8) & 255;
                    b += p & 255;
                    n += 1;
                }
            }
            let n = n.max(1);
            px.push(0xFF00_0000 | (r / n) << 16 | (g / n) << 8 | (b / n));
        }
    }
    media::Art { side, px, avg: art.avg, palette: art.palette }
}

/// A ring (track + clockwise progress from the top) of outer radius `ro`, `thick` wide.
fn draw_ring(b: &mut Buf, cx: f32, cy: f32, ro: f32, corner:f32, thick: f32, frac: f32, track: (Rgb, u32), col: Rgb) {
    let ri = ro - thick;
    let (x0, x1) = ((cx - ro - 1.0).floor().max(0.0) as i32, ((cx + ro + 1.0).ceil() as i32).min(b.w));
    let (y0, y1) = ((cy - ro - 1.0).floor().max(0.0) as i32, ((cy + ro + 1.0).ceil() as i32).min(b.h));
    for y in y0..y1 {
        for x in x0..x1 {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            // Rounded rectangle distance becomes circular at corner == ro.
            let (qx,qy)=(dx.abs()-(ro-corner),dy.abs()-(ro-corner));
            let r = (qx.max(0.).powi(2)+qy.max(0.).powi(2)).sqrt()+qx.max(qy).min(0.)+ro-corner;
            let cov = (r - ri).min(ro - r) + 0.5;
            let cov = cov.clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let mut ang = dx.atan2(-dy);
            if ang < 0.0 {
                ang += std::f32::consts::TAU;
            }
            let d = &mut b.px[(y * b.w + x) as usize];
            over(d, track.0, (track.1 as f32 * cov) as u32);
            if ang / std::f32::consts::TAU <= frac {
                over(d, col, (255.0 * cov) as u32);
            }
        }
    }
}

// ---- settings ---------------------------------------------------------------------------------------

const SKEY: &str = "Software\\NowPlayingTaskbar";
// Logical (96-DPI) text widths, not the physical size of the whole widget.
const MAXW: [i32; 11] = [150,200,250,300,400,500,600,700,800,900,1000];
fn saved_manual_width(value: i32) -> i32 {
    if value == 230 { 250 } else { value.clamp(100,MAXW[MAXW.len()-1]) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    game_pos:Option<u32>,
    enabled: bool,
    anchor: u32,
    x: i32,
    y: i32,
}

impl Default for Layout {
    fn default() -> Self { Self { game_pos:None, enabled: true, anchor: 0, x: placement::DEFAULT_X, y: 0 } }
}

/// Effect, speed and delay of one text line (index into `textfx::SPEEDS_MS` / `DELAYS_MS`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct FxSetting {
    effect: u32,
    speed: u32,
    delay: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Settings {
    fx: [FxSetting; 2], // title, artist
    fx_loop: bool,
    text_size: u32,    // 1..=10
    text_font: u32,    // stable identifier in text_fonts
    text_weight: u32,  // 0 regular, 1 bold title, 2 all bold
    text_color: u32,   // 0 auto, 1 artwork, 2 complementary, 3 custom
    text_rgb: u32,
    text_gradient: u32,
    gradient_first: u32,
    gradient_last: u32,
    cover_shape: u32,  // 0 rounded, 1 square, 2 circle
    marq_speed: u32,   // 0 slow, 1 normal, 2 fast
    tolerance: u32,    // seconds a lyrics record's length may differ
    cover: bool,
    ring: bool,
    show_text: bool,
    text_mode: u32, // 0 artist - title, 1 title, 2 artist
    max_w: i32,
    layout: Layout,
    appear: u32, // 0 none, 1 rise, 2 spring, 3 fade
    change: u32, // 0 none, 1 blur slide, 2 crossfade, 3 vertical
    duration: u32,
    lyrics_offset: i32,
    song_key: Option<u64>,
    song_offset: i32,
    local_only: bool,
    expression: u32,
    lyric_style: u32,
    sync_mode: u32,
    strict_motion:bool,
    ink_mode:u32,
    single_word:bool,
    line_rgb:u32,
    word_rgb:u32,
    text_glow:bool,
    text_glow_mode:u32,
    text_glow_rgb:u32,
    text_glow_intensity:u32,
    ink_strength:u32,
    queue_mode:u32,
    next_label:bool,
    line_motion:u32,
    upcoming: u32,
    entrance_hint: bool,
    frame_limit: u32, // 0 automatic, otherwise a user-selected cap
    plate: bool,
    eq: bool,
    obs: bool,
    hover_card: bool,
    game_overlay: bool,
    toggle_on_click: bool,
    card_progress: bool,
    card_buttons: bool,
    card_options: u32,
    dual: bool,
    mirror: u32,
    service: u32,
    idle_behavior: u32, // 0 fade, 1 keep visible, 2 instant, 3 slide+blur, 4 shrink
    idle_duration: u32,
    ambient: u32,
    holiday: u32,
    bg_speed: u32,
    bg_density: u32,
    bg_size: u32,
    bg_brightness: u32,
    bg_color: u32,
    cover_fx: u32,
    cover_speed: u32,
    orbit_count: u32,
    auto_width: bool,
    lane_fraction: u32,
    pause_slide: bool,
    pause_ms: u32,
    translation: lyrics::translate::Options,
    translation_online_consent: bool,
    // None = no size-disclosed selection. Merely upgrading or using the card
    // must not start a full-pack download. Stored with existing app preferences.
    translation_pack: Option<u32>,
    translation_pack_target: Option<u32>,
    lyrics_priority: u32,
    lang: u32,
    ui_theme: u32,
    strip_theme: u32,
    custom_color: u32,
    custom_color_end: u32,
    gradient: bool,
    motion_blur: u32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            fx: [FxSetting { effect: 4, speed: 1, delay: 0 },
                 FxSetting { effect: 3, speed: 1, delay: 1 }],
            fx_loop: false,
            text_size: 7,
            text_font: 22,
            text_weight: 2,
            text_color: 0,
            text_rgb: 0xffffff,
            text_gradient: 0,
            gradient_first: word_gradient::FIRST_COLOR,
            gradient_last: word_gradient::LAST_COLOR,
            cover_shape: 0,
            marq_speed: 1,
            tolerance: 12,
            cover: true,
            ring: true,
            show_text: true,
            text_mode: 3,
            max_w: 400,
            layout: Layout { anchor: windows_anchor(), ..Layout::default() },
            appear: 1,
            change: 1,
            duration: 220,
            lyrics_offset: 0,
            song_key: None,
            song_offset: 0,
            local_only:false,
            expression: 2,
            lyric_style: 0,
            sync_mode: 0,
            strict_motion:false,
            ink_mode:0, single_word:false, line_rgb:0xFFF3EE, word_rgb:0xFF9672,
            text_glow:false,text_glow_mode:0,text_glow_rgb:0xFFFFFF,text_glow_intensity:1,
            ink_strength:2,
            queue_mode:0,
            next_label:true,
            line_motion:0,
            upcoming: 0,
            entrance_hint: true,
            frame_limit: 0,
            plate: false,
            eq: true,
            obs: false,
            hover_card: true,
            game_overlay: false,
            toggle_on_click: true,
            card_progress: true,
            card_buttons: true,
            card_options: 14, dual: false, mirror: 0, service: 0,
            idle_behavior: 3,
            idle_duration: 350,
            ambient: 7,
            holiday: 0,
            bg_speed: 2,
            bg_density: 2,
            bg_size: 1,
            bg_brightness: 1,
            bg_color: 0,
            cover_fx: 5,
            cover_speed: 2,
            orbit_count: 2,
            auto_width: true,
            lane_fraction: 100,
            pause_slide: true,
            pause_ms: 350,
            translation: lyrics::translate::Options::default(),
            translation_online_consent: false,
            translation_pack: None,
            translation_pack_target: None,
            lyrics_priority: 4,
            lang: 2,
            ui_theme: 1,
            strip_theme: 0,
            custom_color: 0x17121f,
            custom_color_end: 0x36204e,
            gradient: true,
            motion_blur: 2,
        }
    }
}

impl Settings {
    /// One-word display needs genuine source boundaries even when the ordinary
    /// line view is set to estimation-only (2) or lines-only (3). Keep the
    /// stored fallback choice: 2→0, 3→1; turning the display off restores it.
    fn lyric_timing(&self)->u32 {
        if self.single_word { self.sync_mode.min(3)%2 } else { self.sync_mode }
    }

    fn load(display: &str, enabled: bool) -> Settings {
        let d = Settings::default();
        let b = |n: &str, v: bool| reg_dword(SKEY, n).map(|x| x != 0).unwrap_or(v);
        let u = |n: &str, v: u32| reg_dword(SKEY, n).unwrap_or(v);
        let i = |n: &str, v: i32| reg_dword(SKEY, n).map(|x| x as i32).unwrap_or(v);
        let fx = |l: usize| FxSetting {
            effect: effects::sanitize_text(u(&format!("Fx{l}Effect"), d.fx[l].effect)),
            speed: u(&format!("Fx{l}Speed"), d.fx[l].speed).min(3),
            delay: u(&format!("Fx{l}Delay"), d.fx[l].delay).min(4),
        };
        let tolerance = match u("LyricsTolerance", d.tolerance) { v @ (5 | 12 | 20 | 30) => v, _ => 12 };
        lyrics::TOLERANCE.store(tolerance, Ordering::Relaxed);
        let (translation_online,translation_online_consent)=translation_consent::load(
            u("TranslationMode",0),reg_dword(SKEY,"TranslationOnlineFallback"),reg_dword(SKEY,translation_consent::KEY));
        Settings {
            fx: [fx(0), fx(1)],
            fx_loop: b("FxLoop", d.fx_loop),
            text_size: reg_dword(SKEY,"TextSize10").or_else(||reg_dword(SKEY,"TextSize").map(|v|[5,3,7,9][v.min(3) as usize])).unwrap_or(d.text_size).clamp(1,10),
            text_font: text_fonts::sanitize(u("TextFont", d.text_font)),
            text_weight: u("TextWeight", d.text_weight).min(2),
            text_color: u("TextPalette", u("TextColor", d.text_color).min(1)).min(3),
            text_rgb: u("TextRGB", d.text_rgb) & 0xffffff,
            text_gradient: word_gradient::sanitize(u("TextGradient", d.text_gradient)),
            gradient_first: u("TextGradientFirst", d.gradient_first) & 0xffffff,
            gradient_last: u("TextGradientLast", d.gradient_last) & 0xffffff,
            cover_shape: u("CoverShape", d.cover_shape).min(2),
            marq_speed: u("MarqueeSpeed", d.marq_speed).min(2),
            tolerance,
            cover: b("Cover", d.cover),
            ring: b("Ring", d.ring),
            show_text: b("ShowText", d.show_text) || !b("Cover", d.cover),
            text_mode: u("TextMode", d.text_mode).min(3),
            max_w: saved_manual_width(i("MaxWidth", d.max_w)),
            layout: {
                let key = format!("{SKEY}\\Displays\\{display}");
                Layout {
                    game_pos:reg_dword(&key,"GamePosition").filter(|v|*v!=u32::MAX),
                    enabled,
                    anchor: reg_dword(&key, "Anchor").unwrap_or(d.layout.anchor).min(3),
                    x: placement::load_x(reg_dword(&key, "X"), reg_dword(SKEY,"OffsetX")),
                    y: reg_dword(&key, "Y").map(|v| v as i32).unwrap_or(i("OffsetY", 0)).clamp(-1000, 1000),
                }
            },
            appear: effects::sanitize_appear(u("AppearAnimationV3", d.appear)),
            change: effects::sanitize_change(u("ChangeAnimation", d.change)),
            duration: u("AnimationDuration", d.duration).clamp(100, 1200),
            song_key:None,
            song_offset:0,
            local_only:b("LocalLyricsOnly",false),
            lyrics_offset: i("LyricsOffsetMs", 0).clamp(-10000, 10000),
            expression: u("LyricExpression", d.expression).min(3),
            lyric_style: u("LyricStyle", d.lyric_style).min(word_effect::STYLES.len() as u32 - 1),
            strict_motion:b("MotionNeedsWordSync",false),
            ink_mode:u("WordPalette",0).min(4),
            single_word:b("SingleWord",false),
            line_rgb:u("LineRgb",d.line_rgb)&0xFFFFFF,word_rgb:u("WordRgb",d.word_rgb)&0xFFFFFF,
            text_glow:b("TextGlow",d.text_glow),
            text_glow_mode:u("TextGlowMode",d.text_glow_mode).min(2),
            text_glow_rgb:u("TextGlowRgb",d.text_glow_rgb)&0xFFFFFF,
            text_glow_intensity:u("TextGlowIntensity",d.text_glow_intensity).min(2),
            ink_strength:u("WordContrast",2).min(3),
            queue_mode:match u("SpotifyQueueAccess",0){n @ (1|2)=>n,_=>0},
            next_label:b("ShowNext",true),
            line_motion:u("LineMotion",0).min(4),
            // The former mode 2 combined ordinary and instrumental previews.
            upcoming: u("UpcomingLine", d.upcoming).min(1),
            entrance_hint: b("EntranceHint", d.entrance_hint),
            sync_mode: u("LyricTimingMode", if b("EstimateLyricWords", true) { 0 } else { 1 }).min(3),
            frame_limit: frame_clock::saved_rate(u("FrameLimit", 0)),
            plate: b("Plate", d.plate) && u("StripTheme", 0) != 0,
            eq: b("Equalizer", d.eq),
            obs: b("ObsEnabled", false),
            hover_card: b("HoverCard", d.hover_card),
            game_overlay: b("GameOverlay", d.game_overlay),
            // The old Open player (1) and Nothing (2) both leave playback alone.
            toggle_on_click: u("LeftClick", 0) == 0,
            card_progress: b("CardProgress", d.card_progress),
            card_buttons: b("CardButtons", d.card_buttons),
            card_options: u("CardOptions",14)&14, dual:b("Bilingual",false),
            mirror:u("Mirror",0).min(2),service:u("Service",0).min(7),
            idle_behavior: u("IdleBehavior", d.idle_behavior).min(4),
            idle_duration: match u("IdleDuration", d.idle_duration) { v @ (350 | 650 | 1000) => v, _ => 650 },
            holiday: u("HolidayTheme", d.holiday).min(5),
            ambient: effects::sanitize_ambient(u("AmbientAnimation", d.ambient)),
            bg_speed: u("BackgroundSpeed", d.bg_speed).min(4),
            bg_density: u("BackgroundDensity", d.bg_density).min(3),
            bg_size: u("BackgroundSize", d.bg_size).min(3),
            bg_brightness: u("BackgroundBrightness", d.bg_brightness).min(3),
            bg_color: u("BackgroundColorMode", d.bg_color).min(5),
            cover_fx: u("CoverEffect", reg_dword(SKEY,"AmbientAnimation").map_or(d.cover_fx, |v| u32::from(v==4))).min(6),
            cover_speed: u("CoverSpeed", d.cover_speed).min(4),
            orbit_count: u("OrbitCount", d.orbit_count).min(5),
            auto_width: b("AutoWidth", true),
            lane_fraction: match u("LaneFraction", d.lane_fraction) { v @ (50 | 75 | 100) => v, _ => d.lane_fraction },
            pause_slide: b("PauseTextSlide", d.pause_slide),
            pause_ms: match u("PauseTextDuration", d.pause_ms) { v @ (200|350|500|800) => v, _ => 350 },
            translation_pack_target: reg_dword(SKEY,"TranslationPackTargetV1").filter(|id|lyrics::translate::IDS.contains(id)),
            translation_pack: reg_dword(SKEY,"TranslationPackPresetV1").filter(|v|*v<=2)
                .or_else(||(u("TranslationMode",0)!=0).then_some(0)),
            translation: lyrics::translate::Options {
                mode: match u("TranslationMode",0) {n @ (1|2) => n, _=>0},
                target:lyrics::translate::saved_target(reg_dword(SKEY,"TranslationTarget")),
                online:translation_online,
                sources:u("TranslationSources",d.translation.sources) & 0x37f,
            },
            translation_online_consent,
            lyrics_priority: u("LyricsPriority", d.lyrics_priority).min(5),
            lang: Some(u("Language", d.lang)).filter(|n|loc::IDS.contains(n)).unwrap_or(0),
            ui_theme: appearance::theme_id(appearance::theme_index(u("SettingsTheme", d.ui_theme))),
            strip_theme: if b("Plate",false) {u("StripTheme", d.strip_theme).min(7)} else {0},
            custom_color: u("CustomColor", d.custom_color) & 0x00ff_ffff,
            custom_color_end: u("CustomColorEnd", d.custom_color_end) & 0x00ff_ffff,
            gradient: b("Gradient", d.gradient),
            motion_blur: u("MotionBlur", d.motion_blur).min(3),
        }
    }

    fn save(&self, display: &str) {
        let b = |n: &str, v: bool| set_dword(SKEY, n, v as u32);
        for (l, f) in self.fx.iter().enumerate() {
            set_dword(SKEY, &format!("Fx{l}Effect"), f.effect);
            set_dword(SKEY, &format!("Fx{l}Speed"), f.speed);
            set_dword(SKEY, &format!("Fx{l}Delay"), f.delay);
        }
        b("FxLoop", self.fx_loop);
        set_dword(SKEY, "TextSize10", self.text_size);
        set_dword(SKEY, "TextFont", self.text_font);
        set_dword(SKEY, "TextWeight", self.text_weight);
        set_dword(SKEY, "TextPalette", self.text_color);
        set_dword(SKEY, "TextRGB", self.text_rgb);
        set_dword(SKEY, "TextGradient", self.text_gradient);
        set_dword(SKEY, "TextGradientFirst", self.gradient_first);
        set_dword(SKEY, "TextGradientLast", self.gradient_last);
        set_dword(SKEY, "CoverShape", self.cover_shape);
        set_dword(SKEY, "MarqueeSpeed", self.marq_speed);
        set_dword(SKEY, "LyricsTolerance", self.tolerance);
        b("Cover", self.cover);
        b("Ring", self.ring);
        b("ShowText", self.show_text);
        set_dword(SKEY, "TextMode", self.text_mode);
        set_dword(SKEY, "MaxWidth", self.max_w as u32);
        let key = format!("{SKEY}\\Displays\\{display}");
        // Monitor visibility is persisted only by the explicit monitor selector.
        // A temporary fallback while a chosen display is unplugged must not
        // become a permanent second enabled display on an unrelated save.
        set_dword(&key, "Anchor", self.layout.anchor);
        set_dword(&key, "AnchorSchema", 1);
        set_dword(&key, "X", self.layout.x as u32);
        set_dword(&key, "Y", self.layout.y as u32);
        set_dword(SKEY, "AppearAnimationV3", self.appear);
        set_dword(SKEY, "ChangeAnimation", self.change);
        set_dword(SKEY, "AnimationDuration", self.duration);
        set_dword(SKEY, "LyricsOffsetMs", self.lyrics_offset as u32);
        set_dword(SKEY, "LyricExpression", self.expression);
        set_dword(SKEY, "LyricStyle", self.lyric_style);
        b("MotionNeedsWordSync",self.strict_motion);
        set_dword(SKEY,"SpotifyQueueAccess",self.queue_mode);
        b("ShowNext",self.next_label);
        set_dword(SKEY,"WordPalette",self.ink_mode);
        set_dword(SKEY,"SingleWord",self.single_word as u32);
        set_dword(SKEY,"LineRgb",self.line_rgb);set_dword(SKEY,"WordRgb",self.word_rgb);
        b("TextGlow",self.text_glow);
        set_dword(SKEY,"TextGlowMode",self.text_glow_mode);
        set_dword(SKEY,"TextGlowRgb",self.text_glow_rgb);
        set_dword(SKEY,"TextGlowIntensity",self.text_glow_intensity);
        set_dword(SKEY,"WordContrast",self.ink_strength);
        set_dword(SKEY,"LineMotion",self.line_motion);
        set_dword(SKEY,"UpcomingLine",self.upcoming);
        b("EntranceHint", self.entrance_hint);
        set_dword(SKEY,"LyricTimingMode", self.sync_mode);
        b("EstimateLyricWords", matches!(self.sync_mode, 0 | 2));
        set_dword(SKEY, "FrameLimit", self.frame_limit);
        b("Plate", self.plate);
        b("Equalizer", self.eq);
        b("HoverCard", self.hover_card);
        b("GameOverlay", self.game_overlay);
        set_dword(SKEY, "LeftClick", if self.toggle_on_click {0} else {2});
        b("CardProgress", self.card_progress);
        b("CardButtons", self.card_buttons);
        set_dword(SKEY,"CardOptions",self.card_options);
        set_dword(SKEY,"Bilingual",self.dual as u32);
        set_dword(SKEY,"Mirror",self.mirror);
        set_dword(SKEY,"Service",self.service);
        set_dword(SKEY, "IdleBehavior", self.idle_behavior);
        set_dword(SKEY, "IdleDuration", self.idle_duration);
        set_dword(SKEY,"HolidayTheme",self.holiday);
        set_dword(SKEY, "AmbientAnimation", self.ambient);
        set_dword(SKEY, "BackgroundSpeed", self.bg_speed);
        set_dword(SKEY, "BackgroundDensity", self.bg_density);
        set_dword(SKEY, "BackgroundSize", self.bg_size);
        set_dword(SKEY, "BackgroundBrightness", self.bg_brightness);
        set_dword(SKEY, "BackgroundColorMode", self.bg_color);
        set_dword(SKEY, "CoverEffect", self.cover_fx);
        set_dword(SKEY, "CoverSpeed", self.cover_speed);
        set_dword(SKEY, "OrbitCount", self.orbit_count);
        b("AutoWidth", self.auto_width);
        set_dword(SKEY, "LaneFraction", self.lane_fraction);
        b("PauseTextSlide", self.pause_slide);
        set_dword(SKEY,"PauseTextDuration",self.pause_ms);
        set_dword(SKEY,"TranslationMode",self.translation.mode);
        set_dword(SKEY,"TranslationTarget",self.translation.target);
        b("TranslationOnlineFallback",self.translation.online);
        if let Some(id)=self.translation_pack_target {set_dword(SKEY,"TranslationPackTargetV1",id);}
        if let Some(preset)=self.translation_pack {set_dword(SKEY,"TranslationPackPresetV1",preset);}
        set_dword(SKEY,"TranslationSources",self.translation.sources);
        set_dword(SKEY,"LyricsPriority",self.lyrics_priority);
        set_dword(SKEY, "Language", self.lang);
        set_dword(SKEY, "SettingsTheme", self.ui_theme);
        set_dword(SKEY, "StripTheme", self.strip_theme);
        set_dword(SKEY, "CustomColor", self.custom_color);
        set_dword(SKEY, "CustomColorEnd", self.custom_color_end);
        b("Gradient", self.gradient);
        set_dword(SKEY, "MotionBlur", self.motion_blur);
    }
}

// ---- app state ------------------------------------------------------------------------------------

/// One styled piece of the text row (title or artist) with its own effect.
struct TextSeg {
    line: usize, // index into Settings::fx
    text: String,
    w: i32,
    a: Vec<u8>,
    edges: Vec<i32>,
    wide: Vec<u16>,
    start: Instant,
}

fn restart_segs(segs: &mut [TextSeg]) {
    let now = Instant::now();
    for seg in segs { seg.start = now; }
}

fn fx_clock() -> f32 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f32()
}

/// Advance positions from the full run, including the spacing of adjacent glyphs.
fn char_edges(font: HFONT, wide: &[u16]) -> Vec<i32> {
    let scaled = scaled_mask_font(font);
    let font_for_mask = scaled.unwrap_or(font);
    let mut edges = native_char_edges(font_for_mask, wide);
    if let Some(scaled) = scaled {
        del_font(scaled);
        for edge in &mut edges { *edge = (*edge + MASK_SCALE / 2) / MASK_SCALE; }
    }
    edges
}

fn native_char_edges(font: HFONT, wide: &[u16]) -> Vec<i32> {
    let mut edges = vec![0; wide.len() + 1];
    if wide.is_empty() { return edges; }
    unsafe {
        let dc = CreateCompatibleDC(None);
        let old = SelectObject(dc, HGDIOBJ(font.0));
        let mut size = SIZE::default();
        if let Some(plan)=text_fonts::mixed::layout(dc,font,wide){
            edges.copy_from_slice(&plan.edges);
        } else if !GetTextExtentExPointW(dc, PCWSTR(wide.as_ptr()), wide.len() as i32, i32::MAX,
            None, Some(edges[1..].as_mut_ptr()), &mut size).as_bool() {
            for n in 1..=wide.len() {
                let _ = GetTextExtentPoint32W(dc, &wide[..n], &mut size);
                edges[n] = size.cx;
            }
        }
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        edges
    }
}

/// Pick the longest complete prefix using the same font and scale as the card.
/// A comma-separated credits list can be shortened between names, too.
fn fit_card_metadata(font: HFONT, text: &str, width: i32) -> &str {
    let text = text.trim();
    if mask_text_width(font, text) <= width { return text; }
    let mut group = 0u32;
    let mut best = "";
    for (byte, ch) in text.char_indices() {
        let start = matches!(ch, '(' | '[' | '{' | '（' | '【');
        if group == 0 && (start || ch.is_whitespace() || matches!(ch, ',' | '、' | '，' | ';' | '；' | '・' | '·')) {
            let prefix = text[..byte].trim_end_matches(|c: char|
                c.is_whitespace() || matches!(c, '-' | '–' | '—' | ',' | '、' | '，' | ';' | '；' | '・' | '·' | '/' | '&'));
            if prefix.len() > best.len() {
                if mask_text_width(font, prefix) > width { break; }
                best = prefix;
            }
        }
        if start { group += 1; }
        if matches!(ch, ')' | ']' | '}' | '）' | '】') { group = group.saturating_sub(1); }
    }
    if !best.is_empty() { return best; }

    // Only fall back to a character boundary if even the first token won't fit.
    // Avoid splitting surrogate pairs, combining marks, emoji modifiers and ZWJ sequences.
    let mut breaks=text_fonts::mixed::ClusterBoundaries::default();
    for (byte, ch) in text.char_indices() {
        if !breaks.boundary_before(ch) || byte==0 { continue; }
        if mask_text_width(font, &text[..byte]) > width { break; }
        best = &text[..byte];
    }
    best.trim_end()
}


#[test]
fn card_metadata_keeps_supported_clusters_at_any_visible_cut() {
    let font=make_font(16,550,text_face());
    for units in [
        vec!["i", "🇩🇪", "🇵🇱", "M"],
        vec!["i", "👩🏽‍🔬", "M"], vec!["i", "👨‍👩‍👧‍👦", "M"], vec!["i", "1️⃣", "M"],
        vec!["i", "✈️", "M"], vec!["i", "e\u{301}", "M"], vec!["i", "か\u{3099}", "M"],
        vec!["i", "字\u{e0100}", "M"], vec!["i", "x\u{1ab0}", "M"]
    ] {
        let mut allowed=vec![0usize];let mut len=0;
        for piece in &units {len+=piece.len();allowed.push(len);}
        let text=units.concat();
        let width=mask_text_width(font,&text);
        for available in 0..=width {
            let fitted=fit_card_metadata(font,&text,available);
            assert!(allowed.contains(&fitted.len()),"{text:?} cut inside a cluster at width={available}");
        }
    }
    del_font(font);
}

/// Compare the complete metadata before applying any visual truncation.
fn card_metadata<'a>(title: &'a str, artist: &'a str, album: &'a str) -> (&'a str, &'a str, &'a str) {
    let (title, artist, album) = (title.trim(), artist.trim(), album.trim());
    let normalize = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let title = if title.is_empty() { album } else { title };
    let artist = if normalize(artist) == normalize(title) { "" } else { artist };
    let album = if normalize(album) == normalize(title) || normalize(album) == normalize(artist) { "" } else { album };
    (title, artist, album)
}

#[test]
fn card_metadata_keeps_only_distinct_full_fields() {
    assert_eq!(card_metadata(" I Want You ", "Artist", "i want  you"), ("I Want You", "Artist", ""));
    assert_eq!(card_metadata("", "Artist", "Song"), ("Song", "Artist", ""));
    assert_eq!(card_metadata("Midu", "Singer", "Midu Echoing"), ("Midu", "Singer", "Midu Echoing"));
}

#[test]
fn metadata_fills_the_card_with_whole_words_without_ellipsis() {
    let font = make_font(16, 700, text_face());
    for (full, short) in [
        ("A long title here", "A long"),
        ("Длинное русское название", "Длинное русское"),
        ("Моргенштерн Суперклассный исполнитель", "Моргенштерн"),
        ("ふわり - feat. MIMI,可不,初音ミク", "ふわり - feat. MIMI"),
        ("A、B、初音ミク", "A、B"),
        ("Song (Midu Echoing)", "Song"),
        ("Song — remix", "Song"),
    ] {
        let width = mask_text_width(font, short);
        assert_eq!(fit_card_metadata(font, full, width), short);
        assert_eq!(fit_card_metadata(font, full, width + mask_text_width(font, " t")), short);
        assert_eq!(fit_card_metadata(font, full, 1000), full);
    }
    let title = "Supercalifragilisticexpialidocious";
    assert_eq!(fit_card_metadata(font, title, mask_text_width(font, "Supercal")), "Supercal");
    assert_eq!(fit_card_metadata(font, title, 0), "");
    del_font(font);
}

struct LyricView<'a> {
    /// Text a user can actually read (including the post-line fallback).
    visible: Option<&'a str>,
    /// Complete shaped source line; positions, cache and width depend on this.
    layout: Option<&'a str>,
    cue: Option<lyrics::Cue>,
    hint: Option<(&'a str,i64)>,
    isolate: bool,
}

struct TextCover {
    key: String,
    w: i32,
    h: i32,
    a: Vec<u8>,
    columns: Vec<u32>,
    ink_y: (i32,i32),
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Prev,
    Toggle,
    Next,
    Seek,
    Volume,
    Mute,
    Source,
    Copy,
    Earlier,
    Later,
    LyricsButton(LyricsAction),
    Language(u32), Shuffle, SyncInfo, TranslationInfo,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LyricsAction {
    Search,
    Import,
}

#[derive(Clone, Copy)]
enum CardAction {
    Language(u32),
    RetryWords(u64),
    RetryTranslation(u64),
    OpenPlayer,
    Shift { song: u64, step: i32 },
    Lyrics(LyricsAction),
}

struct App {
    taskbar: Option<placement::Taskbar>,
    departure: Option<(Buf, Instant)>,
    preview_until: Option<Instant>,
    text_visibility: f32,
    text_target: f32,
    text_motion: Option<(f32, Instant)>,
    direction: i32,
    ambient_time: f32,
    ambient_scenes: [ambient::Scene;2], // separate desktop/overlay; no cross-surface snow or cursor history
    snow_poll: Option<Instant>,
    marq_phase: f32,
    width_tween: Option<behavior::WidthTween>,
    width_now: f32,
    text_lane: (i32,i32), // Captured from the same frame and mirror mode that are rendered.
    legacy_left: Option<(i32,i32)>, // Only populated from a known pre-schema disk record.
    width_target: i32,
    editing: bool,
    drag: Option<(i32, i32)>,
    pending_click: Option<(POINT,String)>,
    transition: Option<motion::Transition>,
    transition_text_lane:Option<(i32,i32)>,
    transition_origin: (bool,bool), // fullscreen context and actual outgoing cover side
    reveal: Option<Instant>,
    lookup: Option<lyrics::Lookup>,
    subtitle: Option<Arc<lyrics::Lyrics>>,
    sync_searching: bool,
    next_teaser:Option<String>,
    lyric_cue: Option<lyrics::Cue>,
    held_underline: Option<lyrics::Cue>, // visual only; never used for word/glow/provider timing
    isolate_word: bool,
    hint_text: String,
    hint_cover: Option<TextCover>,
    hint_at: i64,
    demo_level: Option<f32>,
    geometry: Option<(i32, i32, i32, i32)>,
    next_frame: Instant,
    main: HWND,
    bar: HWND,
    strip: HWND,
    game_strip: HWND,
    game_visible: bool,
    game_target: Option<placement::GameSurface>, // active native game client, in desktop pixels
    game_grab:Option<POINT>,
    card: HWND,
    tx: Option<Arc<Sender<Cmd>>>,
    snap: Snapshot,
    snap_at: Instant,
    // Set only on detached preview Apps. The live player always uses its normal clock.
    preview_position_ms: Option<i64>,
    set: Settings,
    light: bool,
    scale: f32,

    strip_h: i32,
    text: String,
    text_cover: Option<TextCover>,
    gradient_cache: word_gradient::PaletteCache,
    parts: Vec<(usize, String)>,
    segs: Vec<TextSeg>,
    fx_active: bool,
    glyph_cover: Option<TextCover>,
    strip_art: Option<(usize, i32, media::Art)>,
    artwork:cover_motion::Motion,
    strip_cover_fade:cover_motion::Raster,
    marq_start: Instant,
    marq_active: bool,
    eq_active: bool,
    hovered: bool,

    card_alpha: f32,
    card_want: bool,
    hover_want: bool,
    card_pinned: bool,
    card_buf: Option<Buf>,
    // Hidden popup raster only. Never throttle the visible strip, cover or lyrics.
    last_popup_use: Option<Instant>,
    card_dirty: bool,
    card_visible: bool,
    card_pos: POINT,
    card_hits: Vec<(i32, i32, i32, i32, Hit)>,
    card_hover: Option<Hit>,
    hover_fade: Option<(Option<Hit>,Instant)>,
    sync_fade: Option<(bool,f32,Instant)>,
    card_song: Option<u64>,
    volume: volume::Controller,
    card_volume: Option<u32>,
    card_slider: Option<card::SliderDrag>,
    card_pressed: Option<Hit>,
    pulse: Option<(Hit,Instant,Option<f32>)>,
    language_slide: Option<card::ModeSlide>,
    card_cache: card::CardCache,
    action_feedback:Option<(Hit,u32,Instant)>,
    copy_feedback: Option<(bool, Instant)>,
    offset_save_failed: Option<Instant>,
    hover_since: Option<Instant>,
    leave_since: Option<Instant>,
    menu_open: bool,

    anim_on: bool,
    last_frame: Instant,
}

thread_local! {
    static APPS: RefCell<Vec<App>> = const { RefCell::new(Vec::new()) };
    static ACTIVE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CLOCK: RefCell<Option<frame_clock::FrameClock>> = const { RefCell::new(None) };
    static LYRICS: RefCell<lyrics::Client> = RefCell::new(lyrics::Client::new());
    static DYNAMICS: RefCell<dynamics::Listener> = RefCell::new(dynamics::Listener::default());
    static NAVIGATION: RefCell<behavior::Navigation> = RefCell::new(behavior::Navigation::default());
    static MEDIA_KEYS: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((false, false)) };
    static CONTROL: RefCell<Option<Arc<Sender<Cmd>>>> = const { RefCell::new(None) };
    static LAST_SNAPSHOT: RefCell<Snapshot> = RefCell::new(Snapshot::default());
    static AHEAD:RefCell<lyrics::ahead::Plan>=RefCell::new(Default::default());
    static PREPARED:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
    static TRANSLATOR: RefCell<lyrics::translate::Translator> = RefCell::new(Default::default());
    static LAST_LOOKUP: RefCell<Option<lyrics::Lookup>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APPS.with(|a| a.try_borrow_mut().ok().and_then(|mut apps| {
        let i = ACTIVE.with(|v| v.get()).min(apps.len().saturating_sub(1));
        apps.get_mut(i).map(f)
    }))
}

fn with_all(mut f: impl FnMut(&mut App)) {
    APPS.with(|apps| { if let Ok(mut apps) = apps.try_borrow_mut() { for app in apps.iter_mut() { f(app); } } });
}

fn activate(hwnd: HWND) {
    APPS.with(|apps| { if let Ok(apps) = apps.try_borrow() {
        if let Some(i) = apps.iter().position(|a| a.strip == hwnd || a.card == hwnd) { ACTIVE.with(|v| v.set(i)); }
    } });
}

fn refresh_clock() {
    let streaming = obs::watching();
    let Ok(rate) = APPS.with(|apps| apps.try_borrow().map(|apps| {
        let desktop = apps.iter().filter(|a| a.anim_on && a.set.layout.enabled).map(App::frame_hz);
        let source = apps.iter().find(|a| a.set.obs).filter(|a| streaming && a.snap.has_session);
        desktop.chain(source.map(App::frame_hz)).max()
    })) else { return };
    let controls=settings_window::animating();
    let active = rate.is_some() || controls;
    // A settings control can request its own 120 Hz clock, but cannot slow
    // an unrelated 240/360 Hz taskbar or OBS output.
    let hz = rate.unwrap_or(0).max(if controls {120} else {0}).max(1);
    CLOCK.with(|clock| { if let Some(clock) = clock.borrow().as_ref() { clock.set_active(active, hz); } });
}

/// Honour explicit per-display choices from older installs, including "all".
/// Without an attached enabled display, keep exactly the primary reachable.
/// The fallback is runtime-only; an unplugged user's choice stays in the registry.
fn select_enabled_displays(displays: impl IntoIterator<Item=(bool,Option<u32>)>) -> Vec<bool> {
    let mut primary=None;
    let mut active=Vec::new();
    for (is_primary,saved) in displays {
        if is_primary && primary.is_none(){primary=Some(active.len());}
        active.push(saved.is_some_and(|v|v!=0));
    }
    if !active.iter().any(|v|*v) {
        if let Some(enabled)=active.get_mut(primary.unwrap_or(0)){*enabled=true;}
    }
    active
}

#[test]
fn fresh_displays_default_to_one_primary_even_when_enumerated_out_of_order(){
    assert_eq!(select_enabled_displays([(true,None),(false,None)]),vec![true,false]);
    assert_eq!(select_enabled_displays([(false,None),(true,None)]),vec![false,true]);
    assert_eq!(select_enabled_displays([(false,None),(false,None)]),vec![true,false]);
    assert_eq!(select_enabled_displays([(false,None),(true,None),(false,None)]),vec![false,true,false]);
    assert!(select_enabled_displays([]).is_empty());
}
#[test]
fn explicit_display_selection_survives_hotplug_and_primary_changes(){
    // Preserve legacy stored Enabled values, including the old "all" selection.
    assert_eq!(select_enabled_displays([(true,Some(1)),(false,Some(1))]),vec![true,true]);
    assert_eq!(select_enabled_displays([(true,None),(false,Some(1))]),vec![false,true]);
    assert_eq!(select_enabled_displays([(true,Some(0)),(false,Some(1))]),vec![false,true]);
    // The chosen secondary is disconnected, so keep one fallback reachable.
    assert_eq!(select_enabled_displays([(true,Some(0))]),vec![true]);
    // The old selection resumes automatically; it is not rewritten on hotplug.
    assert_eq!(select_enabled_displays([(true,Some(0)),(false,Some(1))]),vec![false,true]);
    assert_eq!(select_enabled_displays([(false,Some(0)),(true,Some(1))]),vec![false,true]);
    assert_eq!(select_enabled_displays([(false,Some(0)),(true,Some(0))]),vec![false,true]);
    assert_eq!(select_enabled_displays([(true,Some(1)),(false,None)]),vec![true,false]);
    assert_eq!(select_enabled_displays([(true,Some(1)),(false,Some(1)),(false,None)]),vec![true,true,false]);
}

#[test]
#[ignore="requires a process-private registry hive"]
fn saving_layout_never_persists_temporary_display_fallback(){
    let dir=std::env::var_os("WAVEBAR_QA_HIVE_DIR").expect("private registry hive required");
    let ready=std::path::Path::new(&dir).join(format!("qa-{}.ready",std::process::id()));
    assert!(ready.is_file(),"do not run against the signed-in user's registry");
    let key=|id:&str| format!("{SKEY}\\Displays\\{id}");
    let primary="qa-primary-display";
    let chosen="qa-chosen-display";
    let fresh="qa-new-display";
    let selected=|id:&str| reg_dword(&key(id),"Enabled");
    assert_eq!(selected(fresh),None);
    assert!(persist_dword(&key(primary),"Enabled",0));
    assert!(persist_dword(&key(chosen),"Enabled",1));
    let mut fallback=Settings::load(primary,true);
    fallback.layout.anchor=2;
    fallback.layout.x=123;
    fallback.layout.y=-77;
    fallback.save(primary);
    assert_eq!(selected(primary),Some(0));
    assert_eq!(selected(chosen),Some(1));
    let reloaded=Settings::load(primary,false);
    assert_eq!((reloaded.layout.enabled,reloaded.layout.anchor,reloaded.layout.x,reloaded.layout.y),(false,2,123,-77));
    Settings::load(fresh,true).save(fresh);
    assert_eq!(selected(fresh),None,"an unrelated save must not make the implicit default explicit");
    assert_eq!(select_enabled_displays([(true,selected(primary)),(false,selected(chosen))]),vec![false,true]);
}

fn refresh_displays(main: HWND) {
    // Moving a taskbar child can synchronously re-enter WM_SETTINGCHANGE.
    // The next placement tick retries once the outer pass has finished.
    thread_local! { static PLACING:std::cell::Cell<bool>=const {std::cell::Cell::new(false)}; }
    if APPS.with(|v| v.try_borrow_mut().map_or(true,|apps|apps.iter().any(|a|a.menu_open))) || PLACING.replace(true) {return;}
    struct PlacementPass;
    impl Drop for PlacementPass {fn drop(&mut self){PLACING.set(false);}}
    let _pass=PlacementPass;
    let bars = placement::enumerate();
    if bars.is_empty(){return;}
    let tx = CONTROL.with(|v| v.borrow().clone());
    let snap = LAST_SNAPSHOT.with(|v| v.borrow().clone());
    APPS.with(|apps| {
        let Ok(mut apps)=apps.try_borrow_mut() else {return};
        let topology_changed = apps.len()!=bars.len() || apps.iter().any(|a|
            a.taskbar.as_ref().is_none_or(|old| !bars.iter().any(|b| b.id==old.id && b.primary==old.primary)));
        // Resolve once when the connected displays or the primary designation
        // changes, before a new display can render. No registry I/O per frame.
        let selection=topology_changed.then(||select_enabled_displays(bars.iter().map(|bar|
            (bar.primary,reg_dword(&format!("{SKEY}\\Displays\\{}",bar.id),"Enabled"))
        )));
        apps.retain_mut(|a| {
            let keep = a.taskbar.as_ref().is_some_and(|old| bars.iter().any(|b| b.id == old.id));
            if !keep { unsafe { let _ = DestroyWindow(a.strip); let _ = DestroyWindow(a.game_strip); let _ = DestroyWindow(a.card); } }
            keep
        });
        for (index,bar) in bars.into_iter().enumerate() {
            let enabled=selection.as_ref().map(|selected|selected[index]);
            if let Some(a) = apps.iter_mut().find(|a| a.taskbar.as_ref().is_some_and(|old| old.id == bar.id)) {
                let visibility_changed=enabled.is_some_and(|v|a.set.layout.enabled!=v);
                if let Some(enabled)=enabled {
                    if visibility_changed {
                        a.set.layout.enabled=enabled;
                        if !enabled {a.dismiss_card();a.hide_game_strip();}
                    }
                }
                let light = if a.set.plate { appearance::strip_light(&a.set) } else { taskbar_is_light() };
                if a.light != light { a.light = light; a.invalidate(); }
                a.taskbar = Some(bar);
                a.place();
                if visibility_changed {a.update_anim_timer();}
            } else {
                let mut a = App::new();
                a.main = main;
                a.tx = tx.clone();
                a.set = Settings::load(&bar.id,enabled.unwrap_or(bar.primary));
                let layout_key=format!("{SKEY}\\Displays\\{}",bar.id);
                if a.set.layout.anchor==1 && reg_dword(&layout_key,"Anchor")==Some(1) &&
                    reg_dword(&layout_key,"AnchorSchema").unwrap_or(0)==0 {
                    a.legacy_left=Some((a.set.layout.x,a.set.layout.y));
                }
                a.light = if a.set.plate { appearance::strip_light(&a.set) } else { taskbar_is_light() };
                a.bar = bar.hwnd;
                a.taskbar = Some(bar);
                a.card = create_card();
                a.on_snapshot(snap.clone());
                a.subtitle=apps.first().and_then(|other|other.subtitle.clone());
                a.lookup = apps.first().and_then(|other|other.lookup.clone())
                    .or_else(||LAST_LOOKUP.with(|v| v.borrow().clone()));
                a.update_text();
                apps.push(a);
            }
        }
        placement::configure_game_focus(main,apps.iter().any(|a|a.set.game_overlay && a.set.layout.enabled));
    });
    refresh_clock();
}

// Keep existing numeric preferences intact. Providers without a matching
// ready-made language still return the original.
fn preferred_text(s:&Settings)->u32 {
    if s.lyrics_priority!=4 { return s.lyrics_priority; }
    match loc::resolve(s.lang) {1=>1,2=>5,6=>3,_=>0}
}

fn timed_slice(s:&str,from:usize,to:usize)->Option<&str>{
    if from>=to{return None}
    let mut offset=0;
    let mut begin=None;
    for (index,ch) in s.char_indices(){
        if offset==from{begin=Some(index)}
        if offset==to{return Some(&s[begin?..index])}
        offset+=ch.len_utf16();
        if offset>to{return None}
    }
    if offset==to{Some(&s[begin?..])}else{None}
}

#[test]
fn one_word_respects_utf16_and_surrogate_boundaries(){
    assert_eq!(timed_slice("海 🌊 夜",2,4),Some("🌊"));
    assert_eq!(timed_slice("海 🌊 夜",5,6),Some("夜"));
    assert_eq!(timed_slice("海 🌊 夜",3,4),None);
    assert_eq!(timed_slice("唱",0,2),None);
}
fn requested_track() -> Option<lyrics::Track> {
    let mut track=LAST_SNAPSHOT.with(|s|lyrics::Track::from_snapshot(&s.borrow()))?;
    let settings = APPS.with(|apps| {
        let apps = apps.try_borrow().ok()?;
        apps.iter().find(|a| a.set.layout.enabled && a.set.show_text && a.set.text_mode == 3)
            .or_else(|| apps.get(ACTIVE.with(|v| v.get()).min(apps.len().saturating_sub(1))))
            .map(|app| app.set)
    })?;
    track.original_only = settings.translation.mode != 0 && !settings.local_only;
    track.priority = preferred_text(&settings);
    track.precise = settings.lyric_timing() < 2;
    Some(track)
}

fn reload_lyrics() {
    LYRICS.with(|v|v.borrow_mut().invalidate());
    refresh_lyrics_request();
}

fn begin_lyrics_request() -> bool {
    // OBS has an independent acknowledged LRCLIB-only lane. Do not activate
    // or change the desktop provider lookup because the widget is exported.
    let Ok(enabled)=APPS.with(|apps|apps.try_borrow().map(|apps|apps.iter().any(|a|a.set.text_mode==3 && a.set.show_text && a.set.layout.enabled))) else {return false};
    let track = if enabled { requested_track() } else { None };
    let (requested,timing_only)=LYRICS.with(|client|{
        let mut client=client.borrow_mut();
        let same_recording=client.timing_only_request(track.as_ref());
        (client.request(track),same_recording)
    });
    if !requested {return false;}
    if timing_only && LAST_LOOKUP.with(|v|matches!(v.borrow().as_ref(),Some(lyrics::Lookup::Synced(_)))) {
        // Leave the verified view visible while new precision is requested.
        // This is the same retained-view contract as the explicit Sync retry.
        PREPARED.set(true);
        return false;
    }
    PREPARED.set(false);
    TRANSLATOR.with(|v|v.borrow_mut().clear());
    LAST_LOOKUP.with(|v| *v.borrow_mut() = None);
    true
}

fn refresh_lyrics_request() {
    if begin_lyrics_request() {
        with_all(|a| {
            a.subtitle=None; a.lookup = None; a.sync_searching=false; a.card_dirty=true;
            if a.lyric_cue.is_some() { a.update_text(); a.redraw_strip(); }
        });
    }
}

fn refresh_view(){

    let original=LAST_LOOKUP.with(|v|v.borrow().clone());
    with_all(|a|{
        let view=if a.set.translation.mode==0 || a.set.local_only {original.clone()}else{original.clone().map(|o|TRANSLATOR.with(|t|t.borrow().view(o,a.set.translation)))};
        if let Some(view)=view {a.install_view(view);}
        a.invalidate();a.update_text();a.redraw_strip();a.card_dirty=true;
    });
}
fn preparation_policy(s: Settings) -> (bool,u32,u32) {
    // Following the app's display language still affects *translation*. It
    // must not silently enqueue a new bulk download when the locale changes.
    let target=s.translation_pack_target.filter(|id|lyrics::translate::IDS.contains(id));
    let preset=match s.translation_pack {
        Some(1) if target.is_some()=>1, Some(2)=>2, _=>0,
    };
    let enabled=!s.local_only && s.translation.mode!=0;
    (enabled && (preset!=0 || (s.show_text && s.text_mode==3)), if enabled {preset}else{0},target.unwrap_or(1))
}
fn update_translation()->bool{
    let Some(settings)=with_app(|a|a.set) else{return false};
    let opt=settings.translation;
    lyrics::translate::configure_online(translation_consent::allowed(settings));
    let (prepare,preset,target)=preparation_policy(settings);
    lyrics::translate::configure_provision(prepare,preset,target);
    if let Some(view)=LAST_LOOKUP.with(|v|TRANSLATOR.with(|t|t.borrow_mut().poll(v.borrow().as_ref(),opt))){
        with_all(|a| {
            a.install_view(view.clone());
            a.invalidate();
            a.hint_cover=None;
            a.update_text();
            a.update_anim_timer();
        });
        return true
    }
    false
}

// Poll lookup replies at the normal cadence, waking sooner only near a line or word boundary.
fn tick_lyrics(hwnd: HWND) {
    let mut new_text = false;
    if let Some(reply) = LYRICS.with(|v| v.borrow_mut().poll()) {
        // A failed refresh or a line-only result must not discard a verified Word Sync.
        let keep = PREPARED.get() && LAST_LOOKUP.with(|v| {
            match (v.borrow().as_ref(), &reply.result) {
                (Some(lyrics::Lookup::Synced(old)),lyrics::Lookup::Synced(new)) =>
                    old.keep_word_refresh(new),
                (Some(lyrics::Lookup::Synced(_)),_) => true,
                _=>false,
            }
        });
        if !keep && requested_track().as_ref() == Some(&reply.track) {
            PREPARED.set(false);
            LAST_LOOKUP.with(|v| *v.borrow_mut() = Some(reply.result.clone()));
            with_all(|a| { a.install_view(TRANSLATOR.with(|t|t.borrow().view(reply.result.clone(),a.set.translation))); a.card_dirty = true; });
            new_text = true;
        }
    }
    let searching = LYRICS.with(|v| v.borrow().searching_words());
    with_all(|a| {
        if a.sync_searching != searching {
            a.sync_searching=searching;
            a.card_dirty=true;
            a.update_anim_timer();
        }
    });
    new_text |= update_translation();
    if let Some(notice)=lyrics::translate::preparation_notice(){tray_preparation(hwnd,&notice);}
    thread_local!{static LAST_TRANSLATION_HEALTH:std::cell::Cell<u64>=const{std::cell::Cell::new(0)};}
    let revision=lyrics::translate::preparation_revision();
    if LAST_TRANSLATION_HEALTH.with(|v|v.replace(revision)!=revision){settings_window::translation_health_changed();}
    // Verify the visible view separately from the worker. Never change the
    // selected language, enable translation or send a request on a timer.
    thread_local! { static NEXT_VERIFY:std::cell::Cell<Option<Instant>>=const{std::cell::Cell::new(None)}; }
    NEXT_VERIFY.with(|deadline|{
        let now=Instant::now();
        if deadline.get().is_some_and(|at|at>now){return}
        deadline.set(Some(now+Duration::from_secs(10)));
        let Some(lyrics::Lookup::Synced(original))=LAST_LOOKUP.with(|v|v.borrow().clone()) else{return};
        with_all(|a|{
            if !a.set.local_only && a.set.translation.mode!=0 && a.lyrics_in_card(){
                let view=TRANSLATOR.with(|t|t.borrow().view(lyrics::Lookup::Synced(original.clone()),a.set.translation));
                if let lyrics::Lookup::Synced(translated)=view {
                    if translated.translated_by.is_some() && a.repair_translation(&original,&translated){
                        a.hint_cover=None;
                        a.update_text();
                        new_text=true;
                    }
                }
            }
        });
    });
    let mut delay = 100;
    let mut listen = false;
    with_all(|a| {
        if !a.set.show_text || !(a.set.layout.enabled || a.set.obs) { return; }
        if a.set.eq && a.snap.playing && a.snap.has_session {
            listen = true;
            if !a.eq_active && a.equalizer_levels() != [0;4] {
                a.redraw_strip();
                a.update_anim_timer();
            }
        }
        if a.set.text_mode != 3 { return; }
        let pos = a.lyric_position();
        let (changed, cue) = a.sync_lyric_at(pos);
        if changed || new_text {
            a.redraw_strip();
            a.update_anim_timer();
        }
        // When the next real word is close, start the high-resolution frame
        // clock even if the 100 ms data sample did not change the displayed cue.
        if a.isolate_word && !a.anim_on && a.lyrics_frame_pending() { a.update_anim_timer(); }
        if a.snap.playing {
            listen |= a.set.expression != 0 && matches!(a.lookup, Some(lyrics::Lookup::Synced(_)));
            if let Some(next) = cue.and_then(|c| c.next) {
                let until = (next - pos) as f64 / media::valid_rate(a.snap.rate);
                delay = delay.min((until.round() as u32).max(10));
            }
        }
    });
    LAST_SNAPSHOT.with(|snap| {
        let snap = snap.borrow();
        DYNAMICS.with(|d| d.borrow_mut().follow(if listen { &snap.source } else { "" }));
    });
    unsafe { SetTimer(Some(hwnd), TIMER_DATA, delay, None); }
}

fn poll_media_keys() {
    unsafe {
        let keys = (GetAsyncKeyState(0xB0) as u16 & 0x8000 != 0, GetAsyncKeyState(0xB1) as u16 & 0x8000 != 0);
        let previous = MEDIA_KEYS.with(|v| v.replace(keys));
        if keys.0 && !previous.0 { NAVIGATION.with(|v| v.borrow_mut().hint(1)); }
        if keys.1 && !previous.1 { NAVIGATION.with(|v| v.borrow_mut().hint(-1)); }
    }
}

fn tray_preparation(main:HWND,message:&str) {
    use windows::Win32::UI::Shell::{NIF_INFO,NIM_MODIFY,NIIF_INFO};
    let mut d=NOTIFYICONDATAW{cbSize:std::mem::size_of::<NOTIFYICONDATAW>() as u32,hWnd:main,uID:1,
        uFlags:NIF_INFO,dwInfoFlags:NIIF_INFO,..Default::default()};
    for (out,ch) in d.szInfoTitle.iter_mut().zip(loc::tr("WaveBar · офлайн-перевод").encode_utf16()){*out=ch;}
    for (out,ch) in d.szInfo.iter_mut().zip(message.encode_utf16()){*out=ch;}
    unsafe{let _=Shell_NotifyIconW(NIM_MODIFY,&d);}
}

fn tray_icon(main: HWND, add: bool) {
    unsafe {
        let mut data = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: main, uID: 1, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: WM_TRAY,
            hIcon: app_icon(16), ..Default::default() };
        let tip: Vec<u16> = DISPLAY_RELEASE_NAME.encode_utf16().collect();
        data.szTip[..tip.len()].copy_from_slice(&tip);
        let _ = Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &data);
    }
}

fn app_icon(size:i32)->HICON {unsafe {
    let instance=GetModuleHandleW(None).unwrap_or_default();
    LoadImageW(Some(instance.into()),PCWSTR(101usize as *const u16),IMAGE_ICON,size,size,LR_SHARED)
        .map(|image|HICON(image.0)).unwrap_or_else(|_|LoadIconW(None,IDI_APPLICATION).unwrap_or_default())
}}

fn brand_art()->std::sync::Arc<media::Art> {
    static ART:std::sync::OnceLock<std::sync::Arc<media::Art>>=std::sync::OnceLock::new();
    ART.get_or_init(||unsafe {
        let side=64;let dc=CreateCompatibleDC(None);let mut pixels=vec![0;side as usize*side as usize];
        if let Some((bitmap,bits))=make_dib(dc,side,side) {
            let old=SelectObject(dc,HGDIOBJ(bitmap.0));
            std::ptr::write_bytes(bits,0,pixels.len());
            let _=DrawIconEx(dc,0,0,app_icon(side),side,side,0,None,DI_NORMAL);
            let _=GdiFlush();
            let count=pixels.len();pixels.copy_from_slice(std::slice::from_raw_parts(bits,count));
            // Art is consumed as opaque RGB, including the transparent icon padding.
            for px in &mut pixels {if *px & 0x00ffffff==0 {*px=0xff0a0d20;}}
            SelectObject(dc,old);let _=DeleteObject(HGDIOBJ(bitmap.0));
        }
        let _=DeleteDC(dc);
        let avg = (32,220,187);
        let palette = appearance::cover_colors(&pixels, avg);
        std::sync::Arc::new(media::Art{side,px:pixels,avg,palette})
    }).clone()
}

impl App {
    fn new() -> App {
        let now = Instant::now();
        App {
            taskbar: None,
            departure: None,
            preview_until: None,
            text_visibility: 1.0,
            text_target: 1.0,
            text_motion: None,
            direction: 1,
            ambient_time: 0.0,
            ambient_scenes: std::array::from_fn(|i|ambient::Scene::seeded(i as u64)),
            snow_poll: None,
            marq_phase: 0.0,
            width_tween: None,
            width_now: 0.0, text_lane:(0,0), legacy_left:None,
            width_target: 0,
            editing: false,
            drag: None,
            pending_click: None,
            transition: None,
            transition_text_lane:None,
            transition_origin:(false,false),
            reveal: None,
            lookup: None, subtitle:None, sync_searching:false,
            lyric_cue: None, held_underline:None, isolate_word:false, next_teaser:None,
            hint_text:String::new(), hint_cover:None, hint_at:0,
            demo_level: None,
            geometry: None,
            next_frame: now,
            main: HWND::default(),
            bar: HWND::default(),
            strip: HWND::default(),
            game_strip: HWND::default(),
            game_visible: false,
            game_target: None,
            game_grab:None,
            card: HWND::default(),
            tx: None,
            snap: Snapshot::default(),
            snap_at: now,
            preview_position_ms: None,
            set: Settings::default(),
            light: false,
            scale: 1.0,
            strip_h: 40,
            text: String::new(),
            text_cover: None,
            gradient_cache: Default::default(),
            parts: Vec::new(),
            segs: Vec::new(),
            fx_active: false,
            glyph_cover: None,
            strip_art: None,
            artwork:Default::default(),strip_cover_fade:Default::default(),
            marq_start: now,
            marq_active: false,
            eq_active: false,
            hovered: false,
            card_alpha: 0.0,
            card_want: false,
            hover_want: false,
            card_pinned: false,
            card_buf: None,
            last_popup_use: Some(Instant::now()),
            card_dirty: true,
            card_visible: false,
            card_pos: POINT::default(),
            card_hits: Vec::new(),
            card_hover: None, hover_fade:None, sync_fade:None,
            card_song: None,
            volume: volume::Controller::default(),
            card_volume: None,
            card_slider: None,
            card_pressed: None, pulse:None, language_slide:None,
            card_cache: card::CardCache::default(),
            action_feedback:None,
            copy_feedback: None,
            offset_save_failed: None,
            hover_since: None,
            leave_since: None,
            menu_open: false,
            anim_on: false,
            last_frame: now,
        }
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    fn pos_ms(&self) -> i64 {
        if let Some(position) = self.preview_position_ms { return position; }
        let mut p = self.snap.pos_ms;
        if self.snap.playing && !self.snap.position_unknown {
            p = p.saturating_add(media::advance(self.snap_at.elapsed(), self.snap.rate));
        }
        if self.snap.dur_ms > 0 { p.clamp(0, self.snap.dur_ms) } else { p.max(0) }
    }

    fn fraction(&self) -> f32 {
        if self.snap.dur_ms > 0 { (self.pos_ms() as f32 / self.snap.dur_ms as f32).clamp(0.0, 1.0) } else { 0.0 }
    }

    fn visible_wanted(&self) -> bool {
        if !self.set.layout.enabled { return false; }
        if !self.snap.has_session {
            self.editing || self.departure.is_some() || self.set.idle_behavior == 1
                || self.preview_until.is_some_and(|until| Instant::now() < until)
        } else { true }
    }

    fn invalidate(&mut self) {
        self.text_cover = None;
        self.glyph_cover = None;
        self.strip_art = None;
        self.card_dirty = true;
        self.marq_start = Instant::now();
    }

    // ---- data in ----

    fn on_snapshot(&mut self, snap: Snapshot) {
        self.on_snapshot_with_lyrics(snap, None);
    }

    fn on_snapshot_with_lyrics(&mut self, snap: Snapshot, prepared: Option<&lyrics::Lookup>) {
        let changed = snap.title != self.snap.title || snap.artist != self.snap.artist || snap.source != self.snap.source;
        let previously = self.snap.has_session;
        let appears = (!previously || !self.visible_wanted()) && snap.has_session;
        let previous_art_progress=self.artwork.paint_progress();
        let old = if previously && (changed || !snap.has_session) { Some(self.render_strip()) } else { None };
        // Rendering a candidate outgoing strip is not presenting it to the user.
        self.artwork.restore_progress(previous_art_progress);
        if changed || snap.dur_ms!=self.snap.dur_ms || snap.has_session!=self.snap.has_session {
            let key=timing::key(&snap);
            if key!=self.set.song_key {
                self.set.song_key=key;
                self.set.song_offset=key.map(timing::load).unwrap_or_default();
            }
        }
        let previous_lane=self.text_lane;
        let cover_changed=self.artwork.update(&self.snap,&snap,Instant::now());
        let same_art=match (&snap.art,&self.snap.art) {
            (Some(a),Some(b))=>Arc::ptr_eq(a,b),
            (None,None)=>true,
            _=>false,
        };
        let same_content=!changed && previously==snap.has_session && self.snap.playing==snap.playing &&
            self.snap.album==snap.album && self.snap.dur_ms==snap.dur_ms && same_art && !cover_changed && self.snap.cover_pending==snap.cover_pending;
        if (changed || self.snap.album != snap.album || self.snap.dur_ms != snap.dur_ms
            || self.snap.has_session != snap.has_session)
            && lyrics::Track::from_snapshot(&self.snap) != lyrics::Track::from_snapshot(&snap)
        {
            self.subtitle=None; self.lookup = None; self.sync_searching=false;
        }
        // Install the confirmed translation before any new-track text is rendered.
        if let Some(view) = prepared { self.install_view(view.clone()); }
        if changed {
            self.marq_phase = 0.0;
            self.copy_feedback = None;
            self.action_feedback=None;
            self.offset_save_failed = None;
        }
        if self.snap.source != snap.source {
            self.volume.stop();
            self.card_volume = None;
        }
        // The shuffle press was validated against the displayed route on mouse-down.
        // Session/album identity can change without changing title, artist or source.
        let replaced_shuffle_route = self.card_pressed==Some(Hit::Shuffle)
            && (self.snap.shuffle_session!=snap.shuffle_session || self.snap.album!=snap.album);
        let replaced_seek_route=self.card_slider.is_some_and(|drag|drag.hit==Hit::Seek)
            && (self.snap.shuffle_session!=snap.shuffle_session || self.snap.album!=snap.album);
        if changed || !snap.has_session || (self.snap.dur_ms>0 && snap.dur_ms<=0 && !snap.timeline_pending) || replaced_shuffle_route || replaced_seek_route {
            self.stop_card_input();
        }
        if self.snap.shuffle!=snap.shuffle || self.snap.shuffle_smart!=snap.shuffle_smart {self.card_dirty=true;}
        self.snap = snap;
        self.snap_at = self.snap.captured_at.unwrap_or_else(Instant::now);
        // The frame clock already paints active animation layers. Never paint the
        // same strip a second time for a routine clock sample.
        self.card_dirty |= !same_content || self.card_visible || self.card_want;
        if same_content && !appears && prepared.is_none() {
            // Even title-only mode can enter or leave the next-track teaser.
            let changed = self.sync_lyric_at(self.lyric_position()).0;
            if !changed && self.anim_on && self.has_animation_layer() { return; }
        } else {
            self.update_text();
        }
        if appears {
            self.departure = None;
            self.transition = None;
            self.reveal = Some(Instant::now());
        } else if previously && !self.snap.has_session {
            self.transition = None;
            self.reveal = None;
            self.card_want = false;
            self.hover_want = false;
            self.card_pinned = false;
            if matches!(self.set.idle_behavior, 0 | 3 | 4) {
                if let Some(from) = old { self.departure = Some((from, Instant::now())); }
            }
        } else if self.snap.has_session {
            if let Some(from) = old {
                self.transition_text_lane=self.set.cover.then_some(previous_lane);
                self.transition_origin=(self.game_visible,self.cover_on_right_for_strip(self.game_visible,from.w.min(self.strip_limit()),from.h));
                self.transition = Some(motion::Transition { from, start: Instant::now(), duration: self.set.duration as f32 / 1000.0,
                    style: self.set.change, direction: self.direction });
            }
        }
        self.place();
        self.update_anim_timer();
    }

    fn lyric_position(&self) -> i64 {
        let frame_lead = if self.snap.playing && self.snap.captured_at.is_some() {
            // Present the subtitle at the next monitor refresh, using the player's playback speed.
            media::advance(Duration::from_micros(750_000 / self.frame_hz().clamp(30, 500) as u64), self.snap.rate)
        } else { 0 };
        self.pos_ms().saturating_add(i64::from(self.set.total_offset())+frame_lead)
    }

    fn repair_translation(&mut self, original:&Arc<lyrics::Lyrics>, translated:&Arc<lyrics::Lyrics>)->bool {
        if self.set.local_only || self.set.translation.mode==0 || !self.lyrics_in_card() ||
            translated.translated_by.is_none() || original.lines.len()!=translated.lines.len(){return false}
        let expected=if self.set.dual {original}else{translated};
        let shown=matches!(&self.lookup,Some(lyrics::Lookup::Synced(l)) if Arc::ptr_eq(l,expected));
        let second=if self.set.dual {self.subtitle.as_ref().is_some_and(|s|Arc::ptr_eq(s,translated))}else{self.subtitle.is_none()};
        if shown && second {return false}
        self.lookup=Some(lyrics::Lookup::Synced(expected.clone()));
        self.subtitle=self.set.dual.then(||translated.clone());
        self.invalidate();
        true
    }

    fn install_view(&mut self, view:lyrics::Lookup) {
        self.subtitle=None;
        if self.set.dual && self.set.translation.mode!=0 {
            if let lyrics::Lookup::Synced(translated)=&view {
                if translated.translated_by.is_some() {
                    if let Some(lyrics::Lookup::Synced(original))=LAST_LOOKUP.with(|v|v.borrow().clone()) {
                        if original.lines.len()==translated.lines.len() {
                            self.subtitle=Some(translated.clone());
                            self.lookup=Some(lyrics::Lookup::Synced(original));
                            return;
                        }
                    }
                }
            }
        }
        self.lookup=Some(view);
    }

    fn lyric_view(&self, pos:i64)->LyricView<'_> {
        let (mut text,mut cue,mut hint)=self.song_lyric(pos);
        if self.set.single_word {
            if let (Some(line),Some(mark))=(text,cue) {
                let marked=mark.timed_words && matches!(&self.lookup,
                    Some(lyrics::Lookup::Synced(l)) if l.has_marks_for_display(mark.start,line));
                let selected=if marked {Some(mark)} else if let Some(lyrics::Lookup::Synced(l))=&self.lookup {
                    l.approximate_word(pos,self.snap.dur_ms,line,mark)
                }else{None};
                if let Some(word_cue)=selected {
                    let visible=word_cue.word.and_then(|(a,b)|timed_slice(line,a,b)).map(str::trim).unwrap_or("");
                    return LyricView{visible:Some(visible),layout:Some(line),cue:Some(word_cue),hint:None,isolate:true};
                }
                // Without usable line/word information, preserve the ordinary fallback.
                let mut whole=mark;whole.word=None;whole.word_start=0;whole.word_end=None;
                return LyricView{visible:text,layout:text,cue:Some(whole),hint:if self.subtitle.is_some(){hint}else{None},isolate:false};
            }
            // During an instrumental gap in a timed song there is no
            // active word. Do not replace it temporarily with the track title,
            // artist, or a full next-song teaser. Keep the adjacent line's
            // geometry so a short silence does not collapse the widget.
            if let (None,Some(mut gap),Some(lyrics::Lookup::Synced(l)))=(text,cue,&self.lookup) {
                if let Some((row,exact))=l.word_layout_for_rest(pos) {
                    gap.word=None;gap.word_start=0;gap.word_end=None;gap.timed_words=exact;
                    return LyricView{visible:Some(""),layout:Some(row),cue:Some(gap),hint:None,isolate:true};
                }
            }
        }
        if !(self.subtitle.is_some() && text.is_some()) && self.set.queue_mode!=0 && self.set.next_label && self.snap.has_session {
            if let Some(label)=self.next_teaser.as_deref() {
                if text.is_some(){hint=Some((label,self.snap.dur_ms));}
                else {text=Some(label);cue=Some(lyrics::Cue{start:0,end:Some(self.snap.dur_ms),word:None,
                    word_start:0,word_end:None,timed_words:true,chorus:false,next:None});hint=None;}
            }
        }
        LyricView{visible:text,layout:text,cue,hint,isolate:false}
    }

    #[cfg(test)]
    fn current_lyric(&self,pos:i64)->(Option<&str>,Option<lyrics::Cue>,Option<(&str,i64)>) {
        let v=self.lyric_view(pos);
        (v.visible,v.cue,v.hint)
    }

    fn song_lyric(&self,pos:i64)->(Option<&str>,Option<lyrics::Cue>,Option<(&str,i64)>) {
        if self.set.text_mode == 3 && self.snap.has_session {
            if let Some(lyrics::Lookup::Synced(lyrics)) = &self.lookup {
                let motion=self.effective_motion(lyrics,pos);
                let preview_next = motion != 3 || self.set.upcoming != 0;
                let (text, cue, hint) = lyrics.display(
                    pos, self.snap.dur_ms, self.set.lyric_timing(), preview_next, self.set.entrance_hint,
                );
                if let Some(sub)=&self.subtitle {
                    // The muted entrance cue can begin at the first word, later than the LRC stamp.
                    let row=text.and_then(|shown|{
                        let end=lyrics.lines.partition_point(|line|line.at_ms<=cue.start);
                        let index=lyrics.lines[..end].iter().rposition(|line|std::ptr::eq(line.text.as_str(),shown))?;
                        let line=sub.lines.get(index)?;
                        (!line.text.is_empty()).then_some((line.text.as_str(),cue.start))
                    });
                    return (text,Some(cue),row);
                }
                let active_vocals = cue.word.is_some() || !cue.timed_words;
                let hint = if motion == 4 && text.is_some() && self.set.upcoming != 0
                    && cue.start <= pos && active_vocals
                {
                    lyrics.following(pos)
                } else {hint.filter(|(_,at)| self.set.upcoming!=0 || *at-pos<=300)};
                return (text, Some(cue),hint);
            }
        }
        (None, None,None)
    }

    fn sync_lyric_at(&mut self, pos: i64) -> (bool, Option<lyrics::Cue>) {
        let view=self.lyric_view(pos);
        let cue=view.cue;
        let current=if view.visible.is_some(){cue}else{None};
        if current==self.lyric_cue && view.isolate==self.isolate_word &&
           view.visible.is_none_or(|text|text==self.text) &&
           (!view.isolate || self.parts.first().map(|p|p.1.as_str())==view.layout) &&
           view.hint.unwrap_or(("",0))==(self.hint_text.as_str(),self.hint_at) {return (false,cue);}
        self.update_text_at(pos);
        (true,cue)
    }

    fn update_text(&mut self) {
        self.update_text_at(self.lyric_position());
    }

    fn update_text_at(&mut self, pos: i64) {
        let s = &self.snap;
        let pair = || -> Vec<(usize, String)> {
            match (s.artist.is_empty(), s.title.is_empty()) {
                (false, false) => vec![(1, format!("{} \u{2013} ", s.artist)), (0, s.title.clone())],
                (true, false) => vec![(0, s.title.clone())],
                (false, true) => vec![(1, s.artist.clone())],
                _ => Vec::new(),
            }
        };
        let LyricView {visible:lyric, layout, cue, hint, isolate}=self.lyric_view(pos);
        let visible_word=if isolate {lyric.map(str::to_owned)}else{None};
        let (hint,hint_at)=hint.unwrap_or(("",0));
        let hint=hint.to_owned();
        let lyric_line = lyric.is_some();
        let parts: Vec<(usize, String)> = if !s.has_session {
            vec![(0, t("Nothing playing", "Ничего не играет").to_string())]
        } else {
            match self.set.text_mode {
                _ if lyric_line => vec![(0, layout.unwrap().to_owned())],
                1 if !s.title.is_empty() => vec![(0, s.title.clone())],
                2 if !s.artist.is_empty() => vec![(1, s.artist.clone())],
                _ => pair(),
            }
        };
        if lyric_line && self.lyric_cue.is_none() {
            self.transition = None;
            self.reveal = None;
        }
        let was_isolated=self.isolate_word;
        self.isolate_word=isolate;
        self.hint_text=hint;
        self.hint_at=hint_at;
        self.lyric_cue = if lyric_line { cue } else { None };
        if parts != self.parts || was_isolated!=isolate {
            if lyric_line { self.transition = None; self.reveal = None; }
            self.marq_phase = 0.0;
            self.text = parts.iter().map(|(_, x)| x.as_str()).collect();
            self.parts = parts;
            self.text_cover = None;
            self.marq_start = Instant::now();
        }
        if let Some(word)=visible_word {self.text=word;}
        // Calculated once when the displayed cue changes, not on every animation frame.
        self.held_underline=match (&self.lookup,self.lyric_cue) {
            (Some(lyrics::Lookup::Synced(l)),Some(c)) if !isolate => l.finished_karaoke_cue(&self.text,c,pos,self.snap.dur_ms,self.set.lyric_timing()),
            _=>None,
        };
    }

    // ---- strip ----

    /// The text row for this frame while any effect is still running, otherwise `None` (the
    /// static row in `text_cover` is used and nothing needs redrawing).
    fn fx_row(&self) -> Option<Vec<u8>> {
        // A subtitle must already be readable on its first frame, even with a delayed title effect.
        if self.lyric_cue.is_some() { return None; }
        let tc = self.text_cover.as_ref()?;
        let now = Instant::now();
        let looped = self.set.fx_loop;
        let state = |sg: &TextSeg| {
            let f = self.set.fx[sg.line];
            let p = textfx::progress(now.duration_since(sg.start).as_secs_f32(), textfx::DELAYS_MS[f.delay as usize] as f32 / 1000.0,
                textfx::SPEEDS_MS[f.speed as usize] as f32 / 1000.0);
            (f, p)
        };
        if !self.segs.iter().any(|sg| { let (f, p) = state(sg); textfx::animating(f.effect, p, looped) }) { return None; }
        let clock = fx_clock();
        let mut row = vec![0u8; (tc.w * tc.h) as usize];
        let mut x = 0;
        for sg in &self.segs {
            let (f, p) = state(sg);
            let seg = textfx::Seg { a: &sg.a, w: sg.w, h: tc.h, edges: &sg.edges };
            textfx::draw(&mut row, tc.w, tc.h, x, &seg, f.effect, p, clock, looped, 255);
            x += sg.w;
        }
        Some(row)
    }

    fn label_background(&self)->Rgb {
        if self.set.plate {
            let (start,end,gradient)=appearance::strip_colors(&self.set);
            if gradient {mix(start,end,0.62)} else {start}
        } else if self.light {(240,240,240)} else {(24,24,24)}
    }

    fn text_colour(&self) -> Rgb {
        if self.set.text_color==3 { return appearance::rgb(self.set.text_rgb); }
        if self.snap.has_session && self.set.text_color != 0 {
            let art = appearance::text_palette(&self.set,self.snap.art.as_ref().map(|a|a.palette));
            return appearance::lyric_colors(art,self.label_background(),false).word;
        }
        if self.snap.has_session {
            if self.light { (0,0,0) } else { (255,255,255) }
        } else if self.light { (120,120,120) } else { (150,150,150) }
    }

    fn sync_text_motion(&mut self) {
        let now = Instant::now();
        if let Some((from, start)) = self.text_motion {
            let t = start.elapsed().as_secs_f32() / (self.set.pause_ms as f32 / 1000.0);
            self.text_visibility = from + (self.text_target - from) * motion::ease(t);
            if t >= 1.0 { self.text_motion = None; self.text_visibility = self.text_target; }
        }
        let target = if self.set.show_text && (!self.set.pause_slide || !self.snap.has_session || self.snap.playing) { 1.0 } else { 0.0 };
        if self.text_target != target {
            // Finish retracting on a quick pause/resume, then reveal from the left.
            if target>0.5 && self.text_target==0. && self.text_motion.is_some() && self.set.pause_slide {return;}

            self.text_target = target;
            self.text_motion = Some((self.text_visibility, now));
        }
    }

    fn box_size(&self) -> i32 {
        (self.strip_h - self.px(4.0)).max(12)
    }

    fn art_inset(&self) -> i32 {
        if self.set.ring { return self.ring_inset().min(self.box_size()/2 - 1); }
        if self.set.cover_fx == 0 { return 0; }
        self.px(4.).min(self.box_size()/2-1)
    }

    fn has_animation_layer(&self) -> bool { self.set.ambient != 0 || (self.set.cover && self.set.cover_fx != 0) || holidays::active(self.set.holiday)!=0 }

    fn ensure_covers(&mut self) {
        let h = self.strip_h;
        let s = self.scale;
        if self.set.show_text {
            let st = &self.set;
            let raster_text=if self.isolate_word {self.parts.first().map_or("",|p|p.1.as_str())} else {self.text.as_str()};
            let key = format!("{}|{}|{}|{}|{}|{}|{}|{:?}", raster_text, s, h, st.text_size, st.text_weight, st.text_color, st.text_font,
                self.parts.iter().map(|(l, x)| (*l, x.len())).collect::<Vec<_>>());
            let key=format!("{}|{}|{}",key,self.lyric_cue.is_some(),self.subtitle.is_some());
            if self.text_cover.as_ref().map(|c| c.key != key).unwrap_or(true) {
                let parts = if self.parts.is_empty() { vec![(0, self.text.clone())] } else { self.parts.clone() };
                let px=self.strip_font_px();
                let now = Instant::now();
                let mut segs: Vec<TextSeg> = Vec::new();
                for (line, text) in parts {
                    let weight = text_fonts::weight(self.set.text_weight, line == 0 && self.lyric_cue.is_none());
                    let font = make_font(px, weight, text_fonts::face(self.set.text_font).as_ref());
                    let w = (mask_text_width(font, &text) + 1).clamp(1, 16384);
                    let a = lyric_layout::centered(font, &text, w, h, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP,self.lyric_cue.is_some());
                    let wide: Vec<u16> = text.encode_utf16().collect();
                    let edges = char_edges(font, &wide);
                    del_font(font);
                    // Keep the running animation of a line whose text did not change.
                    let start = self.segs.iter().find(|o| o.line == line && o.text == text).map(|o| o.start).unwrap_or(now);
                    segs.push(TextSeg { line, text, w, a, edges, wide, start });
                }
                let tw = (segs.iter().map(|g| g.w).sum::<i32>() + self.px(4.0)).clamp(1, 16384);
                let mut a = vec![0u8; (tw * h) as usize];
                let mut x = 0;
                for sg in &segs {
                    let seg = textfx::Seg { a: &sg.a, w: sg.w, h, edges: &sg.edges };
                    textfx::draw(&mut a, tw, h, x, &seg, textfx::NONE, 1.0, 0.0, false, 255);
                    x += sg.w;
                }
                self.segs = segs;
                let mut columns = vec![0; tw as usize];
                let mut ink_y=(h,0);
                for (y,row) in a.chunks_exact(tw as usize).enumerate() {
                    let mut visible=false;
                    for (sum, &alpha) in columns.iter_mut().zip(row) { *sum += u32::from(alpha); visible|=alpha>16; }
                    if visible {ink_y.0=ink_y.0.min(y as i32);ink_y.1=y as i32;}
                }
                self.text_cover = Some(TextCover { key, w: tw, h, a, columns, ink_y });
                self.marq_start = Instant::now();
            }
        }
        if !self.set.cover {
            self.glyph_cover = None;
            self.strip_art = None; self.strip_cover_fade.clear();
            return;
        }
        let bx = self.box_size();
        let gkey = format!("{}|{}|{}", s, bx, self.set.ring);
        if self.glyph_cover.as_ref().map(|c| c.key != gkey).unwrap_or(true) {
            let font = make_font(if self.set.ring { self.px(13.0) } else { self.px(16.0) }, 400, icon_face());
            // E8D6: musical note in Segoe Fluent Icons / Segoe MDL2 Assets.
            let a = cover(font, "\u{E8D6}", bx, bx, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP);
            del_font(font);
            self.glyph_cover = Some(TextCover { key: gkey, w: bx, h: bx, a, columns: Vec::new(), ink_y:(0,bx-1) });
        }
        // Album art at the size it is drawn at.
        if let (true, Some(art)) = (self.set.cover, self.snap.art.clone()) {
            let side = bx - 2 * self.art_inset();
            let id = std::sync::Arc::as_ptr(&art) as usize;
            if self.strip_art.as_ref().map(|(i, sd, _)| *i != id || *sd != side).unwrap_or(true) {
                self.strip_art = Some((id, side, downscale(&art, side.max(4))));
            }
        }else{self.strip_art=None;}
    }

    fn ring_inset(&self) -> i32 {
        self.px(2.0) + self.px(1.5).max(1)
    }

    fn equalizer_levels(&self) -> [u8;4] {
        if self.set.eq && self.snap.has_session && self.snap.playing {
            return DYNAMICS.with(|d| d.borrow().bars());
        }
        [0;4]
    }

    fn render_strip(&mut self) -> Buf {
        self.render_strip_with_limit(self.strip_limit())
    }

    fn render_strip_with_limit(&mut self,available:i32) -> Buf {
        self.render_strip_with_limit_for(available,self.game_visible)
    }

    fn render_strip_with_limit_for(&mut self,available:i32,game:bool) -> Buf {
        // The text, color and motion all use the same frame's playback position.
        let lyric_pos = self.lyric_position();
        if self.set.text_mode == 3 { self.sync_lyric_at(lyric_pos); }
        self.light = if self.set.plate { appearance::strip_light(&self.set) } else { taskbar_is_light() };
        self.sync_text_motion();
        self.ensure_covers();
        let (s, h) = (self.scale, self.strip_h);
        let pad = self.px(8.0);
        let gap = self.px(8.0);
        let bx = if self.set.cover { self.box_size() } else { 0 };
        let measured_main = self.text_cover.as_ref().map(|c| c.w).unwrap_or(1);
        let teaser=self.next_teaser.is_some() && self.set.queue_mode!=0 && self.set.next_label;
        let dual=self.subtitle.is_some() && !self.hint_text.is_empty();
        let motion=if teaser || dual {3}else if let Some(lyrics::Lookup::Synced(l))=&self.lookup {self.effective_motion(l,lyric_pos)}else{3};
        let flow=!self.set.single_word && motion==4 && self.lyric_cue.is_some_and(|c|c.start<=lyric_pos);
        let showing_text = self.set.show_text && (self.text_visibility > 0.001 || self.text_target > 0.0);
        let eq_w = if self.set.eq && showing_text { self.px(14.0) + gap / 2 } else { 0 };
        let mid = if showing_text && self.set.cover { gap } else { 0 };
        let overhead = pad + bx + mid + eq_w + pad;
        if !self.hint_text.is_empty() && showing_text {
            let key=format!("{}|{}|{}|{}|{}|{}|{}|{}|{}",self.hint_text,h,available,self.set.text_font,self.set.max_w,self.set.auto_width,overhead,self.set.text_size,self.set.text_weight);
            if self.hint_cover.as_ref().is_none_or(|tc|tc.key!=key) {
                let px=self.strip_font_px();
                let font=make_font(px,text_fonts::weight(self.set.text_weight,false),text_fonts::face(self.set.text_font).as_ref());
                let measured=mask_text_width(font,&self.hint_text)+3;
                let width=behavior::text_space(measured,self.px(self.set.max_w as f32),self.set.auto_width,available-overhead);
                let height=h;
                let a=lyric_layout::centered(font,&self.hint_text,width,height,DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_END_ELLIPSIS,true);
                del_font(font);
                self.hint_cover=Some(TextCover{key,w:width,h:height,a,columns:Vec::new(),ink_y:(0,height-1)});
            }
        } else {self.hint_cover=None;}
        let measured=if flow {measured_main+self.hint_cover.as_ref().map_or(0,|t|t.w+gap)}
            else{measured_main.max(self.hint_cover.as_ref().map_or(0,|t|t.w))};
        let maxw = behavior::text_space(measured, self.px(self.set.max_w as f32), self.set.auto_width, available - overhead);
        let desired = overhead + if showing_text { maxw } else { 0 };
        if self.width_now <= 0.0 { self.width_now = desired as f32; self.width_target = desired; }
        if self.width_target != desired {
            if self.lyric_cue.is_some() && self.width_now < desired as f32 {
                self.width_tween = None;
                self.width_now = desired as f32;
            } else {
                self.width_tween = Some(behavior::WidthTween::new(self.width_now, desired as f32));
            }
            self.width_target = desired;
        }
        if let Some(tween) = &self.width_tween {
            let (width, done) = tween.value();
            self.width_now = width;
            if done { self.width_tween = None; }
        }
        let w = (self.width_now.round() as i32).min(available).max(overhead);
        let mirrored = self.cover_on_right_for_strip(game,w.min(available),h);
        let text_origin=if mirrored {pad}else{pad+bx+mid+eq_w};
        let vis = if showing_text { (w - overhead).max(0) } else { 0 };
        self.text_lane=(text_origin,(text_origin+vis).min(available));
        let overflow = showing_text && measured_main > vis;
        let mut b = Buf::new(w, h, 0x0100_0000); // alpha 1: invisible, but the mouse still hits the strip
        let col = self.text_colour();
        let fg_all: Rgb = if self.light { (0, 0, 0) } else { (255, 255, 255) };

        if self.set.plate {
            let (start,end,gradient)=appearance::strip_colors(&self.set);
            strip_plate(&mut b,start,end,gradient,7.*s);
        }
        if self.hovered || self.card_want {
            let hl = if self.light { ((0, 0, 0), 14) } else { ((255, 255, 255), 20) };
            b.fill_rr(0, 0, w, h, 4.0 * s, hl.0, hl.1);
        }
        if self.editing {
            b.fill_rr(0, 1, w, h - 2, 5.0 * s, (55, 155, 255), 80);
        }

        // cover (or the note), optionally inside a progress ring
        let (ix, iy) = (if mirrored {w-pad-bx}else{pad}, (h - bx) / 2);
        let accent = self.accent();
        let idle = !self.snap.has_session;
        let theme=holidays::active(self.set.holiday);
        let accent=holidays::accent(theme).unwrap_or(accent);
        let style=holidays::style(theme,self.set);
        let art_frame=if self.set.cover && !idle {self.artwork.drawn(self.snap.art.as_ref(),Instant::now())}else{None};
        let snow_surface=if theme==2 && !idle && self.set.cover && (self.strip_art.is_some() || art_frame.as_ref().is_some_and(|f|f.has_art())) {
            let inset=self.art_inset();
            let side=bx-2*inset;
            let radius=[5.0*s,1.5*s,side as f32/2.0][self.set.cover_shape as usize];
            ambient::Surface::new(ix+inset,iy+inset,side,radius,s)
        } else {None};
        let scene=usize::from(game);
        self.ambient_scenes[scene].background(&mut b,&style,self.ambient_time,accent,self.light,s,snow_surface);
        ambient::festive(&mut b, theme, self.ambient_time, s);
        if self.set.cover && self.set.ring {
            let thick = self.px(2.0).max(2) as f32;
            let frac = if idle { 0.0 } else { self.fraction() };
            let (cx, cy) = (ix as f32 + bx as f32 / 2.0, iy as f32 + bx as f32 / 2.0);
            let outer=bx as f32 / 2.;
            let corner=ambient::corner(self.set.cover_shape,outer,s);
            draw_ring(&mut b, cx, cy, outer,corner,thick, frac, (fg_all, 55), accent);
        }
        if self.set.cover {
        let inset = self.art_inset();
        let side = bx - 2 * inset;
        let radius = [5.0 * s, 1.5 * s, side as f32 / 2.0][self.set.cover_shape as usize];
        if let Some(frame)=art_frame.as_ref(){
            let g=self.glyph_cover.as_ref().unwrap();
            let layout=cover_motion::Layout{box_size:bx,inset,radius:radius.to_bits(),note_size:if self.set.ring {13}else{16},note:col,tile:false,filtered:true};
            self.strip_cover_fade.paint(frame,layout,&mut b,ix,iy,|base|base.text(&g.a,g.w,g.h,0,0,col,255));
        }else{
            self.strip_cover_fade.clear();
            match (&self.strip_art,!idle) {
                (Some((_,_,art)),true)=>b.art(art,ix+inset,iy+inset,side,radius),
                _=>{let g=self.glyph_cover.as_ref().unwrap();b.text(&g.a,g.w,g.h,ix,iy,col,255);}
            }
        }
        ambient::cover(&mut b, &self.set, self.ambient_time, accent, s, ix, iy, bx);
        if snow_surface.is_some(){self.ambient_scenes[scene].snow_on_cover(&mut b,s);}
        }

        // The four quiet dots retain the same footprint during pauses and silence.
        let levels=self.equalizer_levels();
        self.eq_active = eq_w > 0 && levels != [0;4];
        if eq_w > 0 {
            let bw = self.px(2.0).max(1);
            let maxh = self.px(16.0).min(h).max(bw);
            let ex = if mirrored {w-pad-bx-mid-eq_w+gap/2}else{pad+bx+mid};
            for (i,level) in levels.into_iter().enumerate() {
                let bh = bw + ((maxh-bw) * level as i32 + 127) / 255;
                b.fill_rr(ex+self.px(4.*i as f32), (h-bh)/2, bw, bh, bw as f32/2.,accent,255);
            }
        }

        // text
        self.marq_active = false;
        let waiting=self.lyric_cue.is_some_and(|cue|cue.start>lyric_pos);
        let preview_row=dual || self.set.upcoming!=0 || teaser;
        let rise=if motion==3 && self.hint_cover.is_some() && preview_row {1.}
            else if !flow && self.hint_cover.is_some() && preview_row {
            let start=self.lyric_cue.map_or(0,|c|c.start);
            let lead=((self.hint_at-start)/2).clamp(280,1600);
            let k=((lyric_pos-self.hint_at+lead) as f32/160.).clamp(0.,1.);
            k*k*(3.-2.*k)
        }else{0.};
        let moving = self.text_visibility < 0.999 || (!flow && self.hint_cover.is_some()) || waiting;
        let mut layer = Buf::new(if moving { w } else { 1 }, if moving { h } else { 1 }, 0);
        let text_buf = if moving { &mut layer } else { &mut b };
        // Estimated words may use the selected glow only in One Word mode;
        // source timing evidence and ordinary line glow are unchanged.
        let timed_glow=self.set.text_glow && showing_text && self.lyric_cue.is_some_and(|c|c.word.is_some() && (self.isolate_word || c.timed_words) && c.start<=lyric_pos) &&
            (self.isolate_word || matches!((&self.lookup,self.song_lyric(lyric_pos)),
              (Some(lyrics::Lookup::Synced(l)),(Some(row),Some(cue),_)) if l.has_marks_for_display(cue.start,row)));
        let glow=timed_glow.then(||glyph_glow::Style{
            color:glyph_glow::color(self.set.text_glow_mode,self.set.text_glow_rgb,self.snap.art.as_ref().map(|art|art.palette[0])),
            level:self.set.text_glow_intensity,scale:self.scale,isolated:self.isolate_word});
        let plain_fallback=self.set.single_word && self.lyric_cue.is_some() && !self.isolate_word;
        let fx_row = if showing_text { self.fx_row() } else { None };
        self.fx_active = fx_row.is_some();
        if let (Some(tc), true) = (&self.text_cover, showing_text) {
            let src: &[u8] = fx_row.as_deref().unwrap_or(&tc.a);
            let tx0 = text_origin;
            let fade = self.px(10.0).max(1);
            let karaoke=self.set.lyric_style==3 && !self.set.single_word && !flow && self.set.expression!=0;
            let held=if karaoke {self.held_underline.filter(|tail|self.lyric_cue.is_some_and(|cue|cue.start==tail.start && cue.word.is_none()))} else {None};
            let visual_cue=held.or(self.lyric_cue);
            let word = visual_cue.filter(|_|!plain_fallback).and_then(|cue| cue.word).and_then(|(start, end)| {
                word_effect::Word::from_glyphs(self.segs.first()?, &tc.columns, start, end)
            });
            let lyric_colors = self.lyric_cue.map(|cue| {
                let background = self.label_background();
                let cover = self.snap.art.as_ref().map(|art| art.palette);
                if self.set.lyric_style == 4 && self.set.expression != 0 {
                    appearance::karaoke_palette(&self.set, cover, background)
                } else {
                    let art = appearance::text_palette(&self.set, cover);
                    let mut colors=appearance::lyric_colors(art, background, cue.chorus);
                    if self.set.text_color==3 {
                        colors.text=colors.word;
                        colors.word=colors.strong;
                    }
                    colors
                }
            });
            let effect = visual_cue.zip(lyric_colors).filter(|_| (self.live_word() || held.is_some()) && !plain_fallback).map(|(cue, colors)| {
                let strength = self.demo_level.unwrap_or_else(|| DYNAMICS.with(|d| d.borrow().value()));
                word_effect::Accent::new(cue, lyric_pos, h, colors, self.set.expression, self.set.lyric_style, strength)
            });
            let mask = word.or_else(|| {
                if !self.isolate_word && effect.is_some() && self.lyric_cue.is_some_and(|cue| cue.word.is_none()) {
                    word_effect::ink_bounds(&tc.columns, 0, tc.w)
                } else { None }
            });
            let palette_active = self.set.lyric_style == 4 && self.set.expression != 0;
            let col = if self.set.text_color == 3 && !palette_active {col}
                else {lyric_colors.map_or(col, |colors| colors.text)};
            let accent_word = effect.as_ref().map(|fx| fx.ink)
                .or_else(|| lyric_colors.map(|colors| colors.word)).unwrap_or(col);
            let accent_word = if self.set.expression==0 {col} else if word.is_none() {mix(col,accent_word,0.63)} else {accent_word};
            let col = if self.set.text_color!=3 && self.set.lyric_style!=4 && word.is_some() && effect.is_some() && self.lyric_cue.is_some_and(|cue| cue.chorus) {
                mix(col, accent_word, 0.20)
            } else { col };
            // Only active lyric ink changes. Keep the existing stroke, glow, layout and timing.
            let gradient_spec = if self.set.text_gradient!=0 && self.set.expression!=0 && mask.is_some() {
                let surface=word_gradient::Surface::from_settings(&self.set,self.label_background(),w,self.hovered||self.card_want,self.light,self.editing);
                Some((self.snap.art.as_ref().map(|art|art.palette[0]),surface))
            } else {None};
            if flow {
                let cue=self.lyric_cue.unwrap();
                let (from,to)=if let Some(lyrics::Lookup::Synced(l))=&self.lookup {
                    l.flow_range(lyric_pos,cue)
                }else{(0,0)};
                let gradient=gradient_spec.map(|(cover,surface)|word_gradient::Context{cache:&mut self.gradient_cache,settings:&self.set,cover,surface});
                lyric_layout::flow_row(text_buf,tc,self.hint_cover.as_ref(),&self.segs[0],tx0,vis,gap,col,
                    if self.set.expression==0 {col}else{accent_word},word,from,to,cue,lyric_pos,self.hint_at,glow,gradient);
            } else if overflow && self.lyric_cue.is_none() && measured > available - overhead && vis == available - overhead {
                // Pick a complete glyph boundary. Metadata and clipboard retain the full string.
                let dot = self.px(2.4).max(2);
                let mut cut = 0;
                let mut base = 0;
                for sg in &self.segs {
                    for &edge in &sg.edges {
                        if base + edge > vis - 7 * dot { break; }
                        cut = base + edge;
                    }
                    base += sg.w;
                    if base >= vis - 7 * dot { break; }
                }
                for y in 0..h {
                    for x in 0..cut {
                        over(&mut text_buf.px[(y*w + tx0 + x) as usize], col, src[(y*tc.w+x) as usize] as u32);
                    }
                }
                if vis >= 6 * dot {
                    for i in 0..3 {
                        text_buf.fill_rr(tx0 + cut + (1 + 2*i)*dot, h/2 + h/9, dot, dot, dot as f32/2., col, 245);
                    }
                }
            } else if !overflow && mask.is_none() && !(karaoke && self.lyric_cue.is_some_and(|c|c.start<=lyric_pos)) {
                if !self.isolate_word {text_buf.text(src, tc.w, tc.h, tx0, 0, col, 255);}
            } else {
                let cycle = tc.w + self.px(36.0);
                let scrolling = overflow && self.width_tween.is_none();
                let off = if let Some(cue) = self.lyric_cue {
                    let limit = (tc.w - vis).max(0);
                    if let Some(word) = word {
                        let (left, right) = (word.left, word.right);
                        let at = effect.as_ref().map_or(0.5, |fx| fx.progress);
                        if vis == 0 { 0.0 } else if self.isolate_word && right-left <= vis {
                            // Preserve the fraction of travel along an overflowing virtual line.
                            // No scaling of glyphs: the first & last words remain reachable.
                            let span=(right-left).max(0);
                            let at=left as f32/(tc.w-span).max(1) as f32;
                            (left as f32-at*(vis-span) as f32).clamp(0.,limit as f32)
                        } else if right - left <= vis {
                            ((left + right - vis) as f32 * 0.5).clamp(0.0, limit as f32)
                        } else {
                            (left as f32 + (right-left-vis) as f32 * at).clamp(0.0, limit as f32)
                        }
                    } else {
                        cue.scroll(lyric_pos, self.snap.dur_ms) * limit as f32
                    }
                } else if scrolling {
                    let t = self.marq_phase - 1.5;
                    if t <= 0.0 { 0.0 } else { (t * [18.0, 30.0, 50.0][self.set.marq_speed as usize] * s) % cycle as f32 }
                } else {
                    0.0
                };
                let gradient=gradient_spec.zip(mask).and_then(|((cover,surface),m)|{
                    word_gradient::Context{cache:&mut self.gradient_cache,settings:&self.set,cover,surface}.ramp(m,tc.ink_y,tx0,vis,off)
                });
                if let (Some(fx), Some(mask)) = (&effect, mask) {
                    fx.decoration(text_buf,tx0,vis,mask.left as f32-off,mask.right as f32-off,rise,!self.set.text_glow,
                        gradient.as_ref().map(|r|(r,off)));
                }
                // Shift ink independently of the 3.6 stroke. Use the actual
                // raster (including fallback glyphs), not the font ascent.
                let clearance=if self.lyric_cue.is_some() && matches!(self.set.lyric_style,3|5) && tc.w>0 {
                    let top=src.chunks_exact(tc.w as usize).position(|r|r.iter().any(|&a|a>16)).unwrap_or(0) as i32;
                    let bottom=src.chunks_exact(tc.w as usize).rposition(|r|r.iter().any(|&a|a>16)).unwrap_or(0) as i32;
                    let bar=word_effect::stroke_y(h,self.set.lyric_style,rise);
                    (bottom+3-bar).clamp(0,(top-(h as f32*0.17*rise).round() as i32-1).max(0))
                }else{0};
                let word_fits = word.is_some_and(|word| word.right - word.left <= vis);
                let fade_at=|x:i32| if overflow && x>vis-fade && (self.lyric_cue.is_none() || off<(tc.w-vis) as f32) {
                    (vis-x) as f32/fade as f32
                }else if off>0. && x<fade{x as f32/fade as f32}else{1.};
                if let (Some(style),Some(w))=(glow,word) {
                    glyph_glow::paint(text_buf,tc,w,tx0,vis,off,clearance,effect.as_ref(),style,|x|if word_fits{1.}else{fade_at(x)});
                }
                // Hidden words need neither coverage sampling nor blending.
                // Keep one spare pixel on each side for fractional scrolling.
                let visible_end=vis.min(tc.w);
                let ink_x=if self.isolate_word {
                    mask.map_or(0..0,|mask|{
                        let l=((mask.left as f32-off).floor() as i32-1).clamp(0,visible_end);
                        let r=((mask.right as f32-off).ceil() as i32+1).clamp(0,visible_end);
                        l..r
                    })
                }else{0..visible_end};
                for y in clearance..h {
                    for x in ink_x.clone() {
                        let source = x as f32 + off;
                        let sx = source.floor() as i32 % cycle;
                        if sx >= tc.w {
                            continue;
                        }
                        let f = source.fract();
                        let left = src[(y * tc.w + sx) as usize] as f32;
                        let next = (sx + 1) % cycle;
                        let right = if next < tc.w { src[(y * tc.w + next) as usize] as f32 } else { 0.0 };
                        let mut base = left * (1.0 - f) + right * f;
                        let mut highlighted = 0.0;
                        if let Some(mask) = mask.filter(|mask| mask.contains(sx) || mask.contains(next)) {
                            let left_word = if mask.contains(sx) { left * (1.0 - f) } else { 0.0 };
                            let right_word = if mask.contains(next) { right * f } else { 0.0 };
                            base -= left_word + right_word;
                            highlighted = effect.as_ref().map_or(left_word + right_word, |fx| {
                                fx.coverage(tc, mask, sx, y, f)
                            });
                        }
                        let fade_out = fade_at(x);
                        let pixel = &mut text_buf.px[((y-clearance) * w + tx0 + x) as usize];
                        if !self.isolate_word {over(pixel,col,(base*fade_out).round() as u32);}
                        let opacity=(highlighted * if word_fits { 1.0 } else { fade_out }).round() as u32;
                        let ink=if opacity>0 {gradient.as_ref().map_or(accent_word,|r|r.sample(source,y,tx0+x))}else{accent_word};
                        over(pixel, ink, opacity);
                    }
                }
                self.marq_active = scrolling && !self.isolate_word && self.lyric_cue.is_none_or(|cue| {
                    self.snap.playing && word.is_none() && cue.scroll(lyric_pos, self.snap.dur_ms) < 1.0
                });
            }
        }
        if moving && showing_text {
            let start=self.lyric_cue.map_or(0,|c|c.start);
            let duration=((self.hint_at-start) as f32*0.36).clamp(1.,280.);
            let k=(1.-(self.hint_at-lyric_pos) as f32/duration).clamp(0.,1.);
            let t=if self.hint_cover.is_some() && motion<3 {k*k*(3.-2.*k)}else{0.};
            let push=match motion {0=>0.49,1=>0.19,_=>0.};
            let dy=-(h as f32)*(0.17*rise+push*t);
            let alpha=if waiting {0.64}else{1.-t*t};
            let paused=self.text_visibility<0.999;
            let mut rows=if paused {Some(Buf::new(w,h,0))}else{None};
            let output=rows.as_mut().unwrap_or(&mut b);
            lyric_layout::composite(output,&layer,dy,alpha);
            if let Some(cue) = self.lyric_cue.filter(|_| waiting) {
                let elapsed = lyrics::ENTRANCE_LEAD_MS - (cue.start - lyric_pos);
                let progress = (elapsed as f32 / lyrics::ENTRANCE_LEAD_MS as f32).clamp(0.0, 1.0);
                let line_width = self.text_cover.as_ref().map_or(0, |tc| tc.w);
                let width = (progress * vis.min(line_width).min(self.px(112.0)) as f32).round() as i32;
                if width > 0 {
                    let thickness = self.px(1.5).max(1);
                    output.fill_rr(text_origin, h - 2 * thickness, width, thickness,
                        thickness as f32 / 2.0, self.accent(), 160);
                }
            }
            if let Some(tc)=self.hint_cover.as_ref().filter(|_|!flow) {
                let from=if preview_row {0.255} else {push.min(0.255)};
                let offset=if motion==2 {from*(1.-t).powi(3)}else{from*(1.-t)};
                let alpha=0.62*rise*(1.-t)+t;
                let size=if !preview_row {1.}else{0.76+0.24*t};
                word_effect::next_row(output,tc,text_origin,h as f32*offset,size,col,alpha);
            }
            if let Some(mut rows)=rows {
                lyric_layout::wipe(&mut rows,text_origin,vis,self.text_visibility);
                motion::layer(&mut b,&rows,0.,0.,1.);
            }
        }
        b
    }

    fn strip_limit(&self) -> i32 {
        let lane = self.taskbar.as_ref().map(|b| b.strip_limit(self.placement())).unwrap_or(self.px(1000.0));
        self.limited_lane(lane)
    }

    fn limited_lane(&self, lane:i32)->i32 {
        ((lane as i64 * self.set.lane_fraction.clamp(1,100) as i64 / 100) as i32).max(1)
    }

    fn frame(&mut self) -> Buf {
        self.frame_with_limit(self.strip_limit(),i32::MAX,self.game_visible)
    }

    fn frame_with_limit(&mut self,limit:i32,max_height:i32,game:bool)->Buf {
        let mut b = self.animated_frame(limit,game);
        // An outgoing frame may predate new task button bounds or a DPI move.
        if b.w > limit {
            for y in 1..b.h as usize {
                let from = y * b.w as usize;
                b.px.copy_within(from..from + limit as usize, y * limit as usize);
            }
            b.w = limit;
            b.px.truncate((limit * b.h) as usize);
        }
        if b.h > max_height {b.h=max_height;b.px.truncate((b.w*b.h) as usize);}
        b
    }

    fn animated_frame(&mut self,limit:i32,game:bool) -> Buf {
        if let Some((from, start)) = &self.departure {
            let t = start.elapsed().as_secs_f32() / (self.set.idle_duration as f32 / 1000.0);
            let b = motion::idle_exit_with_blur(from, t, self.set.idle_behavior, self.set.motion_blur);
            if t >= 1.0 { self.departure = None; if self.snap.has_session { self.reveal = Some(Instant::now()); } }
            return b;
        }
        let mut b = self.render_strip_with_limit_for(limit,game);
        // Do not blend an outgoing cover on the opposite side after a fullscreen move or mode switch.
        if self.set.mirror==0 && (game || self.transition_origin.0) && self.transition.is_some() &&
            self.transition_origin.1!=self.cover_on_right_for_strip(game,b.w.min(limit),b.h) {
            self.transition=None;
        }
        if let Some(change) = &self.transition {
            let done=if let Some(lane)=self.transition_text_lane.filter(|_|self.set.cover){
                cover_motion::text_only(&mut b,change,lane,self.text_lane,self.set.motion_blur)
            }else{
                let (next,done)=motion::transition_with_blur(b,change,self.set.motion_blur);b=next;done
            };
            if done { self.transition = None;self.transition_text_lane=None; }
        }
        if let Some(start) = self.reveal {
            let duration = self.set.duration as f32 / 1000.0;
            let (next, done) = motion::reveal_with_blur(b, start, self.set.appear, duration, self.set.motion_blur);
            b = next;
            if done { self.reveal = None; }
        }
        b
    }

    fn dismiss_card(&mut self) {
        let was_open=self.card_want || self.card_visible || self.card_alpha>0.0;
        self.volume.stop();
        self.card_volume = None;
        self.stop_card_input();
        if self.card_visible { unsafe { let _ = ShowWindow(self.card, SW_HIDE); } }
        if was_open {self.last_popup_use=Some(Instant::now());}
        self.card_visible = false;
        self.card_alpha = 0.0;
        self.card_want = false;
        self.hover_want = false;
        self.card_pinned = false;
        self.hover_since = None;
        self.leave_since = None;
        self.card_hover = None;
        self.hovered = false;
    }

    fn hide_game_strip(&mut self) {
        if self.game_visible {
            unsafe { self.finish_game_drag(true); let _ = ShowWindow(self.game_strip, SW_HIDE); }
            self.game_visible = false;
        }
    }

    fn game_surface(&self) -> Option<placement::GameSurface> {
        if !self.set.game_overlay || !self.snap.has_session || !self.set.show_text || !self.set.layout.enabled {return None;}
        self.taskbar.as_ref().filter(|b|b.horizontal()).and_then(placement::game_surface)
    }

    fn hide_strip(&mut self) {
        unsafe { let _ = ShowWindow(self.strip, SW_HIDE); }
        self.hide_game_strip();
        self.dismiss_card();
        self.marq_active = false;
        self.eq_active = false;
        self.anim_on = false;
    }

    fn cover_on_right(&self) -> bool {
        self.set.mirror == 2 || (self.set.mirror == 0 &&
            matches!(self.placement().anchor, placement::Anchor::Tray | placement::Anchor::Right))
    }

    fn cover_on_right_for_strip(&self,game:bool,w:i32,h:i32)->bool {
        if game && self.set.mirror==0 {
            if let (Some(bar),Some(pos))=(&self.taskbar,self.set.layout.game_pos) {
                return game_drag::cover_on_right(self.game_target.map_or(bar.monitor,|s|s.bounds),w,h,pos);
            }
        }
        self.cover_on_right()
    }

    fn recover_legacy_left(&mut self,bar:&placement::Taskbar,width:i32)->bool {
        let Some((x,y))=self.legacy_left else {return false;};
        if self.set.layout.anchor!=1 || (x,y)!=(self.set.layout.x,self.set.layout.y) {
            self.legacy_left=None; return false;
        }
        let left=placement::logical_px(x.saturating_add(2),bar.dpi);
        if left < (bar.client.right-bar.client.left)/2 {self.legacy_left=None;return false;}
        if !self.snap.has_session || width<=0 {return false;}
        self.legacy_left=None;
        let target=bar.dragged(left,width);
        self.set.layout.anchor=target.anchor as u32;
        self.set.layout.x=target.offset_x;
        // Deliberate user saves persist the new schema, not a startup write.
        true
    }

    fn placement(&self) -> placement::Placement {
        placement::Placement {
            anchor: placement::Anchor::from_u32(self.set.layout.anchor),
            offset_x: self.set.layout.x,
            offset_y: self.set.layout.y,
        }
    }

    /// One immutable Explorer snapshot constrains both raster and the eventual HWND.
    /// The fullscreen overlay, popup and Settings preview are not taskbar buttons.
    fn fitted_strip(&mut self,bar:&placement::Taskbar,game:bool)->Option<(Buf,POINT)> {
        let placement=self.placement();
        if self.set.auto_width || game {
            let limit=if game {self.limited_lane(bar.monitor.right-bar.monitor.left)} else {self.strip_limit()};
            let frame=self.frame_with_limit(limit,i32::MAX,game);
            let at=bar.position(frame.w,frame.h,placement);
            return Some((frame,at));
        }
        let lane=bar.manual_lane(placement)?;
        let limit=self.limited_lane(lane.width());
        let h=lane.height().min(self.strip_h);
        // An auto-hidden, partly off-screen panel or a near-full taskbar may
        // not fit even the cover/handle. Do not cover other buttons with it.
        let content_min=2*self.px(8.)+if self.set.cover {self.box_size()}else{0}
            +if self.set.cover&&self.set.show_text {self.px(8.)}else{0}
            +if self.set.eq&&self.set.show_text {self.px(14.)+self.px(8.)/2}else{0};
        if h<self.px(12.) || limit<content_min.max(1) {return None;}
        let frame=self.frame_with_limit(limit,h,false);
        let at=lane.fit(bar.position(frame.w,frame.h,placement),frame.w,frame.h);
        Some((frame,at))
    }

    /// Read only the pointer already over the currently visible strip. Snow
    /// never captures input, activates another surface or changes game drag.
    fn sample_snow_cursor(&mut self,game:bool){
        let index=usize::from(game);
        if holidays::active(self.set.holiday)!=2 || !self.set.cover || !self.snap.has_session
            || self.editing || self.drag.is_some() || self.game_grab.is_some() || self.menu_open
            || game != self.game_visible {
            self.ambient_scenes[index].clear_pointer();
            self.snow_poll=None;return;
        }
        let now=Instant::now();
        if self.snow_poll.is_some_and(|last|now.duration_since(last)<Duration::from_millis(8)){return;}
        self.snow_poll=Some(now);
        self.ambient_scenes[usize::from(!game)].clear_pointer();
        let hwnd=if game{self.game_strip}else{self.strip};
        let point=unsafe {
            let mut cursor=POINT::default();let mut rect=RECT::default();
            if !IsWindow(Some(hwnd)).as_bool() || !IsWindowVisible(hwnd).as_bool() ||
                GetCursorPos(&mut cursor).is_err() || GetWindowRect(hwnd,&mut rect).is_err() ||
                !PtInRect(&rect,cursor).as_bool() || (!game && WindowFromPoint(cursor)!=hwnd) {
                None
            } else {
                Some(ambient::Pointer{x:(cursor.x-rect.left) as f32/self.scale,
                    y:(cursor.y-rect.top) as f32/self.scale,at:self.ambient_time as f64})
            }
        };
        self.ambient_scenes[index].pointer(point);
    }

    fn place(&mut self) {
        let Some(mut bar) = self.taskbar.clone() else { return };
        unsafe {
            if !IsWindow(Some(bar.hwnd)).as_bool() { return; }
            self.bar = bar.hwnd;
            if !IsWindow(Some(self.strip)).as_bool() || GetParent(self.strip).unwrap_or_default() != self.bar {
                if IsWindow(Some(self.strip)).as_bool() { let _ = DestroyWindow(self.strip); }
                self.strip = create_strip(self.bar);
                self.geometry = None;
            }
            let scale = bar.dpi.max(96) as f32 / 96.0;
            if (scale - self.scale).abs() > 0.001 {
                self.scale = scale;
                self.invalidate();
            }
            let surface=self.game_surface();
            let target_changed=self.game_target!=surface;
            self.game_target=surface;
            let game=surface.is_some();
            if let Some(target)=surface {bar.monitor=target.bounds;} else {self.hide_game_strip();}
            if !bar.horizontal() || (!bar.visible && !game) || !self.visible_wanted() {
                self.transition = None;
                self.reveal = None;
                self.hide_strip();
                return;
            }
            let bar_h=bar.client.bottom-bar.client.top;
            self.strip_h=if game && bar_h<self.px(12.) {self.px(48.)} else {bar_h.max(1)};
            self.sample_snow_cursor(game);
            let Some((mut b,mut strip_point))=self.fitted_strip(&bar,game) else {self.hide_strip();return;};
            if !game && self.recover_legacy_left(&bar,b.w) {
                let Some(next)=self.fitted_strip(&bar,game) else {self.hide_strip();return;};
                (b,strip_point)=next;
            }
            if !self.visible_wanted() { self.hide_strip(); return; }
            if let Some(target)=surface {
                // A slow frame can finish after the user Alt+Tabs to a full-screen
                // video. Never show that queued game frame over the new foreground.
                if !placement::still_foreground(target) || b.w>target.bounds.right-target.bounds.left || b.h>target.bounds.bottom-target.bounds.top {
                    self.hide_game_strip(); return;
                }
                if !IsWindow(Some(self.game_strip)).as_bool() {
                    self.game_strip = create_game_strip();
                    self.game_visible = false;
                }
                if !self.game_strip.0.is_null() {
                    let p=self.set.layout.game_pos.map(|v|game_drag::decode(bar.monitor,b.w,b.h,v))
                        .unwrap_or_else(||bar.game_position(b.w,b.h,self.placement()));
                    let interactive=self.game_grab.is_some() || game_drag::chord();
                    game_drag::hit_mode(self.game_strip,interactive);
                    let mut b=b;
                    if interactive {
                        for px in &mut b.px {if *px==0 {*px=0x29121a1b;}}
                    }
                    present(self.game_strip, &b.px, b.w, b.h, Some(p), 255);
                    if !self.game_visible || target_changed {
                        let _ = SetWindowPos(self.game_strip, Some(HWND_TOPMOST), p.x, p.y, b.w, b.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    }
                    self.game_visible = IsWindowVisible(self.game_strip).as_bool();
                    if IsWindowVisible(self.strip).as_bool() { let _ = ShowWindow(self.strip, SW_HIDE); }
                    self.geometry = None;
                    self.dismiss_card();
                    self.update_anim_timer();
                    return;
                }
            }
            let p = strip_point;
            let geometry = (p.x, p.y, b.w, b.h);
            let was_visible = IsWindowVisible(self.strip).as_bool();
            // Upload the complete frame before showing; never expose an unpainted resize.
            if self.geometry != Some(geometry) {
                let _ = SetWindowPos(self.strip, Some(HWND_TOP), p.x, p.y, b.w, b.h, SWP_NOACTIVATE | SWP_NOREDRAW);
                self.geometry = Some(geometry);
            }
            present(self.strip, &b.px, b.w, b.h, None, 255);
            if !was_visible { let _ = ShowWindow(self.strip, SW_SHOWNOACTIVATE); }
            if self.card_visible || self.card_want {
                let old = self.card_pos;
                self.position_card();
                if self.card_visible && (self.card_pos.x != old.x || self.card_pos.y != old.y) {
                    self.present_card();
                }
            }
            self.update_anim_timer();
        }
    }

    fn redraw_strip(&mut self) {
        if !self.game_visible && (self.strip.0.is_null() || unsafe { !IsWindowVisible(self.strip).as_bool() }) { return; }
        self.place();
    }

    // ---- hover card ----

    fn accent(&self) -> Rgb {
        let base=self.artwork.palette(self.snap.art.as_ref(),if self.light{(0,103,192)}else{(96,205,255)},Instant::now(),|a|a.avg);
        if self.light {
            if lum(base) > 120.0 { mix(base, (0, 0, 0), ((lum(base) - 120.0) / lum(base).max(1.0)).clamp(0.0, 0.8)) } else { base }
        } else if lum(base) < 150.0 {
            mix(base, (255, 255, 255), ((150.0 - lum(base)) / (255.0 - lum(base)).max(1.0)).clamp(0.0, 0.85))
        } else {
            base
        }
    }

    fn lyrics_in_card(&self) -> bool {
        self.set.show_text && self.set.text_mode == 3 && self.snap.has_session
    }

    // Both rendering and hit handling use this state, so a hidden/searching
    // badge cannot become an invisible retry target.
    fn card_sync_state(&self) -> Option<u8> {
        if !self.lyrics_in_card() { return None; }
        if self.sync_searching { return Some(0); }
        let Some(lyrics::Lookup::Synced(shown)) = &self.lookup else { return None; };
        let available=if shown.is_original_text(){shown.has_original_words()}else{LAST_LOOKUP.with(|v|
            matches!(v.borrow().as_ref(),Some(lyrics::Lookup::Synced(original)) if original.has_original_words()))};
        // This badge reports availability, not the user's line/word rendering mode.
        available.then_some(1)
    }

    fn card_translation_state(&self) -> Option<u8> {
        if !self.lyrics_in_card() || self.set.translation.mode == 0 || self.set.local_only { return None; }
        let Some(lyrics::Lookup::Synced(l)) = &self.lookup else { return None; };
        if l.local_file { return None; }
        // A refresh may be running while the previous successful translation
        // remains installed. Report the worker before falling back to the view.
        let engine=LAST_LOOKUP.with(|v| {
            let slot=v.borrow();
            let original=match slot.as_ref(){Some(lyrics::Lookup::Synced(source))=>source,_=>l};
            TRANSLATOR.with(|t|t.borrow().badge(original,self.set.translation))
        });
        engine.or_else(||(self.subtitle.is_some() || l.translated_by.is_some()).then_some(1))
    }

    fn lyrics_card_status(&self) -> Option<(&'static str, Option<LyricsAction>)> {
        use lyrics::Lookup::*;
        use LyricsAction::*;
        if !self.lyrics_in_card() {
            return None;
        }
        let status = match &self.lookup {
            Some(Synced(l)) if l.has_words() && self.set.lyric_timing() < 2 => ("Word Sync", None),
            // Line timestamps are usable lyrics, but carry no word timing badge.
            Some(Synced(_)) | None => return None,
            Some(NotFound | Unsynced) if self.set.local_only => ("Текста нет", Some(Import)),
            Some(NotFound | Unsynced | Unavailable) => ("Текста нет", Some(Search)),
            Some(Instrumental | RateLimited) => ("Текста нет", None),
        };
        Some(status)
    }

    fn position_card(&mut self) {
        unsafe {
            let Some(b) = &self.card_buf else { return };
            let Some(bar) = &self.taskbar else { return };
            let mut origin = POINT::default();
            if ClientToScreen(bar.hwnd, &mut origin).as_bool() {
                self.card_pos = bar.card_position(origin, b.w, b.h, self.placement());
            }
        }
    }

    fn card_blocked(&self) -> bool {
        // A maximized browser leaves the taskbar usable. Only fullscreen
        // content blocks the monitor. hover_tick also checks the actual hit.
        self.taskbar.as_ref().is_none_or(placement::fullscreen)
    }

    fn present_card(&mut self) {
        // A game can take focus between the hover timer and the first animation frame.
        if self.card_blocked() {
            self.dismiss_card();
            return;
        }
        let Some(b) = &self.card_buf else { return };
        unsafe {
            if !IsWindow(Some(self.card)).as_bool() {
                return;
            }
            if !self.card_visible {
                let _ = SetWindowPos(self.card, Some(HWND_TOPMOST), self.card_pos.x, self.card_pos.y, b.w, b.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                self.card_visible = true;
            }
            present(self.card, &b.px, b.w, b.h, Some(self.card_pos), (self.card_alpha.clamp(0.0, 1.0) * 255.0) as u8);
            let _ = SetWindowPos(self.card, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    fn trim_closed_card(&mut self, now: Instant, settings_open: bool) {
        if settings_open || self.card_want || self.card_visible || self.card_alpha > 0.0 {
            self.last_popup_use=Some(now);
            return;
        }
        if self.last_popup_use.is_some_and(|last| now.saturating_duration_since(last)>=Duration::from_secs(600)) {
            self.last_popup_use=None;
            self.card_buf=None;
            self.card_cache.trim_raster();
            if !self.card.0.is_null() {
                SURFACES.with(|s| {s.borrow_mut().remove(&(self.card.0 as isize));});
            }
            self.card_dirty=true;
        }
    }

    fn set_card_want(&mut self, want: bool) {
        if want != self.card_want {self.last_popup_use=Some(Instant::now());}
        if want && !self.card_want {
            self.card_dirty = true;
            self.last_frame = Instant::now();
        }
        self.card_want = want;
    }

    // ---- clicks ----

    fn hit_text(&self,x:i32)->bool {
        self.set.show_text && self.text_visibility>0.1 && self.snap.has_session &&
            (self.text_lane.0..self.text_lane.1).contains(&x)
    }

    fn strip_click(&mut self) {
        if self.set.toggle_on_click { self.send(Cmd::Toggle); }
    }

    fn finish_text_click(&mut self,point:POINT)->Option<String>{
        let (old,source)=self.pending_click.take()?;
        if source!=self.snap.source {return None}
        let (x,y)=unsafe{(GetSystemMetrics(SM_CXDOUBLECLK)/2,GetSystemMetrics(SM_CYDOUBLECLK)/2)};
        if (point.x-old.x).abs()<=x && (point.y-old.y).abs()<=y {
            return Some(source)
        }
        self.strip_click();
        None
    }

    fn card_hit(&self, x: i32, y: i32) -> Option<(Hit, i32, i32, i32, i32)> {
        self.card_hits.iter().find(|(hx, hy, hw, hh, _)| x >= *hx && x < hx + hw && y >= *hy && y < hy + hh).map(|(hx, hy, hw, hh, h)| (*h, *hx, *hy, *hw, *hh))
    }

    fn stop_card_input(&mut self) {
        let captured = self.dragging_card() || self.card_pressed.is_some();
        self.cancel_card_input();
        if captured && !self.card.0.is_null() {
            unsafe {
                if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture()==self.card {
                    let _=ReleaseCapture();
                }
            }
        }
    }

    fn card_click(&mut self, x: i32, y: i32) -> Option<CardAction> {
        let (hit, hx, _, hw, _) = self.card_hit(x, y)?;
        match hit {
            Hit::SyncInfo | Hit::TranslationInfo => {
                let song = self.card_song.filter(|&song| Some(song) == self.set.song_key)?;
                return if hit == Hit::SyncInfo {
                    match self.card_sync_state() { Some(1 | 2) => Some(CardAction::RetryWords(song)), _ => None }
                } else {
                    match self.card_translation_state() {
                        Some(1 | 2) => Some(CardAction::RetryTranslation(song)),
                        _ => None,
                    }
                };
            }
            Hit::Language(mode)=>return Some(CardAction::Language(mode)),
            Hit::Shuffle=>if let Some(cmd) = self.card_shuffle_command() {
                ACTION_RESULT.store(0,Ordering::Release);
                self.action_feedback=Some((hit,0,Instant::now())); self.card_dirty=true;
                self.send(cmd);
            },
            Hit::Prev => self.send(Cmd::Prev),
            Hit::Next => self.send(Cmd::Next),
            Hit::Toggle => self.click_play_button(),
            Hit::Copy => {
                let text = clipboard::track_text(&self.snap.title, &self.snap.artist);
                if self.snap.has_session && !text.is_empty() {
                    let success = clipboard::copy_text(self.main, &text).is_ok();
                    self.copy_feedback = Some((success, Instant::now()));
                    self.card_dirty = true;
                    self.update_anim_timer();
                }
            }
            Hit::Earlier | Hit::Later => {
                let song = self.card_song.filter(|&song| Some(song) == self.set.song_key)?;
                let step = if hit == Hit::Earlier { 200 } else { -200 };
                return Some(CardAction::Shift { song, step });
            }
            Hit::LyricsButton(shown) => {
                let (_, action) = self.lyrics_card_status()?;
                if self.card_song != self.set.song_key { return None; }
                return action.filter(|&active| active == shown).map(CardAction::Lyrics);
            }
            Hit::Mute => {
                if self.volume.toggle_mute() {
                    self.card_volume = self.volume.value();
                    self.card_dirty = true;
                    self.update_anim_timer();
                }
            }
            Hit::Volume => {} // handled from button-down through captured drag
            Hit::Source => return Some(CardAction::OpenPlayer),
            Hit::Seek => {
                let frac = ((x - hx) as f32 / (hw - 1).max(1) as f32).clamp(0.0, 1.0);
                self.commit_seek(frac);
            }
        }
        None
    }

    // ---- timers ----

    fn update_hover_intent(&mut self, inside: bool, now: Instant) {
        if self.set.hover_card && self.snap.has_session {
            if inside {
                self.leave_since = None;
                let since = *self.hover_since.get_or_insert(now);
                if !self.hover_want && now.duration_since(since) >= Duration::from_millis(180) {
                    self.hover_want = true;
                }
            } else {
                self.hover_since = None;
                if self.hover_want {
                    let since = *self.leave_since.get_or_insert(now);
                    if now.duration_since(since) >= Duration::from_millis(250) {
                        self.hover_want = false;
                    }
                }
            }
        } else {
            self.hover_since = None;
            self.leave_since = None;
            self.hover_want = false;
        }
    }

    fn hover_tick(&mut self) {
        self.expire_copy_feedback();
        if let Some((hit,state,since))=self.action_feedback {
            let result=ACTION_RESULT.swap(0,Ordering::AcqRel);
            if result!=0 {self.action_feedback=Some((hit,result,Instant::now()));self.card_dirty=true;}
            else if since.elapsed()>Duration::from_millis(if state==0{5000}else{1600}){self.action_feedback=None;self.card_dirty=true;}
        }
        if self.offset_save_failed.is_some_and(|at| at.elapsed() >= Duration::from_secs(2)) {
            self.offset_save_failed = None;
            self.card_dirty = true;
            self.update_anim_timer();
        }
        if self.strip.0.is_null() || self.menu_open {
            return;
        }
        let surface=self.game_surface();
        if self.game_target!=surface || surface.is_some()!=self.game_visible {self.place();}
        if self.game_visible {
            unsafe {
                if let Some(target)=self.game_target {placement::restore_order(self.game_strip,target);}
                if self.game_grab.is_some() && (GetAsyncKeyState(1)>=0 || !game_drag::chord()){self.finish_game_drag(true)}
                if game_drag::hit_mode(self.game_strip,game_drag::chord()){self.place();}
            }
            self.dismiss_card();
            self.update_anim_timer();
            return;
        }
        unsafe {
            let mut p = POINT::default();
            let mut r = RECT::default();
            if !IsWindowVisible(self.strip).as_bool() || GetWindowRect(self.strip, &mut r).is_err()
                || GetCursorPos(&mut p).is_err() {
                self.dismiss_card();
                return;
            }
            let in_bounds = PtInRect(&r, p).as_bool();
            let active = self.card_visible || self.card_want || self.hover_since.is_some() || self.hovered;
            let center = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
            // IsWindowVisible only checks style bits. A video can cover the entire strip.
            if (in_bounds || active) && (self.card_blocked()
                || !placement::taskbar_at(if in_bounds { p } else { center }, self.strip, self.bar)) {
                let lit = self.hovered;
                self.dismiss_card();
                if lit { self.redraw_strip(); }
                self.update_anim_timer();
                return;
            }
            let in_strip = in_bounds;
            let mut over_card = false;
            if self.card_visible && self.card_alpha > 0.05 {
                if let Some(b) = &self.card_buf {
                    let cr = RECT { left: self.card_pos.x, top: self.card_pos.y, right: self.card_pos.x + b.w, bottom: self.card_pos.y + b.h };
                    over_card = PtInRect(&cr, p).as_bool() && WindowFromPoint(p) == self.card;
                }
            }
            // button hover highlight
            let hov = if over_card { self.card_hit(p.x - self.card_pos.x, p.y - self.card_pos.y).map(|h| h.0) } else { None };
            if hov != self.card_hover {
                self.hover_fade=Some((self.card_hover,Instant::now()));
                self.card_hover = hov;
                self.card_dirty = true;
            }

            let now = Instant::now();
            self.update_hover_intent(in_strip || over_card, now);
            // a pinned card closes on a click anywhere else
            if self.card_pinned && !self.dragging_card() && !in_strip && !over_card && (GetAsyncKeyState(0x01) as u16) & 0x8000 != 0 {
                self.card_pinned = false;
            }
            let want = self.hover_want || self.card_pinned || self.dragging_card();
            self.set_card_want(want);
            self.volume.follow(if (want || self.card_visible || in_strip) && self.snap.has_session { &self.snap.source } else { "" });
            let value = self.volume.value();
            if value != self.card_volume {
                self.card_volume = value;
                self.card_dirty = true;
            }

            let lit = in_strip || over_card || self.card_want;
            if lit != self.hovered {
                self.hovered = lit;
                self.redraw_strip();
            }
        }
        self.update_anim_timer();
    }

    fn expire_copy_feedback(&mut self) {
        if self.copy_feedback.as_ref().is_some_and(|entry| entry.1.elapsed() >= Duration::from_millis(1800)) {
            self.copy_feedback = None;
            self.card_dirty = true;
        }
    }

    fn anim_tick(&mut self) {
        let now = Instant::now();
        let art_moving=self.artwork.moving();
        if art_moving && self.card_alpha>0. {self.card_dirty=true;}
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let speed = if self.snap.playing { 1.0 } else { 0.22 };
        // Background and cover share a continuous clock. Transport changes
        // never reset phases or reverse an in-progress orbit.
        self.ambient_time += dt;
        self.marq_phase += dt * speed;

        let target = if self.card_want { 1.0 } else { 0.0 };
        let fading = (self.card_alpha - target).abs() > 0.001;
        if fading {
            self.card_alpha += (target - self.card_alpha) * (1.0 - (-dt / 0.055).exp());
            if (self.card_alpha - target).abs() < 0.002 { self.card_alpha = target; }
        }
        if self.card_alpha > 0.0 {
            self.animate_card_thumb(dt);
            if let Some((hit,at,released))=self.pulse {
                self.card_dirty=true;
                if at.elapsed()>=card::card_pulse_duration(hit,released.is_some()) {self.pulse=None;}
            }
            if self.card_effects_moving() {
                self.card_dirty=true;
            }
            let redo=self.card_dirty || self.card_buf.is_none() || self.card_progress_changed();
            if redo {
                self.render_card();
                self.position_card();
            }
            if fading || redo || !self.card_visible {
                self.present_card();
            }
        } else if self.card_visible {
            unsafe {
                let _ = ShowWindow(self.card, SW_HIDE);
            }
            self.last_popup_use=Some(Instant::now());
            self.card_visible = false;
            self.cancel_card_input();
        }

        if (art_moving && self.set.cover) || self.marq_active || self.eq_active || self.transition.is_some() || self.reveal.is_some() || self.departure.is_some() || self.width_tween.is_some() || self.has_animation_layer() || self.text_motion.is_some() || self.fx_pending() {
            self.redraw_strip();
        }
        if self.artwork.finish(now){self.strip_cover_fade.clear();self.card_cache.finish_cover_fade();}
        self.update_anim_timer();
    }

    fn live_word(&self) -> bool {
        self.snap.playing && self.set.show_text && self.set.expression != 0
            && self.lyric_cue.is_some_and(|cue| cue.word.is_some() || (!self.isolate_word && !cue.timed_words))
    }

    fn frame_hz(&self) -> u32 {
        let hz = self.taskbar.as_ref().map_or(60, |b| b.refresh_hz);
        // Explicit settings request raster cadence, not monitor presentation cadence.
        if self.set.frame_limit == 0 { hz } else { self.set.frame_limit }
    }

    fn lyrics_frame_pending(&self) -> bool {
        self.snap.playing && self.set.show_text &&
            (self.live_word() || !self.hint_text.is_empty() || self.lyric_cue.is_some_and(|cue| {
                (!self.isolate_word && self.set.line_motion == 4) || ((self.isolate_word || cue.timed_words) && cue.word.is_some()) ||
                    cue.start > self.lyric_position() ||
                    (self.isolate_word && cue.next.is_some_and(|next| {
                        // Arm before the next display boundary, even in a short
                        // silent interval. Keep overdue cues pending until repainted.
                        next <= self.lyric_position().saturating_add(media::advance(Duration::from_millis(150),self.snap.rate))
                    }))
            }))
    }

    /// Text effects still running, or the text row is about to be (re)built.
    fn fx_pending(&self) -> bool {
        self.set.show_text && (self.text_cover.is_none() || self.fx_active || self.lyrics_frame_pending())
    }

    fn update_anim_timer(&mut self) {
        let target = if self.card_want { 1.0 } else { 0.0 };
        let card_anim = (self.card_alpha - target).abs() > 0.001
            || (self.card_want && (self.card_dirty || self.pulse.is_some() || self.card_effects_moving() || self.moving_card_thumb() || self.card_progress_changed() || self.card_progress_needs_fast_clock() || !self.card_visible)) || (!self.card_want && self.card_visible);
        let need = self.artwork.moving() && (self.set.cover || self.card_want || self.card_visible) || self.marq_active || self.eq_active || self.transition.is_some() || self.reveal.is_some()
            || card_anim || self.departure.is_some() || self.width_tween.is_some() || self.has_animation_layer() || self.text_motion.is_some() || self.fx_pending();
        if need && !self.anim_on { self.last_frame = Instant::now(); self.next_frame = self.last_frame; }
        self.anim_on = need && self.visible_wanted() &&
            (self.game_visible || self.taskbar.as_ref().is_some_and(|b| b.visible && b.horizontal()));
    }

    fn send(&self, c: Cmd) {
        match &c {
            Cmd::Next => NAVIGATION.with(|v| v.borrow_mut().hint(1)),
            Cmd::Prev => NAVIGATION.with(|v| v.borrow_mut().hint(-1)),
            _ => {},
        }
        if let Some(tx) = &self.tx {
            let _ = tx.send(c);
        }
    }

}

/// Captured once per comparison paint. Playback/metadata are read-only; sample
/// lyrics intentionally retain a synthetic clock and never perform a lookup.
#[derive(Clone, Copy)]
struct PreviewMoment {
    now: Instant,
    elapsed: f32,
    playback: (i64,i64,bool),
    transition_period: f32,
}
impl PreviewMoment {
    fn new(now:Instant, elapsed:f32, live:Option<(i64,i64,bool)>, longest_duration:u32)->Self {
        let elapsed=elapsed.max(0.);
        let playback=live.unwrap_or_else(||(((38_000i64+(elapsed*1000.) as i64)%244_000),244_000,true));
        Self { now, elapsed, playback, transition_period:2.8_f32.max(longest_duration as f32/1000.+1.5) }
    }
    fn scene(self,kind:u32)->(f32,u64,f32) {
        let (elapsed,period)=match kind{
            PREVIEW_ENTRANCE=>(self.elapsed+4.5,10.),
            6|8=>(self.elapsed,6.),5=>(self.elapsed,12.),0|4=>(self.elapsed,4.),
            _=>(self.elapsed,self.transition_period),
        };
        (elapsed,(elapsed/period) as u64,elapsed%period)
    }
}

/// An isolated copy of the real strip renderer. It never sends media commands or saves settings.
struct SettingsPreview {
    app: App,
    sample: Option<Snapshot>,
    settings: Option<Settings>,
    cycle: u64,
    card_stamp: Option<(i64, i64, bool)>,
    kind: u32,
    from: Option<Buf>,
}

impl SettingsPreview {
    fn new() -> Self {
        let mut app = App::new();
        app.strip_h = 48;
        app.snap = Snapshot { has_session: true, playing: true, title: "Midnight City".into(), artist: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(), source: loc::tr("Музыка").into(), pos_ms: 38_000, dur_ms: 244_000,
            art: Some(brand_art()), ..Snapshot::default() };
        Self { app, sample:None, settings: None, cycle: u64::MAX, card_stamp: None, kind: u32::MAX, from: None }
    }

    // Only borrow already loaded metadata. Preview clocks and lyric examples
    // are independent of playback, so changing a draft cannot control a player.
    fn track(&mut self, live:Option<&Snapshot>) {
        let same=match (self.sample.as_ref(),live) {
            (None,None)=>true,
            (Some(old),Some(new))=>old.title==new.title && old.artist==new.artist && old.source==new.source &&
                old.album==new.album && old.art.as_ref().map(Arc::as_ptr)==new.art.as_ref().map(Arc::as_ptr),
            _=>false,
        };
        if same {return;}
        self.sample=live.cloned();
        self.app.snap.art=Some(live.and_then(|s|s.art.clone()).unwrap_or_else(brand_art));
        self.app.snap.album=live.map(|s|s.album.clone()).unwrap_or_else(||"Hurry Up, We're Dreaming".into());
        self.app.snap.source=live.map(|s|s.source.clone()).unwrap_or_else(||"Spotify.exe".into());
        self.app.strip_art=None;
        self.app.invalidate();
        self.settings=None;
    }

    #[cfg(test)]
    fn render(&mut self, settings: Settings, elapsed: f32, kind: u32) -> Buf {
        self.render_at(settings, kind, PreviewMoment::new(Instant::now(),elapsed,None,settings.duration))
    }

    fn render_at(&mut self, settings: Settings, kind: u32, frame: PreviewMoment) -> Buf {
        let now=frame.now;
        let (elapsed,cycle,phase)=frame.scene(kind);
        self.app.preview_position_ms=Some(if matches!(kind,6|8|PREVIEW_ENTRANCE) {
            (phase*1000.).round() as i64
        } else { frame.playback.0 });
        let changed = self.settings != Some(settings) || self.cycle != cycle || self.kind != kind;
        self.app.set = settings;
        self.app.ambient_time = elapsed;
        // The settings preview is synthetic and must never access the real queue.
        self.app.next_teaser=(kind==8 && settings.queue_mode!=0 && settings.next_label && phase>=1.2)
            .then(||format!("{} · M83 — Midnight City",loc::tr("Далее")));
        if kind==5 {self.app.set.auto_width=false;self.app.set.max_w=160;}
        self.app.snap.playing = true;
        self.app.text_visibility = 1.0;
        self.app.text_target = 1.0;
        self.app.text_motion = None;
        if kind == 7 {
            let (pos,dur,playing)=frame.playback;
            self.app.snap.playing=playing;
            self.app.snap.dur_ms=dur;
            self.app.snap.pos_ms=pos;
            self.app.snap_at=now;
            // Keep the progress moving without rasterizing the entire card on every paint.
            let stamp=(pos/200,dur,playing);
            if changed || self.card_stamp!=Some(stamp) {
                self.card_stamp=Some(stamp);
                self.app.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(&loc::demo()))));
                self.app.snap.title=self.sample.as_ref().map_or("Midnight City",|s|&s.title).into();
                self.app.snap.artist=self.sample.as_ref().map_or("M83",|s|&s.artist).into();
                if self.sample.is_none(){self.app.snap.source="Spotify.exe".into();}
                self.app.set.song_key=timing::key(&self.app.snap);
                self.app.card_volume = Some(68);
                self.app.render_card();
                self.settings=Some(settings);
                self.kind=kind;
                self.cycle=cycle;
            }
            return self.app.card_buf.as_ref().unwrap().clone();
        }
        if matches!(kind, 6 | 8 | PREVIEW_ENTRANCE) {
            if changed {
                let demo = if kind == PREVIEW_ENTRANCE { loc::entrance_demo() } else { loc::demo() };
                let mut sample=lyrics::parse_lrc(&demo);
                self.app.subtitle=None;
                if kind==6 && settings.translation.mode!=0 && !settings.local_only {
                    let lang=[2,1,0,4,3,5,6,7,8,9,10][lyrics::translate::target_for_app(settings.translation.target,settings.lang) as usize];
                    let pair=|id| if id==0 {["夜に灯る光","街の音が響く"]}else{
                        [loc::local(id,"Ночь зажигает огни"),loc::local(id,"Громче звучит город!")]
                    };
                    let original=if lang==1 {2}else{1};
                    // Author real onsets for the demo original. Its translated partner has
                    // line timestamps only, just like live machine-translated text.
                    let timed=if original==2 {
                        "[00:00]<00:00>Ночь <00:01>зажигает <00:02>огни\n[00:03]<00:03>Громче <00:04>звучит <00:05>город!\n[00:06]"
                    }else{
                        "[00:00]<00:00>Night <00:01>lights <00:02>up\n[00:03]<00:03>City <00:04>sounds <00:05>rise!\n[00:06]"
                    };
                    sample=lyrics::parse_lrc(timed);
                    let rows=pair(lang);
                    let translated=lyrics::parse_lrc(&format!("[00:00]{}\n[00:03]{}\n[00:06]",rows[0],rows[1]));
                    if settings.dual{self.app.subtitle=Some(Arc::new(translated));}else{sample=translated;}
                }
                self.app.lookup = Some(lyrics::Lookup::Synced(Arc::new(sample)));
                self.app.invalidate();
                self.app.width_now = 0.0;
                self.app.width_tween = None;
                self.settings = Some(settings);
                self.kind = kind;
                self.cycle = cycle;
            }
            self.app.set.text_mode = 3;
            self.app.set.show_text = true;
            self.app.snap_at = now;
            self.app.snap.pos_ms = (phase * 1000.0) as i64;
            if kind == PREVIEW_ENTRANCE {
                // Both examples face the same timeline regardless of the live song's offsets.
                self.app.set.song_offset = 0;
                self.app.set.lyrics_offset = 0;
            }
            self.app.demo_level = Some([0.89, 2.26, 3.24, 4.35, 5.18].into_iter()
                .map(|t| (1.0 - (phase-t).abs() / 0.33).max(0.0)).fold(0.0, f32::max));
            self.app.update_text();
            return self.app.render_strip();
        }
        if changed {
            self.app.subtitle=None; self.app.lookup = None;
            self.app.demo_level = None;
            self.app.snap.pos_ms = 38_000;
            self.app.snap_at = now;
            self.settings = Some(settings);
            self.cycle = cycle;
            self.kind = kind;
            self.app.invalidate();
            self.app.width_now = 0.0;
            self.app.width_tween = None;
            self.app.snap.title = loc::tr("Ночной город").into();
            self.app.snap.artist = loc::tr("Мой плейлист").into();
            self.app.update_text();
            self.app.ensure_covers();
            for segment in &mut self.app.segs { segment.start = now - Duration::from_secs(3); }
            self.from = Some(self.app.render_strip());
            self.app.snap.title = if kind==5 {"Midnight City · Your music, your rhythm · WaveBar".into()}
                else {self.sample.as_ref().map_or("Midnight City",|s|&s.title).into()};
            self.app.snap.artist = self.sample.as_ref().map_or("M83",|s|&s.artist).into();
            self.app.update_text();
            self.app.invalidate();
            self.app.width_now = 0.0;
            self.app.width_tween = None;
        }
        self.app.text_visibility = 1.0;
        self.app.text_target = 1.0;
        self.app.text_motion = None;
        if kind == 4 && settings.pause_slide {
            let duration = settings.pause_ms as f32 / 1000.0;
            self.app.snap.playing = phase < 0.6 || phase >= 2.0;
            self.app.text_target = if self.app.snap.playing { 1.0 } else { 0.0 };
            self.app.text_visibility = if phase < 0.6 { 1.0 }
                else if phase < 2.0 { 1.0 - motion::ease((phase - 0.6) / duration) }
                else { motion::ease((phase - 2.0) / duration) };
        }
        self.app.marq_phase = phase;
        self.app.ensure_covers();
        // Use the same timing and glyph masks as the taskbar, including per-line delays.
        let text_phase = if kind == 0 { phase } else { phase + 2.0 };
        let start = now - Duration::from_secs_f32(text_phase);
        for segment in &mut self.app.segs { segment.start = start; }
        let frame = self.app.render_strip();
        let duration = settings.duration as f32 / 1000.0;
        match kind {
            1 => motion::reveal_at_with_blur(frame, phase / duration.max(0.05), settings.appear, duration, settings.motion_blur).0,
            2 => {
                let change = motion::Transition { from: self.from.as_ref().unwrap().clone(), start: now,
                    duration, style: settings.change, direction: 1 };
                motion::transition_at_with_blur(frame, &change, phase / duration.max(0.05), settings.motion_blur).0
            }
            3 => {
                let progress = ((phase - 0.6) / (settings.idle_duration as f32 / 1000.0).max(0.05)).clamp(0.0, 1.0);
                match settings.idle_behavior {
                    1 => frame,
                    2 if phase >= 0.6 => Buf::new(frame.w, frame.h, 0),
                    2 => frame,
                    style => motion::idle_exit_with_blur(&frame, progress, style, settings.motion_blur),
                }
            }
            _ => frame,
        }
    }
}

fn fmt_time(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

// ---- windows --------------------------------------------------------------------------------------

fn create_strip(bar: HWND) -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(WS_EX_LAYERED | WS_EX_NOACTIVATE, w!("NowPlayingStrip"), w!(""), WS_CHILD | WS_CLIPSIBLINGS, 0, 0, 1, 1, Some(bar), None, Some(hinst.into()), None).unwrap_or_default()
    }
}

fn create_game_strip() -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_TRANSPARENT,
            w!("NowPlayingGameStrip"), w!(""), WS_POPUP, 0, 0, 1, 1,
            None, None, Some(hinst.into()), None,
        ).unwrap_or_default()
    }
}

unsafe extern "system" fn game_strip_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::diagnostics::dispatch(|| {
        if msg == WM_NCDESTROY {
            SURFACES.with(|s| { s.borrow_mut().remove(&(hwnd.0 as isize)); });
        }
        match msg {
            WM_NCHITTEST => LRESULT(if game_drag::chord(){HTCLIENT as isize}else{HTTRANSPARENT as isize}),
            WM_LBUTTONDOWN|WM_LBUTTONUP|WM_MOUSEMOVE|WM_TIMER|WM_CAPTURECHANGED|WM_CANCELMODE=>game_drag::mouse(hwnd,msg,lp),
            WM_SETCURSOR if game_drag::chord()=>{
                if let Ok(cursor)=LoadCursorW(None,IDC_SIZEALL){SetCursor(Some(cursor));} LRESULT(1)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => { let _ = ValidateRect(Some(hwnd), None); LRESULT(0) },
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    })
}

fn create_card() -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, w!("NowPlayingCard"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(hinst.into()), None).unwrap_or_default()
    }
}

unsafe extern "system" fn strip_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::diagnostics::dispatch(|| strip_proc_inner(hwnd, msg, wp, lp))
}

unsafe fn strip_proc_inner(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCDESTROY {
        SURFACES.with(|s| { s.borrow_mut().remove(&(hwnd.0 as isize)); });
    }
    const SINGLE:usize=71;
    if msg==WM_TIMER && wp.0==SINGLE {
        let _=KillTimer(Some(hwnd),SINGLE);
        with_all(|a| if a.strip==hwnd
            && a.pending_click.take().is_some_and(|(_,source)|source==a.snap.source) && !a.editing {a.strip_click();});
        refresh_clock();
        return LRESULT(0);
    }
    if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP | WM_MOUSEWHEEL | WM_MOUSEMOVE | WM_CAPTURECHANGED) { activate(hwnd); }
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => { let _ = ValidateRect(Some(hwnd), None); LRESULT(0) },
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            with_app(|a| {
                if a.editing || GetAsyncKeyState(0x12) as u16 & 0x8000 != 0 {
                    let (mut p, mut r) = (POINT::default(), RECT::default());
                    let _ = GetCursorPos(&mut p);
                    let _ = GetWindowRect(hwnd, &mut r);
                    a.pending_click=None;
                    let _=KillTimer(Some(hwnd),SINGLE);
                    a.drag = Some((p.x - r.left, r.right - r.left));
                    SetCapture(hwnd);
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with_app(|a| {
                if let (Some((grab, width)), Some(bar)) = (a.drag, a.taskbar.as_ref()) {
                    let mut p = POINT::default();
                    if GetCursorPos(&mut p).is_err() || !ScreenToClient(a.bar, &mut p).as_bool() {
                        return;
                    }
                    let target = bar.dragged(p.x - bar.client.left - grab, width);
                    a.set.layout.anchor = target.anchor as u32;
                    a.set.layout.x = target.offset_x;
                    a.legacy_left=None; // Horizontal dragging preserves any existing vertical adjustment.
                    a.place();
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut open=None;
            with_app(|a| {
                if a.drag.take().is_some() {
                    let _ = ReleaseCapture();
                    if let Some(b) = &a.taskbar { a.set.save(&b.id); }
                } else if !a.editing {
                    let x=lp.0 as i16 as i32;
                    if !a.hit_text(x){a.strip_click();return;}
                    let mut point=POINT::default();
                    let _=GetCursorPos(&mut point);
                    if a.pending_click.is_some(){
                        let _=KillTimer(Some(hwnd),SINGLE);
                        open=a.finish_text_click(point);
                        if open.is_some(){return}
                    }
                    let delay=windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime();
                    if SetTimer(Some(hwnd),SINGLE,delay,None)!=0 {
                        a.pending_click=Some((point,a.snap.source.clone()));
                    } else {a.strip_click();}
                }
            });
            if let Some(source)=open {player_window::open(&source);}
            refresh_clock();
            LRESULT(0)
        }
        WM_CAPTURECHANGED => { with_app(|a| { if a.drag.take().is_some() { if let Some(b) = &a.taskbar { a.set.save(&b.id); } } }); LRESULT(0) },
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xffff) as u16 as i16;
            if delta != 0 { with_app(|a| a.send(if delta > 0 { Cmd::Prev } else { Cmd::Next })); }
            LRESULT(0)
        }
        WM_MBUTTONUP => { with_app(|a| a.send(Cmd::Next)); LRESULT(0) },
        WM_RBUTTONUP => { if let Some(main) = with_app(|a| a.main) { show_menu(main); } LRESULT(0) },
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn handle_card_action(action: CardAction) {
    match action {
        CardAction::RetryWords(song) => {
            if with_app(|a| a.set.song_key == Some(song) && matches!(a.card_sync_state(), Some(1 | 2))) != Some(true) { return; }
            let Some(track)=requested_track() else { return; };
            if LYRICS.with(|v| v.borrow_mut().retry_words(&track)) {
                // A failed refresh must not replace the usable original or translation.
                PREPARED.set(true);
                with_all(|a| { a.sync_searching=true; a.card_dirty=true; a.update_anim_timer(); });
            }
        }
        CardAction::RetryTranslation(song) => {
            let Some(Some(opt))=with_app(|a| (a.set.song_key == Some(song) && matches!(a.card_translation_state(),Some(1|2)))
                .then_some(a.set.translation)) else { return; };
            let Some(lyrics::Lookup::Synced(original))=LAST_LOOKUP.with(|v| v.borrow().clone()) else { return; };
            if TRANSLATOR.with(|v| v.borrow_mut().retry_translation(&original,opt)) {
                update_translation();
                with_all(|a| {a.card_dirty=true; a.update_anim_timer();});
            }
        }
        CardAction::Language(mode)=>{
            let Some(settings)=with_app(|a|a.set) else{return};
            let old=settings.translation.mode;
            if old!=0 {set_dword(SKEY,"LastTranslationMode",old);}
            let next=if mode==0 {0}else if old!=0 {old}else{reg_dword(SKEY,"LastTranslationMode").unwrap_or(1).clamp(1,2)};
            let mut candidate=settings;
            candidate.translation.mode=next;
            let decision=if old==0 && translation_consent::needs_confirmation(candidate) {
                Some(translation_consent::choose(with_app(|a|a.main).unwrap_or_default()))
            } else {None};
            if next==0{lyrics::translate::configure_online(false);}
            with_all(|a| {
                a.set.translation.mode=next;
                if let Some(accept)=decision {translation_consent::apply(&mut a.set,accept);}
                if next!=0 && a.set.translation_pack.is_none() {a.set.translation_pack=Some(0);}
                a.set.dual=mode==2;
                a.card_dirty=true;
            });
            set_dword(SKEY,"TranslationMode",next);
            set_dword(SKEY,"Bilingual",(mode==2) as u32);
            AHEAD.with(|plan| *plan.borrow_mut()=Default::default());
            refresh_lyrics_request();
            update_translation();
            refresh_view();
            settings_window::refresh();
        }
        CardAction::OpenPlayer => {
            if let Some(source) = with_app(|a| a.snap.source.clone()) {
                player_window::open(&source);
            }
        }
        CardAction::Shift { song, step } => {
            let Some(current) = with_app(|app| {
                (app.set.song_key == Some(song)).then_some(app.set.song_offset)
            }).flatten() else { return };
            let value = (current + step).clamp(-10000, 10000);
            if value == current { return; }
            if !timing::save(song, value) {
                with_app(|app| {
                    app.offset_save_failed = Some(Instant::now());
                    app.card_dirty = true;
                    app.update_anim_timer();
                });
                return;
            }
            with_all(|app| {
                if app.set.song_key == Some(song) {
                    app.set.song_offset = value;
                    app.offset_save_failed = None;
                    app.card_dirty = true;
                    app.update_text();
                    app.redraw_strip();
                    app.update_anim_timer();
                }
            });
            settings_window::song_offset_saved(song, value);
        }
        CardAction::Lyrics(LyricsAction::Search) => {
            reload_lyrics();
            settings_window::refresh();
        }
        CardAction::Lyrics(LyricsAction::Import) => {
            if let Some(main) = with_app(|app| {
                app.dismiss_card();
                app.main
            }) {
                settings_window::import_for_card(main);
            }
        }
    }
}

unsafe extern "system" fn card_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::diagnostics::dispatch(|| card_proc_inner(hwnd, msg, wp, lp))
}

unsafe fn card_proc_inner(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCDESTROY { SURFACES.with(|s| { s.borrow_mut().remove(&(hwnd.0 as isize)); }); }
    if matches!(msg, WM_MOUSEWHEEL | WM_LBUTTONUP | WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_CAPTURECHANGED | WM_CANCELMODE) { activate(hwnd); }
    let coords = || ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => { let _ = ValidateRect(Some(hwnd), None); LRESULT(0) },
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEWHEEL => {
            let delta=(wp.0>>16) as i16;
            with_app(|a| {
                if !a.dragging_card() && a.volume.turn(delta) {
                    a.card_volume=a.volume.value();
                    a.card_dirty=true;
                    a.update_anim_timer();
                }
            });
            refresh_clock();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x,y)=coords();
            if with_app(|a| a.start_card_input(x,y)).unwrap_or(false) {
                let _ = SetCapture(hwnd);
                if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture()!=hwnd {
                    with_app(|a| a.cancel_card_input());
                }
                refresh_clock();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, _) = coords();
            if with_app(|a| {
                if !a.dragging_card() { return false; }
                if wp.0 & 1 == 0 { a.stop_card_input(); }
                else { a.drag_card_to(x,false); }
                true
            }).unwrap_or(false) { refresh_clock(); }
            LRESULT(0)
        }
        WM_CANCELMODE | WM_CAPTURECHANGED => {
            with_app(|a| {
                if msg==WM_CANCELMODE { a.stop_card_input(); }
                else if a.dragging_card() { a.cancel_card_input(); }
                if a.card_pressed.take().is_some(){a.pulse=None; a.card_dirty=true;}
            });
            refresh_clock();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = coords();
            let (dragged, action)=with_app(|a| {
                let pressed=a.release_button();
                if a.dragging_card() {
                    a.drag_card_to(x,true);
                    (true,None)
                } else if pressed.is_some() && pressed==a.card_hit(x,y).map(|p| p.0) {
                    (false,a.card_click(x,y))
                } else { (false,None) }
            }).unwrap_or((false,None));
            if dragged || windows::Win32::UI::Input::KeyboardAndMouse::GetCapture()==hwnd { let _ = ReleaseCapture(); }
            if let Some(action)=action { handle_card_action(action); }
            refresh_clock();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::diagnostics::dispatch(|| main_proc_inner(hwnd, msg, wp, lp))
}

unsafe fn main_proc_inner(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    invalidate_system_theme(msg);
    match msg {
        placement::WM_GAME_FOREGROUND => {
            if placement::take_game_focus_message(hwnd) {
                with_all(|a| {if a.game_visible || a.set.game_overlay {
                    let target=a.game_surface();
                    if target!=a.game_target || target.is_some()!=a.game_visible {a.place();}
                }});
                refresh_clock();
            }
            LRESULT(0)
        }
        WM_COPYDATA => web_music::receive(wp,lp),
        WM_SETTINGS => { settings_window::show(hwnd); LRESULT(0) },
        WM_FRAME => {
            settings_window::motion_frame();
            let now = Instant::now();
            with_all(|a| { if a.anim_on && now + Duration::from_micros(500) >= a.next_frame {
                let hz = a.frame_hz().clamp(30,500);
                let period = Duration::from_secs_f64(1.0 / hz as f64);
                a.anim_tick();
                a.next_frame += period;
                if a.next_frame + period < now { a.next_frame = now; }
            } });
            obs::tick(true);
            refresh_clock();
            // Avoid queuing another WM_FRAME ahead of input while rendering a slow frame.
            CLOCK.with(|clock| { if let Some(clock) = clock.borrow().as_ref() { clock.acknowledge(); } });
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                TIMER_PLACE => {
                    let now=Instant::now();
                    let settings_open=settings_window::is_open();
                    with_all(|a| a.trim_closed_card(now,settings_open));
                    refresh_displays(hwnd);
                    refresh_lyrics_request();
                    if holidays::refresh() {with_all(|a| if a.set.holiday==0 {a.invalidate();a.place();a.update_anim_timer();});}
                },
                TIMER_HOVER => { poll_media_keys(); with_all(|a| a.hover_tick()); },
                TIMER_DATA => tick_lyrics(hwnd),
                obs::TIMER => obs::tick(false),
                TIMER_RESUME_TRACK => {let _=KillTimer(Some(hwnd),TIMER_RESUME_TRACK);let _=PostMessageW(Some(hwnd),WM_TRACK,WPARAM(0),LPARAM(0));},
                _ => {},
            }
            refresh_clock();
            LRESULT(0)
        }
        WM_TRACK => {
            if APPS.with(|a|a.try_borrow_mut().is_err()) {
                // Leave the queued sample intact. Re-posting immediately would starve input.
                SetTimer(Some(hwnd),TIMER_RESUME_TRACK,30,None);
                return LRESULT(0)
            }
            // The window message is only a wake-up. Never read a pointer from its payload.
            let Some(snap) = MEDIA_UPDATE.lock().ok().and_then(|mut slot| slot.take()) else { return LRESULT(0); };
            {
                let changed = LAST_SNAPSHOT.with(|v| {
                    let old = v.borrow(); old.title != snap.title || old.artist != snap.artist || old.source != snap.source
                });
                let direction = if changed && snap.has_session {
                    NAVIGATION.with(|v| v.borrow_mut().visit(format!("{}|{}|{}", snap.source, snap.artist, snap.title)))
                } else { 1 };
                with_all(|a| { a.direction = direction; });
                LAST_SNAPSHOT.with(|v| *v.borrow_mut() = snap.clone());
                obs::note_snapshot(&snap);
                let settings=APPS.with(|apps|apps.borrow().iter().find(|a|a.set.layout.enabled).map(|a|a.set));
                let plan=AHEAD.with(|p|if let Some(s)=settings {
                    p.borrow_mut().tick(&snap,&s)
                }else{*p.borrow_mut()=Default::default();Default::default()});
                if plan.recheck {
                    lyrics::log("queue: checking the new track with the live lookup");
                    LYRICS.with(|v| v.borrow_mut().invalidate());
                }
                let prepared_view = plan.prepared.map(|prepared| {
                    // Start verification without clearing the previous frame on screen.
                    begin_lyrics_request();
                    lyrics::log(if prepared.has_words() {
                        "queue: applied prefetched Word Sync to the confirmed track"
                    } else {
                        "queue: applied prefetched line timings to the confirmed track"
                    });
                    let result=lyrics::Lookup::Synced(prepared);
                    PREPARED.set(true);
                    LAST_LOOKUP.with(|v|*v.borrow_mut()=Some(result.clone()));
                    TRANSLATOR.with(|slot| {
                        if let Some(warm) = plan.translation { *slot.borrow_mut() = warm; }
                        settings.and_then(|s| slot.borrow_mut().poll(Some(&result), s.translation))
                    }).unwrap_or(result)
                });
                let mut teaser_displayed = false;
                with_all(|app| {
                    let new_label = plan.label.is_some() && app.next_teaser != plan.label;
                    app.next_teaser = plan.label.clone();
                    app.on_snapshot_with_lyrics(snap.clone(), prepared_view.as_ref());
                    if new_label && IsWindowVisible(app.strip).as_bool() {
                        teaser_displayed |= app.text.starts_with(loc::tr("Далее")) || app.hint_text.starts_with(loc::tr("Далее"));
                    }
                });
                if teaser_displayed {
                    lyrics::log("queue: next track label displayed on the widget");
                }
                if prepared_view.is_none() { refresh_lyrics_request(); }
                tick_lyrics(hwnd);
                refresh_clock();
            }
            LRESULT(0)
        }
        WM_TRAY => {
            if lp.0 as u32 == WM_LBUTTONUP { settings_window::show(hwnd); }
            else if lp.0 as u32 == WM_RBUTTONUP { show_menu(hwnd); }
            LRESULT(0)
        }
        WM_POWERBROADCAST if wp.0 == PBT_APMRESUMEAUTOMATIC as usize => {
            CONTROL.with(|control| {
                if let Some(tx) = control.borrow().as_ref() {
                    let _ = tx.send(Cmd::PowerResumed);
                }
            });
            LRESULT(1)
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => { refresh_displays(hwnd); LRESULT(0) },
        WM_DESTROY => {
            placement::configure_game_focus(hwnd,false);
            lyrics::translate::stop_provision();
            obs::configure(hwnd,false);
            tray_icon(hwnd, false);
            CONTROL.with(|v| { v.borrow_mut().take(); });
            CLOCK.with(|v| { v.borrow_mut().take(); });
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            tray_icon(hwnd, true);
            with_all(|a| { a.geometry = None; });
            refresh_displays(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// ---- menu -----------------------------------------------------------------------------------------

unsafe fn item(menu: HMENU, id: u32, label: &str, checked: bool) {
    let l: Vec<u16> = label.encode_utf16().chain(Some(0)).collect();
    let _ = AppendMenuW(menu, if checked { MF_STRING | MF_CHECKED } else { MF_STRING }, id as usize, PCWSTR(l.as_ptr()));
}

unsafe fn show_menu(main: HWND) {
    let theme = with_app(|a| {
        a.menu_open = true;
        a.hover_want = false;
        a.card_pinned = false;
        a.set_card_want(false);
        a.set.ui_theme
    }).unwrap_or(2);
    set_menu_theme(!appearance::palette(theme).light);
    let menu = CreatePopupMenu().unwrap_or_default();
    if menu.0.is_null() {
        with_app(|a| a.menu_open = false);
        return;
    }
    item(menu, 4, t("Settings…", "Настройки…"), false);
    if with_app(|a|!a.set.local_only && a.set.text_mode==3 && a.snap.has_session && a.set.show_text).unwrap_or(false) {
        item(menu, 5, t("Word Sync versions…", "Версии Word Sync…"), false);
    }
    item(menu, 9, t("Exit", "Выход"), false);
    let mut point = POINT::default();
    let invocation = GetCursorPos(&mut point).ok().map(|_|point);
    let _ = SetForegroundWindow(main);
    let id = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_BOTTOMALIGN,
        point.x, point.y, Some(0), main, None).0;
    let _ = PostMessageW(Some(main), WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);
    with_app(|a| a.menu_open = false);
    match id {
        4 => settings_window::show(main),
        5 => settings_window::show_versions(main),
        9 => {
            let widget=with_app(|a|if a.game_visible{a.game_strip}else{a.strip});
            if !settings_window::popup::exit(main,theme,invocation,widget){return;}
            if let Some(hwnd) = settings_window::window() { if !settings_window::confirm_close(hwnd) {return;} }
            else if settings_window::popup::anchor::owned_settings(main).is_some(){
                // A reentrant Panel borrow must not bypass unsaved-draft confirmation.
                return;
            }
            with_all(|a| { let _ = DestroyWindow(a.strip); let _ = DestroyWindow(a.game_strip); let _ = DestroyWindow(a.card); });
            let _ = DestroyWindow(main);
        }
        _ => {},
    }
}

static ACTION_RESULT:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(0);
mod diagnostics;
mod storage;
mod web_music;
mod updater_release;
mod updater_handoff;
#[path="../maintenance/Registration.rs"]
mod registration;

fn main() {
    if web_music::host(){return;}
    diagnostics::install();
    unsafe {
        let _mutex = CreateMutexW(None, false, w!("Local\\NowPlayingTaskbar.Single"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(existing) = FindWindowW(w!("NowPlayingMain"), None) {
                let _ = PostMessageW(Some(existing), WM_SETTINGS, WPARAM(0), LPARAM(0));
            }
            return;
        }
        storage::initialize();
        #[cfg(not(test))]
        if std::env::args_os().count()==1 {
            if let Ok(exe)=std::env::current_exe(){registration::register(&exe);}
        }
        if !std::env::args().any(|a| a == "--preview-build") { web_music::repair_configured_async(); }
        text_fonts::initialize();
        // One-time upgrade reset; later manual lyric timing adjustments remain available.
        if reg_dword(SKEY,"LyricsOffsetZeroV1")!=Some(1) {
            set_dword(SKEY,"LyricsOffsetMs",0);
            set_dword(SKEY,"LyricsOffsetZeroV1",1);
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let classes: [(PCWSTR, unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT); 4] =
            [(w!("NowPlayingMain"), main_proc), (w!("NowPlayingStrip"), strip_proc),
             (w!("NowPlayingCard"), card_proc), (w!("NowPlayingGameStrip"), game_strip_proc)];
        for (name, proc_) in classes {
            let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc_), hInstance: hinst.into(), hCursor: arrow, hIcon:app_icon(32), hIconSm:app_icon(16), lpszClassName: name, ..Default::default() };
            RegisterClassExW(&wc);
        }
        let Ok(main) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("NowPlayingMain"), &HSTRING::from(DISPLAY_RELEASE_NAME), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst.into()), None) else {
            return;
        };
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);

        let (tx, rx) = channel::<Cmd>();
        let tx = Arc::new(tx);
        CONTROL.with(|v| *v.borrow_mut() = Some(tx.clone()));
        holidays::refresh();
        let defaults=Settings::load("default",true);
        media::PRIORITY.store(defaults.service,Ordering::Relaxed);
        LANG.store(defaults.lang, Ordering::Relaxed);
        lyrics::set_local_only(defaults.local_only);
        lyrics::translate::configure_online(translation_consent::allowed(defaults));
        let (prepare,preset,target)=preparation_policy(defaults);
        lyrics::translate::configure_provision(prepare,preset,target);
        lyrics::TOLERANCE.store(defaults.tolerance,Ordering::Relaxed);
        CLOCK.with(|v| *v.borrow_mut() = Some(frame_clock::FrameClock::new(main, WM_FRAME)));
        tray_icon(main, true);
        refresh_displays(main);
        if with_app(|a| a.set.obs)==Some(true) {obs::configure(main,true);}
        settings_window::check_updates_on_launch();
        if std::env::args().any(|a| a == "--settings") { settings_window::show(main); }

        let hwnd_raw = main.0 as isize;
        media::spawn(rx, Arc::downgrade(&tx), move |snap| {
            if let Ok(mut slot) = MEDIA_UPDATE.lock() {
                if slot.replace(snap).is_none() &&
                    PostMessageW(Some(HWND(hwnd_raw as *mut c_void)), WM_TRACK, WPARAM(0), LPARAM(0)).is_err() {
                    slot.take();
                }
            }
        });

        SetTimer(Some(main), TIMER_PLACE, 1000, None);
        SetTimer(Some(main), TIMER_HOVER, 80, None);
        SetTimer(Some(main), TIMER_DATA, 100, None);

        // An update relaunch opens the settings window before acknowledging health.
        // Never announce health from a duplicate/native-host/preview startup path.
        const UPDATE_UI_READY: u32=WM_APP+0x159;
        let mut health_pending=std::env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--update-health"));
        if health_pending {
            settings_window::show(main);
            health_pending=PostMessageW(Some(main),UPDATE_UI_READY,WPARAM(0),LPARAM(0)).is_ok();
        } else {
            // Ordinary startup: retire only already-terminal, authenticated update leftovers.
            // The helper deliberately retains foreign files and unfinished recovery data.
            let _=updater_handoff::signal_healthy_from_args();
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message==WM_FRAME {
                // A stream of posted frames must not starve hardware input. Dispatch
                // at most one waiting input event, then render; never drain unboundedly.
                let mut input=MSG::default();
                if PeekMessageW(&mut input,None,0,0,PM_REMOVE|PM_QS_INPUT).as_bool() {
                    if input.message==WM_QUIT {break;}
                    if !settings_window::filter_message(&input) {
                        let _=TranslateMessage(&input);
                        DispatchMessageW(&input);
                    }
                }
            }
            if health_pending && msg.hwnd==main && msg.message==UPDATE_UI_READY {
                health_pending=false;
                if settings_window::window().is_some_and(|h| {
                    let mut r=RECT::default();
                    IsWindowVisible(h).as_bool() && GetClientRect(h,&mut r).is_ok() && r.right>0 && r.bottom>0
                }) {
                    let _=updater_handoff::signal_healthy_from_args();
                }
                continue;
            }
            if settings_window::filter_message(&msg) { continue; }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod app_tests {
    use super::*;
    #[test]
    fn frame_limit_and_repeated_samples_keep_the_latest_position() {
        let mut a = app();
        a.set.frame_limit=60;
        a.set.ambient=5;
        a.set.text_mode=0;
        a.snap.playing=true;
        a.snap.dur_ms=60_000;
        a.update_text();
        let initial=a.text.clone();
        let mut next=a.snap.clone();
        next.pos_ms=9000;
        a.on_snapshot(next.clone());
        assert_eq!(a.frame_hz(),60);
        assert_eq!(a.text,initial);
        assert_eq!(a.snap.pos_ms,9000);
        next.album="Another album".into();
        a.on_snapshot(next);
        assert_eq!(a.text,initial);
    }

    #[test]
    fn pause_preserves_full_rate_and_phase() {
        let mut a = app();
        a.set.frame_limit=240;
        a.set.ambient=7;
        a.snap.playing=false;
        a.ambient_time=13.0;
        assert_eq!(a.frame_hz(),240);
        a.last_frame=Instant::now()-Duration::from_millis(16);
        a.anim_tick();
        assert!(a.ambient_time>13.0);
        a.text_motion=Some((1.0,Instant::now()));
        assert_eq!(a.frame_hz(),240);
        a.text_motion=None;
        a.set.frame_limit=60;
        assert_eq!(a.frame_hz(),60);
        a.set.frame_limit=240;
        a.snap.playing=true;
        assert_eq!(a.frame_hz(),240);
    }

    #[test]
    fn next_track_teaser_changes_even_when_the_current_title_does_not() {
        let mut a=app();
        a.snap.playing=true;
        a.set.text_mode=0;
        a.set.queue_mode=1;
        a.set.next_label=true;
        a.update_text();
        let initial=a.text.clone();
        a.next_teaser=Some("Next · Example".into());
        a.on_snapshot(a.snap.clone());
        assert_eq!(a.text,"Next · Example");
        a.next_teaser=None;
        a.on_snapshot(a.snap.clone());
        assert_eq!(a.text,initial);
    }

    #[test]
    fn text_double_click_always_opens_player_without_toggling() {
        let mut a=app();
        let (tx,rx)=std::sync::mpsc::channel();
        a.tx=Some(Arc::new(tx));
        a.snap.source="Spotify.exe".into();
        let point=POINT{x:100,y:12};
        for enabled in [false,true] {
            a.set.toggle_on_click=enabled;
            a.strip_click();
            assert_eq!(matches!(rx.try_recv(),Ok(Cmd::Toggle)),enabled);
            a.pending_click=Some((point,a.snap.source.clone()));
            assert_eq!(a.finish_text_click(point).as_deref(),Some("Spotify.exe"));
            assert!(a.pending_click.is_none() && rx.try_recv().is_err());
        }
    }

    include!("qa_fullscreen_karaoke.rs");

    fn app() -> App {
        let mut a = App::new();
        a.taskbar = Some(placement::Taskbar { hwnd: HWND::default(), id: "test".into(), primary: true,
            rect: RECT { left:0, top:1032, right:1920, bottom:1080 },
            client: RECT { left:0, top:0, right:1920, bottom:48 },
            monitor: RECT { left:0, top:0, right:1920, bottom:1080 },
            occupied: None, start_left: None, tray_left: Some(1700), dpi:96, refresh_hz:240, visible:true });
        a.strip_h = 48;
        a.snap.has_session = true;
        a.snap.title = "Music".into();
        a.snap.artist = "Artist".into();
        a.snap.source = "Spotify.exe".into();
        a.text = "Music".into();
        a
    }
    #[test]
    fn game_and_desktop_request_the_same_animation_rate() {
        for hz in [60, 120, 144, 240, 360] {
            for game in [false, true] {
                let mut a = app();
                a.taskbar.as_mut().unwrap().refresh_hz = hz;
                a.taskbar.as_mut().unwrap().visible = !game;
                a.game_visible = game;
                a.set.layout.enabled = true;
                a.snap.playing = true;
                a.set.ambient = 5;
                a.set.frame_limit = 0;
                a.update_anim_timer();
                assert!(a.anim_on);
                assert_eq!(a.frame_hz(),hz);
                a.set.frame_limit = 60;
                assert_eq!(a.frame_hz(),60);
            }
        }
    }

    #[test]
    #[ignore = "Measure desktop and game frame scheduling with hidden Win32 surfaces"]
    fn measure_game_and_desktop_fps() {
        for hz in [60,144] {
            for game in [false,true] {
                unsafe {
                    let host = CreateWindowExW(WINDOW_EX_STYLE(0),w!("STATIC"),w!(""),WS_POPUP,
                        -30000,-30000,1920,48,None,None,None,None).unwrap();
                    let surface = CreateWindowExW(WS_EX_LAYERED | WS_EX_NOACTIVATE,w!("STATIC"),w!(""),
                        if game { WS_POPUP } else { WS_CHILD },0,0,1,1,(!game).then_some(host),None,None,None).unwrap();
                    let mut a=app();
                    a.snap.playing=true;
                    a.set.layout.enabled=true;
                    a.set.game_overlay=game;
                    a.game_visible=game;
                    a.taskbar.as_mut().unwrap().refresh_hz=hz;
                    a.taskbar.as_mut().unwrap().visible=!game;
                    a.set.ambient=5;
                    a.set.frame_limit=0;
                    a.set.text_mode=0;
                    a.set.show_text=true;
                    a.update_anim_timer();
                    APPS.with(|v|v.borrow_mut().push(a));
                    CLOCK.with(|v|*v.borrow_mut()=Some(frame_clock::FrameClock::new(host,WM_FRAME)));
                    refresh_clock();
                    let start=Instant::now();
                    let mut count=0;
                    let mut msg=MSG::default();
                    let mut prev=start;
                    while start.elapsed()<Duration::from_secs(2) {
                        if !PeekMessageW(&mut msg,Some(host),WM_FRAME,WM_FRAME,PM_REMOVE).as_bool() {
                            std::thread::sleep(Duration::from_micros(450));
                            continue;
                        }
                        main_proc_inner(host,msg.message,msg.wParam,msg.lParam);
                        with_all(|a| {
                            if a.last_frame <= prev { return; }
                            prev=a.last_frame;
                            let b=a.frame();
                            present(surface,&b.px,b.w,b.h,game.then_some(POINT{x:-30000,y:-30000}),255);
                            count+=1;
                        });
                    }
                    let mut rect=RECT::default();
                    GetWindowRect(surface,&mut rect).unwrap();
                    let fps=count as f64/start.elapsed().as_secs_f64();
                    eprintln!("{} @ {hz}Hz: {fps:.1} frames/s",if game {"game"} else {"desktop"});
                    CLOCK.with(|v|v.borrow_mut().take());
                    APPS.with(|v|v.borrow_mut().clear());
                    DestroyWindow(surface).unwrap();
                    DestroyWindow(host).unwrap();
                    assert!(rect.right-rect.left > 1);
                    assert!(fps>hz as f64*0.85);
                }
            }
        }
    }

    #[test]
    fn regression32_title_bold_does_not_change_lyrics() {
        let mut a=app();
        a.set.text_font=24;
        a.lyric_cue=Some(lyrics::Cue{start:0,end:None,word:None,word_start:0,word_end:None,timed_words:true,chorus:false,next:None});
        let mut render=|weight|{a.set.text_weight=weight;a.ensure_covers();a.segs[0].a.clone()};
        let normal=render(0);
        assert!(normal==render(1),"title weight changed lyric mask");
        assert!(normal!=render(2),"missing all-bold mask");
    }

    #[test]
    fn regression32_yandex_sources() {
        for source in ["Yandex_Music.exe","com.squirrel.yandex-music.Яндекс Музыка","music.yandex.ru","com.squirrel.YandexMusic.YandexMusic","Yandex.Music_123!App","ru.yandex.desktop.music","Яндекс Музыка.exe","YandexMusic.exe"] {
            assert_eq!(dynamics::player_key(source),"yandexmusic","{source}");
        }
        assert_ne!(dynamics::player_key("YandexBrowser.exe"),"yandexmusic");
    }
    #[test]
    fn equalizer_is_quiet_without_audio_in_any_display_mode() {
        let mut a=app();
        a.set.eq=true;
        a.set.ambient=0;
        a.set.holiday=1;
        a.set.cover_fx=0;
        a.set.pause_slide=false;
        for mode in [0,1,2,3] {
            a.set.text_mode=mode;
            for playing in [true,false] {
                a.snap.playing=playing;
                a.update_text();
                let first=a.render_strip();
                a.ambient_time+=3.;
                let next=a.render_strip();
                assert!(!a.eq_active);
                let x=a.px(8.)+a.box_size()+a.px(8.);
                for y in 0..first.h {
                    let row=(y*first.w+x) as usize;
                    let row2=(y*next.w+x) as usize;
                    assert_eq!(&first.px[row..row+14],&next.px[row2..row2+14],"{mode}, {playing}, {y}");
                }
            }
        }
    }

    #[test]
    fn spectrum_follows_player_even_in_title_mode_but_never_on_pause() {
        let mut a=app();
        a.set.text_mode=1;
        a.set.eq=true;
        a.set.expression=0;
        a.snap.playing=true;
        DYNAMICS.with(|d| d.borrow().set_test_bars([225,173,81,204]));
        assert_eq!(a.equalizer_levels(), [225,173,81,204]);
        a.render_strip();
        assert!(a.eq_active);
        a.snap.playing=false;
        a.render_strip();
        assert!(!a.eq_active);
        assert_eq!(a.equalizer_levels(), [0;4]);
        a.snap.playing=true;
        a.snap.has_session=false;
        assert_eq!(a.equalizer_levels(), [0;4]);
        DYNAMICS.with(|d|d.borrow().set_test_bars([0;4]));
    }

    #[test]
    fn lyrics_card_uses_the_rendered_song_and_keeps_controls_inside() {
        let mut a = app();
        a.set.text_mode = 3;
        a.set.show_text = true;
        a.snap.dur_ms = 180_000;
        a.set.song_key = timing::key(&a.snap);
        a.set.lyrics_offset = 100;
        a.lookup = Some(lyrics::Lookup::NotFound);
        assert_eq!(a.lyrics_card_status(), Some(("Текста нет", Some(LyricsAction::Search))));
        for scale in [1.0, 1.25, 1.5, 2.0] {
            a.scale = scale;
            a.render_card();
            let b = a.card_buf.as_ref().unwrap();
            assert!(a.card_hits.iter().all(|&(x,y,w,h,_)| x >= 0 && y >= 0 && x+w <= b.w && y+h <= b.h));
            let (early_x, early_y, _, _, _) = a.card_hits.iter().find(|r| r.4 == Hit::Earlier).copied().unwrap();
            let (late_x, late_y, _, _, _) = a.card_hits.iter().find(|r| r.4 == Hit::Later).copied().unwrap();
            assert!(matches!(a.card_click(early_x, early_y), Some(CardAction::Shift { song, step: 200 })
                if Some(song) == a.set.song_key));
            assert!(matches!(a.card_click(late_x, late_y), Some(CardAction::Shift { song, step: -200 })
                if Some(song) == a.set.song_key));
            assert_eq!(a.set.lyrics_offset, 100);
        }
        let (x, y, _, _, _) = a.card_hits.iter().find(|r| r.4 == Hit::LyricsButton(LyricsAction::Search))
            .copied().unwrap();
        assert!(matches!(a.card_click(x, y), Some(CardAction::Lyrics(LyricsAction::Search))));
        a.set.local_only = true;
        assert!(a.card_click(x, y).is_none());
        assert_eq!(a.lyrics_card_status(), Some(("Текста нет", Some(LyricsAction::Import))));
        a.set.song_key = Some(a.set.song_key.unwrap() ^ 1);
        let (x, y, _, _, _) = a.card_hits.iter().find(|r| r.4 == Hit::Earlier).copied().unwrap();
        assert!(a.card_click(x, y).is_none());
    }

    #[test]
    fn card_volume_control_has_a_separate_hit_area_and_can_be_unavailable() {
        let mut a = app();
        a.set.text_mode = 3;
        a.set.song_key = Some(42);
        a.snap.dur_ms = 200_000;
        for scale in [0.75, 1.0, 1.5, 2.0] {
            a.scale = scale;
            a.card_volume = Some(68);
            a.render_card();
            let b = a.card_buf.as_ref().unwrap();
            let slider = a.card_hits.iter().find(|r| r.4 == Hit::Volume).unwrap();
            assert!(slider.0 >= 0 && slider.1 >= 0 && slider.0 + slider.2 <= b.w && slider.1 + slider.3 <= b.h);
            assert!(a.card_hits.iter().filter(|r| r.4 != Hit::Volume).all(|r|
                r.0 + r.2 <= slider.0 || slider.0 + slider.2 <= r.0 ||
                r.1 + r.3 <= slider.1 || slider.1 + slider.3 <= r.1));
            let height = b.h;
            a.card_volume = None;
            a.render_card();
            assert_eq!(a.card_buf.as_ref().unwrap().h, height);
            assert!(!a.card_hits.iter().any(|r| r.4 == Hit::Volume));
        }
    }

    #[test]
    fn synced_card_keeps_offsets_without_a_source_row() {
        let mut a = app();
        a.set.text_mode = 3;
        a.set.show_text = true;
        a.snap.dur_ms = 180_000;
        a.set.song_key = timing::key(&a.snap);
        a.lookup = Some(lyrics::Lookup::NotFound);
        a.render_card();
        let initial_size = a.card_buf.as_ref().map(|b| (b.w, b.h));
        let offset_y = a.card_hits.iter().find(|r| r.4 == Hit::Earlier).unwrap().1;
        a.subtitle=None; a.lookup = None;
        assert!(a.lyrics_card_status().is_none());
        a.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc("[00:10]Line only"))));
        assert!(a.lyrics_card_status().is_none());
        a.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:10]<00:10>Timing <00:11>works<00:12>"
        ))));
        assert_eq!(a.lyrics_card_status(), Some(("Word Sync", None)));
        a.render_card();
        assert_eq!(a.card_buf.as_ref().map(|b| (b.w, b.h)), initial_size);
        assert!(a.card_hits.iter().all(|r| !matches!(r.4, Hit::LyricsButton(_))));
        assert_eq!(a.card_hits.iter().find(|r| r.4 == Hit::Earlier).unwrap().1, offset_y);
        assert!(a.card_hits.iter().any(|r| r.4 == Hit::Later));
    }

    #[test]
    fn entrance_preview_does_not_keep_stale_text_or_motion_after_toggle() {
        let mut a = app();
        a.set.text_mode = 3;
        a.set.pause_slide = false;
        a.set.line_motion = 4;
        a.set.upcoming = 0;
        a.set.ambient = 0;
        a.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:07]<00:07>Chorus <00:08>starts"
        ))));
        a.snap.pos_ms = 6000;
        a.render_strip();
        assert_eq!(a.text, "Chorus starts");
        assert!(a.lyric_cue.is_some_and(|c| c.start == 7000 && c.word.is_none()));
        a.set.entrance_hint = false;
        a.render_strip();
        assert!(a.text.contains("Music"));
        a.set.entrance_hint = true;
        a.snap.pos_ms = 7000;
        a.render_strip();
        assert!(a.lyric_cue.is_some_and(|c| c.word.is_some()));
    }

    #[test]
    fn line_motion_is_seekable_and_keeps_current_cue() {
        let mut a=app();
        a.set.text_mode=3; a.set.pause_slide=false; a.set.ambient=0;
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:01]Current line\n[00:04]Upcoming line"
        ))));
        let mut frames=Vec::new();
        for mode in 0..4 {
            a.set.line_motion=mode;
            a.snap.pos_ms=3860;
            let frame=a.frame();
            assert_eq!(a.text,"Current line");
            assert_eq!(frame.px,a.frame().px);
            assert!(frames.iter().all(|other| other!=&frame.px));
            frames.push(frame.px);
        }
        a.snap.pos_ms=4000;
        a.frame();
        assert_eq!(a.text,"Upcoming line");
        a.snap.pos_ms=1500;
        a.frame();
        assert!(a.hint_cover.is_none());
        assert!(a.hit_text((a.text_lane.0+a.text_lane.1)/2));
        assert!(!a.hit_text(a.text_lane.1));
    }

    #[test]
    fn motion_gated_on_real_timing_and_teaser_preserves_vocals() {
        let mut a=app();
        a.set.text_mode=3;
        a.set.strict_motion=true;
        a.set.line_motion=4;
        a.set.upcoming=1;
        a.set.pause_slide=false;
        let l=lyrics::parse_lrc("[00:01]Estimated line\n[00:04]<00:04>Actual <00:05>words\n[00:06]");
        assert_eq!(a.effective_motion(&l,2980),3);
        assert_eq!(a.effective_motion(&l,4010),4);
        a.set.sync_mode=2;
        assert_eq!(a.effective_motion(&l,4110),3);
        a.set.sync_mode=0;
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(l)));
        a.snap.pos_ms=4200;
        a.next_teaser=Some("Далее · А — Б".into());
        a.render_strip();
        assert!(a.hint_text.is_empty());
        a.set.queue_mode=1;
        a.render_strip();
        assert_eq!(a.text,"Actual words");
        assert_eq!(a.hint_text,"Далее · А — Б");
        assert_eq!(a.lyric_cue.unwrap().word_start,4000);
        a.snap.pos_ms=6200;
        a.render_strip();
        assert_eq!(a.text,"Далее · А — Б");
        a.next_teaser=None;
        a.render_strip();
        assert!(a.text.contains("Music"));
    }

    #[test]
    fn fast_resume_finishes_the_outgoing_wipe_before_revealing() {
        let mut a=app();
        a.set.pause_slide=true;
        a.set.ambient=5;
        a.snap.playing=true;
        a.text_target=0.;
        a.text_visibility=0.8;
        a.text_motion=Some((1., Instant::now()-Duration::from_millis(90)));
        a.ambient_time=16.;
        a.sync_text_motion();
        assert_eq!(a.text_target,0.);
        a.text_motion=Some((1.,Instant::now()-Duration::from_secs(2)));
        a.sync_text_motion();
        assert_eq!((a.text_visibility,a.text_target),(0.,1.));
        assert_eq!(a.ambient_time,16.);
    }

    #[test]
    fn drag_across_start_keeps_strip_visible_and_right_edge_stable() {
        let mut a = app();
        a.set.mirror = 0;
        a.set.layout.anchor = 1;
        a.set.layout.x = 1750;
        a.set.lane_fraction = 100;
        a.snap.title = "Виджет справа".into();
        a.set.text_mode = 0;
        a.set.pause_slide = false;
        a.update_text();
        for dpi in [96,120,144,192] {
            a.scale = dpi as f32 / 96.;
            let bar = a.taskbar.as_mut().unwrap();
            bar.client.right = 2560;
            bar.client.left = 0;
            bar.start_left = Some(970);
            bar.tray_left = Some(2140);
            bar.dpi = dpi;
            let bar = bar.clone();
            a.legacy_left=Some((a.set.layout.x,a.set.layout.y));
            assert!(a.recover_legacy_left(&bar,256));
            assert!(a.cover_on_right());
            assert!(a.frame().w > 1);
            for left in (0..2560).step_by(7) {
                let target = bar.dragged(left, 256);
                assert!(bar.strip_limit(target) >= 256);
                let x = bar.position(256,48,target).x;
                assert!((x - left.min(1884)).abs() <= 1);
            }
            let target = bar.dragged(2450,256);
            a.set.layout.anchor = target.anchor as u32;
            a.set.layout.x = target.offset_x;
            assert!(a.cover_on_right());
            for width in [86,256,450] {assert_eq!(bar.position(width,48,a.placement()).x+width,2140);}
            a.set.mirror=1;
            assert!(!a.cover_on_right());
            a.set.mirror=0;
            a.set.layout.anchor=1;
            a.set.layout.x=0;
            assert!(!a.cover_on_right());
            a.set.layout.x=1750;
        }
    }


    #[test]
    fn fullscreen_auto_cover_follows_saved_drag_without_changing_desktop_anchor() {
        for dpi in [96,120,144,192] {
            for origin in [0,-3840] {
                for anchor in [0,1,2,3] {
                    let px=|n|placement::logical_px(n,dpi);
                    let mut a=app();
                    a.set.layout.anchor=anchor;
                    a.set.layout.x=-2;
                    a.set.auto_width=true;a.set.lane_fraction=100;
                    a.set.show_text=true;a.set.cover=true;a.set.eq=false;
                    a.set.ring=false;a.set.cover_fx=0;a.set.ambient=0;a.set.holiday=1;
                    a.set.text_mode=1;a.set.pause_slide=false;a.set.plate=false;
                    for f in &mut a.set.fx {f.effect=0;}
                    a.text_visibility=1.;a.text_target=1.;a.text_motion=None;
                    a.snap.playing=false;
                    a.snap.title="A stable test title".into();
                    a.snap.art=Some(Arc::new(media::Art{side:1,px:vec![0xffc91371],avg:(201,19,113),palette:[(201,19,113),(201,19,113)]}));
                    a.scale=dpi as f32/96.;a.strip_h=px(48);
                    let bar=a.taskbar.as_mut().unwrap();
                    bar.dpi=dpi;bar.client.right=px(1920);bar.client.bottom=px(48);
                    bar.rect=RECT{left:origin,top:px(1032),right:origin+px(1920),bottom:px(1080)};
                    bar.monitor=RECT{left:origin,top:0,right:origin+px(1920),bottom:px(1080)};
                    bar.start_left=Some(px(900));bar.tray_left=Some(px(1700));
                    let bar=bar.clone();
                    a.update_text();
                    for mirror in [0,1,2] {
                        a.set.mirror=mirror;
                        for game_pos in [Some(0xdfff|(0x7000<<16)),Some(0x1000|(0x2000<<16)),None] {
                            a.set.layout.game_pos=game_pos;
                            let desktop_right=mirror==2 || mirror==0 && matches!(anchor,0|3);
                            let expected=mirror==2 || mirror==0 && game_pos.map_or(matches!(anchor,0|3),|p|p&65535>32767);
                            // The first fullscreen frame must be correct even before game_visible is set.
                            // The stored desktop anchor must remain independent.
                            a.game_visible=false;
                            let (frame,_)=a.fitted_strip(&bar,true).unwrap();
                            let cover_x=if expected {frame.w-px(8)-a.box_size()/2}else{px(8)+a.box_size()/2};
                            assert_eq!(a.text_lane.0==px(8),expected,
                                "fullscreen auto cover side wrong dpi={dpi} origin={origin} anchor={anchor} mirror={mirror} game_pos={game_pos:?}");
                            assert_eq!(frame.px[(frame.h/2*frame.w+cover_x) as usize],0xffc91371,"cover raster is not on expected side");

                            let export=dpi==96 && origin==0 && anchor==1 && mirror==0 && game_pos==Some(0xdfff|(0x7000<<16));
                            if export {
                                if let Some(dir)=std::env::var_os("WAVEBAR_QA_FULLSCREEN_COVER_DIR") {
                                    save(std::path::PathBuf::from(dir).join("fullscreen-fixed.bmp"),&frame);
                                }
                            }
                            // Re-entry and return to ordinary placement must not reuse stale mode.
                            a.game_visible=true;
                            let (frame,_)=a.fitted_strip(&bar,true).unwrap();
                            assert_eq!(a.text_lane.0==px(8),expected);
                            let cover_x=if expected {frame.w-px(8)-a.box_size()/2}else{px(8)+a.box_size()/2};
                            assert_eq!(frame.px[(frame.h/2*frame.w+cover_x) as usize],0xffc91371);
                            let (frame,_)=a.fitted_strip(&bar,false).unwrap();
                            assert_eq!(a.text_lane.0==px(8),desktop_right);
                            let cover_x=if desktop_right {frame.w-px(8)-a.box_size()/2}else{px(8)+a.box_size()/2};
                            assert_eq!(frame.px[(frame.h/2*frame.w+cover_x) as usize],0xffc91371);
                            if export {
                                if let Some(dir)=std::env::var_os("WAVEBAR_QA_FULLSCREEN_COVER_DIR") {
                                    save(std::path::PathBuf::from(dir).join("ordinary-anchor-reference.bmp"),&frame);
                                }
                            }
                            assert_eq!(a.set.layout.anchor,anchor);
                            assert_eq!(a.set.layout.x,-2);
                            assert_eq!(a.set.layout.game_pos,game_pos);
                        }
                    }
                }
            }
        }
    }


    #[test]
    fn fullscreen_auto_cover_drag_crossing_requests_immediate_repaint() {
        for dpi in [96,120,144,192] {
            for origin in [0,-3840] {
                let px=|n|placement::logical_px(n,dpi);
                let mut a=app();
                a.scale=dpi as f32/96.;a.strip_h=px(48);
                a.game_visible=true;a.snap.playing=false;
                a.anim_on=false;
                let bar=a.taskbar.as_mut().unwrap();
                bar.dpi=dpi;bar.monitor=RECT{left:origin,top:-600,right:origin+px(1920),bottom:-600+px(1080)};
                let bounds=bar.monitor;
                for anchor in [0,1,2,3] {
                    a.set.layout.anchor=anchor;
                    a.set.layout.x=-2;
                    for mirror in [0,1,2] {
                        a.set.mirror=mirror;a.set.layout.game_pos=None;
                        let mut previous_x:Option<i32>=None;
                        for (width,local_x) in [(400,-300),(400,759),(400,760),(400,761),(400,1300),(900,600),(300,2300),(2400,600),(400,0)] {
                            let w=px(width);let h=px(48);
                            let x=px(local_x).clamp(0,(bounds.right-bounds.left-w).max(0));
                            let expected=mirror==2 || mirror==0 && (2*x+w.min(bounds.right-bounds.left)>bounds.right-bounds.left);
                            let span=bounds.right-bounds.left;
                            let old_right=mirror==2 || mirror==0 && previous_x.map_or(matches!(anchor,0|3),|old|
                                2*old.clamp(0,(span-w).max(0))+w.min(span)>span);
                            a.transition=Some(motion::Transition{from:Buf::new(20,8,0xff123456),start:Instant::now(),
                                duration:10.,style:1,direction:1});
                            let (at,repaint)=a.set_game_drag_position(w,h,POINT{x:origin+px(local_x),y:-600+px(100)}).unwrap();
                            assert_eq!((at.x,at.y),(origin+x,-600+px(100)));
                            assert_eq!(repaint,old_right!=expected,"dpi={dpi} origin={origin} width={width} x={local_x} mirror={mirror}");
                            assert_eq!(a.transition.is_none(),repaint,"stale-side transition must be discarded only on crossing");
                            assert_eq!(a.cover_on_right_for_strip(true,w,h),expected);
                            assert_eq!(a.cover_on_right_for_strip(false,w,h),mirror==2 || mirror==0 && matches!(anchor,0|3));
                            assert_eq!(a.set.layout.anchor,anchor);assert_eq!(a.set.layout.x,-2);
                            previous_x=Some(at.x-origin);
                        }
                    }
                }
                // A left-coordinate below the monitor midpoint still anchors to the right
                // when the widget centre crosses the midpoint; changing width uses that
                // same decoded position on every frame, not the grab-time width.
                a.set.mirror=0;a.set.layout.anchor=1;
                a.set_game_drag_position(px(200),px(48),POINT{x:origin+px(800),y:-600}).unwrap();
                assert!(!a.cover_on_right_for_strip(true,px(200),px(48)));
                assert!(a.cover_on_right_for_strip(true,px(400),px(48)));
                assert!(!a.cover_on_right_for_strip(false,px(400),px(48)));
                a.set.layout.game_pos=None;
                assert!(!a.cover_on_right_for_strip(true,px(400),px(48)));
            }
        }
        // Real rendering must never blend the outgoing opposite-side track
        // over a new fullscreen frame. Capture metadata models the old raster.
        let mut a=app();
        a.set.layout.anchor=1;a.set.mirror=0;a.set.layout.game_pos=Some(0xdfff|(0x7000<<16));
        a.set.auto_width=true;a.set.lane_fraction=100;a.set.cover=true;a.set.show_text=true;
        a.set.text_mode=1;a.set.pause_slide=false;a.set.eq=false;
        a.snap.playing=false;a.update_text();
        let bar=a.taskbar.as_ref().unwrap().clone();
        for (old_game,old_right,new_game) in [(false,false,true),(true,false,true),(true,true,false)] {
            a.game_visible=old_game;
            a.transition_origin=(old_game,old_right);
            a.transition=Some(motion::Transition{from:Buf::new(20,8,0xff123456),start:Instant::now(),
                duration:10.,style:1,direction:1});
            assert!(a.fitted_strip(&bar,new_game).is_some());
            assert!(a.transition.is_none(),"mismatched outgoing cover side survived");
        }

        a.set.ring=false;a.set.cover_fx=0;a.set.ambient=0;a.set.holiday=1;a.set.plate=false;
        a.snap.art=Some(Arc::new(media::Art{side:1,px:vec![0xffc91371],avg:(201,19,113),palette:[(201,19,113),(201,19,113)]}));
        a.game_visible=true;
        let mut next=a.snap.clone();next.title="Another test track".into();
        a.on_snapshot_with_lyrics(next,None);
        assert_eq!(a.transition_origin,(true,true));
        let frame=&a.transition.as_ref().unwrap().from;
        let cover_x=frame.w-a.px(8.)-a.box_size()/2;
        assert_eq!(frame.px[(frame.h/2*frame.w+cover_x) as usize],0xffc91371,"outgoing track captured the wrong fullscreen side");
        // Ordinary preview/OBS-style renderers ignore the independent game position.
        a.game_visible=false;a.transition=None;a.width_now=0.;a.width_tween=None;
        // Freeze unrelated live title animation for an exact paired-raster comparison.
        for f in &mut a.set.fx {f.effect=0;}
        a.set.fx_loop=false;a.text_visibility=1.;a.text_target=1.;a.text_motion=None;
        a.set.layout.game_pos=None;
        let normal=a.render_strip();
        a.set.layout.game_pos=Some(0xdfff|(0x7000<<16));
        let ordinary=a.render_strip();
        assert_eq!((ordinary.w,ordinary.h),(normal.w,normal.h));
        assert!(ordinary.px==normal.px,"ordinary raster changed with only fullscreen position");
    }

    #[test]
    fn manual_width_caps_the_actual_animated_window_including_cover_and_spacing() {
        for dpi in [96,120,144,192] {
            let px=|n|placement::logical_px(n,dpi);
            let mut a=app();
            a.scale=dpi as f32/96.;a.strip_h=px(48);
            a.set.auto_width=false;a.set.max_w=1000;a.set.lane_fraction=100;
            a.set.layout.anchor=1;a.set.layout.x=0;a.set.layout.y=0;
            a.set.cover=true;a.set.eq=true;a.set.show_text=true;a.set.text_mode=0;a.set.pause_slide=false;
            a.snap.playing=true;a.snap.title="A deliberately long track name ".repeat(20);a.update_text();
            let mut bar=a.taskbar.as_ref().unwrap().clone();
            bar.dpi=dpi;bar.client=RECT{left:0,top:0,right:px(2400),bottom:px(48)};
            bar.rect=RECT{left:-px(2400),top:-px(48),right:0,bottom:0};
            bar.monitor=RECT{left:-px(2400),top:-px(1080),right:0,bottom:0};
            bar.tray_left=Some(px(2250));
            bar.occupied=Some(vec![(px(1500),px(1700))].into());
            let (wide,point)=a.fitted_strip(&bar,false).unwrap();
            let overhead=2*a.px(8.)+a.box_size()+a.px(8.)+a.px(14.)+a.px(8.)/2;
            assert_eq!(wide.w-overhead,px(1000));assert_eq!(point.x,px(2));
            // The outgoing raster predates pinned buttons appearing in the lane.
            a.departure=Some((wide,Instant::now()));
            bar.occupied=Some(vec![(px(570),px(1200))].into());
            for fraction in [100,75,50] {
                a.set.lane_fraction=fraction;
                let (frame,at)=a.fitted_strip(&bar,false).unwrap();
                assert!(at.x>=0 && at.x+frame.w<=px(570)-px(3));
                assert!(frame.w<=a.limited_lane(px(570)-px(3)-px(2)));
                assert_eq!(frame.px.len(),(frame.w*frame.h) as usize);
                assert_eq!(a.set.max_w,1000);
            }
            a.departure=None;a.set.lane_fraction=100;
            bar.occupied=None;assert!(a.fitted_strip(&bar,false).is_none());
            bar.occupied=Some(vec![(px(35),px(2250))].into());
            assert!(a.fitted_strip(&bar,false).is_none(),"no space for a whole cover");
            bar.occupied=Some(vec![(0,px(2250))].into());assert!(a.fitted_strip(&bar,false).is_none());
            bar.occupied=Some(vec![(px(1500),px(1750))].into());a.width_now=0.;
            assert_eq!(a.fitted_strip(&bar,false).unwrap().0.w-overhead,px(1000));
        }
    }

    #[test]
    fn long_titles_stop_before_start_even_when_the_lane_shrinks() {
        assert_eq!(Settings::default().frame_limit, 0);
        assert_eq!(Settings::default().lane_fraction, 100);
        let mut a=app();
        a.set.lane_fraction=50;
        a.set.layout.anchor=1;
        a.set.layout.x=27;
        a.set.text_mode=0;
        a.set.eq=true;
        a.set.auto_width=true;
        a.set.pause_slide=false;
        a.snap.title="Очень длинное название и ещё много слов 🎤 ".repeat(9);
        a.update_text();
        for (start,dpi) in [(985,96),(655,96),(421,144),(300,192),(70,96)] {
            let b=a.taskbar.as_mut().unwrap();
            b.start_left=Some(start);b.dpi=dpi;
            a.scale=dpi as f32/96.;
            let frame=a.frame();
            let at=a.taskbar.as_ref().unwrap().position(frame.w,frame.h,a.placement());
            assert!(at.x+frame.w<=start-placement::logical_px(10,dpi));
            assert!(frame.w <= (a.taskbar.as_ref().unwrap().strip_limit(a.placement()) / 2).max(1));
            assert_eq!(frame.px.len(),(frame.w*frame.h) as usize);
            assert!(!a.marq_active);
            assert!(a.text.contains(a.snap.title.as_str()));
        }
    }

    #[test]
    fn upcoming_preview_does_not_replace_the_active_word_or_survive_seeks() {
        let mut a=app();
        a.set.text_mode=3;a.set.upcoming=1;a.set.pause_slide=false;
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:01]<00:01>Этот <00:02>свет\n[00:03.5]\n[00:04]Падает на город"
        ))));
        a.snap.pos_ms=3000;
        a.render_strip();
        assert_eq!(a.text,"Этот свет");assert_eq!(a.hint_text,"Падает на город");
        assert_eq!(a.lyric_cue.unwrap().word_start,2000);
        a.snap.pos_ms=3640;
        a.render_strip();
        assert_eq!(a.text,"Этот свет");assert!(a.lyric_cue.unwrap().word.is_none());
        a.snap.pos_ms=1500;
        a.render_strip();
        assert!(a.hint_text.is_empty() && a.hint_cover.is_none());
        a.snap.pos_ms=4100;
        a.render_strip();
        assert_eq!(a.text,"Падает на город");assert!(a.hint_text.is_empty());
    }

    #[test]
    fn jump_uses_the_whole_ink_span_even_if_the_glyph_starts_before_its_advance() {
        let height = 48;
        // The first stroke of the active word starts two pixels to the left of its advance.
        let mut pixels = vec![0; 24 * height];
        for x in [2,3,4,8,9,10,11,12,16,17] { pixels[24 * 20 + x] = 255; }
        let seg = TextSeg { line: 0, text: "a l b".into(), w: 24, a: pixels.clone(),
            edges: vec![0,6,10,12,14,24], wide: "a l b".encode_utf16().collect(), start: Instant::now() };
        let columns = (0..24).map(|x| u32::from(pixels[20 * 24 + x])).collect::<Vec<_>>();
        let word = word_effect::Word::from_glyphs(&seg, &columns, 2, 3).unwrap();
        assert_eq!(word, word_effect::Word { left: 8, right: 13 });
        let tc = TextCover { key: String::new(), w: 24, h: height as i32, a: pixels, columns, ink_y:(0,height as i32-1) };
        let lyrics = lyrics::parse_lrc("[00:00]<00:00>a <00:01>l <00:02>b");
        let cue = lyrics.cue_for_player(1100, 3000, false).1;
        let colors = appearance::lyric_colors(None, (0,0,0), cue.chorus);
        let fx = word_effect::Accent::new(cue, 1100, height as i32, colors, 3, 0, 1.0);
        assert!((15..20).any(|y| fx.coverage(&tc, word, 8, y, 0.0) > 0.0));
        assert!((15..21).all(|y| fx.coverage(&tc, word, 16, y, 0.0) == 0.0));
    }

    #[test]
    fn any_render_frame_resyncs_word_and_line_after_seeking() {
        let mut a = app();
        a.set.sync_mode = 1; // Exercise the line-only fallback explicitly.
        a.set.text_mode = 3;
        a.set.pause_slide = false;
        a.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:01]<00:01>First <00:02>word\n[00:04]Second line"
        ))));
        a.snap.dur_ms = 10_000;
        a.snap.pos_ms = 1000;
        let _ = a.render_strip();
        assert_eq!(a.lyric_cue.unwrap().word_start, 1000);
        a.snap.pos_ms = 2150;
        let _ = a.render_strip();
        assert_eq!(a.lyric_cue.unwrap().word_start, 2000);
        a.snap.pos_ms = 5800;
        let _ = a.render_strip();
        assert_eq!(a.text, "Second line");
        assert_eq!(a.lyric_cue.unwrap().word, None);
        a.snap.pos_ms = 1100;
        let _ = a.render_strip();
        assert_eq!(a.lyric_cue.unwrap().word_start, 1000);
    }

    #[test]
    fn live_words_change_only_pixels_and_stop_on_pause_or_when_disabled() {
        let mut a = app();
        a.set.sync_mode = 1; // Exercise the line-only fallback explicitly.
        a.set.text_mode = 3;
        a.set.pause_slide = false;
        a.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[Припев]\n[00:01]Громче музыка\n[00:04]Дальше"
        ))));
        a.snap.playing = true;
        a.snap_at = Instant::now();
        a.snap.pos_ms = 1480;
        a.update_text();
        a.demo_level = Some(0.0);
        let calm = a.render_strip();
        assert!(a.live_word());
        a.demo_level = Some(1.0);
        let loud = a.render_strip();
        assert_eq!((loud.w,loud.h), (calm.w,calm.h));
        assert_ne!(calm.px, loud.px);
        assert!(a.width_tween.is_none());
        a.taskbar.as_mut().unwrap().refresh_hz = 360;
        a.set.frame_limit=0;
        assert_eq!(a.frame_hz(),360);
        a.snap.playing = false;
        a.update_text();
        assert!(!a.live_word());
        a.set.expression = 0;
        a.snap.playing = true;
        a.update_text();
        assert!(!a.live_word());
        assert!(a.lyric_cue.unwrap().word.is_none());
        assert_eq!(a.text, "Громче музыка");
    }

    #[test]
    fn orbit_clears_square_cover_without_ring_and_combines_with_stars() {
        let mut a = app();
        a.set.ring = false;
        a.set.cover_shape = 1;
        a.set.ambient = 5;
        a.snap.art = Some(brand_art());
        let background = a.render_strip();
        a.set.cover_fx = 1;
        let both = a.render_strip();
        assert_ne!(background.px, both.px);
        assert_eq!(a.art_inset(),a.px(4.));
        a.set.ambient = 0;
        assert!(a.has_animation_layer());
        assert_ne!(both.px, a.render_strip().px);
        a.set.cover_fx = 0;
        assert_eq!(a.art_inset(),0);
    }

    #[test]
    fn lyric_preview_switches_sections_and_clears_the_demo_when_leaving() {
        let mut preview = SettingsPreview::new();
        let settings = Settings::default();
        preview.render(settings, 0.9, 6);
        assert!(!preview.app.lyric_cue.unwrap().chorus);
        preview.render(settings, 3.3, 6);
        assert!(preview.app.lyric_cue.unwrap().chorus);
        assert!(preview.app.demo_level.is_some());
        preview.render(settings, 0.1, 0);
        assert!(preview.app.demo_level.is_none() && preview.app.lyric_cue.is_none());
        assert_eq!(preview.app.set, settings);
    }

    #[test]
    fn synced_text_skips_title_delays_and_respects_user_offset_and_gaps() {
        let mut a = app();
        a.set.text_mode = 3;
        a.set.pause_slide = false;
        a.set.fx[0].delay = 4;
        a.set.lyrics_offset = 200;
        a.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:02]<00:02>Мой <00:02.5>город\n[00:03]Вторая строка\n[00:04]"
        ))));
        a.snap.pos_ms = 1800;
        a.update_text();
        assert_eq!(a.text, "Мой город");
        let frame = a.render_strip();
        assert!(!a.fx_active && a.transition.is_none());
        a.snap.pos_ms = 2300;
        a.update_text();
        assert_ne!(frame.px, a.render_strip().px);
        a.snap.pos_ms = 2800;
        a.update_text();
        assert_eq!(a.text, "Вторая строка");
        a.snap.pos_ms = 3900;
        a.update_text();
        assert!(a.text.contains("Artist") && a.text.contains("Music"));
        assert!(a.lyric_cue.is_none());
        a.set.lyrics_offset = -200;
        a.snap.pos_ms = 2100;
        a.update_text();
        assert!(a.lyric_cue.is_some_and(|cue| cue.start==2000 && cue.word.is_none()));
        a.set.entrance_hint = false;
        a.update_text();
        assert!(a.lyric_cue.is_none());
    }

    #[test]
    fn one_word_masks_the_shaped_virtual_line_and_keeps_each_words_position(){
        let mut a=app();
        a.set.text_mode=3;a.set.show_text=true;a.set.single_word=true;a.set.sync_mode=0;
        a.set.lyric_style=4;a.set.expression=3;a.set.line_motion=4;a.set.ink_mode=4;
        a.set.word_rgb=0xf020a0;a.set.line_rgb=0x105020;a.set.plate=false;
        a.set.cover=false;a.set.eq=false;a.set.ambient=0;a.set.holiday=1;
        a.set.upcoming=0;a.set.auto_width=true;a.set.pause_slide=false;a.set.lyrics_offset=0;
        a.snap.playing=false;a.snap.dur_ms=12000;
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:00]<00:00>Alpha <00:01>Bravo <00:02>🌊 <00:03>Море <00:04>Delta<00:05>\n[00:06]Entire fallback line\n[00:10]"))));
        let mut width=None;
        let mut last_x=-1;
        for (i,wanted) in ["Alpha","Bravo","🌊","Море","Delta"].iter().enumerate(){
            a.snap.pos_ms=250+1000*i as i64;
            let frame=a.render_strip();
            assert!(a.isolate_word);
            assert_eq!(a.text,*wanted);
            assert_eq!(a.parts[0].1,"Alpha Bravo 🌊 Море Delta");
            if let Some(w)=width{assert_eq!(frame.w,w);}width=Some(frame.w);
            let mut ink=Vec::new();
            for x in 0..frame.w{
                if (0..frame.h).any(|y|{
                    let p=frame.px[(y*frame.w+x) as usize];
                    let (r,g,b)=((p>>16)&255,(p>>8)&255,p&255);
                    r>g+14 && b>g+14
                }){ink.push(x);}
            }
            assert!(!ink.is_empty(),"{wanted}");
            let (lo,hi)=a.lyric_cue.unwrap().word.unwrap();
            let mask=word_effect::Word::from_glyphs(&a.segs[0],&a.text_cover.as_ref().unwrap().columns,lo,hi).unwrap();
            assert!(ink.iter().all(|&x|mask.contains(x-a.text_lane.0)));
            assert!(ink[0]>last_x,"{wanted} must move along the virtual row");last_x=*ink.last().unwrap();
        }
        a.snap.pos_ms=5250;a.render_strip();assert!(a.isolate_word && a.text.is_empty());
        a.snap.pos_ms=6250;a.render_strip();assert!(a.isolate_word);assert_eq!(a.text,"Entire");
        assert!(!a.lyric_cue.unwrap().timed_words);
    }

    #[test]
    fn one_word_keeps_frame_clock_across_close_real_boundaries() {
        let mut a=glyph_glow_fixture(96,false);
        a.snap.playing=true;
        a.set.expression=0;
        a.set.line_motion=0;
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:01]<00:01>First<00:01.20>\n[00:01.24]<00:01.24>word<00:01.40>\n[00:03]<00:03>Long<00:03.10>\n[00:04]Whole unmarked line"
        ))));
        a.preview_position_ms=Some(1100);
        a.render_strip();
        assert_eq!(a.text,"First");
        a.preview_position_ms=Some(1210);
        a.render_strip();
        assert!(a.isolate_word && a.text.is_empty());
        assert_eq!(a.lyric_cue.unwrap().next,Some(1240));
        assert!(a.lyrics_frame_pending(),"coarse WM_TIMER must not be the only wakeup for the next fast word");
        a.preview_position_ms=Some(1240);a.render_strip();
        assert_eq!(a.text,"word");
        a.snap.playing=false;
        assert!(!a.lyrics_frame_pending());
        a.snap.playing=true;
        a.preview_position_ms=Some(1800);a.render_strip();
        assert!(a.isolate_word && a.text.is_empty());
        assert!(!a.lyrics_frame_pending(),"do not spin the frame clock through a longer instrumental gap");
        a.preview_position_ms=Some(1000);a.render_strip();
        assert_eq!(a.text,"First");
        a.preview_position_ms=Some(4100);a.render_strip();
        assert_eq!(a.text,"Whole");
        assert!(a.isolate_word && !a.lyric_cue.unwrap().timed_words);
    }

    #[test]
    fn one_word_long_silent_row_does_not_run_marquee_or_hidden_flow() {
        let mut a=glyph_glow_fixture(96,false);
        a.set.auto_width=false;a.set.max_w=150;a.set.line_motion=4;
        a.snap.playing=true;
        let row=format!("[00:01]<00:01>First <00:01.10>{}<00:01.20>\n[00:03]<00:03>Long<00:03.10>", "Silence ".repeat(20));
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(&row))));
        a.preview_position_ms=Some(1800);
        a.render_strip();
        assert!(a.isolate_word && a.text.is_empty());
        assert!(a.text_cover.as_ref().unwrap().w > a.text_lane.1-a.text_lane.0);
        assert!(!a.marq_active && !a.lyrics_frame_pending(),
            "a long hidden row isn't scrolling (marquee={}) or flowing (frame_pending={})",a.marq_active,a.lyrics_frame_pending());
        // The near real boundary still wakes the clock, even without decoration.
        a.preview_position_ms=Some(2920);
        a.render_strip();
        assert!(a.lyrics_frame_pending() && !a.marq_active);
        a.preview_position_ms=Some(3000);a.render_strip();
        assert_eq!(a.text,"Long");
    }

    #[test]
    #[ignore="Native timing benchmark (no wall-time assertions)"]
    fn measure_one_word_native_long_row() {
        for dpi in [96,192] {for black in [false,true] {
            let mut a=glyph_glow_fixture(dpi,black);
            // 1000 logical pixels, 50 real timed short words on a long virtual row.
            let words=["Cat","sea","air","sun","sky"];
            let lyric=format!("[00:00]{}<00:05>\n[00:05]",(0..50).map(|i|
                format!("<00:{:02}.{:02}>{} ",i/10,(i%10)*10,words[i%5])).collect::<String>());
            a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(&lyric))));
            a.set.auto_width=false;a.set.max_w=1000;
            a.set.expression=3;a.set.lyric_style=4;a.set.line_motion=0;
            a.set.ink_mode=4;a.set.word_rgb=0xf020a0;
            a.snap.playing=true; a.demo_level=Some(0.35);
            a.preview_position_ms=Some(50);
            a.render_strip_with_limit(a.px(1000.));
            // Warm raster and measure frames for exact boundary samples.
            let mut durations=Vec::new();
            let mut hash=0xcbf29ce484222325u64;
            for k in 0..200 {
                let position=(k%50)*100+50;
                a.preview_position_ms=Some(position);
                let t=Instant::now();
                let b=a.render_strip_with_limit(a.px(1000.));
                durations.push(t.elapsed().as_micros());
                assert_eq!(a.text,words[k as usize%5]);
                for p in b.px{hash=(hash^u64::from(p)).wrapping_mul(0x100000001b3);}
            }
            durations.sort_unstable();
            println!("one-word {dpi} DPI black={black}: median={}us p95={}us hash={hash:016x}",durations[100],durations[190]);
        }}
    }


    fn readable_glow_fixture(dpi:u32,black:bool,isolated:bool,mode:u32)->App {
        let mut a=glyph_glow_fixture(dpi,black);
        a.set.single_word=isolated;a.set.line_motion=0;
        a.set.text_font=22;a.set.text_weight=2;
        a.set.max_w=1000;
        a.set.text_glow_mode=mode;a.set.text_glow_rgb=0xf66bb5;
        a.snap.art=Some(Arc::new(media::Art{side:1,px:vec![0xff28c9fa],avg:(40,201,250),palette:[(40,201,250),(80,20,130)]}));
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:00]<00:00>City <00:01>Synchronization<00:02>\n[00:04]"
        ))));
        a
    }

    #[test]
    fn native_glow_levels_keep_readable_edges_in_all_color_modes() {
        let mut failures=Vec::new();
        for dpi in [96,120,144,192] {for black in [false,true] {for isolated in [true,false] {for mode in 0..=2 {
            let mut a=readable_glow_fixture(dpi,black,isolated,mode);
            for (at,label) in [(500,"City"),(1500,"Synchronization")] {
                a.preview_position_ms=Some(at);
                a.set.text_glow=false;
                let core=a.render_strip_with_limit(a.px(1000.));
                let mut last_sum=0u64;
                for level in 0..=2 {
                    a.set.text_glow=true;a.set.text_glow_intensity=level;
                    let halo=a.render_strip_with_limit(a.px(1000.));
                    assert_eq!((core.w,core.h),(halo.w,halo.h));
                    assert_eq!(a.text,if isolated{label}else{"City Synchronization"});
                    let mut peak=0;let mut sum=0u64;
                    for (&c,&p) in core.px.iter().zip(&halo.px) {
                        let alpha=p>>24;
                        if c==0xffffffff {assert_eq!(p,c,"opaque glyph core changed");}
                        for shift in [0u32,8,16] {
                            let channel=(p>>shift)&255;
                            assert!(channel<=alpha);
                            let delta=channel.abs_diff((c>>shift)&255);
                            peak=peak.max(delta);sum+=u64::from(delta);
                        }
                    }
                    let cap=if isolated {[62,72,86][level as usize]}else{[224,135,150][level as usize]};
                    if peak>cap || sum<=last_sum {
                        failures.push(format!("{dpi} DPI black={black} isolated={isolated} mode={mode} {label} level={level} peak={peak}/{cap} halo={sum}/{last_sum}"));
                    }
                    last_sum=sum;
                }
            }
        }}}}
        assert!(failures.is_empty(),"{} unsafe/indistinct native frames:\n{}",failures.len(),failures.join("\n"));
    }

    #[test]
    #[ignore="Writes native comparison frames only to explicit QA directory"]
    fn export_native_readable_glow_levels() {
        let dest=std::path::PathBuf::from(std::env::var("WAVEBAR_QA_DIR").expect("explicit QA directory"))
            .join("readable-glow-levels");
        std::fs::create_dir_all(&dest).unwrap();
        for (theme,black) in [("transparent",false),("black",true)] {
            for mode in [0,1,2] {
                let mut a=readable_glow_fixture(144,black,true,mode);
                for (id,at) in [("city",500),("long",1500)] {
                    a.preview_position_ms=Some(at);
                    for level in 0..=2 {
                        a.set.text_glow_intensity=level;
                        let b=a.render_strip_with_limit(a.px(1000.));
                        let mut out=format!("{} {}\n",b.w,b.h).into_bytes();
                        for px in b.px{out.extend_from_slice(&px.to_le_bytes());}
                        std::fs::write(dest.join(format!("{theme}-{mode}-{id}-{level}.bgra")),out).unwrap();
                    }
                }
            }
        }
    }


    #[test]
    fn one_word_keeps_lift_and_selected_underlines_with_or_without_glow() {
        let mut a=readable_glow_fixture(144,false,true,0);
        a.snap.art=None;a.set.expression=3;a.demo_level=Some(1.);
        a.set.text_glow_intensity=2;
        let mut frames=Vec::new();
        // Keep the exact musical position across pause and resume; no simulated beats.
        for glow in [false,true] {
            a.set.lyric_style=0;a.set.text_glow=glow;
            a.preview_position_ms=Some(500);
            let mut center=Vec::new();
            for playing in [false,true,false] {
                a.snap.playing=playing;
                let b=a.render_strip_with_limit(a.px(1000.));
                assert_eq!(a.text,"City");
                assert!(a.isolate_word);
                let mut n=0;let mut ys=0;
                for (i,p) in b.px.iter().enumerate(){if p>>24>=200 {
                    n+=1;ys+=i/b.w as usize;
                }}
                assert!(n>20);
                center.push(ys as f32/n as f32);
            }
            assert!(center[1]<center[0]-0.3,"selected lift disappeared, glow={glow}: {center:?}");
            assert_eq!(center[0],center[2],"pause must not advance the lyric or its motion");
            for style in [3,5] {
                a.set.lyric_style=style;a.snap.playing=true;
                a.preview_position_ms=Some(1500);
                let b=a.render_strip_with_limit(a.px(1000.));
                assert_eq!(a.text,"Synchronization");
                let (from,to)=a.lyric_cue.unwrap().word.unwrap();
                let run=word_effect::Word::from_glyphs(&a.segs[0],&a.text_cover.as_ref().unwrap().columns,from,to).unwrap();
                let y=word_effect::stroke_y(b.h,style,0.);
                let x=a.text_lane.0+run.left;
                let stroke=(x..x+(run.right-run.left)/3).filter(|x|b.px[(y*b.w+*x) as usize]>>24>150).count();
                assert!(stroke>(run.right-run.left) as usize/8,"selected underline lost: style={style}, glow={glow}");
                frames.push((style,b));
                // The next real mark/seek still controls which word is drawn.
                a.preview_position_ms=Some(500);a.render_strip_with_limit(a.px(1000.));
                assert_eq!(a.text,"City");
            }
        }
        assert_eq!(a.set.lyric_style,5);
        assert!(a.set.single_word);
        assert_eq!(frames.len(),4);
    }

    #[test]
    #[ignore="Writes native comparison frames only to explicit QA directory"]
    fn export_one_word_selected_effects() {
        let dest=std::path::PathBuf::from(std::env::var("WAVEBAR_QA_DIR").expect("explicit QA directory"))
            .join("one-word-selected-effects");
        std::fs::create_dir_all(&dest).unwrap();
        let mut a=readable_glow_fixture(144,false,true,1);
        a.set.ink_mode=4;a.set.word_rgb=0x65d4ff;
        a.set.expression=3;a.demo_level=Some(1.);a.snap.playing=true;
        a.set.text_glow_intensity=1;
        for style in [0,3,5] {for glow in [false,true] {for at in [250,650,1500] {
            a.set.lyric_style=style;a.set.text_glow=glow;a.preview_position_ms=Some(at);
            let b=a.render_strip_with_limit(a.px(1000.));
            let mut out=format!("{} {}\n",b.w,b.h).into_bytes();
            for px in b.px{out.extend_from_slice(&px.to_le_bytes());}
            std::fs::write(dest.join(format!("{style}-{glow}-{at}.bgra")),out).unwrap();
        }}}
    }


    fn gradient_fixture(dpi:u32,text:&str,style:u32,one:bool)->App {
        let mut a=app();a.scale=dpi as f32/96.;a.strip_h=placement::logical_px(48,dpi);
        a.set.text_mode=3;a.set.show_text=true;a.set.single_word=one;
        a.set.lyric_style=style;a.set.expression=2;a.set.line_motion=0;a.set.text_font=22;
        a.set.text_size=10;a.set.text_weight=2;
        a.set.plate=true;a.set.strip_theme=2;a.set.gradient=false;a.set.cover=false;a.set.eq=false;
        a.set.ambient=0;a.set.holiday=1;a.set.upcoming=0;a.set.auto_width=true;a.set.pause_slide=false;
        a.set.text_glow=false;a.set.entrance_hint=false;a.set.sync_mode=0;
        a.set.lyrics_offset=0;a.set.song_offset=0;a.snap.playing=true;a.snap.dur_ms=12000;
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(text))));
        a.preview_position_ms=Some(1450);a.demo_level=Some(0.35);
        a
    }

    #[test]
    fn gradient_native_recolors_active_glyphs_and_underline_and_recovers_exact_disabled_pixels(){
        for dpi in [96,120,144,192] {
            for lyric in ["[00:00]<00:00>Soft <00:01>midnight <00:02>fades<00:03>",
                          "[00:00]<00:00>Свет <00:01>полуночи <00:02>угас<00:03>",
                          "[00:00]<00:00>明日 <00:01>星空之光 <00:02>远方<00:03>"]{
                for one in [false,true] { for custom in [false,true] {
                    let mut a=gradient_fixture(dpi,lyric,3,one);
                    if custom {a.set.text_color=3;a.set.text_rgb=0xE2B095;a.set.gradient_first=0xFFB4CC;a.set.gradient_last=0x8AB8FF;}
                    let baseline=a.render_strip_with_limit(a.px(1000.));
                    let (lo,hi)=a.lyric_cue.unwrap().word.unwrap();
                    let run=word_effect::Word::from_glyphs(&a.segs[0],&a.text_cover.as_ref().unwrap().columns,lo,hi).unwrap();
                    let lane=a.text_lane;let (w,h)=(baseline.w,baseline.h);
                    let underline=word_effect::stroke_y(h,3,0.);
                    let thickness=(h as f32*0.067).round().max(1.) as i32;
                    for mode in 1..crate::word_gradient::NAMES.len() as u32 {
                        a.set.text_gradient=mode;
                        let frame=a.render_strip_with_limit(a.px(1000.));
                        assert_eq!((frame.w,frame.h,a.text_lane),(w,h,lane));
                        let (mut changed,mut stroke_changed)=(0,0);
                        for (i,(x,y)) in baseline.px.iter().zip(&frame.px).enumerate() {
                            assert_eq!(x>>24,y>>24,"only RGB may change");
                            if x!=y{
                                changed+=1;
                                let xx=i as i32%w;let yy=i as i32/w;
                                assert!((lane.0+run.left-1..lane.0+run.right+1).contains(&xx),"gradient escaped active run");
                                assert!(yy<underline+thickness,"gradient escaped glyphs and underline");
                                if yy>=underline{stroke_changed+=1;}
                            }
                        }
                        assert!(changed>stroke_changed+3,"mode {mode} did not color native glyphs at {dpi}");
                        assert!(stroke_changed>0,"mode {mode} did not recolor the karaoke underline at {dpi}");
                    }
                    a.set.text_gradient=0;
                    a.set.gradient_first=0xff0000;a.set.gradient_last=0x00ff00;
                    assert_eq!(baseline.px,a.render_strip_with_limit(a.px(1000.)).px);
                }}
            }
        }
    }

    #[test]
    fn gradient_keeps_flow_translation_word_gap_and_paused_layout(){
        let lyric="[00:00]<00:00>Soft <00:01>midnight <00:02>fades<00:03>\n[00:04]Next row";
        for motion in [0,4] {
            let mut a=gradient_fixture(144,lyric,4,false);
            a.set.line_motion=motion;a.set.auto_width=false;a.set.max_w=150;
            let baseline=a.render_strip_with_limit(a.px(400.));
            a.set.text_gradient=3;
            assert_eq!(baseline.w,a.render_strip_with_limit(a.px(400.)).w);
            a.set.line_motion=0;a.set.auto_width=true;a.width_now=0.;a.width_tween=None;
            a.snap.playing=false;
            let pause=a.render_strip_with_limit(a.px(1000.));
            a.set.text_gradient=0;
            let before=a.render_strip_with_limit(a.px(1000.));
            assert_ne!(pause.px,before.px,"paused active word retains gradient");
            a.set.text_gradient=3;a.set.single_word=false;
            a.set.dual=true;a.subtitle=Some(Arc::new(lyrics::parse_lrc("[00:00]Sanftes Licht\n[00:04]Weiter")));
            a.snap.playing=true;a.width_now=0.;
            let after=a.render_strip_with_limit(a.px(1000.));
            assert!(a.hint_cover.is_some());
            a.set.text_gradient=0;
            let before=a.render_strip_with_limit(a.px(1000.));
            assert_ne!(after.px,before.px);assert_eq!((after.w,after.h),(before.w,before.h));
            a.set.single_word=true;a.set.dual=false;a.subtitle=None;a.preview_position_ms=Some(3500);
            a.set.text_gradient=8;
            let gap=a.render_strip_with_limit(a.px(1000.));
            a.set.text_gradient=0;
            assert_eq!(gap.px,a.render_strip_with_limit(a.px(1000.)).px);
        }
    }

    #[test]
    #[ignore="Native timing benchmark and optional QA frames (explicit private directory)"]
    fn measure_gradient_native_preview(){
        let lyric="[00:00]<00:00>Soft light after <00:01>midnight <00:02>fades<00:03>";
        for dpi in [96,192] {
            let mut a=gradient_fixture(dpi,lyric,3,false);
            let mut times=vec![];
            for mode in 0..crate::word_gradient::NAMES.len() as u32 {
                a.set.text_gradient=mode;a.render_strip_with_limit(a.px(1000.));
                let mut elapsed=vec![];
                for _ in 0..150 {let t=Instant::now();let b=a.render_strip_with_limit(a.px(1000.));
                    std::hint::black_box(&b);elapsed.push(t.elapsed().as_micros());}
                elapsed.sort_unstable();times.push((mode,elapsed[75],elapsed[142]));
            }
            println!("gradient {dpi} DPI mode median_us p95_us: {times:?}");
        }
    }

    fn glyph_glow_fixture(dpi:u32,black:bool)->App {
        let mut a=app();a.scale=dpi as f32/96.;a.strip_h=placement::logical_px(48,dpi);
        a.set.text_mode=3;a.set.show_text=true;a.set.single_word=true;a.set.sync_mode=0;
        a.set.lyric_style=4;a.set.expression=0;a.set.line_motion=4;a.set.text_color=3;
        a.set.text_rgb=0xffffff;a.set.text_font=32;a.set.text_size=6;a.set.text_weight=0;
        a.set.text_glow=true;a.set.text_glow_mode=0;a.set.text_glow_intensity=0;
        a.set.plate=black;a.set.strip_theme=1;a.set.gradient=false;a.set.cover=false;a.set.eq=false;
        a.set.ambient=0;a.set.holiday=1;a.set.upcoming=0;a.set.auto_width=true;a.set.pause_slide=false;
        a.set.lyrics_offset=0;a.set.song_offset=0;a.set.entrance_hint=false;
        a.snap.playing=false;a.snap.dur_ms=12000;
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:00]<00:00>Тихо <00:01>светит <00:02>луна <00:03>над <00:04>рекой<00:05>\n[00:06]Строка без меток слов\n[00:10]"))));
        a
    }

    #[test]
    fn real_word_glow_moves_over_five_native_glyph_runs_without_revealing_hidden_words() {
        assert!(!Settings::default().text_glow);
        for dpi in [96,120,144,192] {for black in [false,true] {
            let mut a=glyph_glow_fixture(dpi,black);
            let mut prev_x=-1;let mut width=0;
            for (i,label) in ["Тихо","светит","луна","над","рекой"].iter().enumerate() {
                a.snap.pos_ms=250+1000*i as i64;a.set.text_glow=false;let core=a.render_strip();
                a.set.text_glow=true;let halo=a.render_strip();
                assert!(a.isolate_word);assert_eq!(a.text,*label);assert_eq!(core.w,halo.w);
                if i==0 {width=halo.w;} assert_eq!(width,halo.w);
                let (lo,hi)=a.lyric_cue.unwrap().word.unwrap();
                let run=word_effect::Word::from_glyphs(&a.segs[0],&a.text_cover.as_ref().unwrap().columns,lo,hi).unwrap();
                assert!(run.left>prev_x);prev_x=run.right;
                let (left,right)=a.text_lane;let margin=(6.*a.scale).ceil() as i32+1;
                let mut changed=0;
                for (n,(&c,&p)) in core.px.iter().zip(&halo.px).enumerate() {
                    let x=n as i32%halo.w;let alpha=p>>24;
                    assert!([(p>>16)&255,(p>>8)&255,p&255].iter().all(|&ch|ch<=alpha));
                    // Opaque ink stays unchanged; soft halo alone cannot make a gap look like ink.
                    if c==0xffffffff {assert_eq!(p,c);}
                    if c!=p {changed+=1;
                        assert!([0u32,8,16,24].into_iter().all(|shift|((p>>shift)&255).abs_diff((c>>shift)&255)<=62),
                            "{label}: blown-out soft halo at {dpi} DPI, black={black}");
                        assert!((left..right).contains(&x));
                        assert!((left+run.left-margin..left+run.right+margin).contains(&x));}
                }
                assert!(changed>15,"{label}: native contour did not glow");
            }
            for at in [5250,6250] {
                a.snap.pos_ms=at;
                // At a new line the independent 300ms width tween can advance
                // one pixel between samples. Capture exactly the same geometry
                // for both renderings, and still compare the ENTIRE frame.
                let mut settled=|on:bool|{
                    a.width_now=0.;a.width_target=0;a.width_tween=None;
                    a.set.text_glow=on;a.render_strip()
                };
                let before=settled(false);let after=settled(true);
                assert_eq!((before.w,before.h),(after.w,after.h));
                if at==6250 {
                    assert!(a.isolate_word);assert_eq!(a.text,"Строка");assert!(!a.lyric_cue.unwrap().timed_words);
                    assert!(before.px!=after.px,"the chosen contour glow must work on the estimated word");
                }else {
                    assert!(a.isolate_word && a.text.is_empty());
                    assert!(before.px==after.px,"no halo during a rest");
                }
            }
        }}
    }

    #[test]
    #[ignore="Writes native premultiplied frames only when explicitly requested"]
    fn export_one_word_glyph_glow_frames() {
        let dest=std::path::PathBuf::from(std::env::var("WAVEBAR_QA_DIR").expect("explicit QA directory"));
        let dest=dest.join("one-word-glyph-glow");std::fs::create_dir_all(&dest).unwrap();
        for (name,black) in [("transparent",false),("black",true)] {
            let mut a=glyph_glow_fixture(144,black);
            for i in 0..5 {
                a.snap.pos_ms=250+1000*i;let b=a.render_strip();
                let mut out=format!("{} {}\n",b.w,b.h).into_bytes();
                for px in b.px {out.extend_from_slice(&px.to_le_bytes());}
                std::fs::write(dest.join(format!("{name}-{}.bgra",i+1)),out).unwrap();
            }
        }
    }

    #[test]
    fn one_word_honors_real_marks_despite_every_previous_timing_mode() {
        let mut a=app();
        a.set.text_mode=3;a.set.show_text=true;a.snap.dur_ms=12000;
        a.set.upcoming=0;a.set.pause_slide=false;a.set.entrance_hint=false;
        a.set.lyrics_offset=0;a.set.song_offset=0;
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:01]<00:01>First <00:02>light<00:03>\n[00:04]Entire line without word marks\n[00:09]"))));
        for raw in 0..4 {
            a.set.sync_mode=raw;
            for enabled in [false,true,false,true] {
                a.set.single_word=enabled;
                let v=a.lyric_view(2250);
                assert_eq!(v.visible, Some(if enabled{"light"}else{"First light"}));
                assert_eq!(v.layout,Some("First light"));
                assert_eq!(v.isolate,enabled);
                assert_eq!(a.set.sync_mode,raw,"never overwrite the saved timing preference");
                assert_eq!(a.set.lyric_timing(),if enabled{raw%2}else{raw});
                let row=a.lyric_view(5500);
                assert_eq!(row.layout,Some("Entire line without word marks"));
                if enabled {
                    assert!(row.isolate && !row.cue.unwrap().timed_words);
                    assert_eq!(row.visible.unwrap().split_whitespace().count(),1);
                }else{
                    assert_eq!(row.visible,Some("Entire line without word marks"));
                    assert!(!row.isolate);
                }
            }
        }
        let mut preview=SettingsPreview::new();a.set.translation.mode=0;
        for raw in [2,3] {
            a.set.sync_mode=raw;
            let _=preview.render(a.set,1.25,6);
            assert!(preview.app.isolate_word);
            assert!(preview.app.text.split_whitespace().count()==1);
            assert_eq!(preview.app.set.sync_mode,raw);
        }
    }

    #[test]
    fn one_word_estimated_rows_use_the_same_virtual_layout_without_word_sync_evidence() {
        for black in [false,true] {
            let mut a=glyph_glow_fixture(96,black);
            a.snap.playing=true;a.set.expression=0;a.set.queue_mode=0;
            a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
                "[00:01]Go 夜 свет\n[00:04]\n[00:08]<00:08>Small line wrapper<00:09.2>\n[00:12]Next row\n[00:14]"
            ))));
            let (mut width,mut previous)=(None,-1);
            for (at,wanted) in [(1100,"Go"),(2400,"夜"),(3000,"свет")] {
                a.preview_position_ms=Some(at);let frame=a.render_strip();
                assert!(a.isolate_word && !a.lyric_cue.unwrap().timed_words);
                assert_eq!(a.text,wanted);assert_eq!(a.parts[0].1,"Go 夜 свет");
                assert!(a.lyrics_frame_pending(),"estimated words need frame-clock updates even without expression");
                if let Some(w)=width{assert_eq!(frame.w,w);}width=Some(frame.w);
                let (lo,hi)=a.lyric_cue.unwrap().word.unwrap();
                let run=word_effect::Word::from_glyphs(&a.segs[0],&a.text_cover.as_ref().unwrap().columns,lo,hi).unwrap();
                assert!(run.left>previous);previous=run.right;
                assert_eq!(a.lyrics_card_status(),None);
                assert_eq!(a.card_sync_state(),None);
            }
            for at in [4300,7990,9700] {
                a.preview_position_ms=Some(at);a.render_strip();
                assert!(a.isolate_word && a.text.is_empty());
                assert!(a.lyric_cue.unwrap().word.is_none() && !a.lyric_cue.unwrap().timed_words);
                if at==4300{assert!(!a.lyrics_frame_pending());}
            }
            a.preview_position_ms=Some(8050);a.render_strip();
            assert_eq!(a.text,"Small");assert!(!a.lyric_cue.unwrap().timed_words);
            assert_eq!(a.lyric_view(8050).layout,Some("Small line wrapper"));
            assert!(a.lyric_cue.unwrap().word_end.unwrap()<9200);
            let final_word_end=a.lyric_view(9180).cue.unwrap().word_end.unwrap();
            assert_eq!(final_word_end,9200,"do not continue beyond the phrase's true end");
            a.lookup=Some(lyrics::Lookup::Unsynced);
            a.update_text_at(3000);
            assert!(!a.isolate_word && a.lyric_cue.is_none());
            assert_eq!(a.text,"Artist – Music","absent untimed lyrics must not generate guessed words");
        }
    }

    #[test]
    fn one_word_estimated_word_preserves_lift_underline_and_contour() {
        let mut a=readable_glow_fixture(144,false,true,0);
        a.snap.art=None;a.set.expression=3;a.demo_level=Some(1.);
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc("[00:00]City Synchronization\n[00:03]"))));
        let end=a.lyric_view(0).cue.unwrap().word_end.unwrap();
        for glow in [false,true] {
            a.set.lyric_style=0;a.set.text_glow=glow;
            a.preview_position_ms=Some(end/2);
            let mut center=Vec::new();
            for playing in [false,true,false] {
                a.snap.playing=playing;let b=a.render_strip_with_limit(a.px(1000.));
                assert_eq!(a.text,"City");assert!(a.isolate_word && !a.lyric_cue.unwrap().timed_words);
                let (mut n,mut ys)=(0,0);
                for (i,p) in b.px.iter().enumerate(){if p>>24>=200{n+=1;ys+=i/b.w as usize;}}
                assert!(n>20);center.push(ys as f32/n as f32);
            }
            assert!(center[1]<center[0]-0.3 && center[0]==center[2],"estimated word lost its selected lift: {center:?}");
            for style in [3,5] {
                a.set.lyric_style=style;a.snap.playing=true;
                a.preview_position_ms=Some((end+3000)/2);
                let b=a.render_strip_with_limit(a.px(1000.));
                assert_eq!(a.text,"Synchronization");
                let (from,to)=a.lyric_cue.unwrap().word.unwrap();
                let run=word_effect::Word::from_glyphs(&a.segs[0],&a.text_cover.as_ref().unwrap().columns,from,to).unwrap();
                let y=word_effect::stroke_y(b.h,style,0.);
                let x=a.text_lane.0+run.left;
                let stroke=(x..x+(run.right-run.left)/3).filter(|x|b.px[(y*b.w+*x) as usize]>>24>150).count();
                assert!(stroke>(run.right-run.left) as usize/8,"selected underline lost on estimated word: {style}, glow={glow}");
            }
        }
    }

    #[test]
    fn instrumental_gap_keeps_word_display_blank_and_never_resurrects_queue_or_metadata() {
        let mut a=app();a.set.text_mode=3;a.set.single_word=true;a.set.sync_mode=3;
        a.set.show_text=true;a.snap.dur_ms=20000;a.set.entrance_hint=false;
        a.set.queue_mode=1;a.set.next_label=true;a.next_teaser=Some("Next track / teaser".into());
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:02]<00:02>Left <00:02.5>word<00:03>\n[00:03]\n[00:12]<00:12>Right <00:13>word<00:14>\n[00:14]\n[00:17]Plain row\n[00:19]"))));
        for pos in [100,3120,8000,14100] {
            let v=a.lyric_view(pos);
            assert_eq!(v.visible,Some(""),"at {pos}");
            assert!(v.layout.is_some_and(|s|!s.is_empty()) && v.isolate);
            assert!(v.cue.unwrap().word.is_none() && v.hint.is_none());
            a.update_text_at(pos); assert!(a.text.is_empty() && a.isolate_word);
        }
        assert_eq!(a.lyric_view(12500).visible,Some("Right"));
        assert_eq!(a.lyric_view(17500).visible,Some("Plain"));
        a.set.single_word=false;
        assert_eq!(a.lyric_view(8000).visible,Some("Next track / teaser"));
        a.set.single_word=true;a.lookup=None;
        assert_eq!(a.lyric_view(8000).visible,Some("Next track / teaser"),"do not hide unrelated missing-lyrics state");
    }

    #[test]
    fn preserving_during_word_refresh_requires_same_recording_and_same_language_policy() {
        let old=lyrics::Track{title:"Song".into(),artist:"Singer".into(),album:"Record".into(),
            duration_s:60,priority:5,original_only:true,precise:false};
        let mut next=old.clone();assert!(!old.only_timing_differs(&next));next.precise=true;
        assert!(old.only_timing_differs(&next));
        let mut other=next.clone();other.title+=" B";assert!(!old.only_timing_differs(&other));
        let mut other=next.clone();other.priority=1;assert!(!old.only_timing_differs(&other));
        let mut other=next.clone();other.original_only=false;assert!(!old.only_timing_differs(&other));
        next.duration_s=61;assert!(!old.only_timing_differs(&next));
    }

    #[test]
    fn mixed_preview_uses_word_timed_original_and_line_only_translation(){
        let mut preview=SettingsPreview::new();
        let mut s=Settings{single_word:true,show_text:true,text_mode:3,sync_mode:0,dual:true,
            local_only:false,pause_slide:false,lang:2,..Settings::default()};
        s.translation.mode=1;s.translation.target=0;
        let _=preview.render(s,1.25,6);
        assert!(preview.app.isolate_word);
        assert_eq!(preview.app.text,"lights");
        assert_eq!(preview.app.parts[0].1,"Night lights up");
        assert_eq!(preview.app.lyric_cue.unwrap().word,Some((6,13)));
        s.dual=false;
        let _=preview.render(s,1.25,6);
        assert!(preview.app.isolate_word && !preview.app.lyric_cue.unwrap().timed_words);
        assert_eq!(preview.app.parts[0].1,"Ночь зажигает огни");
        assert_eq!(preview.app.text.split_whitespace().count(),1);
        s.dual=true;s.single_word=false;
        let _=preview.render(s,1.25,6);
        assert_eq!(preview.app.text,"Night lights up");assert_eq!(preview.app.hint_text,"Ночь зажигает огни");
    }

    #[test]
    fn manual_left_anchor_is_not_migrated_mirrored_text_hit_matches_raster(){
        let mut a=app();
        a.set.layout.anchor=1;a.set.layout.x=1100;a.set.layout.y=7;
        a.set.show_text=true;a.set.cover=true;a.set.eq=true;a.set.pause_slide=false;
        a.snap.playing=false;a.set.text_mode=1;a.snap.title="A wide title for the player".into();
        a.update_text();
        for dpi in [96,120,144,192]{
            let px=|n|placement::logical_px(n,dpi);
            let bar=a.taskbar.as_mut().unwrap();bar.dpi=dpi;bar.client.right=px(1920);
            bar.client.bottom=px(48);bar.start_left=Some(px(900));bar.tray_left=Some(px(1740));
            let bar=bar.clone();a.scale=dpi as f32/96.;a.strip_h=px(48);
            assert!(!a.recover_legacy_left(&bar,px(300)));
            assert_eq!(a.placement().anchor,placement::Anchor::Left);
            assert_eq!(bar.position(px(300),px(48),a.placement()).x,px(2)+px(1100));
            assert!(bar.strip_limit(a.placement())>=px(300));
            for mirror in [1,2]{
                a.set.mirror=mirror;a.invalidate();
                let frame=a.render_strip();let (x,end)=a.text_lane;
                assert!(x<end && a.hit_text(x) && a.hit_text(end-1));
                assert!(!a.hit_text(x-1) && !a.hit_text(end));
                if mirror==2 {assert_eq!(x,px(8));assert!(!a.hit_text(frame.w-px(12)));}
                else {assert!(!a.hit_text(px(12)));}
            }
        }
        let bar=a.taskbar.as_ref().unwrap().clone();
        a.legacy_left=Some((1100,7)); assert!(a.recover_legacy_left(&bar,placement::logical_px(300,bar.dpi)));
        assert_eq!(a.placement().offset_y,7);
        assert!(!a.recover_legacy_left(&bar,100));
    }

    #[test]
    fn disabled_word_accents_do_not_recolor_a_masked_word(){
        let mut a=app();a.set.text_mode=3;a.set.lyric_style=4;a.set.expression=0;
        a.set.line_motion=3;a.set.sync_mode=0;a.set.ink_mode=4;a.set.plate=false;
        a.set.cover=false;a.set.eq=false;a.set.ambient=0;a.set.holiday=1;a.set.pause_slide=false;
        a.set.upcoming=0;a.set.single_word=false;a.set.entrance_hint=false;
        a.snap.playing=false;a.snap.dur_ms=5000;
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:00]<00:00>First <00:02>second<00:04>"))));
        a.snap.pos_ms=500;let first=a.render_strip();
        a.snap.pos_ms=2500;let second=a.render_strip();
        assert_eq!(first.px,second.px);
        a.set.expression=3;a.set.line_rgb=0x45ff19;a.set.word_rgb=0xff46dd;
        a.snap.pos_ms=500;let accented_first=a.render_strip();a.snap.pos_ms=2500;
        assert_ne!(accented_first.px,a.render_strip().px);
    }

    #[test]
    fn preferred_text_preserves_old_ids_and_includes_russian(){
        let mut s=Settings::default();
        for (lang,want) in [(1,1),(2,5),(6,3),(5,0)] {s.lang=lang;s.lyrics_priority=4;assert_eq!(preferred_text(&s),want);}
        for id in [0,1,2,3,5] {s.lyrics_priority=id;assert_eq!(preferred_text(&s),id);}
    }

    #[test]
    fn hover_opens_without_click_and_survives_crossing_to_card() {
        let mut a = app();
        a.snap.has_session = true;
        a.set.hover_card = true;
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        a.update_hover_intent(true, start);
        a.update_hover_intent(true, at(179));
        assert!(!a.hover_want);
        a.update_hover_intent(true, at(180));
        assert!(a.hover_want && !a.card_pinned);
        a.update_hover_intent(false, at(200));
        a.update_hover_intent(true, at(400));
        assert!(a.hover_want);
        a.update_hover_intent(false, at(500));
        a.update_hover_intent(false, at(749));
        assert!(a.hover_want);
        a.update_hover_intent(false, at(750));
        assert!(!a.hover_want);
    }

    #[test]
    fn hover_respects_preference_and_restarts_after_session_loss() {
        let mut a = app();
        let start = Instant::now();
        a.snap.has_session = true;
        a.set.hover_card = false;
        a.update_hover_intent(true,start);
        a.update_hover_intent(true,start + Duration::from_secs(1));
        assert!(!a.hover_want);
        a.set.hover_card = true;
        a.update_hover_intent(true,start + Duration::from_secs(2));
        a.snap.has_session = false;
        a.update_hover_intent(true,start + Duration::from_secs(3));
        a.snap.has_session = true;
        a.update_hover_intent(true,start + Duration::from_secs(4));
        assert!(!a.hover_want && a.leave_since.is_none());
    }

    #[test]
    fn blocking_an_open_card_cancels_pin_fade_and_pending_hover() {
        let mut a = app();
        a.card_pinned = true;
        a.card_want = true;
        a.hover_want = true;
        a.hovered = true;
        a.card_alpha = 0.7;
        a.hover_since = Some(Instant::now());
        a.leave_since = a.hover_since;
        a.card_hover = Some(Hit::Seek);
        a.dismiss_card();
        assert!(!a.card_pinned && !a.card_want && !a.hover_want && !a.hovered);
        assert!(a.hover_since.is_none() && a.leave_since.is_none() && a.card_hover.is_none());
        assert_eq!(a.card_alpha, 0.0);
    }

    #[test]
    fn losing_a_session_with_unchanged_metadata_still_starts_a_soft_exit() {
        for style in [0, 3, 4] {
            let mut a = app();
            a.set.idle_behavior = style;
            let mut stopped = a.snap.clone();
            stopped.has_session = false;
            stopped.playing = false;
            a.on_snapshot(stopped.clone());
            assert!(a.departure.is_some(), "idle style {style}");
            let start = a.departure.as_ref().unwrap().1;
            a.on_snapshot(stopped);
            assert_eq!(a.departure.as_ref().unwrap().1, start);
        }
    }
    #[test]
    fn preview_has_readable_outgoing_text_and_does_not_modify_media() {
        let before = LAST_SNAPSHOT.with(|s| (s.borrow().title.clone(), s.borrow().playing));
        let mut preview = SettingsPreview::new();
        let mut settings = Settings::default();
        settings.ambient = 0;
        let frame = preview.render(settings, 0.1, 2);
        assert_eq!(frame.h, 48);
        let outgoing = preview.from.as_ref().unwrap();
        assert!(outgoing.px.iter().enumerate().any(|(i, p)| (i as i32 % outgoing.w) > 65 && (p & 255) > 180));
        preview.render(settings, 1.5, 3);
        preview.render(settings, 1.5, 4);
        preview.render(settings, 0.1, 2);
        let outgoing = preview.from.as_ref().unwrap();
        assert!(outgoing.px.iter().enumerate().any(|(i, p)| (i as i32 % outgoing.w) > 65 && (p & 255) > 180));
        let after = LAST_SNAPSHOT.with(|s| (s.borrow().title.clone(), s.borrow().playing));
        assert_eq!(before, after);
    }
    #[test]
    fn pause_preview_hides_and_returns_text_without_changing_settings() {
        let mut preview = SettingsPreview::new();
        let settings = Settings::default();
        preview.render(settings, 1.5, 4);
        assert_eq!(preview.app.text_visibility, 0.0);
        preview.render(settings, 3.0, 4);
        assert_eq!(preview.app.text_visibility, 1.0);
        assert_eq!(preview.app.set, settings);
    }
    #[test]
    fn paused_music_and_visible_idle_keep_ambient_animation_but_hidden_idle_stops() {
        let mut a = app();
        a.set.ambient = 5;
        a.snap.playing = false;
        a.update_anim_timer();
        assert!(a.anim_on);
        a.snap.has_session = false;
        a.set.idle_behavior = 1;
        a.update_anim_timer();
        assert!(a.anim_on);
        a.set.idle_behavior = 0;
        a.update_anim_timer();
        assert!(!a.anim_on);
    }
    #[test]
    fn completed_departure_hides_without_restarting_the_idle_clock() {
        let mut a = app();
        a.snap.has_session = false;
        a.departure = Some((Buf::new(200,48,0xffff_ffff), Instant::now() - Duration::from_secs(6)));
        assert!(a.visible_wanted());
        a.frame();
        assert!(a.departure.is_none());
        assert!(!a.visible_wanted());
        a.update_anim_timer();
        assert!(!a.anim_on);
    }
    #[test]
    fn automatic_size_follows_text_and_plate_fills_the_taskbar_height() {
        let mut short = app();
        short.set.ambient = 0;
        short.set.plate = true;
        let small = short.render_strip();
        let mut long = app();
        long.set.ambient = 0;
        long.set.plate = true;
        long.set.max_w = 150;
        long.text = "Синхронная строка песни намного длиннее названия".into();
        let large = long.render_strip();
        assert!(large.w > small.w + 100);
        assert_eq!(large.h, 48);
        assert!(large.px[(large.w / 2) as usize] >> 24 > 200);
        assert!(large.px[((large.h - 1) * large.w + large.w / 2) as usize] >> 24 > 200);
        long.set.show_text = false;
        long.render_strip();
        assert!(long.width_target < 100);
    }
    #[test]
    fn text_only_removes_the_entire_cover_block() {
        let mut a = app();
        a.set.text_mode = 1;
        a.set.pause_slide = false;
        a.set.fx.iter_mut().for_each(|f| f.effect = textfx::NONE);
        a.set.ambient = 0;
        a.set.holiday = 1;
        a.set.eq = false;
        a.set.max_w = 120;
        a.set.auto_width = false;
        a.set.cover_fx = 1;
        a.set.ring = true;
        a.update_text();
        let shown = a.render_strip().w;
        a.set.cover = false;
        a.width_now = 0.0;
        a.width_tween = None;
        let text_only = a.render_strip();
        assert!(text_only.w + a.box_size() <= shown);
        assert!(a.glyph_cover.is_none() && a.strip_art.is_none());
        assert!(a.hit_text(a.px(10.0)));
        a.set.ring = false;
        a.set.cover_fx = 0;
        assert!(text_only.px == a.render_strip().px, "hidden cover effects changed the text-only pixels");
    }

    #[test]
    fn first_frame_of_confirmed_song_uses_the_prepared_translation() {
        let mut a = app();
        a.set.text_mode=3;
        a.set.show_text=true;
        a.set.song_offset=0;
        let song = Snapshot {
            has_session: true, playing: true, title: "Test track".into(), artist:"Band".into(),
            source:"Spotify.exe".into(), pos_ms:1400, dur_ms:180000,..Default::default()
        };
        let translated = lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc("[00:00.10]Ловим рассвет\n[00:04.10]Вторая строка")));
        a.on_snapshot_with_lyrics(song, Some(&translated));
        assert_eq!(a.text,"Ловим рассвет");
    }

    #[test]
    fn changing_only_the_player_does_not_discard_lyrics() {
        let mut a = app();
        a.snap.dur_ms = 180_000;
        a.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc("[00:00]Keep lyrics"))));
        let mut snap = a.snap.clone();
        snap.source = "OtherPlayer.exe".into();
        a.on_snapshot(snap);
        assert!(matches!(a.lookup, Some(lyrics::Lookup::Synced(_))));
    }

    #[test]
    fn fresh_settings_show_lyrics_by_default_with_private_features_opt_in() {
        let s = Settings::default();
        assert_eq!(s.text_mode, 3);
        assert!(s.show_text && s.cover && s.ring);
        assert_eq!(s.text_weight, 2);
        assert_eq!((s.text_font,s.text_size,s.cover_shape,s.cover_fx),(22,7,0,5));
        assert!(s.eq && !s.plate && s.strip_theme==0 && s.ui_theme==1);
        assert!(!s.local_only && !s.game_overlay && !s.obs);
        assert_eq!(s.queue_mode, 0);
    }

    #[test]
    fn card_timeline_is_flat_and_seek_reaches_both_ends() {
        for scale in [0.85, 1.0, 1.25, 1.5, 2.0] {
            let mut a = app();
            a.scale = scale;
            a.snap.dur_ms = 180_000;
            a.snap.pos_ms = 90_000;
            a.snap.shuffle_session = 9;
            let (tx,rx)=std::sync::mpsc::channel(); a.tx=Some(Arc::new(tx));
            a.render_card();
            let &(x,y,w,h,_) = a.card_hits.iter().find(|r| r.4 == Hit::Seek).unwrap();
            let frame = a.card_buf.as_ref().unwrap();
            let mid = y + h/2;
            let pixel = |xx,yy| frame.px[(yy * frame.w + xx) as usize];
            let played = pixel(x+w/4, mid);
            assert!((x+a.px(4.)..x+w/2-a.px(4.)).all(|xx| pixel(xx,mid) == played));
            assert_ne!(played, pixel(x+w*3/4, mid));
            assert_ne!(played, pixel(x+w/4, mid + a.px(4.)));
            a.card_click(x+w-1, mid);
            assert!(matches!(rx.try_recv(),Ok(Cmd::Seek(k,frac,_)) if k.matches(&a.snap) && frac==1.0));
            assert_eq!(a.snap.pos_ms,90_000,"the click alone is not a provider observation");
            let mut observed=a.snap.clone(); observed.pos_ms=observed.dur_ms;
            a.on_snapshot(observed);
            assert_eq!(a.snap.pos_ms, a.snap.dur_ms);
            a.render_card();
            a.card_click(x, mid);
            assert!(matches!(rx.try_recv(),Ok(Cmd::Seek(k,frac,_)) if k.matches(&a.snap) && frac==0.0));
            assert_eq!(a.snap.pos_ms,180_000,"the requested beginning is not yet confirmed");
            let mut observed=a.snap.clone(); observed.pos_ms=0;
            a.on_snapshot(observed);
            assert_eq!(a.snap.pos_ms, 0);
            assert!(rx.try_recv().is_err(),"one seek per click");
            a.snap.dur_ms = 0;
            a.render_card();
            assert!(!a.card_hits.iter().any(|r| r.4 == Hit::Seek));
        }
    }

    #[test]
    fn hovering_the_timeline_adds_a_thumb_at_the_current_position() {
        let mut a = app();
        a.snap.dur_ms = 60_000;
        a.snap.pos_ms = 30_000;
        a.render_card();
        let before = a.card_buf.as_ref().unwrap().clone();
        a.card_hover = Some(Hit::Seek);
        a.render_card();
        let after = a.card_buf.as_ref().unwrap();
        let &(x,y,width,height,_) = a.card_hits.iter().find(|r| r.4 == Hit::Seek).unwrap();
        let center = x + width/2;
        assert!((y..y+height).any(|yy| (center-5..=center+5).any(|xx| {
            let index = (yy*after.w + xx) as usize;
            before.px[index] != after.px[index]
        })));
    }

    #[test]
    fn lyric_ink_gap_matrix(){
        text_fonts::initialize();
        let mut errors=vec![];
        for h in [40,48,60,72,96] {for face in [0,2,4] {for size in [9,10] {
            for (lang,phrase) in [("ja","空が青いってどうやって"),("zh","夜晚的城市亮起来"),("ru","Громче звучит город"),("en","City lights are shining")] {
                for mode in 0..3 {
                    let mut a=app();
                    a.strip_h=h;a.scale=h as f32/48.;
                    a.set.lyric_style=3;a.set.text_font=face;a.set.text_size=size;a.set.text_mode=3;
                    a.set.ambient=0;a.set.eq=false;a.set.cover=false;a.set.pause_slide=false;
                    a.set.dual=mode==2;a.set.upcoming=u32::from(mode==1);
                    a.snap.playing=true;a.snap.dur_ms=12000;a.snap.pos_ms=1810;a.snap_at=Instant::now();
                    a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(&format!("[00:00]<00:00>{phrase}<00:02.30>\n[00:03]歌の続きはここから\n[00:06]")))));
                    if mode==2 {a.set.translation.mode=1;a.subtitle=Some(Arc::new(lyrics::parse_lrc("[00:00]Как объяснить, что небо голубое?\n[00:03]Тише\n[00:06]")));}
                    let b=a.render_strip();
                    if lang=="ja" && face==2 && size==9 && h==48 {
                        if let Some(dir)=std::env::var_os("WAVEBAR_QA_DIR"){save(std::path::PathBuf::from(dir).join(format!("japanese-{mode}.bmp")),&b);}
                    }
                    let mut rows=b.px.chunks_exact(b.w as usize).map(|row|{
                        let visible=|v:&u32| v>>24>=80;
                        if row.split(|v|!visible(v)).any(|run|run.len()>h as usize/2){2}else{u8::from(row.iter().any(visible))}
                    }).collect::<Vec<_>>();
                    let bottom=rows.iter().rposition(|v|*v==2).expect("line missing");
                    let mut top=bottom;
                    while top>0 && rows[top-1]==2 {top-=1;}
                    rows[top..=bottom].fill(0);
                    let before=top-1-rows[..top].iter().rposition(|v|*v!=0).expect("missing original");
                    let after=rows[bottom+1..].iter().position(|v|*v!=0).unwrap_or(999);
                    if before<1 || (mode!=0 && !(1..100).contains(&after)){errors.push((h,face,size,lang,mode,before,after));}
                }
            }
        }}}
        assert!(errors.is_empty(),"{} failures {:?}",errors.len(),&errors[..errors.len().min(10)]);
    }
    #[test]
    fn underline_spacing_in_preview_and_taskbar() {
        text_fonts::initialize();
        let mut settings = Settings::default();
        settings.lyric_style = 3;
        settings.upcoming = 1;
        settings.text_size = 9;
        settings.ambient = 0;
        settings.eq = false;
        settings.cover = false;
        settings.pause_slide = false;
        let mut preview = SettingsPreview::new();
        preview.app.scale = 2.;
        preview.app.strip_h = 96;
        let mut failures = Vec::new();
        for (name,dual,strip_h) in [("preview",false,96),("taskbar",false,48),("translation",true,48),
            ("compact",false,40),("large",false,60),("scaled",true,72),("double",false,96)] {
            let mut a = app();
            a.strip_h=strip_h;
            a.scale=strip_h as f32/48.;
            a.set = settings;
            a.snap.playing=true;
            a.snap.dur_ms=12000;
            a.snap.pos_ms=1810;
            a.snap_at=Instant::now();
            a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
                "[00:00]<00:00>Ночь <00:01>зажигает <00:02>огни\n[00:03]Громче звучит город!\n[00:06]"
            ))));
            if dual {
                a.set.dual=true;
                a.set.upcoming=0;
                a.set.translation.mode=1;
                a.subtitle=Some(Arc::new(lyrics::parse_lrc("[00:00]И через мгновение мы исчезнем.\n[00:03]Тише\n[00:06]")));
            }
            let (frame,renderer) = if name=="preview" {
                (preview.render(settings,1.81,6),&preview.app)
            } else {
                (a.render_strip(),&a)
            };
            assert!(renderer.live_word() && renderer.hint_cover.is_some(),"{name}");
            let (w,h)=(frame.w,frame.h);
            if let Some(dir)=std::env::var_os("WAVEBAR_QA_DIR") {
                save(std::path::PathBuf::from(dir).join(format!("underline-{name}.bmp")),&frame);
            }
            // Underline is a continuous horizontal stroke, much longer than letter strokes.
            // Use one opacity cutoff for both edges so the stroke's antialiased
            // fringe at fractional offsets isn't counted as the next lyric.
            let visible = |p:&u32| p>>24>=80;
            let line=frame.px.chunks_exact(w as usize).rposition(|row| {
                row.split(|p|!visible(p)).any(|run|run.len()>h as usize/2)
            }).expect("active underline") as i32;
            let start=frame.px.chunks_exact(w as usize).enumerate().skip(line as usize+1)
                .find(|(_,row)|row.iter().any(visible)).expect("visible second row").0 as i32;
            let gap = start-line-1;
            eprintln!("{name} h={h} underline={line} next={start} gap={gap}");
            if gap<2 { failures.push((name,gap)); }
        }
        assert!(failures.is_empty(),"need two clear pixels before the lower text: {failures:?}");
    }

    #[test]
    fn card_badges_always_retry_only_the_displayed_recording() {
        let mut a=app();
        a.set.text_mode=3; a.set.show_text=true; a.set.local_only=false;
        a.set.translation.mode=1; a.set.sync_mode=0;
        a.set.song_key=Some(27); a.card_song=Some(27);
        a.card_hits=vec![(0,0,20,20,Hit::SyncInfo),(24,0,20,20,Hit::TranslationInfo)];
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc("[00:01]Only a line"))));
        assert_eq!(a.card_sync_state(),None);
        assert!(a.card_click(2,2).is_none());
        let word=Arc::new(lyrics::parse_lrc("[00:01]<00:01>Morning <00:02>comes"));
        assert!(word.has_words());
        a.lookup=Some(lyrics::Lookup::Synced(word.clone()));
        assert_eq!(a.card_sync_state(),Some(1));
        assert!(matches!(a.card_click(2,2),Some(CardAction::RetryWords(27))));
        a.set.sync_mode=2;
        assert_eq!(a.card_sync_state(),Some(1));
        assert!(matches!(a.card_click(2,2),Some(CardAction::RetryWords(27))));
        a.sync_searching=true;
        assert_eq!(a.card_sync_state(),Some(0));
        assert!(a.card_click(2,2).is_none());
        a.sync_searching=false;
        let mut translated=lyrics::parse_lrc("[00:01]Наступает утро");
        translated.translated_by=Some("test");
        let tr=Arc::new(translated);
        a.set.dual=true; a.subtitle=Some(tr.clone());
        assert_eq!(a.card_translation_state(),Some(1));
        assert!(matches!(a.card_click(26,2),Some(CardAction::RetryTranslation(27))));
        a.set.dual=false; a.subtitle=None;
        let mut timed_translation=lyrics::parse_lrc("[00:01]<00:01>Translated <00:02>words");
        timed_translation.translated_by=Some("test");
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(timed_translation)));
        LAST_LOOKUP.with(|v|*v.borrow_mut()=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc("[00:01]Only a line")))));
        assert_eq!(a.card_sync_state(),None); // translation-only marks are not the original
        assert!(a.card_click(2,2).is_none());
        a.lookup=Some(lyrics::Lookup::Synced(tr));
        LAST_LOOKUP.with(|v|*v.borrow_mut()=Some(lyrics::Lookup::Synced(word)));
        assert_eq!(a.card_sync_state(),Some(1)); // actual words belong to the original
        assert!(matches!(a.card_click(26,2),Some(CardAction::RetryTranslation(27))));
        a.set.song_key=Some(28);
        assert!(a.card_click(2,2).is_none() && a.card_click(26,2).is_none());
        a.set.local_only=true;
        assert_eq!(a.card_translation_state(),None);
        a.set.show_text=false;
        assert_eq!(a.card_sync_state(),None);
        LAST_LOOKUP.with(|v|v.borrow_mut().take());
    }

    #[test]
    fn verification_restores_only_requested_translation(){
        let mut a=app();a.set.text_mode=3;a.set.show_text=true;a.snap.has_session=true;
        let l=Arc::new(lyrics::parse_lrc("[00:01]明日は雨です"));
        let mut translated=lyrics::parse_lrc("[00:01]Завтра дождь");
        translated.translated_by=Some("test");
        let tr=Arc::new(translated);
        a.set.translation.mode=0;
        assert!(!a.repair_translation(&l,&tr));
        a.set.translation.mode=2;a.set.dual=true;a.set.local_only=true;
        assert!(!a.repair_translation(&l,&tr));
        a.set.local_only=false;
        assert!(a.repair_translation(&l,&tr));
        assert!(!a.repair_translation(&l,&tr));
        a.subtitle=None;
        assert!(a.repair_translation(&l,&tr));
        a.set.dual=false;
        assert!(a.repair_translation(&l,&tr));
        assert!(a.subtitle.is_none());
        assert!(!a.repair_translation(&l,&tr));
    }
    #[test]
    fn simultaneous_translation_preserves_original_word_timing() {
        let mut a=app();
        a.set.text_mode=3; a.set.sync_mode=0; a.set.translation.mode=1; a.set.dual=true; a.set.upcoming=0;
        a.snap.has_session=true;a.snap.dur_ms=12000;
        let l=lyrics::parse_lrc("[00:01]<00:01>First <00:02>light\n[00:04]<00:04>Second <00:05>line");
        let mut t=lyrics::parse_lrc("[00:01]Первый свет\n[00:04]Вторая строка");
        t.translated_by=Some("test");
        LAST_LOOKUP.with(|v|*v.borrow_mut()=Some(lyrics::Lookup::Synced(Arc::new(l))));
        a.install_view(lyrics::Lookup::Synced(Arc::new(t)));
        for (pos,english,ru) in [(1500,"First light","Первый свет"),(4100,"Second line","Вторая строка"),(1200,"First light","Первый свет")] {
            let (line,cue,lower)=a.current_lyric(pos);
            assert_eq!(line,Some(english));assert!(cue.unwrap().word.is_some());
            assert_eq!(lower.unwrap().0,ru);
        }
        LAST_LOOKUP.with(|v|v.borrow_mut().take());
        a.set.text_color=3;a.set.text_rgb=0;assert_eq!(a.text_colour(),(0,0,0));
        assert_eq!((default_anchor(19045),default_anchor(22621)),(2,1));
    }
    #[test]
    fn shuffle_on_card_without_lyrics_still_targets_rendered_track(){
        let mut a=app();
        a.snap.title="First Light".into();
        a.snap.artist="Coastal".into();
        a.snap.source="Spotify.exe".into();
        a.set.song_key=Some(42);a.set.text_mode=0;
        let (tx,rx)=channel();
        a.tx=Some(Arc::new(tx));
        a.render_card();
        let &(x,y,w,h,_)=a.card_hits.iter().find(|r|r.4==Hit::Shuffle).unwrap();
        a.card_click(x+w/2,y+h/2);
        assert!(matches!(rx.try_recv(),Ok(Cmd::Shuffle(track,_)) if track.source=="Spotify.exe" && track.title=="First Light" && track.artist=="Coastal"));
        a.set.song_key=Some(43);
        a.card_click(x+w/2,y+h/2);
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn shuffle_duplicate_release_is_consumed_but_new_press_dispatches_once() {
        let mut a=app();a.snap.title="First Light".into();a.snap.artist="Coastal".into();
        a.snap.source="Spotify.exe".into();a.snap.shuffle_session=8;a.set.song_key=Some(42);a.set.text_mode=0;
        let (tx,rx)=channel();a.tx=Some(Arc::new(tx));a.render_card();
        let &(x,y,w,h,_)=a.card_hits.iter().find(|r|r.4==Hit::Shuffle).unwrap();let(x,y)=(x+w/2,y+h/2);
        let release=|a:&mut App|{let pressed=a.release_button();if pressed==Some(Hit::Shuffle)&&pressed==a.card_hit(x,y).map(|p|p.0){a.card_click(x,y);}};
        assert!(a.start_card_input(x,y));release(&mut a);release(&mut a);
        assert!(matches!(rx.try_recv(),Ok(Cmd::Shuffle(track,_)) if track.matches(&a.snap)));
        assert!(rx.try_recv().is_err(),"duplicate release dispatched again");
        assert!(a.start_card_input(x,y));release(&mut a);
        assert!(matches!(rx.try_recv(),Ok(Cmd::Shuffle(track,_)) if track.matches(&a.snap)));
        assert!(rx.try_recv().is_err(),"distinct press must dispatch exactly once");
    }
    #[test]
    fn shuffle_held_press_never_moves_to_replacement_session_or_recording() {
        let mut a=app();a.snap.title="First Light".into();a.snap.artist="Coastal".into();a.snap.album="Original".into();
        a.snap.source="Spotify.exe".into();a.snap.shuffle_session=8;a.set.song_key=Some(42);a.set.text_mode=0;
        let (tx,rx)=channel();a.tx=Some(Arc::new(tx));a.render_card();
        let &(x,y,w,h,_)=a.card_hits.iter().find(|r|r.4==Hit::Shuffle).unwrap();let(x,y)=(x+w/2,y+h/2);
        let release=|a:&mut App|{let pressed=a.release_button();if pressed==Some(Hit::Shuffle)&&pressed==a.card_hit(x,y).map(|p|p.0){a.card_click(x,y);}};
        assert!(a.start_card_input(x,y));
        let mut next=a.snap.clone();next.shuffle_session=9; // same AUMID/title/artist, new identity
        a.on_snapshot(next);a.render_card();
        assert!(a.card_shuffle_command().is_some(),"new rendered route independently actionable");
        assert!(a.card_hit(x,y).map(|p|p.0)==Some(Hit::Shuffle));
        release(&mut a);
        assert!(!rx.try_iter().any(|cmd|matches!(cmd,Cmd::Shuffle(..))),"old held press dispatched to replacement session");
        assert!(a.start_card_input(x,y));release(&mut a);
        assert!(rx.try_iter().any(|cmd|matches!(cmd,Cmd::Shuffle(track,_) if track.matches(&a.snap))),"fresh replacement press must work");
        assert!(a.start_card_input(x,y));let mut other=a.snap.clone();other.album="Live".into();
        a.on_snapshot(other);a.render_card();release(&mut a);
        assert!(!rx.try_iter().any(|cmd|matches!(cmd,Cmd::Shuffle(..))),"old held press dispatched to different recording");
    }
    #[test]
    fn shuffle_stale_render_at_press_never_targets_new_frame() {
        let mut a=app();a.snap.title="First Light".into();a.snap.artist="Coastal".into();
        a.snap.source="Spotify.exe".into();a.snap.shuffle_session=8;a.set.song_key=Some(42);a.set.text_mode=0;
        let (tx,rx)=channel();a.tx=Some(Arc::new(tx));a.render_card();
        let &(x,y,w,h,_)=a.card_hits.iter().find(|r|r.4==Hit::Shuffle).unwrap();let(x,y)=(x+w/2,y+h/2);
        let mut next=a.snap.clone();next.shuffle_session=9;a.on_snapshot(next); // old rendered hits, new snapshot
        a.start_card_input(x,y);a.render_card();
        let pressed=a.release_button();if pressed==Some(Hit::Shuffle)&&pressed==a.card_hit(x,y).map(|p|p.0){a.card_click(x,y);}
        assert!(!rx.try_iter().any(|cmd|matches!(cmd,Cmd::Shuffle(..))),"mouse-down on stale rendered route must not dispatch to a new frame");
        assert!(a.start_card_input(x,y));assert!(a.release_button()==Some(Hit::Shuffle));a.card_click(x,y);
        assert!(rx.try_iter().any(|cmd|matches!(cmd,Cmd::Shuffle(track,_) if track.matches(&a.snap))));
    }
    #[test]
    fn card_album_and_player_switches_preserve_the_control_geometry() {
        let mut a = app();
        a.set.text_mode=3;
        a.set.song_key=Some(42);
        a.snap.dur_ms=120_000;
        a.card_volume=Some(40);
        let geometry = |a: &App| {
            let b=a.card_buf.as_ref().unwrap();
            let mut hits=vec![(0,0,b.w,b.h)];
            for hit in [Hit::Prev,Hit::Toggle,Hit::Next,Hit::Copy,Hit::Later,Hit::Earlier,Hit::Source,Hit::Mute,Hit::Volume] {
                let &(x,y,w,h,_)=a.card_hits.iter().find(|r| r.4==hit).unwrap();
                hits.push((x,y,w,h));
            }
            hits
        };
        for scale in [0.75,1.0,1.25,1.5,2.0] {
            a.scale=scale;
            a.snap.source="Spotify.exe".into();
            a.snap.title="Music".into();
            a.snap.album="Music".into();
            a.render_card();
            let before=geometry(&a);
            let centers = [1,2,3].map(|i| before[i].0 + before[i].2/2);
            assert_eq!(centers[1]-centers[0], centers[2]-centers[1]);
            let shuffle=a.card_hits.iter().find(|r|r.4==Hit::Shuffle).unwrap();
            // The approved playback centre belongs to the whole card, not
            // the remaining space after the optional shuffle/copy buttons.
            assert_eq!(before[2].0 * 2 + before[2].2, before[0].2);
            assert!(before[3].0+before[3].2<=shuffle.0);
            assert_eq!(shuffle.0+shuffle.2+a.px(5.),before[4].0);
            let header = |a: &App| {
                let b = a.card_buf.as_ref().unwrap();
                b.px[..(before[2].1*b.w) as usize].to_vec()
            };
            let initial = header(&a);
            a.card_hover=Some(Hit::Copy);
            a.render_card();
            assert_eq!(header(&a),initial,"copy hover moved the header");
            a.copy_feedback=Some((true, Instant::now()));
            a.render_card();
            assert_eq!(header(&a),initial,"copy feedback moved the header");
            a.copy_feedback=None;
            a.card_hover=None;
            let &(sx,sy,sw,sh,_) = a.card_hits.iter().find(|r|r.4==Hit::Source).unwrap();
            assert!(matches!(a.card_click(sx+sw/2,sy+sh/2),Some(CardAction::OpenPlayer)));
            a.snap.album="A different album with an unusually long name in brackets (extended recording)".into();
            a.snap.source="Yandex Music.exe".into();
            a.render_card();
            assert_eq!(geometry(&a),before);
            let (x,_,w,_)=before[7];
            assert!((2*x+w-before[0].2).abs()<=1);
        }
    }
    #[test]
    fn pause_slides_the_text_without_greying_it_and_resume_reverses_it() {
        let mut a=app();
        a.snap.playing=true;
        let full_color=a.text_colour();
        a.snap.playing=false;
        assert_eq!(a.text_colour(),full_color);
        a.sync_text_motion();
        assert_eq!(a.text_target,0.0);
        assert_eq!(a.text_visibility,1.0);
        a.text_motion=Some((1.0,Instant::now()-Duration::from_secs(1)));
        a.sync_text_motion();
        assert_eq!(a.text_visibility,0.0);
        assert!(a.text_motion.is_none());
        a.snap.playing=true;
        a.sync_text_motion();
        assert_eq!(a.text_target,1.0);
        assert_eq!(a.text_visibility,0.0);
        a.text_motion=Some((0.0,Instant::now()-Duration::from_secs(1)));
        a.sync_text_motion();
        assert_eq!(a.text_visibility,1.0);
        assert_eq!(a.text_colour(),full_color);
    }

    #[test]
    fn changing_the_font_rebuilds_glyphs_and_card_metadata_without_changing_the_track() {
        let mut a=app();a.snap.title="Ночной город · iii WWW".into();a.update_text();a.ensure_covers();
        let first=a.text_cover.as_ref().unwrap();
        let before=(first.w,first.a.clone());
        a.render_card();let before_card=a.card_buf.as_ref().unwrap().px.clone();
        let fonts=text_fonts::catalog();
        let selected=fonts.iter().find(|entry|entry.0==8)
            .or_else(||fonts.iter().find(|entry|entry.0==2)).expect("A Windows text face").0;
        a.set.text_font=selected;a.ensure_covers();
        let after=a.text_cover.as_ref().unwrap();
        assert_ne!(before,(after.w,after.a.clone()));
        a.render_card();assert_ne!(before_card,a.card_buf.as_ref().unwrap().px);
        assert_eq!(a.snap.title,"Ночной город · iii WWW");
        assert_eq!(a.snap.artist,"Artist");
    }

    #[test]
    fn copy_button_remains_available_without_playback_buttons_and_has_no_overlapping_targets() {
        for scale in [0.75,1.0,1.25,1.5,2.0] {for buttons in [false,true] {for duration in [0,244000] {
            let mut a=app();a.scale=scale;a.set.card_buttons=buttons;a.snap.dur_ms=duration;a.render_card();
            let copy=a.card_hits.iter().find(|entry|entry.4==Hit::Copy).unwrap();
            let b=a.card_buf.as_ref().unwrap();
            assert!(copy.0>=0&&copy.1>=0&&copy.0+copy.2<=b.w&&copy.1+copy.3<=b.h);
            assert_eq!(a.card_hits.iter().filter(|entry|entry.4==Hit::Copy).count(),1);
            for other in a.card_hits.iter().filter(|entry|entry.4!=Hit::Copy) {
                assert!(copy.0+copy.2<=other.0||other.0+other.2<=copy.0||copy.1+copy.3<=other.1||other.1+other.3<=copy.1);
            }
            assert_eq!(a.card_hits.iter().any(|entry|entry.4==Hit::Toggle),buttons);
        }}}
        let mut a=app();a.snap.has_session=false;a.render_card();
        assert!(!a.card_hits.iter().any(|entry|entry.4==Hit::Copy));
    }

    #[test]
    fn copy_feedback_expires_even_when_the_track_is_paused() {
        let mut a=app();a.snap.playing=false;a.copy_feedback=Some((true,Instant::now()-Duration::from_secs(2)));
        a.card_dirty=false;a.hover_tick();assert!(a.copy_feedback.is_none());assert!(a.card_dirty);
    }

    pub(super) fn save(path:std::path::PathBuf,b:&Buf) {
            let count=(b.w*b.h*4) as u32;let mut file=Vec::new();
            file.extend_from_slice(b"BM");file.extend_from_slice(&(54+count).to_le_bytes());file.extend_from_slice(&[0;4]);file.extend_from_slice(&54u32.to_le_bytes());
            file.extend_from_slice(&40u32.to_le_bytes());file.extend_from_slice(&b.w.to_le_bytes());file.extend_from_slice(&(-b.h).to_le_bytes());
            file.extend_from_slice(&1u16.to_le_bytes());file.extend_from_slice(&32u16.to_le_bytes());file.extend_from_slice(&0u32.to_le_bytes());
            file.extend_from_slice(&count.to_le_bytes());file.extend_from_slice(&[0;16]);
            for pixel in &b.px {let a=pixel>>24;let inv=255-a;let r=((pixel>>16)&255)+12*inv/255;let g=((pixel>>8)&255)+15*inv/255;let blue=(pixel&255)+24*inv/255;file.extend_from_slice(&(0xff000000|(r.min(255)<<16)|(g.min(255)<<8)|blue.min(255)).to_le_bytes());}
            std::fs::write(path,file).unwrap();
        }

    #[test]
    #[ignore="Writes local render samples only when explicitly requested"]
    fn export_render_samples() {
        let directory=std::path::PathBuf::from(std::env::var("WAVEBAR_QA_DIR").expect("WAVEBAR_QA_DIR"));
        println!("Available fonts: {:?}",text_fonts::catalog());
        std::fs::write(directory.join("font-notices.txt"),format!("\u{feff}{}",text_fonts::license_text())).unwrap();
        text_fonts::initialize();

        let mut card = SettingsPreview::new().app;
        LANG.store(2, Ordering::Relaxed);
        card.set.card_progress = true;
        card.set.card_buttons = true;
        card.set.text_mode = 3;
        card.set.show_text = true;
        card.set.song_key = timing::key(&card.snap);
        card.set.song_offset = 200;
        card.card_volume = Some(68);
        card.snap.pos_ms = 41_000;
        card.snap.source = "Spotify.exe".into();
        card.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:01]<00:01>Ночь <00:02>зажигает <00:03>огни"
        ))));
        for (case, local, lookup) in [
            ("timing", false, card.lookup.clone()),
            ("missing", false, Some(lyrics::Lookup::NotFound)),
            ("local", true, Some(lyrics::Lookup::NotFound)),
        ] {
            card.set.local_only = local;
            card.lookup = lookup;
            card.render_card();
            save(directory.join(format!("music-card-{case}.bmp")), card.card_buf.as_ref().unwrap());
        }

        card.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc("[00:01]歌詞"))));
        card.set.local_only = false;
        card.snap.title = "弥渡山歌 (Midu Echoing)".into();
        card.snap.artist = "YANGYINYUE".into();
        card.snap.album = card.snap.title.clone();
        card.set.song_key = timing::key(&card.snap);
        card.set.text_font = 24;
        card.card_volume = Some(50);
        card.render_card();
        save(directory.join("music-card-japanese.bmp"), card.card_buf.as_ref().unwrap());

        for (case,title,artist,album,font) in [
            ("yuika","かわいくない","『ユイカ』","",24),
            ("toc","Toc toc","Patrick Sébastien","Ça va bouger !",22),
            ("natori","ラブソング","natori","劇場",24),
            ("natori-rubik","ラブソング","natori","劇場",22),
            ("natori-comfortaa","ラブソング","natori","劇場",23),
        ] {
            card.set.text_font=font;
            card.snap.title=title.into();
            card.snap.artist=artist.into();
            card.snap.album=album.into();
            card.set.song_key=timing::key(&card.snap);
            card.render_card();
            save(directory.join(format!("music-card-{case}.bmp")),card.card_buf.as_ref().unwrap());
        }
        card.set.text_font=24;
        card.snap.title = "танцор".into();
        card.snap.artist = "madk1d".into();
        card.snap.album = "sexyswag".into();
        card.snap.pos_ms=71_000;
        card.snap.dur_ms=88_000;
        card.snap.playing=false;
        card.set.song_offset=0;
        card.lookup=Some(lyrics::Lookup::Unavailable);
        card.render_card();
        save(directory.join("music-card-short.bmp"),card.card_buf.as_ref().unwrap());
        if std::env::var_os("WAVEBAR_QA_CARD_DRAG").is_some() {
            card.volume = volume::Controller::simulated(50);
            for (index, hit) in [Hit::Seek, Hit::Volume].into_iter().enumerate() {
                let &(x,y,w,h,_) = card.card_hits.iter().find(|r| r.4 == hit).unwrap();
                let start = if hit == Hit::Seek { card.fraction() } else { 0.5 };
                let point = |p:f32| x + ((w-1) as f32 * p).round() as i32;
                for frame in 0..60 {
                    let t = (frame as f32 - 6.)/36.;
                    let pos = start + (0.12 - start) * (t*2.).clamp(0.,1.)
                        + (start-0.12) * (t*2.-1.).clamp(0.,1.);
                    if frame == 6 { assert!(card.start_card_input(point(pos),y+h/2)); }
                    if (7..=42).contains(&frame) { card.drag_card_to(point(pos),frame==42); }
                    for _ in 0..4 { card.animate_card_thumb(0.01); }
                    card.render_card();
                    save(directory.join(format!("drag-{:03}.bmp",60*index+frame)),card.card_buf.as_ref().unwrap());
                }
                assert!(card.card_slider.is_none());
            }
        }
        card.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc("[00:01]歌詞"))));
        card.snap.pos_ms=41_000;
        card.snap.dur_ms=244_000;
        card.snap.playing=true;
        card.snap.title = "ふわり - feat. MIMI,可不,初音ミク".into();
        card.snap.artist = "Loveit Core".into();
        card.snap.album = "ふわり (feat. MIMI,可不,初音ミク)".into();
        card.set.song_key = timing::key(&card.snap);
        card.card_hover = Some(Hit::Copy);
        card.render_card();
        save(directory.join("music-card-credits.bmp"), card.card_buf.as_ref().unwrap());
        card.card_hover = None;

        card.snap.source = "Yandex Music.exe".into();
        card.snap.title = "ReI".into();
        card.snap.artist = "THE ORAL CIGARETTES".into();
        card.snap.album = "Kisses and Kills".into();
        card.set.song_key = timing::key(&card.snap);
        card.card_volume = Some(40);
        card.render_card();
        save(directory.join("music-card-yandex.bmp"),card.card_buf.as_ref().unwrap());

        let mut entrance = SettingsPreview::new();
        let settings = Settings { text_mode: 3, line_motion: 0, ..Settings::default() };
        for (case, seconds, enabled) in [
            ("before", 0.3, true), ("muted", 1.7, true), ("sung", 2.7, true), ("disabled", 1.7, false)
        ] {
            let frame = entrance.render(Settings { entrance_hint: enabled, ..settings }, seconds, PREVIEW_ENTRANCE);
            save(directory.join(format!("entrance-{case}.bmp")), &frame);
        }

        let mut sample=app();
        sample.set.layout.anchor=1;
        sample.taskbar.as_mut().unwrap().start_left=Some(620);
        sample.set.text_mode=0;sample.set.auto_width=true;sample.set.pause_slide=false;
        sample.set.ambient=7;sample.set.bg_size=3;sample.set.bg_density=3;
        sample.set.text_size=9;sample.set.text_weight=2;sample.set.plate=false;
        sample.snap.artist="Justice".into();
        sample.snap.title="Flower In A Hurricane (feat. Tame Impala, SZA, King Gizzard & The Lizard Wizard) - From ATM".into();
        sample.update_text();
        sample.set.fx.iter_mut().for_each(|f| f.effect=textfx::NONE);
        save(directory.join("title-limit.bmp"),&sample.frame());
        sample.set.text_mode=3;sample.set.upcoming=1;
        sample.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:01]<00:01>Ночь <00:02>зажигает <00:03>огни\n[00:03.8]\n[00:04]Громче звучит город"
        ))));
        sample.snap.pos_ms=3270;sample.width_now=0.;sample.width_tween=None;
        save(directory.join("next-line.bmp"),&sample.frame());
        sample.set.ambient=0;
        sample.set.plate=true;
        sample.set.ring=false;sample.set.cover_shape=1;sample.set.cover_fx=1;
        sample.snap.art=Some(brand_art());
        for i in 0..=14 {
            sample.ambient_time=i as f32*0.02;
            sample.snap.pos_ms=3720+i*20;
            save(directory.join(format!("roll-{i:02}.bmp")),&sample.frame());
        }
        sample.set.lyric_style=4;
        sample.set.ink_mode=3;
        sample.set.ink_strength=2;
        sample.snap.playing=true;
        for i in 1..=6 {
            sample.set.cover_fx=i;sample.ambient_time=0.45;
            sample.snap.pos_ms=2600;sample.snap_at=Instant::now();
            save(directory.join(format!("cover-{i}.bmp")),&sample.frame());
        }
        sample.set.line_motion=4;
        sample.set.ink_mode=0;
        for (i,pos) in [1200,1830,2490,2890,3100,3800,3930,4010].into_iter().enumerate() {
            sample.snap.pos_ms=pos;sample.snap_at=Instant::now();
            save(directory.join(format!("flow-{i}.bmp")),&sample.frame());
        }
        sample.set.queue_mode=1;
        sample.next_teaser=Some("Далее · Исполнитель — Песня".into());
        save(directory.join("teaser.bmp"),&sample.frame());
        let mut regression = app();
        regression.set.text_mode = 3;
        regression.set.strip_theme = 7;
        regression.set.custom_color = 0x30291f;
        regression.set.custom_color_end = 0x423626;
        regression.set.text_font = 22;
        regression.set.text_size = 9;
        regression.set.text_weight = 2;
        regression.snap.playing = true;
        regression.strip_h = 64;
        regression.lookup = Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[Chorus]\n[00:00]<00:00>you <00:00.25>ain't <00:01>last <00:02>that <00:03>long<00:04>"
        ))));
        regression.demo_level = Some(0.9);
        for style in 0..word_effect::STYLES.len() as u32 {
            regression.set.lyric_style = style;
            for (name, pos) in [("last", 1190), ("long", 3190)] {
                regression.snap_at = Instant::now();
                regression.snap.pos_ms = pos;
                let frame = regression.render_strip();
                save(directory.join(format!("sync-{style}-{name}.bmp")), &frame);
            }
        }
        if std::env::var_os("WAVEBAR_QA_ANIMATION").is_some() {
            let mut demo = SettingsPreview::new();
            demo.app.scale = 2.0;
            demo.app.strip_h = 96;
            for n in 0..150 {
                let frame = demo.render(Settings {text_font:22, text_size:3, ..Settings::default()}, n as f32 / 25.0, 6);
                save(directory.join(format!("live-frame-{n:03}.bmp")), &frame);
            }
        }
        let mut preview = SettingsPreview::new();
        for theme in [1, 4] {
            let settings = Settings { strip_theme: theme, ..Settings::default() };
            for (name, phase) in [("verse", 0.91), ("chorus", 3.24), ("emphasis", 4.35)] {
                let b = preview.render(settings, phase, 6);
                save(directory.join(format!("live-{theme}-{name}.bmp")), &b);
            }
        }
        for holiday in 2..=5 {
            let mut view=SettingsPreview::new();view.app.scale=2.;view.app.strip_h=96;
            let demo=Settings{holiday,bg_brightness:3,bg_density:2,cover_fx:1,cover_shape:1,
                ring:false,text_font:22,text_size:4,..Default::default()};
            save(directory.join(format!("holiday-{holiday}.bmp")),&view.render(demo,3.4,6));
        }
        for &(id,_) in &effects::AMBIENT[1..] {
            let mut view=SettingsPreview::new();
            view.app.scale=2.;
            view.app.strip_h=96;
            let demo=Settings{ambient:id,bg_brightness:3,bg_density:2,cover_fx:1,cover_shape:1,
                ring:false,text_font:28,text_size:2,bg_color:if id==9 {3} else {0},..Default::default()};
            save(directory.join(format!("effect-{id}.bmp")),&view.render(demo,3.4,6));
        }
        for (name,id) in [("segoe",0),("montserrat",21),("rubik",22),("comfortaa",23),("unbounded",24),("exo2",25),("nunito",26),("monocraft",28),("pixelify",29),("geologica",30),("russoone",31)] {
            let mut a=app();a.snap.playing=true;a.snap.art=Some(brand_art());a.snap.title="Ночной город".into();a.snap.artist="M83".into();
            a.snap.dur_ms=244000;a.set.text_font=id;a.update_text();a.ensure_covers();
            for segment in &mut a.segs {segment.start=Instant::now()-Duration::from_secs(3);}
            save(directory.join(format!("strip-{name}.bmp")),&a.render_strip());
            a.render_card();save(directory.join(format!("card-{name}.bmp")),a.card_buf.as_ref().unwrap());
        }
    }
}


#[test]
fn nested_display_notifications_wait_for_the_next_tick(){
    APPS.with(|apps|{
        let _outer=apps.borrow_mut();
        refresh_displays(HWND::default());
        refresh_clock();
        refresh_lyrics_request();
        settings_window::refresh();
    });
}
