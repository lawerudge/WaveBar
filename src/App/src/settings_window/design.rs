//! Shared native rendering for the settings window. The player keeps its own fonts.
use super::*;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

// Owner-drawn buttons otherwise lose every second click in a burst.
unsafe extern "system" fn button_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if let Some(result)=sidebar::handle(hwnd,msg,wp){return result}
    if msg == WM_NCDESTROY {
        let _ = RemoveWindowSubclass(hwnd, Some(button_proc), id);
    }
    let msg = if msg == WM_LBUTTONDBLCLK { WM_LBUTTONDOWN } else { msg };
    if msg == WM_LBUTTONDOWN { segments::press(hwnd, true); }
    let result = DefSubclassProc(hwnd, msg, wp, lp);
    if matches!(msg, WM_LBUTTONUP | WM_CANCELMODE | WM_CAPTURECHANGED) {
        segments::press(hwnd, false);
    }
    result
}
pub(super) fn button(hwnd: HWND) {
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(button_proc), 1, 0);
    }
}

const RUBIK: u32 = 22;
pub(super) fn family() -> &'static str {
    match loc::current() {
        6 => "Microsoft YaHei UI",
        7 => "Nirmala UI",
        10 => "Segoe UI",
        _ => text_fonts::fixed_face(RUBIK),
    }
}
pub(super) fn font(px: i32, weight: i32) -> HFONT {
    make_font(px.max(8), weight, family())
}

unsafe fn blend(dc: HDC, area: RECT, surface: &Surface) -> bool {
    let mode = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    GdiAlphaBlend(
        dc, area.left, area.top, surface.w, surface.h, surface.dc, 0, 0, surface.w, surface.h, mode,
    )
    .as_bool()
}

// Large settings labels only. Keep the widget and the animated player on
// their regular 2x path. Bound the scratch surface for unusually wide controls.
fn label_mask(font: HFONT, text: &str, w: i32, h: i32, flags: DRAW_TEXT_FORMAT) -> Vec<u8> {
    if UI_SCALE.with(|s|s.get()) < 1.35 || w*h > 250_000 || !flags.contains(DT_SINGLELINE) {
        return cover(font,text,w,h,flags);
    }
    let Some(large) = mask_font_at(font,3) else {return cover(font,text,w,h,flags)};
    let raw = native_cover(large,text,3*w,3*h,flags);
    del_font(large);
    let stride = 3*w as usize;
    let mut mask = Vec::with_capacity((w*h) as usize);
    for block in raw.chunks_exact(3*stride) {
        for x in (0..stride).step_by(3) {
            let triple = |i:usize| raw_sum(&block[i..i+3]);
            let sum = triple(x)+triple(x+stride)+triple(x+stride*2);
            // Tighten only the partially covered edge. No outline or RGB fringes.
            let a = (sum as i32+4)/9;
            mask.push((a+(a-128)*a*(255-a)/65_536) as u8);
        }
    }
    mask
}

fn raw_sum(t: &[u8]) -> u16 {
    u16::from(t[0])+u16::from(t[1])+u16::from(t[2])
}

pub(super) unsafe fn text(dc: HDC, text: &str, mut rect: RECT, c: Rgb, flags: DRAW_TEXT_FORMAT) {
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    if text.is_empty() || w <= 0 || h <= 0 {
        return;
    }
    let font = HFONT(GetCurrentObject(dc, OBJ_FONT).0);
    if !font.0.is_null() && i64::from(w) * i64::from(h) <= 1_000_000 {
        if let Some(layer) = Surface::new(w, h) {
            #[cfg(test)]
            if flags.contains(DT_SINGLELINE) && std::env::var_os("WAVEBAR_QA_WIDTHS").is_some() {
                let need=mask_text_width(font,text);
                if need>w {eprintln!("overflow {} {} {} {}",loc::current(),need,w,text);}
            }
            let mut mask = label_mask(font, text, w, h, flags);
            // Normalize side bearings of the fallback CJK face in language lists.
            if matches!(text,"中文"|"日本語"|"简体中文"|"简体中文（普通话）") && !flags.contains(DT_CENTER) {
                let width=w as usize;
                let shift=mask.chunks_exact(width).filter_map(|row|row.iter().position(|&a|a>40)).min().unwrap_or(0).saturating_sub(1);
                if shift>0 {
                    for row in mask.chunks_exact_mut(width) {
                        row.copy_within(shift..,0);
                        row[width-shift..].fill(0);
                    }
                }
            }
            for (dst, a) in std::slice::from_raw_parts_mut(layer.bits, mask.len())
                .iter_mut()
                .zip(mask)
            {
                let a = a as u32;
                *dst = (a << 24)
                    | ((c.0 as u32 * a / 255) << 16)
                    | ((c.1 as u32 * a / 255) << 8)
                    | (c.2 as u32 * a / 255);
            }
            if blend(dc, rect, &layer) {
                return;
            }
        }
    }
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, color(c));
    let mut wide: Vec<_> = text.encode_utf16().collect();
    DrawTextW(dc, &mut wide, &mut rect, flags | DT_NOPREFIX);
}

pub(super) unsafe fn surface(dc: HDC, rc: RECT, painter: impl FnOnce(&mut Buf)) {
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 4_000_000 {
        return;
    }
    let Some(s) = Surface::new(w, h) else { return };
    let mut buf = Buf::new(w, h, 0);
    painter(&mut buf);
    std::ptr::copy_nonoverlapping(buf.px.as_ptr(), s.bits, buf.px.len());
    blend(dc, rc, &s);
}

pub(super) unsafe fn box_bg(dc: HDC, rc: RECT, bg: Rgb, border: Rgb, radius: i32) {
    let line = UI_SCALE.with(|v| v.get().round().max(1.) as i32);
    surface(dc, rc, |b| {
        let r = radius.min(b.w.min(b.h) / 2).max(0) as f32;
        b.fill_rr(0, 0, b.w, b.h, r, border, 255);
        if border != bg {
            b.fill_rr(
                line,
                line,
                b.w - 2 * line,
                b.h - 2 * line,
                (r - line as f32).max(0.),
                bg,
                255,
            );
        }
    });
}

pub(super) unsafe fn styled(
    dc: HDC,
    label: &str,
    rc: RECT,
    ink: Rgb,
    flags: DRAW_TEXT_FORMAT,
    size: i32,
    weight: i32,
) {
    let f = font(size, weight);
    let old = SelectObject(dc, HGDIOBJ(f.0));
    label_dc(dc, label, rc, ink, flags);
    SelectObject(dc, old);
    del_font(f);
}

// The outlines are in a 24 x 24 view box. Rounded line ends keep the small
// icons legible at fractional Windows scaling without a dependency on an icon font.
#[derive(Clone, Copy)]
pub(super) enum Icon {
    Lyrics,
    Brush,
    Mic,
    Translate,
    Sliders,
    Games,
    Flask,
    Gear,
    Note,
    Title,
    Artist,
    Picture,
    Widget,
    Card,
    Save,
    Download,
    OpenRelease,
    Chevron(f32),
    Check,
    Warning,
    Minimize,
    Maximize,
    Restore,
    Close,
    InlineRemove,
}
pub(super) unsafe fn icon(dc: HDC, kind: Icon, x: i32, y: i32, size: i32, c: Rgb) {
    use Icon::*;
    let rc = RECT {
        left: x,
        top: y,
        right: x + size,
        bottom: y + size,
    };
    surface(dc, rc, |b| {
        let scale = size as f32 / 24.;
        let thick = if matches!(kind, InlineRemove) { 2.2 } else if matches!(kind, Minimize | Maximize | Restore | Close) {
            1.55
        } else {
            1.9
        };
        let mut line = |x1: f32, y1: f32, x2: f32, y2: f32| {
            // Straight strokes should end on physical pixel boundaries.
            let snap = |p:f32| {if p==12. {return p;} let phase=0.5*((thick*scale).round() as i32 & 1) as f32; ((p*scale-phase).round()+phase)/scale };
            let (x1,x2) = if scale>=1.15 && x1==x2 {(snap(x1),snap(x2))}else{(x1,x2)};
            let (y1,y2) = if scale>=1.15 && y1==y2 {(snap(y1),snap(y2))}else{(y1,y2)};
            let (dx, dy) = (x2 - x1, y2 - y1);
            let d2 = (dx * dx + dy * dy).max(0.0001);
            let r = 0.5 * thick * scale;
            let x0 = ((x1.min(x2) * scale - r - 1.).floor() as i32).max(0);
            let y0 = ((y1.min(y2) * scale - r - 1.).floor() as i32).max(0);
            for j in y0..((y1.max(y2) * scale + r + 1.).ceil() as i32).min(size) {
                for i in x0..((x1.max(x2) * scale + r + 1.).ceil() as i32).min(size) {
                    let u = (i as f32 + 0.5) / scale - x1;
                    let v = (j as f32 + 0.5) / scale - y1;
                    let t = ((u * dx + v * dy) / d2).clamp(0., 1.);
                    let a = ((r + 0.5 - ((u - t * dx).hypot(v - t * dy)) * scale).clamp(0., 1.) * 255.) as u32;
                    let p = &mut b.px[(j * size + i) as usize];
                    if a > *p >> 24 {
                        *p = 0;
                        over(p, c, a);
                    }
                }
            }
        };
        let mut path = |pts: &[(f32, f32)]| {
            for q in pts.windows(2) {
                line(q[0].0, q[0].1, q[1].0, q[1].1);
            }
        };
        let arc = |cx: f32, cy: f32, rx: f32, ry: f32, start: f32, end: f32| -> Vec<(f32, f32)> {
            (0..=24)
                .map(|i| {
                    let t = (start + (end - start) * i as f32 / 24.).to_radians();
                    (cx + rx * t.cos(), cy + ry * t.sin())
                })
                .collect()
        };
        let circle = |x, y, r| arc(x, y, r, r, 0., 360.);
        let rect = |l: f32, t: f32, r: f32, b: f32, rad: f32| {
            let mut pts = vec![];
            for (x, y, start) in [
                (l + rad, t + rad, 180.),
                (r - rad, t + rad, 270.),
                (r - rad, b - rad, 0.),
                (l + rad, b - rad, 90.),
            ] {
                pts.extend(arc(x, y, rad, rad, start, start + 90.));
            }
            pts.push(pts[0]);
            pts
        };
        match kind {
            Warning => {
                path(&[(12.,3.),(22.,20.),(2.,20.),(12.,3.)]);
                path(&[(12.,9.),(12.,13.4)]);
                path(&[(12.,17.),(12.,17.25)]);
            }
            Lyrics => {
                for (i, w) in [18., 13., 8.].into_iter().enumerate() {
                    let y = 4. + i as f32 * 5.;
                    path(&[(2., y), (w, y)]);
                }
                path(&[(18., 18.), (18., 10.), (22., 9.)]);
                path(&arc(15., 18., 3., 2.5, 0., 360.));
            }
            Brush => {
                path(&[(10.,14.),(18.,3.),(20.,2.),(22.,4.),(21.,6.),(13.,16.),(10.,14.)]);
                path(&[(10.,14.),(7.,14.),(5.,17.),(4.,20.),(2.,21.),(7.,21.),(11.,20.),(13.,16.)]);
            }
            Mic => {
                path(&circle(15.5,7.5,5.));
                path(&[(10.5,8.),(3.,18.),(6.,21.),(16.,12.5)]);
                path(&[(4.,20.),(2.,22.)]);
                path(&[(13.,5.),(18.,10.)]);
            }
            Translate => {
                path(&[(2.,5.),(14.,5.)]);
                path(&[(8.,2.),(8.,5.)]);
                path(&[(12.,5.),(10.,10.),(7.,13.),(3.,16.)]);
                path(&[(5.,8.),(7.,11.),(11.,14.)]);
                path(&[(12.,21.),(17.,9.),(22.,21.)]);
                path(&[(14.,17.),(20.,17.)]);
            }
            Sliders => {
                for (x,y) in [(9.,6.),(16.,12.),(7.,18.)] {
                    path(&[(3.,y),(x-2.,y)]);
                    path(&circle(x,y,2.));
                    path(&[(x+2.,y),(21.,y)]);
                }
            }
            Games => {
                path(&[(10.,17.),(4.,17.),(2.,15.),(2.,5.),(4.,3.),(19.,3.),(21.,5.),(21.,9.)]);
                path(&[(8.,17.),(8.,21.)]);
                path(&[(5.,21.),(10.,21.)]);
                path(&[(14.,12.),(19.,12.),(21.,14.),(22.,20.),(21.,21.),(18.,18.),(15.,18.),(12.,21.),(11.,20.),(12.,14.),(14.,12.)]);
                path(&[(14.,15.),(15.,15.)]);
                path(&[(18.5,15.),(19.,15.)]);
            }
            Flask => {
                path(&[(8.,2.),(16.,2.)]);
                path(&[(10.,2.),(10.,9.),(3.,19.),(3.,21.),(5.,22.),(19.,22.),(21.,21.),(21.,19.),(14.,9.),(14.,2.)]);
                path(&[(7.,14.),(17.,14.)]);
                path(&[(10.,18.),(10.3,18.)]);
                path(&[(14.,17.),(14.3,17.)]);
            }
            Gear => {
                path(&circle(12., 12., 3.4));
                let outline: Vec<_> = (0..=48)
                    .map(|i| {
                        let a = (i as f32 * 7.5).to_radians();
                        let r = if matches!(i % 8, 0 | 1 | 7) { 10.3 } else { 8. };
                        (12. + a.cos() * r, 12. + a.sin() * r)
                    })
                    .collect();
                path(&outline);
            }
            Note => {
                path(&[(9., 17.), (9., 5.), (21., 2.), (21., 15.)]);
                path(&[(9., 9.), (21., 6.)]);
                path(&arc(5.8, 17.4, 3.2, 2.7, 0., 360.));
                path(&arc(17.8, 15.2, 3.2, 2.7, 0., 360.));
            }
            Title => {
                path(&[(3., 6.), (3., 3.), (21., 3.), (21., 6.)]);
                path(&[(12., 3.), (12., 21.)]);
                path(&[(8., 21.), (16., 21.)]);
            }
            Artist => {
                path(&circle(12., 7., 4.));
                path(&arc(12., 21., 8., 7., 180., 360.));
            }
            Picture => {
                path(&rect(2., 2., 22., 22., 4.));
                path(&circle(8., 8., 1.9));
                path(&[(3., 18.), (9., 12.), (13., 16.), (17., 12.), (22., 17.)]);
            }
            Widget => {
                path(&rect(2., 4., 22., 20., 2.5));
                path(&[(2., 14.), (22., 14.)]);
                path(&[(5., 17.), (10., 17.)]);
            }
            Card => {
                path(&rect(2., 4., 22., 20., 2.5));
                path(&[(7.,9.),(7.,15.),(11.,12.),(7.,9.)]);
                path(&[(15.,10.),(19.,10.)]);
                path(&[(15.,14.),(18.,14.)]);
            }
            OpenRelease => {
                path(&[(4.,20.),(20.,4.)]);
                path(&[(7.,4.),(20.,4.),(20.,17.)]);
            }
            Download => {
                path(&[(12., 3.), (12., 15.)]);
                path(&[(7., 10.), (12., 15.), (17., 10.)]);
                path(&[(3., 15.), (3., 19.), (4., 20.), (20., 20.), (21., 19.), (21., 15.)]);
            }
            Save => {
                path(&[
                    (4., 3.),
                    (16., 3.),
                    (21., 8.),
                    (21., 21.),
                    (3., 21.),
                    (3., 3.),
                    (4., 3.),
                ]);
                path(&[(8., 3.), (8., 10.), (16., 10.), (16., 3.)]);
                path(&[(7., 21.), (7., 14.), (17., 14.), (17., 21.)]);
            }
            Check => path(&[(3.,12.),(9.,18.),(21.,6.)]),
            Chevron(k) => {
                let (s,c)=(k*std::f32::consts::PI).sin_cos();
                let p=|x:f32,y:f32|(12.+x*c-y*s,12.+x*s+y*c);
                path(&[p(-7.,-3.),p(0.,4.),p(7.,-3.)]);
            }
            Minimize => path(&[(4., 12.), (20., 12.)]),
            Maximize => path(&rect(5., 5., 19., 19., 1.)),
            Restore => {
                path(&rect(4., 8., 16., 20., 1.));
                path(&[(8., 7.), (8., 4.), (20., 4.), (20., 16.), (17., 16.)]);
            }
            Close | InlineRemove => {
                path(&[(5., 5.), (19., 19.)]);
                path(&[(5., 19.), (19., 5.)]);
            }
        }
    });
}

// Some translations need an extra line. Measure the supersampled glyphs
// with the same wrap width used by the final mask before choosing a note size.
unsafe fn note(dc: HDC, rc: RECT, label: &str, c: Rgb, scale: f32) {
    let mut wide: Vec<_> = label.encode_utf16().collect();
    let mut last = 0;
    for size in (12..=15).rev() {
        let px = (size as f32 * scale).round().max(8.) as i32;
        if last == px && size != 12 {
            continue;
        }
        last = px;
        let f = font(px * MASK_SCALE, 400);
        let old = SelectObject(dc, HGDIOBJ(f.0));
        let mut measure = RECT {
            right: rc.right * MASK_SCALE,
            ..Default::default()
        };
        DrawTextW(dc, &mut wide, &mut measure, DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT);
        SelectObject(dc, old);
        del_font(f);
        if measure.bottom <= rc.bottom * MASK_SCALE || size == 12 {
            styled(dc, label, rc, c, DT_WORDBREAK | DT_END_ELLIPSIS, px, 400);
            break;
        }
    }
}

unsafe fn profile_group(hwnd:HWND,index:usize)->Option<&'static str>{
    let slot=send(hwnd,CB_GETITEMDATA,WPARAM(index),LPARAM(0)).0;
    (slot>=0).then(||profiles::group_key(slot as usize)).flatten()
}
// A single profile pill for both hover and selection, with a physical gap
// between its antialiased edge and the independent group separator.
pub(super) fn profile_pill(rc:RECT)->RECT{
    let gap=UI_SCALE.with(|v|(2.*v.get()).round().max(1.) as i32).min(((rc.bottom-rc.top-1)/2).max(0));
    RECT{top:rc.top+gap,bottom:rc.bottom-gap,..rc}
}
pub(super) unsafe fn profile_separator(hwnd:HWND,dc:HDC,index:usize,rc:RECT,p:appearance::Palette){
    if GetDlgCtrlID(hwnd)!=profiles::SELECT||index==0||profile_group(hwnd,index-1)==profile_group(hwnd,index){return}
    let scale=UI_SCALE.with(|v|v.get());
    let px=|n:f32|(n*scale).round().max(1.) as i32;
    // The full row rect, not the label/check/X rect, owns this stable line.
    let rule=RECT{left:rc.left+px(9.),right:rc.right-px(36.),top:rc.top,bottom:rc.top+px(1.)};
    if rule.right>rule.left{fill(dc,rule,mix(p.surface,p.muted,0.28));}
}
// These labels are presentation only: never prepend to a native combo item,
// insert fake headers, or move its selection/viewport.
pub(super) unsafe fn combo_row_label(hwnd:HWND,dc:HDC,index:usize,name:&str,mut rc:RECT,ink:Rgb,p:appearance::Palette){
    if GetDlgCtrlID(hwnd)==VERSIONS{
        if let Some((head,tail))=lyrics::variants::compact_parts(name){
            let short=lyrics::variants::compact_caption(name);
            let font=HFONT(send(hwnd,WM_GETFONT,WPARAM(0),LPARAM(0)).0 as _);
            let available=rc.right-rc.left;
            let single=DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS;
            if mask_text_width(font,short)<=available{
                label_dc(dc,short,rc,ink,single);
            }else{
                let metrics=mask_text_width(font,tail).saturating_add(2);
                let min_name=UI_SCALE.with(|v|(86.*v.get()).round() as i32);
                if available-metrics>=min_name{
                    let split=rc.right-metrics;
                    label_dc(dc,head,RECT{right:split,..rc},ink,single);
                    label_dc(dc,tail,RECT{left:split,..rc},ink,single);
                }else{label_dc(dc,short,rc,ink,single);}
            }
            return;
        }
    }
    if GetDlgCtrlID(hwnd)==profiles::SELECT{
        let group=profile_group(hwnd,index);
        let scale=UI_SCALE.with(|v|v.get());
        let px=|n:f32|(n*scale).round().max(1.) as i32;
        if let Some(key)=group{
            let tag=loc::tr(key);
            let f=font(px(12.),400);
            let w=mask_text_width(f,tag).saturating_add(2);
            let split=rc.right-w;
            // Keep a useful area for the name even in the smallest window.
            if split-px(9.)-rc.left>=px(88.){
                let old=SelectObject(dc,HGDIOBJ(f.0));
                label_dc(dc,tag,RECT{left:split,..rc},p.muted,DT_SINGLELINE|DT_VCENTER|DT_RIGHT);
                SelectObject(dc,old);
                rc.right=split-px(9.);
            }
            del_font(f);
        }
    }
    combo_label(hwnd,dc,index,name,rc,ink,p);
}

// Shared by the collapsed field and the owner-drawn drop-down list.
pub(super) unsafe fn combo_label(hwnd: HWND, dc: HDC, index: usize, name: &str, rc: RECT, ink: Rgb, p:appearance::Palette) {
    let single = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
    let data = send(hwnd, CB_GETITEMDATA, WPARAM(index), LPARAM(0)).0;
    if let Some(pair)=gradient_item_colors(data) {
        let scale=UI_SCALE.with(|v|v.get());
        let px=|v:f32|(v*scale).round().max(1.) as i32;
        let width=px(36.);let height=px(12.);
        if rc.right-rc.left>width+px(92.) {
            let top=(rc.top+rc.bottom-height)/2;
            if index==1 {
                for j in 0..height {
                    let inset=if j<px(2.)||j>=height-px(2.){px(3.)}else{0};
                    fill(dc,RECT{left:rc.left+inset,right:rc.left+width-inset,top:top+j,bottom:top+j+1},
                        crate::word_gradient::lerp(pair,(j*255/(height-1).max(1)) as u32));
                }
            }else{
                for i in 0..width {
                    let inset=if i<px(3.)||i>=width-px(3.){px(2.)}else{0};
                    fill(dc,RECT{left:rc.left+i,right:rc.left+i+1,top:top+inset,bottom:top+height-inset},
                        crate::word_gradient::lerp(pair,(i*255/(width-1).max(1)) as u32));
                }
            }
            label_dc(dc,name,RECT{left:rc.left+width+px(9.),..rc},ink,single);
            return;
        }
    }
    if !(FIRST..FIRST+500).contains(&GetDlgCtrlID(hwnd)) || data<=0 {
        let visible=if GetDlgCtrlID(hwnd)==VERSIONS{lyrics::variants::compact_caption(name)}else{name};
        label_dc(dc,visible,rc,ink,single);
        return;
    }
    let id = (data-1) as u32;
    let face = text_fonts::face(id);
    let scale = UI_SCALE.with(|v|v.get());
    let px = |n:f32| (n*scale).round().max(1.) as i32;
    // Keep descriptions readable in menu type even when a family only
    // supports Latin. The actual family name is always a sample.
    let (sample,note) = match name.split_once(" · ") {
        Some((auto,base)) if id==0 => (base,auto),
        Some((base,note)) if id<0x40000000 => (base,note),
        _ if font_removal::from_item(data).is_some() => (name,loc::tr("Личный")),
        _ => (name,""),
    };
    let font=make_font(px(17.),500,face.as_ref());
    let old=SelectObject(dc,HGDIOBJ(font.0));
    let width=mask_text_width(font,sample);
    let split=rc.left+width+px(14.);
    text(dc,sample,rc,ink,single);
    SelectObject(dc,old);
    del_font(font);
    if !note.is_empty() && split+px(38.)<rc.right {
        styled(dc,note,RECT{left:split,..rc},p.muted,single|DT_RIGHT,px(12.),400);
    }
}

// Own the visible focus state of the skinned combo. On WM_KILLFOCUS a
// native control can repaint before GetFocus reports the final new window.
thread_local! {static FOCUSED_FIELD:std::cell::Cell<Option<HWND>>=const{std::cell::Cell::new(None)};}
pub(super) unsafe fn skin(hwnd: HWND, combo: bool) {
    if combo && GetFocus()==hwnd {FOCUSED_FIELD.with(|v|v.set(Some(hwnd)));}
    let _ = SetWindowSubclass(hwnd, Some(skin_proc), 1, combo as usize);
}

unsafe extern "system" fn skin_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    crate::diagnostics::dispatch(|| {
        let combo = data != 0;
        match msg {
            WM_NCDESTROY => {
                if combo {FOCUSED_FIELD.with(|v|if v.get()==Some(hwnd){v.set(None)});}
                let _ = RemoveWindowSubclass(hwnd, Some(skin_proc), id);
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
                    // Filling the real DC before drawing the label showed a blank
                    // field between chevron/tint frames. Present one complete field.
                    let target=dc;
                    let frame=if (combo || GetDlgCtrlID(hwnd)==STATUS_INFO) && rc.right>0 && rc.bottom>0 {
                        Surface::new(rc.right,rc.bottom)
                    } else {None};
                    let dc=frame.as_ref().map_or(target,|f|f.dc);
                    let scale = UI_SCALE.with(|s| s.get());
                    let px = |v: i32| (v as f32 * scale).round() as i32;
                    let p = ui_palette();
                    let id = GetDlgCtrlID(hwnd);
                    let old = SelectObject(
                        dc,
                        HGDIOBJ(send(hwnd, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as *mut c_void),
                    );
                    let single = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
                    if combo {
                        fill(dc, rc, p.bg);
                        let enabled = GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_DISABLED.0 == 0;
                        let focused = FOCUSED_FIELD.with(|v|v.get()==Some(hwnd));
                        let open=DROPPED.with(|v|v.get()==Some(hwnd));
                        let k = if list_scroll::field_motion() {
                            progress(hwnd,open,true).clamp(0.,1.)
                        } else if open { 1. } else { 0. };
                        box_bg(
                            dc,
                            rc,
                            if enabled { mix(p.surface,p.accent,0.09*k) } else { mix(p.surface, p.bg, 0.65) },
                            if focused { p.accent } else { p.border },
                            px(10),
                        );
                        // Browsing another option previews it in the list/demo;
                        // repainting the closed field keeps its committed label.
                        let i = if open { OPEN_INDEX.with(|v|v.get()) }
                            else {send(hwnd,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0};
                        if i >= 0 {
                            let name = combo_text(hwnd, i as usize);
                            let field = RECT {
                                left: px(13),
                                right: rc.right - px(32),
                                ..rc
                            };
                            combo_label(hwnd,dc,i as usize,&name,field,if enabled { p.text } else { p.muted },p);
                        }
                        let size = px(16);
                        icon(dc, Icon::Chevron(k), rc.right - px(28), (rc.bottom - size) / 2, size, mix(p.muted,p.accent,k));
                    } else {
                        let label = window_text(hwnd);
                        fill(dc, rc, if id == STATUS_INFO { p.surface } else { p.bg });
                        if id == STATUS_INFO {
                            footer::paint(dc,rc,&label,scale);
                        } else {
                            let right = GetWindowLongW(hwnd, GWL_STYLE) as u32 & 31 == 2;
                            let multiline = rc.bottom > px(32) && id != SECTION;
                            if multiline {
                                note(dc, rc, &label, p.muted, scale);
                            } else {
                                label_dc(dc, &label, rc, p.text, if right { single | DT_RIGHT } else { single });
                            }
                        }
                    }
                    SelectObject(dc, old);
                    if frame.is_some() {
                        let _=BitBlt(target,0,0,rc.right,rc.bottom,Some(dc),0,0,SRCCOPY);
                    }
                }
                if msg == WM_PAINT {
                    let _ = EndPaint(hwnd, &ps);
                }
                return LRESULT(0);
            }
            WM_KEYDOWN | WM_CHAR if combo && DROPPED.with(|v|v.get()==Some(hwnd)) => {
                if msg==WM_KEYDOWN && wp.0==0x2e && list_scroll::inline_delete_key(hwnd){return LRESULT(0)}
                let cancel=(msg==WM_KEYDOWN && wp.0==0x1b).then(||OPEN_INDEX.with(|v|v.get()));
                // Escape cancels the native popup; unlike navigation it
                // must not force a full reveal just before the list hides.
                if wp.0!=0x1b{list_scroll::combo_key(hwnd,true);}
                let result=DefSubclassProc(hwnd,msg,wp,lp);
                list_scroll::combo_key(hwnd,false);
                // Some native themes finalize their current item only *after*
                // sending CBN_CLOSEUP. Do not leave an unaccepted End/arrow choice.
                if let Some(index)=cancel {
                    if send(hwnd,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0==0 {restore_combo_choice(hwnd,index);}
                }
                return result;
            }
            WM_SETFOCUS | WM_KILLFOCUS if combo => {
                FOCUSED_FIELD.with(|v|if msg==WM_SETFOCUS {v.set(Some(hwnd))}
                    else if v.get()==Some(hwnd){v.set(None)});
                // Keep all native notification/capture/keyboard semantics.
                // Present the *whole* field now, before a neighbour can enter
                // the modal dropdown loop. Do not animate/move the outline.
                let result=DefSubclassProc(hwnd,msg,wp,lp);
                let _=RedrawWindow(Some(hwnd),None,None,
                    RDW_INVALIDATE|RDW_UPDATENOW|RDW_NOERASE|RDW_NOCHILDREN);
                return result;
            }
            // The stock STATIC paints its unstyled multiline text synchronously in
            // WM_SETTEXT, before our buffered WM_PAINT. Keep the native window name
            // (including accessibility) but present only the skinned footer.
            WM_SETTEXT if !combo && GetDlgCtrlID(hwnd)==STATUS_INFO => {
                let result=DefWindowProcW(hwnd,msg,wp,lp);
                let _=InvalidateRect(Some(hwnd),None,false);
                return result;
            }
            WM_SETTEXT | WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE | CB_SETCURSEL | CB_SHOWDROPDOWN => {
                let result = DefSubclassProc(hwnd, msg, wp, lp);
                let _ = InvalidateRect(Some(hwnd), None, false);
                return result;
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    })
}

// A restrained glow distinguishes a pending preview. Cache the static panel
// and sample the same pixels under the transparent widget to avoid a hard seam.
pub(super) struct Glow {
    pub(super) area: RECT,
    pixels: Buf,
}
impl Glow {
    pub(super) fn new(area: RECT, base: Rgb, radius: i32) -> Self {
        let w = area.right - area.left;
        let h = area.bottom - area.top;
        let mut pixels = Buf::new(w, h, 0);
        for y in 0..h {
            for x in 0..w {
                let dx = x as f32 / w as f32 - 0.35;
                let dy = y as f32 / h as f32 - 1.15;
                let amount = (1. - dx * dx * 2.7 - dy * dy * 0.68).max(0.);
                let tone = mix(base, (83, 63, 122), amount * amount * 0.80);
                let a = rr_cov(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, radius as f32);
                over(&mut pixels.px[(y * w + x) as usize], tone, (a * 255.) as u32);
            }
        }
        Self { area, pixels }
    }
    pub(super) unsafe fn paint(&self, dc: HDC) {
        let Some(s) = Surface::new(self.pixels.w, self.pixels.h) else {
            return;
        };
        std::ptr::copy_nonoverlapping(self.pixels.px.as_ptr(), s.bits, self.pixels.px.len());
        blend(dc, self.area, &s);
    }
    pub(super) fn color(&self, x: i32, y: i32) -> Rgb {
        let xx = (x - self.area.left).clamp(0, self.pixels.w - 1);
        let yy = (y - self.area.top).clamp(0, self.pixels.h - 1);
        let v = self.pixels.px[(yy * self.pixels.w + xx) as usize];
        ((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
}
