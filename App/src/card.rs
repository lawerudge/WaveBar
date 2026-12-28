//! The hover player shares the live session, timing and controls of the taskbar strip.
use super::*;
use crate::drop_motion::DropMotion;
#[path="card_toggle.rs"] mod play_button;
#[path="card_shuffle.rs"] mod shuffle;
#[path="card_brand_marks.rs"] mod brand_marks;

fn translate_hint_label(badge:u8,details:Option<(bool,Option<(lyrics::TranslationEvidence,usize)>)>,
    shown:Option<lyrics::TranslationEvidence>)->&'static str{
    use lyrics::TranslationEvidence::*;
    if details.is_some_and(|(active,_)|active){return "Поиск перевода";}
    let ready=details.and_then(|(_,v)|v);
    if ready.is_some_and(|(_,missing)|missing>0){return "Приблизительный перевод";}
    // A worker can finish between installing the two views. Describe the
    // text actually drawn, even if its own provenance is unknown.
    let evidence=shown.or_else(||ready.map(|(hint,_)|hint));
    if badge==0 && ready.is_none(){return "Поиск перевода";}
    if badge==2 && evidence.is_none(){return "Перевод не найден · нажмите для поиска";}
    match evidence.unwrap_or(Unknown){
        Direct=>"Более точный перевод",
        Approximate=>"Приблизительный перевод",
        Unknown=>"Перевод · источник не указан",
    }
}

/// Track geometry is fixed at press time so changing time labels don't move
/// the target under the pointer. Fractions stay continuous on both tracks.
#[derive(Clone, Copy)]
pub(super) struct SliderDrag {
    pub(super) hit: Hit,
    left: i32,
    span: i32,
    drop: DropMotion,
    moving: bool,
}

impl SliderDrag {
    fn fraction(self, x: i32) -> f32 {
        ((x - self.left) as f32 / self.span as f32).clamp(0., 1.)
    }
}

impl App {
    pub(super) fn dragging_card(&self) -> bool {
        self.card_slider.is_some_and(|s| s.drop.held)
    }

    pub(super) fn moving_card_thumb(&self) -> bool {
        self.card_slider.is_some_and(|s| s.moving)
    }

    pub(super) fn start_card_input(&mut self, x: i32, y: i32) -> bool {
        let target = self.card_hit(x, y).filter(|p| p.0 != Hit::Shuffle || self.card_shuffle_target().is_some());
        self.card_cache.play_pressed=None;
        if target.is_some_and(|p|p.0==Hit::Toggle){
            self.card_cache.toggle_origin=self.button_amount(Hit::Toggle);
            if self.card_cache.shuffle_target.as_ref().is_some_and(|k|k.matches(&self.snap)){
                self.card_cache.play_pressed=self.snap.card_play.clone();
            }
        }
        self.card_pressed = target.map(|p| p.0);
        let Some((hit, left, _, w, _)) = target else {
            return false;
        };
        let fraction = match hit {
            Hit::Volume if self.card_volume.is_some() || self.volume.listening() => {
                self.card_volume.map_or_else(||volume::slider_value(x,left,w-1),|v|v) as f32 / 100.
            }
            Hit::Seek if (self.snap.dur_ms > 0 || self.snap.timeline_pending) && self.set.card_progress => self.fraction(),
            _ => {self.pulse=Some((hit,Instant::now(),None)); self.card_dirty=true; self.update_anim_timer(); return true},
        };
        self.card_pressed = None;
        let mut drop = self.thumb(hit).unwrap_or_else(|| DropMotion::new(fraction));
        drop.held = true;
        self.card_slider = Some(SliderDrag {
            hit,
            left,
            span: (w - 1).max(1),
            drop,
            moving: true,
        });
        self.drag_card_to(x, false);
        true
    }

    pub(super) fn cancel_card_input(&mut self) {
        self.card_cache.play_pressed=None;
        let pressed=self.card_pressed.take().is_some();
        if pressed {self.pulse=None;}
        if self.card_slider.take().is_some() || pressed {
            self.card_dirty = true;
            self.update_anim_timer();
        }
    }

    pub(super) fn drag_card_to(&mut self, x: i32, release: bool) {
        let Some(mut drag) = self.card_slider.filter(|s| s.drop.held) else {
            return;
        };
        let mut pos = drag.fraction(x);
        if drag.hit == Hit::Volume {
            let percent = volume::slider_value(x, drag.left, drag.span);
            if (release || self.card_volume != Some(percent)) && self.volume.set(percent) {
                self.card_volume = self.volume.value();
            }
            if release {
                pos = self.card_volume.map_or(pos, |v| v as f32 / 100.);
            }
        }
        // Only the settings slider has inertia on its head. Media tracks
        // follow the pointer immediately, leaving inertia to the tail.
        drag.drop.aim(pos, !release);
        drag.drop.head=drag.drop.target;
        drag.moving = true;
        self.card_slider = Some(drag);
        if release && drag.hit == Hit::Seek {
            self.commit_seek(pos);
        }
        self.card_dirty = true;
        self.update_anim_timer();
    }

    pub(super) fn commit_seek(&mut self, pos: f32) {
        if (self.snap.dur_ms <= 0 && !self.snap.timeline_pending) || !self.set.card_progress || !self.snap.has_session {
            return;
        }
        self.send(Cmd::Seek(media::ShuffleTrack::from_snapshot(&self.snap),pos,Instant::now()));
        // The drag preview follows the pointer; only a provider reading changes playback time.
        self.card_dirty = true;
        self.update_text();
        self.redraw_strip();
    }

    fn seek_time(&self, pos: f32) -> i64 {
        (pos.clamp(0., 1.) as f64 * self.snap.dur_ms as f64).round() as i64
    }

    pub(super) fn animate_card_thumb(&mut self, dt: f32) {
        let Some(drag) = self.card_slider.as_mut().filter(|s| s.moving) else {
            return;
        };
        // Some players quantize volume. Settle at the reported percentage.
        // Leave the seek destination fixed so advancing playback cannot keep
        // an otherwise stationary tail alive indefinitely.
        if drag.hit == Hit::Volume && !drag.drop.held {
            if let Some(value) = self.card_volume {
                drag.drop.aim(value as f32 / 100., false);
            }
        }
        // The HTML prototype advances the thumb damper's clock by dt / speed.
        // Leave the pointer, media time and actual volume values unfiltered.
        let dt = dt / CARD_RESPONSE_SCALE;
        drag.moving = if drag.hit == Hit::Volume {
            drag.drop.advance_with_limit(dt, 0.22)
        } else {
            drag.drop.advance(dt)
        };
        if !drag.drop.held && !drag.moving {
            self.card_slider = None;
        }
        self.card_dirty = true;
    }

    fn thumb(&self, hit: Hit) -> Option<DropMotion> {
        self.card_slider.filter(|s| s.hit == hit).map(|s| s.drop)
    }

    fn cursor_time(&self) -> i64 {
        self.thumb(Hit::Seek)
            .filter(|m| m.held)
            .map_or_else(|| self.pos_ms(), |m| self.seek_time(m.target))
    }
}

// Cache masks, never GDI handles. The slider can move at the monitor's
// refresh rate without measuring the same three strings on every frame.
#[derive(Default)]
pub(super) struct CardCache {
    labels: [Option<Label>; 3],
    progress: Option<(i32,(i32,i64,Option<u32>))>,
    background: Option<(Backdrop, Buf)>,
    cover_fade:cover_motion::Raster,
    tinted_fade:Option<(Backdrop,Backdrop,Buf,Buf)>,
    trans_fade: Option<(bool, f32, Instant)>,
    search_since: [Option<Instant>; 2],
    animate_search: bool,
    shuffle_target: Option<media::ShuffleTrack>,
    play_motion: Option<play_button::Motion>,
    play_pressed: Option<media::play_button::Route>,
    toggle_origin: f32,
}

impl CardCache {
    pub(super) fn trim_raster(&mut self) {
        self.background=None; self.finish_cover_fade();
        self.labels=[None,None,None];
        self.progress=None;
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Backdrop {
    w: i32,
    h: i32,
    radius: i32,
    tone: Rgb,
    footer: i32,
    light: bool,
}

#[derive(Clone, PartialEq)]
struct LabelStyle {
    w: i32,
    h: i32,
    min: i32,
    max: i32,
    weight: i32,
    face: text_fonts::FontName,
}

struct Label {
    text: String,
    style: LabelStyle,
    mask: Vec<u8>,
    #[cfg(test)]
    size: i32,
    #[cfg(test)]
    visible: String,
}

impl Label {
    fn new(text: &str, style: LabelStyle) -> Self {
        // Keep as many complete words as will fit at the readable minimum.
        // Then choose the largest size that still fits that entire prefix.
        let small = make_font(style.min, style.weight, style.face.as_ref());
        let visible = fit_card_metadata(small, text, style.w);
        del_font(small);
        let mut size = style.max;
        let mask = loop {
            let font = make_font(size, style.weight, style.face.as_ref());
            if size > style.min && mask_text_width(font, visible) > style.w {
                del_font(font);
                size -= 1;
                continue;
            }
            // GDI may substitute a CJK font whose ascent is much larger
            // than the selected face's. Centre the painted glyphs, not the
            // nominal line box. This runs only on a label cache miss.
            let pixels = cover(
                font,
                visible,
                style.w,
                style.h + 4 * size,
                DT_SINGLELINE | DT_LEFT | DT_VCENTER,
            );
            del_font(font);
            let (w, h) = (style.w as usize, style.h as usize);
            let rows = pixels.chunks_exact(w);
            let ink = |row: &[u8]| row.iter().any(|&a| a != 0);
            let Some(top) = rows.clone().position(ink) else {
                break vec![0; w * h];
            };
            let bottom = rows.rev().position(ink).unwrap_or(0);
            let height = pixels.len() / w - top - bottom;
            if height + 2 > h && size > 1 {
                size -= 1;
                continue;
            }
            let mut centered = vec![0; w * h];
            let offset = h.saturating_sub(height) / 2 * w;
            let len = height.min(h) * w;
            centered[offset..offset + len].copy_from_slice(&pixels[top * w..top * w + len]);
            break centered;
        };
        Self {
            text: text.to_owned(),
            style,
            mask,
            #[cfg(test)]
            size,
            #[cfg(test)]
            visible: visible.to_owned(),
        }
    }
}

impl CardCache {
    pub(super) fn finish_cover_fade(&mut self){self.cover_fade.clear();self.tinted_fade=None;}
    fn art_base(&mut self,key:Backdrop,tones:(Rgb,Rgb),k:u8)->Buf{
        let (a,b)=(Backdrop{tone:tones.0,..key},Backdrop{tone:tones.1,..key});
        if a==b || k==0 || k==255{return self.base(if k==255 {b}else{a});}
        if self.tinted_fade.as_ref().is_none_or(|(x,y,_,_)|*x!=a||*y!=b){
            let first=self.base(a);let second=self.base(b);self.tinted_fade=Some((a,b,first,second));
        }
        let (_,_,first,second)=self.tinted_fade.as_ref().unwrap();
        let mut out=first.clone();for (p,&q) in out.px.iter_mut().zip(&second.px){*p=cover_motion::pixel(*p,q,k);}out
    }
    fn base(&mut self, key: Backdrop) -> Buf {
        if let Some((old, b)) = &self.background {
            if *old == key {
                return b.clone();
            }
        }
        let b = background(
            key.w,
            key.h,
            key.radius as f32,
            key.tone,
            key.footer,
            key.light,
        );
        self.background = Some((key, b.clone()));
        b
    }

    fn line(
        &mut self,
        b: &mut Buf,
        index: usize,
        at: (i32, i32),
        text: &str,
        style: LabelStyle,
        color: Rgb,
    ) {
        let slot = &mut self.labels[index];
        if slot
            .as_ref()
            .is_some_and(|label| label.text != text || label.style != style)
        {
            *slot = None;
        }
        let label = slot.get_or_insert_with(|| Label::new(text, style));
        b.text(&label.mask, label.style.w, label.style.h, at.0, at.1, color, 255);
    }
}

type Area = (i32, i32, i32, i32);

/// A single physical-pixel grid supplies all drawn and hit-tested rectangles.
/// Derive it once, independent of which optional controls are actually shown.
#[derive(Clone, Copy, Debug)]
struct CardGeometry {
    w: i32,
    pad: i32,
    right: i32,
    art: i32,
    art_y: i32,
    info_top: i32,
    row_y: i32,
    playback: [Area; 3],
    shuffle: Area,
    copy: Area,
    sync: Area,
    translate: Area,
    language_x: [i32; 4],
}
impl CardGeometry {
    fn new(scale: f32) -> Self {
        let px = |dip: f32| (dip * scale).round() as i32;
        let w = px(388.);
        let pad = px(17.);
        let right = w - pad;
        let art = px(108.);
        // The cover and badge tops share exactly the existing badge baseline.
        // Keep the original metadata baseline even though the cover moves up.
        let info_top = pad + px(9.);
        let art_y = info_top - px(14.);
        let row_y = pad + px(90.);
        let actions = px(36.).max(1);
        let gap = px(5.);
        let copy_x = right - actions;
        let shuffle_x = copy_x - gap - actions;
        // Match width parity at custom fractional DPI so the actual centre
        // of a physical-pixel disc is exactly the centre of the entire strip.
        // On the eight standard scalings this leaves the original diameter.
        let play_side = if (w - actions) & 1 == 0 { actions }
            else if actions as f32 > 36. * scale && actions > 1 { actions - 1 }
            else { actions + 1 };
        let play_x = (w - play_side) / 2;
        // Keep the full-size cover. On unusual rounding boundaries only,
        // shorten the equal playback spacing if needed for a safe hit gap.
        let spacing = px(49.).max(play_side)
            .min((play_x - pad - art - 1).max(play_side));
        let playback = [-1, 0, 1].map(|i| (play_x + i * spacing, row_y, play_side, play_side));
        // Round the two outside cells identically. The middle cell, its
        // visible inset tile and the circle then have the same exact axis.
        let outer = ((right - pad) as f32 / 3.).round() as i32;
        let language_x = [pad, pad + outer, right - outer, right];
        Self {
            w, pad, right, art, art_y, info_top, row_y, playback, language_x,
            shuffle: (shuffle_x, row_y, actions, actions),
            copy: (copy_x, row_y, actions, actions),
            sync: (shuffle_x, art_y, actions, actions),
            translate: (copy_x, art_y, actions, actions),
        }
    }

    fn language_cell(self, i: usize, y: i32, height: i32) -> Area {
        (self.language_x[i], y, self.language_x[i + 1] - self.language_x[i], height)
    }

    fn language_tile(self, fraction: f32, y: i32, height: i32, inset_x: i32, inset_y: i32) -> Area {
        // Preserve the existing slide curve/timing. Interpolate the actual
        // neighbouring cell edges so resting states share hit boundaries.
        let f = fraction.clamp(0., 2.);
        let i = f.floor() as usize;
        let j = (i + 1).min(2);
        let t = f - i as f32;
        let edge = |u: i32, v: i32| (u as f32 + (v - u) as f32 * t).round() as i32;
        let left = edge(self.language_x[i], self.language_x[j]);
        let right = edge(self.language_x[i + 1], self.language_x[j + 1]);
        (left + inset_x, y + inset_y, right - left - 2 * inset_x, height - 2 * inset_y)
    }

    fn prev_expansion_limit(self) -> f32 {
        // Preserve pulse duration, glyph growth and vertical expansion.
        // A half-device-pixel margin protects the cover at the largest pulse.
        (self.playback[0].0 - self.pad - self.art) as f32 - 0.5
    }
}

// Cache only small caption masks, never GDI handles. The same mask is
// recoloured on every animation frame, including shuffle and copy feedback.
fn caption_mask(font:HFONT,text:&str,w:i32,h:i32,flags:DRAW_TEXT_FORMAT)->std::rc::Rc<[u8]> {
    type Key=([u16;32],i32,i32,i32,i32,u32,String);
    thread_local! {
        static MASKS:RefCell<std::collections::VecDeque<(Key,std::rc::Rc<[u8]>)>>=const{RefCell::new(std::collections::VecDeque::new())};
    }
    let mut f=LOGFONTW::default();
    let valid=unsafe{GetObjectW(HGDIOBJ(font.0),size_of::<LOGFONTW>() as i32,Some((&mut f as *mut LOGFONTW).cast()))};
    if valid==0 || text.len()>128 || i64::from(w)*i64::from(h)>32768 {
        return cover(font,text,w,h,flags).into()
    }
    let key=(f.lfFaceName,f.lfHeight,f.lfWeight,w,h,flags.0,text.to_owned());
    if let Some(mask)=MASKS.with(|v|v.borrow().iter().find(|x|x.0==key).map(|x|x.1.clone())) {return mask}
    let mask:std::rc::Rc<[u8]>=cover(font,text,w,h,flags).into();
    MASKS.with(|v|{
        let mut q=v.borrow_mut();
        if q.len()>=64 {q.pop_front();}
        q.push_back((key,mask.clone()));
    });
    mask
}

fn text_at(
    buf: &mut Buf,
    rect: Area,
    font: HFONT,
    text: &str,
    color: Rgb,
    flags: DRAW_TEXT_FORMAT,
) {
    let (x, y, w, h) = rect;
    let mask = caption_mask(font, text, w, h, flags | DT_SINGLELINE | DT_VCENTER);
    buf.text(&mask, w, h, x, y, color, 255);
}

// Variant A centres the *group*: the ink of the label, its gap and the
// underline. Native font ascent and asymmetric side bearings vary with DPI.
fn sync_glyph(buf: &mut Buf, rect: Area, scale: f32, k: f32, ink: Rgb, accent: Rgb, light: f32) {
    let (x, y, w, h) = rect;
    let sx = scale * (1. + k);
    let sy = scale * (1. + k * 0.5);
    let f = make_font((12. * sy).round().max(1.) as i32, 550, text_fonts::fixed_face(22));
    let mask = caption_mask(f, "Sync", w, h, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
    del_font(f);
    let (mut l, mut r, mut t, mut bottom) = (w, -1, h, -1);
    for (i, &a) in mask.iter().enumerate() {
        if a < 12 { continue; }
        let (u, v) = (i as i32 % w, i as i32 / w);
        l = l.min(u); r = r.max(u); t = t.min(v); bottom = bottom.max(v);
    }
    if r < l || bottom < t { return; }
    let ink_h = bottom - t + 1;
    let gap = (4. * sy).round().max(1.) as i32;
    let line_h = (2. * sy).round().max(1.) as i32;
    let line_w = (24. * sx * (0.86 + 0.14 * light)).round().max(1.) as i32;
    let top = y + (h - ink_h - gap - line_h).div_euclid(2);
    buf.text(&mask, w, h, x + (w - 1 - l - r).div_euclid(2), top - t, ink, 255);
    let (lx, ly) = (x + (w - line_w) / 2, top + ink_h + gap);
    if light > 0. {
        for i in (1..=(3. * scale).round() as i32).rev() {
            buf.fill_rr(lx-i, ly-i, line_w+2*i, line_h+2*i, i as f32+sy, accent, (20.*light) as u32);
        }
    }
    buf.fill_rr(lx, ly, line_w, line_h, sy, ink, (59.+196.*light) as u32);
}

pub(super) fn bezier(t:f32,[x1,y1,x2,y2]:[f32;4])->f32{
    if t<=0. || t>=1. {return t.clamp(0.,1.)}
    let curve=|u:f32,a:f32,b:f32|3.*u*(1.-u)*((1.-u)*a+u*b)+u*u*u;
    let (mut lo,mut hi)=(0.,1.);
    for _ in 0..12 {
        let u=(lo+hi)*0.5;
        if curve(u,x1,x2)<t {lo=u}else{hi=u}
    }
    curve((lo+hi)*0.5,y1,y2)
}

// Shared by the language bar and the two three-way settings selectors.
// Positions are measured in cells so resizing does not change the destination.
#[derive(Clone, Copy)]
pub(super) struct ModeSlide {
    from: f32,
    to: usize,
    at: Instant,
    duration: f32,
}

impl ModeSlide {
    pub(super) fn idle(index: usize, now: Instant) -> Self {
        Self { from: index as f32, to: index, at: now, duration: 0. }
    }

    pub(super) fn position(self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.at).as_secs_f32();
        if elapsed >= self.duration { return self.to as f32; }
        let k = bezier(elapsed / self.duration, [0.18, 0.82, 0.22, 1.14]);
        (self.from + (self.to as f32 - self.from) * k).clamp(0., 2.)
    }

    pub(super) fn move_to(&mut self, index: usize, pressed: bool, now: Instant) {
        if index != self.to {
            *self = Self { from: self.position(now), to: index, at: now,
                duration: if pressed { 0.17 } else { 0.32 } };
        }
    }

    fn moving(self) -> bool { self.duration > 0. && self.at.elapsed().as_millis() < 340 }
}

pub(super) fn button_curve(seconds:f32,release:Option<f32>)->f32{
    let ease=|v|bezier(v,[0.23,0.72,0.28,1.]);
    let Some(start)=release else{return 0.09*ease(seconds/0.13)};
    if seconds>=0.415 {return 0.}
    let frames=[start,0.11,-0.025,0.015,0.];
    let u=seconds*4./0.415;
    let i=(u as usize).min(3);
    frames[i]+(frames[i+1]-frames[i])*ease(u-i as f32)
}

// Response preset C, as distinct from the *visual* variant A. The language
// selector and shared settings controls keep their own transition timing.
const CARD_RESPONSE_SCALE: f32 = 0.65;
fn card_response_scale(hit: Hit) -> f32 {
    if matches!(hit, Hit::Language(_)) { 1. } else { CARD_RESPONSE_SCALE }
}

pub(super) fn card_pulse_duration(hit: Hit, released: bool) -> Duration {
    if hit==Hit::Toggle {return Duration::from_millis(if released{140}else{78})}
    Duration::from_secs_f32((if released { 0.415 } else { 0.130 }) * card_response_scale(hit))
}


/// A raised cover makes the hover caption's old full-width band narrower.
/// Fit the same complete localized text into the band to its right. Cache
/// the chosen split and font size; animated painting does not remeasure it.
#[derive(Clone, Copy)]
struct HintLayout { size: i32, split: usize }
fn fit_card_hint(text: &str, width: i32, max_size: i32, min_size: i32, row_height: i32) -> HintLayout {
    type Key = (String, i32, i32, i32, i32);
    thread_local! {
        static CACHE: RefCell<std::collections::VecDeque<(Key, HintLayout)>> =
            const { RefCell::new(std::collections::VecDeque::new()) };
    }
    if let Some(value) = CACHE.with(|v| v.borrow().iter().find(|x|
        x.0.0 == text && x.0.1 == width && x.0.2 == max_size && x.0.3 == min_size
            && x.0.4 == row_height).map(|x| x.1)) {
        return value;
    }
    let key = (text.to_owned(), width, max_size, min_size, row_height);
    let width = width.max(1);
    let mut result = None;
    // Keep at least the existing small-caption minimum. Use the largest
    // size whose complete native ink fits both the width and row height.
    let max_size = max_size.max(1);
    let min_size = min_size.max(1).min(max_size);
    for size in (min_size..=max_size).rev() {
        let font = make_font(size, 600, text_face());
        if mask_text_width(font, text) <= width {
            result = Some(HintLayout { size, split: text.len() });
        } else {
            let mut best = None;
            let mut score_best = i32::MAX;
            // Keep words intact when possible, but CJK does not use spaces.
            for word_boundary in [true, false] {
                for (idx, ch) in text.char_indices().skip(1) {
                    if word_boundary && !ch.is_whitespace() { continue; }
                    let left = text[..idx].trim_end();
                    let right = text[idx..].trim_start();
                    if left.is_empty() || right.is_empty() { continue; }
                    let lw = mask_text_width(font, left);
                    let rw = mask_text_width(font, right);
                    if lw <= width && rw <= width && lw.max(rw) < score_best {
                        score_best = lw.max(rw);
                        best = Some(idx);
                    }
                }
                if best.is_some() { break; }
            }
            if let Some(split) = best { result = Some(HintLayout { size, split }); }
        }
        // Native font metrics include fallback ascent/descent. A line may
        // fit horizontally while clipping at 75% or fractional DPI.
        // Compare with a roomy reference only on a cache miss, preserving
        // animation cost and font choice on every paint.
        if let Some(candidate) = result {
            let single = candidate.split == text.len();
            let h = if single { row_height.max(1) * 2 } else { row_height.max(1) };
            let flags = DT_CENTER | DT_SINGLELINE | DT_VCENTER;
            let ink = |mask: &[u8]| mask.iter().map(|&v| u64::from(v)).sum::<u64>();
            let parts = [text[..candidate.split].trim_end(), text[candidate.split..].trim_start()];
            if parts.iter().filter(|part| !part.is_empty()).any(|part| {
                let normal = ink(&caption_mask(font, part, width, h, flags));
                let tall = ink(&caption_mask(font, part, width, h + size * 4, flags));
                tall == 0 || normal * 100 < tall * 98
            }) {
                result = None;
            }
        }
        del_font(font);
        if result.is_some() { break; }
    }
    // Text is a short static translation; this only protects an impossible
    // subpixel-wide synthetic panel. Never point into a UTF-8 code unit.
    let result = result.unwrap_or(HintLayout { size: min_size.max(1), split: text.len() });
    CACHE.with(|v| {
        let mut q = v.borrow_mut();
        if q.len() >= 64 { q.pop_front(); }
        q.push_back((key, result));
    });
    result
}

// The same 24-unit path as the prototype. Rasterize round caps in device pixels.
fn ink_path(buf:&mut Buf,center:(f32,f32),size:f32,segments:&[[f32;4]],ink:Rgb){
    let scale=size/24.;
    let x0=center.0-size/2.;
    let y0=center.1-size/2.;
    for y in (y0.floor() as i32).max(0)..((y0+size).ceil() as i32).min(buf.h) {
        for x in (x0.floor() as i32).max(0)..((x0+size).ceil() as i32).min(buf.w) {
            let px=(x as f32+0.5-x0)/scale;
            let py=(y as f32+0.5-y0)/scale;
            let mut distance=999.;
            for &[a,b,c,d] in segments {
                let (u,v)=(c-a,d-b);
                let t=(((px-a)*u+(py-b)*v)/(u*u+v*v).max(0.001)).clamp(0.,1.);
                let e=(px-a-t*u).powi(2)+(py-b-t*v).powi(2);
                if e<distance {distance=e;}
            }
            let coverage=(0.5+scale*(1.-distance.sqrt())).clamp(0.,1.);
            over(&mut buf.px[(y*buf.w+x) as usize],ink,(coverage*255.) as u32);
        }
    }
}

fn translation_icon(buf:&mut Buf,center:(f32,f32),size:f32,ink:Rgb,absent:bool){
    let mut path=vec![[2.,5.,14.,5.],[8.,2.,8.,5.],[13.,21.,17.5,9.],[17.5,9.,22.,21.],[15.,17.,20.,17.]];
    for [x,y,a,b,c,d] in [[5.,8.,7.,13.,12.,15.],[12.,5.,10.,13.,3.,17.]] {
        let mut last=(x,y);
        for n in 1..=8 {
            let t=n as f32/8.;
            let u=1.-t;
            let next=(x*u*u+2.*a*u*t+c*t*t,y*u*u+2.*b*u*t+d*t*t);
            path.push([last.0,last.1,next.0,next.1]);last=next;
        }
    }
    if absent {path.push([2.,22.,22.,2.]);}
    ink_path(buf,center,size,&path,ink);
}

const SEARCH_PERIOD: Duration = Duration::from_millis(1440);

// Short scanning arc from the approved motion study. Each request starts at
// the centre; only the ink moves, never the tile or its pointer target.
fn search_offset(elapsed: Duration, scale: f32) -> (f32, f32) {
    let phase = (elapsed.as_secs_f64() % SEARCH_PERIOD.as_secs_f64())
        * std::f64::consts::TAU / SEARCH_PERIOD.as_secs_f64();
    let (s, c) = phase.sin_cos();
    (1.5 * s as f32 * scale, -0.55 * (1. - c) as f32 * scale)
}

fn search_icon(buf: &mut Buf, centre: (f32, f32), size: f32, ink: Rgb) {
    // Smooth circle and diagonal grip with joined coverage (no double seam).
    // Both are evaluated in the same 24-unit coordinate system as Translate.
    let scale = size / 24.;
    let (x0, y0) = (centre.0 - size / 2., centre.1 - size / 2.);
    for y in (y0.floor() as i32).max(0)..((y0+size).ceil() as i32).min(buf.h) {
        for x in (x0.floor() as i32).max(0)..((x0+size).ceil() as i32).min(buf.w) {
            let (px, py) = ((x as f32+0.5-x0)/scale, (y as f32+0.5-y0)/scale);
            let ring = ((px-9.5).hypot(py-9.5)-7.2).abs();
            let u = ((px+py-29.)/13.).clamp(0., 1.);
            let handle = (px-14.5-6.5*u).hypot(py-14.5-6.5*u);
            let cov = (0.5 + scale * (1.15 - ring.min(handle))).clamp(0., 1.);
            over(&mut buf.px[(y*buf.w+x) as usize], ink, (255.*cov) as u32);
        }
    }
}

fn client_motion_enabled() -> bool {
    unsafe {
        let mut enabled = windows::core::BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0,
            Some((&mut enabled as *mut windows::core::BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        enabled.as_bool()
    }
}

impl CardCache {
    fn search_offsets(&mut self, searching: [bool; 2], scale: f32) -> [(f32, f32); 2] {
        let now = Instant::now();
        if (0..2).any(|i| searching[i] && self.search_since[i].is_none()) {
            self.animate_search = client_motion_enabled();
        }
        let mut offsets = [(0., 0.); 2];
        for i in 0..2 {
            if searching[i] {
                let since = *self.search_since[i].get_or_insert(now);
                if self.animate_search { offsets[i] = search_offset(now.duration_since(since), scale); }
            } else {
                self.search_since[i] = None;
            }
        }
        offsets
    }
}

// Colours and the underline ease to their actual state, not a local fake
// toggle. Reversals start from the displayed value.
fn badge_light(fade: &mut Option<(bool, f32, Instant)>, state: Option<u8>) -> f32 {
    let Some(state) = state else { *fade = None; return 0.; };
    let active = state == 1;
    let target = u8::from(active) as f32;
    let Some((on, from, at)) = *fade else {
        *fade = Some((active, target, Instant::now() - Duration::from_secs(1)));
        return target;
    };
    let light = from + (u8::from(on) as f32 - from)*bezier(at.elapsed().as_secs_f32()/0.25,[0.25,0.1,0.25,1.]);
    if active != on { *fade = Some((active, light, Instant::now())); }
    light
}

// Never move hit zones. Subpixel edges keep small spring movements visible at 100% DPI.
pub(super) fn tile(buf:&mut Buf,rect:Area,r:f32,c:Rgb,alpha:u32,k:f32){
    tile_limited_x(buf,rect,r,c,alpha,k,f32::INFINITY);
}
fn tile_limited_x(buf:&mut Buf,rect:Area,r:f32,c:Rgb,alpha:u32,k:f32,max_dx:f32){
    let (x,y,w,h)=rect;
    let (dx,dy)=((w as f32*k/2.).min(max_dx.max(0.)),h as f32*k/4.);
    let (l,t)=(x as f32-dx,y as f32-dy);
    let (dw,dh)=(w as f32+2.*dx,h as f32+2.*dy);
    for j in (t.floor() as i32).max(0)..((t+dh).ceil() as i32).min(buf.h){
        for i in (l.floor() as i32).max(0)..((l+dw).ceil() as i32).min(buf.w){
            let cov=rr_cov(i as f32+0.5-l,j as f32+0.5-t,dw,dh,r.min(dh/2.));
            over(&mut buf.px[(j*buf.w+i) as usize],c,(cov*alpha as f32) as u32);
        }
    }
}

fn icon_at(buf: &mut Buf, rect: Area, size: i32, glyph: &str, color: Rgb) {
    let font = make_font(size, 400, icon_face());
    text_at(buf, rect, font, glyph, color, DT_CENTER);
    del_font(font);
}


// Historical 5.5 renderer, retained only for an exact regression comparison.
#[cfg(test)]
fn copy_shift_mask(mask: &[u8], w: i32, h: i32, scale: f32) -> Vec<u8> {
    // Inverse mapping: destination (x, y) samples (x + 1 DIP, y - 0.5 DIP).
    let (sx, sy) = (scale, -0.5 * scale);
    let (ix, iy) = (sx.floor() as i32, sy.floor() as i32);
    let (fx, fy) = (sx - ix as f32, sy - iy as f32);
    let sample = |x: i32, y: i32| {
        if x >= 0 && x < w && y >= 0 && y < h {
            mask[(y * w + x) as usize] as f32
        } else {
            0.0
        }
    };
    let mut shifted = Vec::with_capacity(mask.len());
    for y in 0..h {
        for x in 0..w {
            let (x, y) = (x + ix, y + iy);
            let top = sample(x, y) * (1.0 - fx) + sample(x + 1, y) * fx;
            let bottom = sample(x, y + 1) * (1.0 - fx) + sample(x + 1, y + 1) * fx;
            shifted.push((top * (1.0 - fy) + bottom * fy).round() as u8);
        }
    }
    shifted
}

#[cfg(test)]
fn released_copy_icon_at(buf: &mut Buf, rect: Area, size: i32, scale: f32, glyph: &str, color: Rgb) {
    let (x, y, w, h) = rect;
    let font = make_font(size, 400, icon_face());
    let mask = caption_mask(font, glyph, w, h, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
    del_font(font);
    let shifted = copy_shift_mask(&mask, w, h, scale);
    buf.text(&shifted, w, h, x, y, color, 255);
}

// The owner's selected editor paths are already in 36 DIP tile coordinates.
// Keep the full lower-left front and occlude the rear by its filled outline.
#[cfg(test)]
fn copy_outline(x: f64, y: f64) -> bool {
    let rr = |left: f64, top: f64, w: f64, h: f64, r: f64| {
        let qx = (x - (left + w / 2.)).abs() - (w / 2. - r);
        let qy = (y - (top + h / 2.)).abs() - (h / 2. - r);
        qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - r
    };
    let front = rr(9.6, 12.7, 13.65, 14.7, 3.15);
    let back = rr(14.85, 7.45, 12.6, 15.75, 3.15);
    // Both strokes are 1.785 DIP. The mask hides the rear inside the front
    // fill plus half of 2.625 DIP (front stroke + twice the 0.42 gap).
    front.abs() <= 0.8925 || (front > 1.3125 && back.abs() <= 0.8925)
}

#[cfg(test)]
fn copy_vector_mask(w: i32, h: i32, scale: f32, pulse: i32) -> std::rc::Rc<[u8]> {
    type Key = (i32, i32, u32, i32);
    thread_local! {
        static MASKS: RefCell<std::collections::VecDeque<(Key, std::rc::Rc<[u8]>)>> =
            const { RefCell::new(std::collections::VecDeque::new()) };
    }
    let key = (w, h, scale.to_bits(), pulse);
    if let Some(mask) = MASKS.with(|v| v.borrow().iter().find(|x| x.0 == key).map(|x| x.1.clone())) {
        return mask;
    }
    // The exported transform is already resolved (scale 1.2, dx=0, dy=1).
    // Only DPI and existing physical pixel pulse remain; the idle anchor
    // is (18,19) DIP and the nominal size is 21*1.2 = 25.2 DIP.
    let scale = f64::from(scale);
    let unit = scale + f64::from(pulse) / 25.2;
    let cx = f64::from(w) / 2.;
    let cy = f64::from(h) / 2. + scale;
    const SS: i32 = 8;
    let mut mask = vec![0u8; (w * h) as usize];
    for y in 0..h {
        let top = (f64::from(y) - cy) / unit + 19.;
        if top + 1. / unit < 6.5575 || top > 28.2925 { continue; }
        for x in 0..w {
            let left = (f64::from(x) - cx) / unit + 18.;
            if left + 1. / unit < 8.7075 || left > 28.3425 { continue; }
            let mut covered = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let u = left + (f64::from(sx) + 0.5) / (f64::from(SS) * unit);
                    let v = top + (f64::from(sy) + 0.5) / (f64::from(SS) * unit);
                    covered += i32::from(copy_outline(u, v));
                }
            }
            mask[(y * w + x) as usize] = ((covered * 255 + SS * SS / 2) / (SS * SS)) as u8;
        }
    }
    let mask: std::rc::Rc<[u8]> = mask.into();
    MASKS.with(|v| {
        let mut q = v.borrow_mut();
        if q.len() >= 24 { q.pop_front(); }
        q.push_back((key, mask.clone()));
    });
    mask
}

#[cfg(test)]
fn copy_icon_at(buf: &mut Buf, rect: Area, scale: f32, pulse: i32, color: Rgb) {
    let (x, y, w, h) = rect;
    buf.text(&copy_vector_mask(w, h, scale, pulse), w, h, x, y, color, 255);
}


/// A small filled triangle for the play and skip buttons, with antialiased edges.
fn triangle(buf: &mut Buf, x: i32, y: i32, w: i32, h: i32, left: bool, color: Rgb) {
    for row in 0..h {
        let half = (1.0 - (2.0 * (row as f32 + 0.5) / h as f32 - 1.0).abs()) * w as f32;
        for column in 0..w {
            let distance = if left { w - 1 - column } else { column };
            let alpha = ((half - distance as f32).clamp(0.0, 1.0) * 255.0) as u32;
            over(
                &mut buf.px[((y + row) * buf.w + x + column) as usize],
                color,
                alpha,
            );
        }
    }
}

fn source_mark(buf: &mut Buf, source: &str, area: Area, clear: Area, size: i32, fallback: Rgb) {
    let (brand, name) = match dynamics::player_key(source).as_str() {
        "spotify" => (brand_marks::Brand::Spotify, "Spotify"),
        "yandexmusic" => (brand_marks::Brand::Yandex, "Yandex Music"),
        _ => {icon_at(buf, area, size, "\u{E8D6}", fallback);return;}
    };
    if brand_marks::draw(buf, brand, clear, size) {return;}
    // No compliant mark can be drawn in the measured space/background.
    // Keep the same source activation hit and full existing hover description.
    let ink=brand_marks::neutral_ink(buf,area,fallback);
    let (x,y,w,h)=area;
    if w<=0||h<=0 {return;}
    let spotify_rows=[name]; let yandex_rows=["Yandex","Music"];
    let rows:&[&str]=if brand==brand_marks::Brand::Yandex {&yandex_rows} else {&spotify_rows};
    let row_h=(h/rows.len() as i32).max(1);
    let preferred=(size*10/23).max(8);
    let mut px=preferred;
    let mut font=make_font(px,600,text_face());
    while px>7 && rows.iter().any(|t|mask_text_width(font,t)>w-2) {
        del_font(font);px-=1;font=make_font(px,600,text_face());
    }
    for (i,label) in rows.iter().enumerate() {
        text_at(buf,(x,y+i as i32*row_h,w,row_h),font,label,ink,DT_CENTER|DT_END_ELLIPSIS);
    }
    del_font(font);
}

#[test]
fn card_background_exact_pixels() {
    fn baseline(w: i32, h: i32, radius: f32, tone: Rgb, footer: i32, light: bool) -> Buf {
        // Match the earlier card surface. Its 28/255 underlay added no whole
        // alpha step after integer compositing at either of these opacities.
        let opacity = if light { 250.0 } else { 246.0 };
        let mut buf = Buf::new(w, h, 0);
        let base = mix((27, 21, 31), tone, 0.13);
        let glow = mix((32, 24, 35), tone, 0.40);
        let edge = mix(base, tone, 0.38);
        for y in 0..h {
            for x in 0..w {
                let outer = rr_cov(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, radius);
                if outer == 0.0 {
                    continue;
                }
                let nx = (x as f32 / w as f32 - 0.12) / 0.97;
                let ny = (y as f32 / h as f32) / 0.77;
                let k = (1.0 - (nx * nx + ny * ny).sqrt()).clamp(0.0, 1.0);
                let color = mix(base, glow, k);
                let color = if y >= footer {
                    mix(color, (17, 11, 23), 0.13)
                } else {
                    color
                };
                let inner = if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                    0.0
                } else {
                    rr_cov(
                        x as f32 - 0.5,
                        y as f32 - 0.5,
                        (w - 2) as f32,
                        (h - 2) as f32,
                        radius - 1.0,
                    )
                };
                over(
                    &mut buf.px[(y * w + x) as usize],
                    mix(edge, color, inner),
                    (outer * opacity) as u32,
                );
            }
        }
        buf.fill_rr(1, footer, w - 2, 1, 0.0, (255, 255, 255), 21);
        buf
    }
    
    for (w,h,r,f,light) in [(388,276,18.,220,false),(776,552,36.,440,true),(485,298,23.,228,false)] {
        let c=(67,122,198);
        assert!(baseline(w,h,r,c,f,light).px==background(w,h,r,c,f,light).px);
    }
}

fn background(w: i32, h: i32, radius: f32, tone: Rgb, footer: i32, light: bool) -> Buf {
    // Match the earlier card surface. Its 28/255 underlay added no whole
    // alpha step after integer compositing at either of these opacities.
    let opacity = if light { 250.0 } else { 246.0 };
    let mut buf = Buf::new(w, h, 0);
    let base = mix((27, 21, 31), tone, 0.13);
    let glow = mix((32, 24, 35), tone, 0.40);
    let edge = mix(base, tone, 0.38);
    for y in 0..h {
        let ny = (y as f32 / h as f32) / 0.77;
        let middle_row = y.min(h - 1 - y) as f32 + 0.5 >= radius;
        for x in 0..w {
            let nx = (x as f32 / w as f32 - 0.12) / 0.97;
            let k = (1.0 - (nx * nx + ny * ny).sqrt()).clamp(0.0, 1.0);
            let mut color = if k == 0.0 { base } else { mix(base, glow, k) };
            if y >= footer {
                color = mix(color, (17, 11, 23), 0.13);
            }
            // Only the perimeter needs edge coverage. The interior starts
            // transparent, so store its premultiplied colour directly.
            if x > 0 && x < w - 1 && y > 0 && y < h - 1
                && (middle_row || x.min(w - 1 - x) as f32 + 0.5 >= radius)
            {
                let a = opacity as u32;
                buf.px[(y * w + x) as usize] = (a << 24) | ((color.0 as u32 * a / 255) << 16)
                    | ((color.1 as u32 * a / 255) << 8) | (color.2 as u32 * a / 255);
                continue;
            }
            let outer = rr_cov(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, radius);
            let inner = if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                0.0
            } else {
                rr_cov(
                    x as f32 - 0.5,
                    y as f32 - 0.5,
                    (w - 2) as f32,
                    (h - 2) as f32,
                    radius - 1.0,
                )
            };
            over(
                &mut buf.px[(y * w + x) as usize],
                mix(edge, color, inner),
                (outer * opacity) as u32,
            );
        }
    }
    buf.fill_rr(1, footer, w - 2, 1, 0.0, (255, 255, 255), 21);
    buf
}

impl App {
    fn card_shuffle_target(&self) -> Option<&media::ShuffleTrack> {
        let rendered = self.card_cache.shuffle_target.as_ref()?;
        (self.snap.has_session && self.card_song == self.set.song_key && rendered.matches(&self.snap))
            .then_some(rendered)
    }
    pub(super) fn card_shuffle_command(&self) -> Option<Cmd> {
        self.card_shuffle_target().map(|rendered| Cmd::Shuffle(rendered.clone(), Instant::now()))
    }

    fn play_wanted(&self,now:Instant)->bool{
        self.snap.card_play.as_ref().map_or(self.snap.playing,|p|p.display(self.snap.playing,now))
    }
    pub(super) fn click_play_button(&mut self){
        let Some(press)=self.card_cache.play_pressed.take() else{return};
        if !self.snap.has_session || !self.snap.card_play.as_ref().is_some_and(|r|r.same(&press))
            || !self.card_cache.shuffle_target.as_ref().is_some_and(|t|t.matches(&self.snap)){return;}
        let now=Instant::now();
        if press.click(self.snap.playing,now){
            let want=self.play_wanted(now);
            self.card_cache.play_motion.get_or_insert_with(||play_button::Motion::idle(self.snap.playing,now)).aim(want,now);
            self.card_dirty=true;self.update_anim_timer();
        }
    }
    pub(super) fn card_progress_changed(&self)->bool {
        if !self.set.card_progress || !self.snap.playing || self.snap.dur_ms<=0 || self.snap.position_unknown {return false;}
        self.card_cache.progress.is_some_and(|(width,was)|{
            let frac=self.thumb(Hit::Seek).map_or_else(||self.fraction(),|m|m.head);
            self.progress_stamp(width,frac,self.cursor_time())!=was
        })
    }

    fn progress_stamp(&self,width:i32,frac:f32,pos:i64)->(i32,i64,Option<u32>){
        let knob=self.thumb(Hit::Seek).is_some() || self.card_hover==Some(Hit::Seek);
        ((width as f32 * frac).round() as i32,(pos/1000).max(0),knob.then_some(frac.to_bits()))
    }

    pub(super) fn card_progress_needs_fast_clock(&self)->bool {
        if !self.set.card_progress || !self.snap.playing || self.snap.position_unknown || self.snap.dur_ms<=0 {return false;}
        if self.card_hover==Some(Hit::Seek) || self.thumb(Hit::Seek).is_some() {return true;}
        // At least one new filled pixel per ordinary 80ms hover poll: drive it
        // from the chosen animation clock. Long songs do not need 360 wakeups
        // a second just to move an integer-pixel timeline every half second.
        self.card_cache.progress.is_some_and(|(width,_)|
            media::advance(Duration::from_millis(80),self.snap.rate).saturating_mul(i64::from(width))>=self.snap.dur_ms)
    }

    pub(super) fn card_effects_moving(&self)->bool {
        self.card_cache.play_motion.is_some_and(|m|self.set.card_buttons && m.needs(self.play_wanted(Instant::now())))
            || self.action_feedback.is_some_and(|(_,state,t)|state==1 && t.elapsed().as_millis()<680)
            || self.copy_feedback.is_some_and(|(ok,t)|ok && t.elapsed().as_millis()<290)
            || self.language_slide.is_some_and(ModeSlide::moving)
            || self.hover_fade.is_some_and(|v|v.1.elapsed().as_millis()<260)
            || self.sync_fade.is_some_and(|v|v.2.elapsed().as_millis()<280)
            || self.card_cache.trans_fade.is_some_and(|v|v.2.elapsed().as_millis()<280)
            || (self.card_want && self.card_cache.animate_search
                && self.card_cache.search_since.iter().any(Option::is_some))
    }
    fn hover_opacity(&self,hit:Hit)->f32{
        let now=u8::from(self.card_hover==Some(hit)) as f32;
        let Some((old,at))=self.hover_fade else{return now};
        let from=u8::from(old==Some(hit)) as f32;
        from+(now-from)*bezier(at.elapsed().as_secs_f32()/0.23,[0.25,0.1,0.25,1.])
    }
    pub(super) fn release_button(&mut self)->Option<Hit>{
        let hit=self.card_pressed?;
        let from=self.button_amount(hit);
        self.card_pressed=None;
        self.pulse=Some((hit,Instant::now(),Some(from)));
        self.card_dirty=true;
        self.update_anim_timer();
        Some(hit)
    }
    fn button_amount(&self,hit:Hit)->f32{
        if let Some((_,at,from))=self.pulse.filter(|v|v.0==hit){
            if hit==Hit::Toggle {return play_button::press(from.unwrap_or(self.card_cache.toggle_origin),from.is_some(),at.elapsed().as_secs_f32())}
            return button_curve(at.elapsed().as_secs_f32() / card_response_scale(hit),from)
        }
        if self.card_pressed==Some(hit){0.09}else{0.}
    }
    fn swell(&self,hit:Hit)->i32{
        (self.px(18.) as f32*self.button_amount(hit)).round() as i32
    }
    fn mode_x(&mut self, active: usize) -> f32 {
        let now = Instant::now();
        let pressed = self.card_pressed.is_some();
        let slide = self.language_slide.get_or_insert_with(|| ModeSlide::idle(active, now));
        slide.move_to(active, pressed, now);
        slide.position(now)
    }
    fn translation_hint(&self,badge:Option<u8>)->Option<&'static str>{
        let badge=badge?;
        let Some(lyrics::Lookup::Synced(shown))=&self.lookup else{return None};
        let details=LAST_LOOKUP.with(|v|{
            let slot=v.try_borrow().ok()?;
            let original=if shown.translated_by.is_none(){shown}
                else{match slot.as_ref(){Some(lyrics::Lookup::Synced(source))=>source,_=>shown}};
            TRANSLATOR.with(|t|t.try_borrow().ok()?.result_details(original,self.set.translation))
        });
        let shown_evidence=self.subtitle.as_deref().filter(|v|v.translated_by.is_some())
            .or_else(||shown.translated_by.is_some().then_some(shown.as_ref())).map(|v|v.translation_evidence);
        Some(translate_hint_label(badge,details,shown_evidence))
    }
    pub(super) fn render_card(&mut self) {
        let geometry = CardGeometry::new(self.scale);
        let w = geometry.w;
        let languages=self.set.card_options&8!=0 && !self.set.local_only;
        let footer = self.px(if self.set.card_progress { 182.0 } else { 154.0 })+if languages {self.px(38.)}else{0};
        let h = footer + self.px(56.0);
        let pad = geometry.pad;
        let art = geometry.art;
        let text_gap = self.px(10.0);
        let tx = pad + art + text_gap;
        let right = geometry.right;
        let tw = w - text_gap - tx;
        let art_frame=self.artwork.drawn(self.snap.art.as_ref(),Instant::now());
        let neutral=(164,112,156);
        let tones=art_frame.as_ref().map(|f|f.tones(neutral,|a|a.palette[0]));
        let tone=tones.map_or_else(||self.snap.art.as_ref().map_or(neutral,|a|a.palette[0]),|t|t.2);
        let accent = mix(tone, (255, 255, 255), 0.72);
        let fg = (255, 250, 255);
        let muted = mix((239, 233, 243), accent, 0.24);
        let secondary = mix(muted, (180, 170, 188), 0.35);
        let tint = (255, 255, 255);
        let key = Backdrop {
            w,
            h,
            radius: self.px(18.0),
            tone,
            footer,
            light: appearance::palette(self.set.ui_theme).light,
        };
        let mut b=if let Some((a,z,_))=tones{self.card_cache.art_base(key,(a,z),art_frame.as_ref().unwrap().k)}else{self.card_cache.finish_cover_fade();self.card_cache.base(key)};
        self.card_hits.clear();
        self.card_cache.progress=None;
        self.card_song = self.set.song_key;
        if !self.snap.has_session {
            self.card_cache.play_motion = None;
            self.card_cache.shuffle_target = None;
        } else if !self.card_cache.shuffle_target.as_ref().is_some_and(|k| k.matches(&self.snap)) {
            self.card_cache.play_motion = None;
            self.card_cache.shuffle_target = Some(media::ShuffleTrack::from_snapshot(&self.snap));
        }

        let art_y = geometry.art_y;
        let art_radius=self.px(10.) as f32;
        let note_size=self.px(36.);
        if let Some(frame)=art_frame.as_ref(){
            let note= mix((239,233,243),mix(neutral,(255,255,255),0.72),0.24);
            let layout=cover_motion::Layout{box_size:art,inset:0,radius:art_radius.to_bits(),note_size,note,tile:true,filtered:false};
            self.card_cache.cover_fade.paint(frame,layout,&mut b,pad,art_y,|base|{
                base.fill_rr(0,0,art,art,art_radius,tint,18);
                icon_at(base,(0,0,art,art),note_size,"\u{E8D6}",note);
            });
        }else{
            match &self.snap.art {
                Some(cover_art)=>b.art(cover_art,pad,art_y,art,art_radius),
                None=>{b.fill_rr(pad,art_y,art,art,art_radius,tint,18);
                    icon_at(&mut b,(pad,art_y,art,art),note_size,"\u{E8D6}",muted);}
            }
        }

        let actions = geometry.copy.2;
        let row_y = geometry.row_y;
        let info_top = geometry.info_top;
        let info_h = row_y - self.px(2.) - info_top;
        let control_right = right;
        let sync = self.card_sync_state();
        let tr = self.card_translation_state();
        // Keep the approved slot grid. A single Sync badge occupies the
        // right-hand slot only when Translate is actually hidden (None).
        // The same rect controls the glyph, hit area and metadata reservation.
        let sync_rect = if tr.is_some() { geometry.sync } else { geometry.translate };
        let lights = [badge_light(&mut self.sync_fade, sync), badge_light(&mut self.card_cache.trans_fade, tr)];
        let offsets = self.card_cache.search_offsets([sync == Some(0), tr == Some(0)], self.scale);
        let (title, artist, album) =
            card_metadata(&self.snap.title, &self.snap.artist, &self.snap.album);
        let title = if title.is_empty() {
            t("Unknown track", "Неизвестный трек")
        } else {
            title
        };
        let mut first_badge = None;
        for (index, hit, state, rect) in [
            (1, Hit::TranslationInfo, tr, geometry.translate),
            (0, Hit::SyncInfo, sync, sync_rect),
        ] {
            let Some(state) = state else { continue; };
            let (left, top, side, _) = rect;
            first_badge = Some(left);
            let k = self.button_amount(hit);
            let light = lights[index];
            let ink = mix(muted, accent, light);
            let opacity = 19. + 15.*light + 18.*self.hover_opacity(hit) + 240.*k.max(0.);
            tile(&mut b, rect, self.scale*10., accent, opacity as u32, k);
            let centre = (left as f32+side as f32/2., top as f32+side as f32/2.);
            if state == 0 {
                let (dx, dy) = offsets[index];
                search_icon(&mut b, (centre.0+dx, centre.1+dy), 19.*self.scale*(1.+k), ink);
            } else if hit == Hit::SyncInfo {
                sync_glyph(&mut b, rect, self.scale, k, ink, accent, light);
            } else {
                translation_icon(&mut b, centre, 19.*self.scale*(1.+k), ink, state == 2);
            }
            self.card_hits.push((left, top, side, side, hit));
        }
        let status_right = first_badge.map_or(control_right, |x| x-self.px(12.));
        let available = first_badge.map_or(tw, |_| (status_right-tx).max(1));
        let artist_h = if artist.is_empty() { 0 } else { self.px(23.) };
        let album_h = if album.is_empty() { 0 } else { self.px(22.) };
        let title_h = (info_h - artist_h - album_h).min(self.px(37.));
        let mut y = info_top + (info_h - title_h - artist_h - album_h) / 2;
        let metadata_face = text_fonts::face(self.set.text_font);
        for (i, (text, height, minimum, maximum, weight, color)) in [
            (
                title,
                title_h,
                16.,
                27.,
                700,
                fg,
            ),
            (artist, artist_h, 13., 18., 550, muted),
            (album, album_h, 12., 16., 400, secondary),
        ]
        .into_iter()
        .enumerate()
        {
            if height <= 0 {
                continue;
            }
            let style = LabelStyle {
                w: if y<info_top+self.px(36.){available}else{tw},
                h: height,
                min: self.px(minimum),
                max: self.px(maximum),
                weight,
                face: metadata_face.clone(),
            };
            self.card_cache.line(&mut b, i, (tx, y), text, style, color);
            y += height;
        }
        let source_name =
            (self.card_hover == Some(Hit::Source)).then(|| media::pretty_source(&self.snap.source));
        // The quality hint stays in the band above metadata, right of the
        // raised artwork, without overlapping the badge or receiving input.
        let hint=(self.card_hover==Some(Hit::TranslationInfo)).then(||self.translation_hint(tr)).flatten();
        let normal = self
            .lyrics_card_status()
            .filter(|(k,_)|*k!="Word Sync")
            .map(|(key, action)| (loc::tr(key), action))
            .or_else(|| source_name.as_deref().map(|name| (name, None)));
        let status=hint.map(|key|(loc::tr(key),None)).or(normal);
        if let Some((text, action)) = status {
            let mut font = make_font(self.px(11.), 600, text_face());
            let available = (status_right - tx).max(1);
            let full_width = mask_text_width(font, text) + self.px(18.);
            let mut width = full_width.min(available);
            let mut height = self.px(17.);
            let mut wrap = None;
            if hint.is_some() && full_width > available {
                width = available;
                height = (info_top - self.px(2.)).max(height);
                let layout = fit_card_hint(text, (width - 2*self.px(6.)).max(1),
                    self.px(11.).min(height / 2).max(1), self.px(8.), height / 2);
                del_font(font);
                font = make_font(layout.size, 600, text_face());
                wrap = Some(layout.split);
            }
            let left = status_right - width;
            let top = (info_top - height) / 2;
            let hovered = action.is_some_and(|a| self.card_hover == Some(Hit::LyricsButton(a)));
            let color = if text == "Word Sync" || hovered {
                accent
            } else {
                secondary
            };
            b.fill_rr(
                left,
                top,
                width,
                height,
                height as f32 * 0.5,
                color,
                if hovered { 44 } else { 18 },
            );
            if let Some(split) = wrap.filter(|&split| split < text.len()) {
                let half = height / 2;
                let inset = self.px(6.);
                let lines = [(text[..split].trim_end(), top, half),
                    (text[split..].trim_start(), top + half, height - half)];
                for (line, y, h) in lines {
                    text_at(&mut b, (left + inset, y, (width - 2*inset).max(1), h),
                        font, line, color, DT_CENTER);
                }
            } else {
                text_at(&mut b, (left, top, width, height), font, text, color,
                    DT_CENTER | DT_END_ELLIPSIS);
            }
            del_font(font);
            if let Some(action) = action {
                self.card_hits
                    .push((left, 0, width, info_top, Hit::LyricsButton(action)));
            }
        }

        if self.set.card_buttons {
            for (i, hit) in [Hit::Prev, Hit::Toggle, Hit::Next].into_iter().enumerate() {
                let rect = geometry.playback[i];
                let (x, y, side, _) = rect;
                let cx = x + side / 2;
                let cy = y + side / 2;
                let mut color = fg;
                let d=self.swell(hit);
                if hit == Hit::Toggle {
                    play_button::disc(&mut b,rect,accent,self.button_amount(hit));
                    color = (42, 25, 43);
                } else {
                    let k=self.button_amount(hit);
                    let limit = if hit == Hit::Prev { geometry.prev_expansion_limit() } else { f32::INFINITY };
                    tile_limited_x(&mut b,rect,9.*self.scale,tint,
                        (22.*self.hover_opacity(hit)+200.*k.max(0.)) as u32,k,limit);
                }
                let glyph_h = (self.px(14.0)+d).max(2);
                let glyph_w = (self.px(10.0)+d).max(2);
                let stroke = self.px(2.0).max(1);
                let yy = cy - glyph_h / 2;
                if hit == Hit::Toggle {
                    let now=Instant::now();
                    let want=self.play_wanted(now);
                    let m=self.card_cache.play_motion.get_or_insert_with(||play_button::Motion::idle(want,now));
                    m.aim(want,now);let blend=m.frame(now);
                    play_button::glyph(&mut b,cx,cy,self.px(10.),self.px(14.),stroke,self.px(3.).max(1),side%2!=0,
                        self.px(18.) as f32*self.button_amount(hit),blend,color);
                } else {
                    let skip = (stroke + self.px(2.0)) / 2;
                    let xx = cx - glyph_w / 2
                        + match hit {
                            Hit::Prev => skip,
                            Hit::Next => -skip,
                            _ => self.px(1.0),
                        };
                    triangle(&mut b, xx, yy, glyph_w, glyph_h, hit == Hit::Prev, color);
                    if hit != Hit::Toggle {
                        let stop_x = if hit == Hit::Prev {
                            xx - stroke - self.px(2.0)
                        } else {
                            xx + glyph_w + self.px(2.0)
                        };
                        b.fill_rr(stop_x, yy, stroke, glyph_h, stroke as f32 / 2.0, color, 255);
                    }
                }
                self.card_hits.push((x, y, side, side, hit));
            }
        }
        if self.set.card_options&2!=0 {
            let rect = geometry.shuffle;
            let (x,hit,glyph)=(rect.0,Hit::Shuffle,"\u{E8B1}");
            // Press and hover still animate the tile; its "on" colour belongs
            // exclusively to the player's observed state, including after an OFF action.
            let glow=if self.snap.shuffle==Some(true){1.}else{0.};
            let d=self.swell(hit);
            tile(&mut b,rect,10.*self.scale,accent,20+(22.*self.hover_opacity(hit)+45.*glow) as u32,self.button_amount(hit));
            if shuffle::smart_visible(&self.snap) {
                shuffle::draw_legacy_smart(&mut b,rect,self.scale,d,self.px(18.)+d,glyph,mix(tint,accent,glow));
            } else {
                icon_at(&mut b,rect,self.px(18.)+d,glyph,mix(tint,accent,glow));
            }
            if self.snap.has_session {self.card_hits.push((x,rect.1,rect.2,rect.3,hit));}
        }
        if self.snap.has_session && self.set.card_options&4!=0
            && !clipboard::track_text(&self.snap.title, &self.snap.artist).is_empty()
        {
            let rect = geometry.copy;
            let x = rect.0;
            let (glyph, color) = match self.copy_feedback {
                Some((true, _)) => ("\u{E73E}", accent),
                Some((false, _)) => ("\u{E711}", (255, 163, 165)),
                None => ("\u{E8C8}", tint),
            };
            let d=self.swell(Hit::Copy);
            tile(&mut b,rect,10.*self.scale,accent,20+(22.*self.hover_opacity(Hit::Copy)) as u32,self.button_amount(Hit::Copy));
            if let Some((true,at))=self.copy_feedback {
                let t=(at.elapsed().as_secs_f32()/0.25).min(1.);
                let a=(t*3.).min(1.);
                let z=((t*3.-1.)/2.).max(0.);
                let mut path=vec![[4.,12.,4.+5.*a,12.+5.*a]];
                if z>0. {path.push([9.,17.,9.+11.*z,17.-11.*z]);}
                ink_path(&mut b,((x+actions/2) as f32,(row_y+actions/2) as f32),18.*self.scale,&path,accent);
            } else {icon_at(&mut b,rect,self.px(18.)+d,glyph,color);}
            self.card_hits.push((x, rect.1, rect.2, rect.3, Hit::Copy));
        }

        if self.set.card_progress {
            let seek_y = row_y + actions + self.px(3.0);
            let seek_h = self.px(32.0);
            let font = make_font(self.px(12.0), 550, text_face());
            let timeline_pos=self.cursor_time();
            let left = if self.snap.dur_ms > 0 {
                fmt_time(timeline_pos)
            } else {
                "—".into()
            };
            let end = if self.snap.dur_ms > 0 {
                fmt_time(self.snap.dur_ms)
            } else {
                "—".into()
            };
            // Reserve a fixed time column for the entire track, including its
            // longest possible timestamp. Digits can have proportional widths.
            let template: String = end
                .chars()
                .map(|c| if c.is_ascii_digit() { '8' } else { c })
                .collect();
            let time_w =
                mask_text_width(font, &template).max(self.px(if self.snap.dur_ms >= 3_600_000 {
                    59.
                } else {
                    36.
                }));
            text_at(
                &mut b,
                (pad, seek_y, time_w, seek_h),
                font,
                &left,
                fg,
                DT_LEFT,
            );
            text_at(
                &mut b,
                (right - time_w, seek_y, time_w, seek_h),
                font,
                &end,
                fg,
                DT_RIGHT,
            );
            del_font(font);
            let x = pad + time_w + self.px(11.0);
            let width = (right - x - time_w - self.px(11.0)).max(1);
            let seek = self.thumb(Hit::Seek);
            let frac = seek.map_or_else(|| self.fraction(), |m| m.head);
            // A playback position is known, but a full-track audio envelope isn't.
            // Keep the 32-pixel hit target around a slim, continuous timeline.
            let thickness = self.px(5.0).max(2);
            let top = seek_y + (seek_h - thickness) / 2;
            let radius = thickness as f32 * 0.5;
            b.fill_rr(x, top, width, thickness, radius, tint, 52);
            let stamp=self.progress_stamp(width,frac,timeline_pos);
            self.card_cache.progress=Some((width,stamp));
            let played=stamp.0;
            if played > 0 {
                b.fill_rr(
                    x,
                    top,
                    played,
                    thickness,
                    radius.min(played as f32 * 0.5),
                    accent,
                    255,
                );
            }
            if self.snap.dur_ms > 0 || self.snap.timeline_pending {
                if seek.is_some() || self.card_hover == Some(Hit::Seek) {
                    let drop = seek.unwrap_or_else(|| DropMotion::new(frac));
                    let span = (width - 1) as f32;
                    let cy = top as f32 + thickness as f32 * 0.5;
                    drop.paint(
                        &mut b,
                        x as f32 + 0.5 + span * frac,
                        cy,
                        span,
                        self.scale * (5.5 + 2.2 * drop.pressure),
                        self.scale,
                        accent,
                        false,
                    );
                }
                self.card_hits.push((x, seek_y, width, seek_h, Hit::Seek));
            }
        }

        if languages {
            let y=footer-self.px(36.);
            let height=self.px(30.);
            let active=if self.set.translation.mode==0{0}else if self.set.dual {2}else{1};
            let font=make_font(self.px(13.),600,text_face());
            b.fill_rr(pad,y,right-pad,height,self.px(9.) as f32,tint,16);
            let target=match self.card_pressed {Some(Hit::Language(i))=>i as usize,_=>active};
            let fraction=self.mode_x(target);
            let mode=self.card_pressed.or(self.pulse.map(|v|v.0)).and_then(|hit|if let Hit::Language(i)=hit{Some(i)}else{None}).unwrap_or(active as u32);
            let k=self.button_amount(Hit::Language(mode));
            let pad_x=self.px(3.);
            let pad_y=self.px(3.);
            let selected = geometry.language_tile(fraction, y, height, pad_x, pad_y);
            tile(&mut b,selected,10.*self.scale,accent,(59.+k*250.) as u32,k.min(0.1));
            for (i,label) in ["Оригинал","Перевод","Оба языка"].iter().enumerate(){
                let rect = geometry.language_cell(i, y, height);
                let hit=Hit::Language(i as u32);
                text_at(&mut b,rect,font,loc::tr(label),if active==i{tint}else{muted},DT_CENTER|DT_END_ELLIPSIS);
                self.card_hits.push((rect.0,rect.1,rect.2,rect.3,hit));
            }
            del_font(font);
        }
        let hh = self.px(40.0);
        let y = footer + (h - footer - hh) / 2;
        let ww = (w - 2 * pad - self.px(46.0).max(44)) / 2;
        let volume_x = right - ww;
        let source_x = pad + ww;
        let source_w = volume_x - source_x;
        for x in [pad, volume_x] {
            b.fill_rr(x, y, ww, hh, self.px(11.0) as f32, tint, 16);
        }
        let step_w = self.px(29.0);
        let font = make_font(self.px(13.0), 600, text_face());
        let enabled = self.lyrics_in_card() && self.card_song.is_some();
        let offset = if self.offset_save_failed.is_some() {
            loc::tr("Ошибка записи").to_owned()
        } else if enabled {
            format!("{:+} {}", self.set.song_offset, loc::tr("мс"))
        } else {
            "—".into()
        };
        let label = format!("{} {}", loc::tr("Текст"), offset);
        let cw = ww - 2 * step_w;
        let label_font = if mask_text_width(font, &label) > cw {
            make_font(self.px(11.0), 600, text_face())
        } else {
            font
        };
        text_at(
            &mut b,
            (pad + step_w, y, cw, hh),
            label_font,
            &label,
            accent,
            DT_CENTER,
        );
        if label_font != font {
            del_font(label_font);
        }
        for (x, hit) in [(pad, Hit::Later), (pad + ww - step_w, Hit::Earlier)] {
            if enabled {
                let k=self.button_amount(hit);
                tile(&mut b,(x,y+3,step_w,hh-6),8.*self.scale,accent,(30.*self.hover_opacity(hit)+200.*k.max(0.)) as u32,k);
            }
            let length = self.px(13.0)+self.swell(hit);
            let thickness = self.px(2.0).max(1);
            let cx = x + step_w / 2;
            let cy = y + hh / 2;
            let c = if enabled { fg } else { secondary };
            b.fill_rr(
                cx - length / 2,
                cy - thickness / 2,
                length,
                thickness,
                1.0,
                c,
                if enabled { 255 } else { 100 },
            );
            if hit == Hit::Earlier {
                b.fill_rr(
                    cx - thickness / 2,
                    cy - length / 2,
                    thickness,
                    length,
                    1.0,
                    c,
                    if enabled { 255 } else { 100 },
                );
            }
            if enabled {
                self.card_hits.push((x, y, step_w, hh, hit));
            }
        }
        source_mark(
            &mut b,
            &self.snap.source,
            (source_x, y, source_w, hh),
            (source_x, footer+1, source_w, h-footer-2),
            self.px(23.0),
            secondary,
        );
        self.card_hits
            .push((source_x, y, source_w, hh, Hit::Source));

        let speaker_w = self.px(32.0);
        let number_w = self.px(38.0);
        let track_x = volume_x + speaker_w;
        let track_w = (ww - speaker_w - number_w - self.px(6.0)).max(1);
        let track_h = self.px(5.0).max(1);
        let track_y = y + (hh - track_h) / 2;
        let icon = if self.card_volume == Some(0) {
            "\u{E74F}"
        } else {
            "\u{E767}"
        };
        icon_at(
            &mut b,
            (volume_x, y, speaker_w, hh),
            self.px(17.0),
            icon,
            muted,
        );
        b.fill_rr(
            track_x,
            track_y,
            track_w,
            track_h,
            track_h as f32 / 2.0,
            tint,
            45,
        );
        if let Some(value) = self.card_volume {
            let drop = self
                .thumb(Hit::Volume)
                .unwrap_or_else(|| DropMotion::new(value as f32 / 100.));
            let span = (track_w - 1) as f32;
            let fill = drop.head * span;
            b.fill_rr(
                track_x,
                track_y,
                fill.round() as i32,
                track_h,
                track_h as f32 / 2.,
                accent,
                255,
            );
            let hover = if self.card_hover == Some(Hit::Volume) {
                1.
            } else {
                0.
            };
            let r = self.scale * (5. + hover * (1. - drop.pressure) + 2.2 * drop.pressure);
            drop.paint(
                &mut b,
                track_x as f32 + 0.5 + fill,
                track_y as f32 + track_h as f32 * 0.5,
                span,
                r,
                self.scale,
                accent,
                false,
            );
            self.card_hits.push((track_x, y, track_w, hh, Hit::Volume));
            self.card_hits.push((volume_x, y, speaker_w, hh, Hit::Mute));
        } else if self.volume.listening() {
            // A paused or recently relaunched player may publish its slider later.
            // Keep the track interactive while the first reading is pending.
            self.card_hits.push((track_x, y, track_w, hh, Hit::Volume));
            b.fill_rr(track_x,track_y,track_w,track_h,track_h as f32/2.,accent,85);
        }
        let label = self
            .card_volume
            .map_or_else(|| if self.volume.listening() {"…"} else {"—"}.to_owned(), |v| format!("{v}%"));
        text_at(
            &mut b,
            (right - number_w, y, number_w - self.px(6.0), hh),
            font,
            &label,
            fg,
            DT_RIGHT,
        );
        del_font(font);
        self.card_buf = Some(b);
        self.card_dirty = false;
    }
}

#[test]
fn card_restores_previous_opacity_in_both_themes() {
    for (light, alpha) in [(false, 246), (true, 250)] {
        let card = background(388, 238, 18.0, (148, 104, 220), 182, light);
        assert_eq!(card.px[0], 0);
        for y in [20, 150, 210] {
            assert_eq!(card.px[y * 388 + 40] >> 24, alpha);
        }
    }
}

#[cfg(test)]
mod drag_tests {
    use super::*;

    fn copy_mask_moment(mask: &[u8], w: i32) -> (f64, f64, f64) {
        let (mut weight, mut x, mut y) = (0., 0., 0.);
        for (i, &v) in mask.iter().enumerate() {
            let a = f64::from(v);
            weight += a;
            x += a * (i as i32 % w) as f64;
            y += a * (i as i32 / w) as f64;
        }
        assert!(weight > 0.);
        (weight, x / weight, y / weight)
    }

    #[test]
    fn copy_mask_moves_by_fractional_dip_without_changing_tile_dimensions() {
        let mut mask = vec![0; 9 * 9];
        mask[4 * 9 + 4] = 255;
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let moved = copy_shift_mask(&mask, 9, 9, scale);
            assert_eq!(moved.len(), mask.len());
            let (mass, x, y) = copy_mask_moment(&moved, 9);
            assert!((mass - 255.).abs() <= 2.);
            assert!((x - (4. - f64::from(scale))).abs() < 0.01);
            assert!((y - (4. + 0.5 * f64::from(scale))).abs() < 0.01);
        }
    }

    // Independent golden: follow the two exported SVG path literals, not
    // the production rounded-rectangle SDF. Flatten arcs into 128 chords,
    // stamp round strokes onto a sample lattice, scan-fill the occluding
    // front path and its 2.625 DIP mask stroke, then average the union once.
    fn copy_svg_reference(w: i32, h: i32, scale: f32, pulse: i32) -> Vec<u8> {
        fn arc(path: &mut Vec<(f64, f64)>, cx: f64, cy: f64, start: f64) {
            for i in 1..=128 {
                let t = (start + 90. * f64::from(i) / 128.).to_radians();
                path.push((cx + 3.15 * t.cos(), cy + 3.15 * t.sin()));
            }
        }
        let mut front = vec![(12.75, 12.7), (20.1, 12.7)];
        arc(&mut front, 20.1, 15.85, -90.);
        front.push((23.25, 24.25));
        arc(&mut front, 20.1, 24.25, 0.);
        front.push((12.75, 27.4));
        arc(&mut front, 12.75, 24.25, 90.);
        front.push((9.6, 15.85));
        arc(&mut front, 12.75, 15.85, 180.);
        front.push((12.75, 12.7));

        let mut rear = vec![(18., 7.45), (24.3, 7.45)];
        arc(&mut rear, 24.3, 10.6, -90.);
        rear.push((27.45, 20.05));
        arc(&mut rear, 24.3, 20.05, 0.);
        rear.push((18., 23.2));
        arc(&mut rear, 18., 20.05, 90.);
        rear.push((14.85, 10.6));
        arc(&mut rear, 18., 10.6, 180.);
        rear.push((18., 7.45));

        let scale = f64::from(scale);
        const N: i32 = 8;
        let size = (scale + f64::from(pulse) / (21. * 1.2)) * f64::from(N);
        let x0 = f64::from(w) / 2. * f64::from(N) - 18. * size;
        let y0 = (f64::from(h) / 2. + scale) * f64::from(N) - 19. * size;
        let (ww, hh) = (w * N, h * N);
        let lattice = |path: &[(f64,f64)]| path.iter().map(|p| (x0 + p.0*size, y0 + p.1*size)).collect::<Vec<_>>();
        let front=lattice(&front);
        let rear=lattice(&rear);
        let stamp = |path: &[(f64,f64)], radius: f64, grid: &mut [bool]| {
            for pair in path.windows(2) {
                let a = pair[0]; let b = pair[1];
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let ll = dx * dx + dy * dy;
                if ll < 1e-20 { continue; }
                let x_min = ((a.0.min(b.0) - radius).floor() as i32).max(0);
                let y_min = ((a.1.min(b.1) - radius).floor() as i32).max(0);
                let x_max = ((a.0.max(b.0) + radius).ceil() as i32).min(ww);
                let y_max = ((a.1.max(b.1) + radius).ceil() as i32).min(hh);
                for yy in y_min..y_max {
                    for xx in x_min..x_max {
                        let j = (yy * ww + xx) as usize;
                        if grid[j] { continue; }
                        let (u, v) = (f64::from(xx) + 0.5 - a.0, f64::from(yy) + 0.5 - a.1);
                        let t = ((u * dx + v * dy) / ll).clamp(0., 1.);
                        grid[j] = (u - t * dx).powi(2) + (v - t * dy).powi(2) <= radius * radius;
                    }
                }
            }
        };
        let mut fg=vec![false; (ww*hh) as usize];
        let mut bg=fg.clone();
        let mut mask=fg.clone();
        stamp(&front, 1.785*size/2., &mut fg);
        stamp(&rear, 1.785*size/2., &mut bg);
        stamp(&front, 2.625*size/2., &mut mask);
        // Fill from exact scan-line intersections of the closed front path.
        for yy in 0..hh {
            let y=f64::from(yy)+0.5;
            let mut left=f64::INFINITY; let mut right=f64::NEG_INFINITY;
            for p in front.windows(2) {
                let (a,b)=(p[0],p[1]);
                if (a.1>y)!=(b.1>y) {
                    let x=a.0+(b.0-a.0)*(y-a.1)/(b.1-a.1);
                    left=left.min(x); right=right.max(x);
                }
            }
            if left < right {
                for xx in ((left-0.5).ceil() as i32).max(0)..((right-0.5).floor() as i32+1).min(ww) {
                    mask[(yy*ww+xx) as usize]=true;
                }
            }
        }
        let mut gold = vec![0; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let mut n = 0;
                for sy in 0..N {
                    for sx in 0..N {
                        let j=((y * N + sy) * ww + x * N + sx) as usize;
                        n += i32::from(fg[j] || (!mask[j] && bg[j]));
                    }
                }
                gold[(y * w + x) as usize] = ((n * 255 + N * N / 2) / (N * N)) as u8;
            }
        }
        gold
    }

    #[test]
    fn copy_vector_matches_selected_editor_svg_not_mirrored_at_every_dpi_and_pulse() {
        for scale in [1_f32, 1.25, 1.5, 1.75, 2.] {
            let side = (36. * scale).round() as i32;
            for pulse in -1..=4 {
                let actual = copy_vector_mask(side, side, scale, pulse);
                let expected = copy_svg_reference(side, side, scale, pulse);
                let max_error = actual.iter().zip(&expected).map(|(&a, &b)| a.abs_diff(b)).max().unwrap();
                let sum_error: u32 = actual.iter().zip(&expected).map(|(&a, &b)| u32::from(a.abs_diff(b))).sum();
                // Only an arc flattened to chords can differ (one subpixel
                // sample). Bounds and interior orientation must be identical.
                assert!(max_error <= 4 && sum_error <= 48, "scale={scale} pulse={pulse} max={max_error} sum={sum_error}");
                assert!(actual.iter().enumerate().all(|(i,&a)| a == 0 ||
                    (i % side as usize > 0 && i % side as usize + 1 < side as usize &&
                     i / side as usize > 0 && i / side as usize + 1 < side as usize)));
                let mirror_error = (0..side).flat_map(|y| (0..side).map(move |x| (x,y)))
                    .map(|(x,y)| u32::from(actual[(y*side+x) as usize].abs_diff(expected[(y*side+side-1-x) as usize]))).sum::<u32>();
                assert!(mirror_error > 5000, "orientation must be asymmetric");
                if let Some(dir) = std::env::var_os("WAVEBAR_QA_COPY_GOLDEN") {
                    let dir = std::path::PathBuf::from(dir);
                    let dpi = (scale * 100.) as u32;
                    std::fs::write(dir.join(format!("candidate-copy-{dpi}-{pulse}.raw")), &*actual).unwrap();
                    std::fs::write(dir.join(format!("svg-reference-copy-{dpi}-{pulse}.raw")), &expected).unwrap();
                }
            }
        }
    }


    #[test]
    fn copy_icon_native_frames_keep_tile_hits_and_check_error_feedback() {
        let mut a = App::new();
        a.set.card_progress = true;
        a.set.card_buttons = true;
        a.set.card_options = 4;
        a.snap.has_session = true;
        a.snap.title = "Fixture track".into();
        a.snap.artist = "Fixture artist".into();
        a.snap.album = "Fixture album".into();
        a.snap.source = "Fixture.exe".into();
        a.snap.playing = false;
        a.snap.pos_ms = 31_000;
        a.snap.dur_ms = 88_000;
        a.card_volume = Some(50);
        let export = std::env::var_os("WAVEBAR_QA_COPY").and_then(|_| std::env::var_os("WAVEBAR_QA_DIR"));
        let crop = |b: &Buf, (x, y, w, h): Area| {
            (y..y+h).flat_map(|row| {
                let left = (row * b.w + x) as usize;
                b.px[left..left + w as usize].iter().copied()
            }).collect::<Vec<_>>()
        };
        let mut frames = 0;
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            a.scale = scale;
            a.card_hover = None;
            a.hover_fade = None;
            a.pulse = None;
            a.card_pressed = None;
            a.copy_feedback = None;
            a.render_card();
            let hits = a.card_hits.clone();
            let &(x,y,w,h,_) = hits.iter().find(|r| r.4 == Hit::Copy).unwrap();
            let rect = (x,y,w,h);
            assert_eq!(rect, (a.px(388.) - a.px(17.) - a.px(36.),
                a.px(17.) + a.px(90.), a.px(36.), a.px(36.)));
            let dpi = (scale * 100.) as u32;
            let glyph = "\u{E8C8}";
            let tint = (255,255,255);
            let tone = (164,112,156);
            let accent = mix(tone, (255,255,255), 0.72);
            for (state, hovered, pressed) in [("idle",false,false),("hover",true,false),("pressed",false,true)] {
                a.card_hover = if hovered { Some(Hit::Copy) } else { None };
                a.card_pressed = if pressed { Some(Hit::Copy) } else { None };
                a.copy_feedback = None;
                a.render_card();
                assert!(a.card_hits == hits);
                let d = a.swell(Hit::Copy);
                let old_size = a.px(18.) + d;
                let new_size = a.px(21.) + d;
                let font = make_font(new_size, 400, icon_face());
                let mask = caption_mask(font, glyph, w, h, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
                del_font(font);
                let old_font = make_font(old_size, 400, icon_face());
                let old_mask = caption_mask(old_font, glyph, w, h, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
                del_font(old_font);
                let moved = copy_shift_mask(&mask, w, h, scale);
                let (mass, old_x, old_y) = copy_mask_moment(&mask, w);
                let (new_mass, new_x, new_y) = copy_mask_moment(&moved, w);
                assert!(mass > copy_mask_moment(&old_mask, w).0);
                assert!((mass - new_mass).abs() / mass < 0.015);
                assert!((new_x - old_x + f64::from(scale)).abs() < 0.05);
                assert!((new_y - old_y - 0.5*f64::from(scale)).abs() < 0.05);
                // No antialiased ink can leak across the tile/hit zone edges.
                assert!(moved.iter().enumerate().all(|(i,&v)| v == 0 ||
                    (i % w as usize > 0 && i % w as usize + 1 < w as usize &&
                     i / w as usize > 0 && i / w as usize + 1 < h as usize)));
                let mut blank = a.card_cache.background.as_ref().unwrap().1.clone();
                tile(&mut blank,rect,10.*scale,accent,20+(22.*a.hover_opacity(Hit::Copy)) as u32,a.button_amount(Hit::Copy));
                let expected = copy_svg_reference(w,h,scale,d);
                let actual = copy_vector_mask(w,h,scale,d);
                assert!(expected.iter().zip(actual.iter()).all(|(&a,&b)| a.abs_diff(b)<=4));
                let mut reference = blank.clone();
                reference.text(&old_mask,w,h,x,y,tint,255);
                let mut released = blank.clone();
                released_copy_icon_at(&mut released,rect,new_size,scale,glyph,tint);
                let current = a.card_buf.as_ref().unwrap();
                assert_eq!(crop(current,rect),crop(&reference,rect));
                assert_ne!(crop(current,rect),crop(&released,rect));
                if let Some(dir) = &export {
                    // Exact same native frame outside the Copy ink.
                    let with_tile = |from: &Buf| {
                        let mut frame = current.clone();
                        for row in y..y+h {
                            let j = (row * frame.w + x) as usize;
                            frame.px[j..j+w as usize].copy_from_slice(&from.px[j..j+w as usize]);
                        }
                        frame
                    };
                    let dir = std::path::PathBuf::from(dir);
                    crate::app_tests::save(dir.join(format!("copy-{dpi}-{state}-blank.bmp")),&with_tile(&blank));
                    crate::app_tests::save(dir.join(format!("copy-{dpi}-{state}-released.bmp")),&with_tile(&released));
                    crate::app_tests::save(dir.join(format!("copy-{dpi}-{state}-candidate.bmp")),current);
                    std::fs::write(dir.join(format!("copy-{dpi}-{state}-rect.txt")),format!("{x} {y} {w} {h} {d}")).unwrap();
                }
                frames += 1;
            }
            a.card_hover = None;
            a.card_pressed = None;
            for ok in [false,true] {
                a.copy_feedback = Some((ok, Instant::now()-Duration::from_secs(1)));
                a.render_card();
                assert!(a.card_hits == hits);
                let mut reference = a.card_cache.background.as_ref().unwrap().1.clone();
                tile(&mut reference,rect,10.*scale,accent,20,0.);
                if ok {
                    let path = vec![[4.,12.,9.,17.],[9.,17.,20.,6.]];
                    ink_path(&mut reference,((x+w/2) as f32,(y+h/2) as f32),18.*scale,&path,accent);
                } else {
                    icon_at(&mut reference,rect,a.px(18.),"\u{E711}",(255,163,165));
                }
                let current = a.card_buf.as_ref().unwrap();
                assert_eq!(crop(current,rect),crop(&reference,rect));
                if let Some(dir) = &export {
                    let state = if ok { "check" } else { "error" };
                    crate::app_tests::save(std::path::PathBuf::from(dir).join(format!("copy-{dpi}-{state}.bmp")),current);
                }
                frames += 1;
            }
        }
        assert_eq!(frames,25);
    }

    #[test]
    fn shuffle_selected_native_frames_keep_tile_hits_and_observed_states() {
        let mut a = App::new();
        a.set.card_progress = true;
        a.set.card_buttons = true;
        a.set.card_options = 2;
        a.snap.has_session = true;
        a.snap.title = "Fixture track".into();
        a.snap.artist = "Fixture artist".into();
        a.snap.album = "Fixture album".into();
        a.snap.source = "Spotify.exe".into();
        a.snap.playing = false;
        a.snap.pos_ms = 31_000;
        a.snap.dur_ms = 88_000;
        a.snap.shuffle_session = 1;
        a.card_volume = Some(50);
        let accent = mix((164,112,156), (255,255,255), 0.72);
        let tint=(255,255,255);
        let crop = |b: &Buf, (x, y, w, h): Area| {
            (y..y+h).flat_map(|row| {
                let left = (row * b.w + x) as usize;
                b.px[left..left + w as usize].iter().copied()
            }).collect::<Vec<_>>()
        };
        let export = std::env::var_os("WAVEBAR_QA_COPY").and_then(|_| std::env::var_os("WAVEBAR_QA_DIR"));
        let mut frames=0;
        for scale in [1_f32,1.25,1.5,1.75,2.] {
            a.scale=scale;
            a.hover_fade=None;
            a.pulse=None;
            a.card_hover=None;
            a.card_pressed=None;
            a.snap.shuffle=Some(false);
            a.snap.shuffle_smart=false;
            a.render_card();
            let hits=a.card_hits.clone();
            let &(x,y,w,h,_) = hits.iter().find(|r|r.4==Hit::Shuffle).unwrap();
            let rect=(x,y,w,h);
            assert_eq!(rect,(a.px(388.)-a.px(17.)-2*a.px(36.)-a.px(5.),
                a.px(17.)+a.px(90.),a.px(36.),a.px(36.)));
            let dpi=(scale*100.) as u32;
            for (mode, on, smart) in [("off",false,false),("normal",true,false),("smart",true,true)] {
                a.snap.shuffle=Some(on);
                a.snap.shuffle_smart=smart;
                assert_eq!(shuffle::smart_visible(&a.snap),smart);
                let glow=u8::from(on) as f32;
                for (state, hovered,pressed) in [("idle",false,false),("hover",true,false),("pressed",false,true)] {
                    a.card_hover=if hovered {Some(Hit::Shuffle)}else{None};
                    a.card_pressed=if pressed{Some(Hit::Shuffle)}else{None};
                    a.render_card();
                    assert!(a.card_hits==hits);
                    let d=a.swell(Hit::Shuffle);
                    let mut blank=a.card_cache.background.as_ref().unwrap().1.clone();
                    tile(&mut blank,rect,10.*scale,accent,20+(22.*a.hover_opacity(Hit::Shuffle)+45.*glow) as u32,a.button_amount(Hit::Shuffle));
                    let color=mix(tint,accent,glow);
                    let mut candidate=blank.clone();
                    if smart {shuffle::draw_legacy_smart(&mut candidate,rect,scale,d,a.px(18.)+d,"\u{E8B1}",color);}
                    else {icon_at(&mut candidate,rect,a.px(18.)+d,"\u{E8B1}",color);}
                    let mut released=blank.clone();
                    shuffle::draw_released_for_test(&mut released,rect,scale,d,smart,color);
                    let current=a.card_buf.as_ref().unwrap();
                    assert_eq!(crop(current,rect),crop(&candidate,rect));
                    assert_ne!(crop(current,rect),crop(&released,rect));
                    if let Some(dir)=&export {
                        let with_tile=|from:&Buf| {
                            let mut frame=current.clone();
                            for row in y..y+h {
                                let j=(row*frame.w+x) as usize;
                                frame.px[j..j+w as usize].copy_from_slice(&from.px[j..j+w as usize]);
                            }
                            frame
                        };
                        let dir=std::path::PathBuf::from(dir);
                        crate::app_tests::save(dir.join(format!("shuffle-{dpi}-{mode}-{state}-blank.bmp")),&with_tile(&blank));
                        crate::app_tests::save(dir.join(format!("shuffle-{dpi}-{mode}-{state}-released.bmp")),&with_tile(&released));
                        crate::app_tests::save(dir.join(format!("shuffle-{dpi}-{mode}-{state}-candidate.bmp")),current);
                        std::fs::write(dir.join(format!("shuffle-{dpi}-{mode}-{state}-rect.txt")),format!("{x} {y} {w} {h} {d}")).unwrap();
                    }
                    frames+=1;
                }
            }
        }
        assert_eq!(frames,45);
    }


    fn test_card() -> App {
        let mut a = App::new();
        a.scale = 1.;
        a.set.card_progress = true;
        a.set.card_buttons = true;
        a.snap.has_session = true;
        a.snap.title = "танцор".into();
        a.snap.artist = "madk1d".into();
        a.snap.album = "sexyswag".into();
        a.snap.source = "Spotify.exe".into();
        a.snap.pos_ms = 71_000;
        a.snap.dur_ms = 88_000;
        a.snap.playing = false;
        a.card_volume = Some(50);
        a.render_card();
        a
    }

    #[test]
    fn shuffle_colour_tracks_player_state_in_both_directions_not_command_feedback() {
        let mut a = test_card();
        a.set.card_options |= 2;
        let pixels = |app: &mut App, active: Option<bool>, feedback: Option<u32>| {
            app.snap.shuffle = active;
            app.action_feedback = feedback.map(|s: u32| (Hit::Shuffle, s, Instant::now()));
            app.render_card();
            let &(x,y,w,h,_) = app.card_hits.iter().find(|r| r.4 == Hit::Shuffle).unwrap();
            let buf = app.card_buf.as_ref().unwrap();
            (y..y+h).flat_map(|row| {
                let left = (row*buf.w+x) as usize;
                buf.px[left..left+w as usize].iter().copied()
            }).collect::<Vec<_>>()
        };
        let off = pixels(&mut a, Some(false), None);
        let on = pixels(&mut a, Some(true), Some(1));
        assert!(on != off);
        assert!(pixels(&mut a, Some(false), Some(1)) == off);
        assert!(pixels(&mut a, None, Some(0)) == off);
    }

    #[test]
    fn shuffle_rejects_replaced_session_or_album_until_that_frame_is_drawn() {
        let mut a = test_card();
        a.snap.shuffle_session = 10;
        a.render_card();
        assert!(a.card_shuffle_command().is_some());
        a.snap.shuffle_session = 11;
        assert!(a.card_shuffle_command().is_none());
        a.render_card();
        assert!(a.card_shuffle_command().is_some());
        a.snap.album.push_str(" (Live)");
        assert!(a.card_shuffle_command().is_none());
        a.render_card();
        a.snap.artist.push_str(" feat. another artist");
        assert!(a.card_shuffle_command().is_none());
    }

    #[test]
    fn actual_button_frames_hold_and_settle_without_shifting_targets(){
        let mut a=test_card();
        let (x,y,w)=target(&a,Hit::Toggle);
        let before=a.card_buf.as_ref().unwrap().px.clone();
        assert!(a.start_card_input(x+w/2,y));
        let mut frames=std::collections::HashSet::new();
        for ms in [0,12,24,44,65,90,130,600] {
            a.pulse=Some((Hit::Toggle,Instant::now()-Duration::from_millis(ms),None));
            a.render_card();
            let b=a.card_buf.as_ref().unwrap();
            frames.insert(b.px[((y-w/2-2)*b.w+x+w/2) as usize..((y+w/2+2)*b.w+x+w/2) as usize].to_vec());
            assert_eq!(target(&a,Hit::Toggle),(x,y,w));
        }
        assert!(frames.len()>=5);
        a.release_button();
        a.pulse=Some((Hit::Toggle,Instant::now()-Duration::from_millis(450),Some(0.09)));
        a.render_card();
        assert!(before==a.card_buf.as_ref().unwrap().px);
    }

    #[test]
    fn button_held_until_release(){
        assert_eq!(button_curve(2.,None),0.09);
        assert!(button_curve(0.415/4.,Some(0.09))>0.109);
        assert!(button_curve(0.415/2.,Some(0.09))<0.);
        assert_eq!(button_curve(0.415,Some(0.09)),0.);
    }

    #[test]
    fn response_preset_c_only_scales_card_buttons() {
        assert!(card_pulse_duration(Hit::SyncInfo, false).as_micros().abs_diff(84_500) <= 1);
        assert!(card_pulse_duration(Hit::TranslationInfo, true).as_micros().abs_diff(269_750) <= 1);
        assert!(card_pulse_duration(Hit::Language(1), true).as_micros().abs_diff(415_000) <= 1);
        assert_eq!(card_response_scale(Hit::Language(1)), 1.);
    }

    #[test]
    fn sync_group_centred_at_fractional_dpi() {
        for scale in [1_f32, 1.25, 1.5, 1.75, 2.] {
            let side = (36.*scale).round() as i32;
            let mut buf = Buf::new(side, side, 0);
            sync_glyph(&mut buf, (0,0,side,side), scale, 0., (255,255,255), (255,255,255), 1.);
            let (mut l, mut r, mut t, mut b) = (side, -1, side, -1);
            // Strong ink excludes the decorative glow under the 2-DIP line.
            for (i, p) in buf.px.iter().enumerate() {
                if p>>24 < 128 { continue; }
                let (x,y) = (i as i32%side,i as i32/side);
                l=l.min(x); r=r.max(x); t=t.min(y); b=b.max(y);
            }
            assert!(r>l && b>t);
            assert!((l+r+1-side).abs()<=2 && (t+b+1-side).abs()<=2);
        }
    }

    #[test]
    fn scanning_arc_loops_and_stays_inside_fixed_tile() {
        for scale in [0.75_f32, 1., 1.25, 1.5, 2.] {
            let start = search_offset(Duration::ZERO, scale);
            assert_eq!(start, (0.,0.));
            assert_eq!(search_offset(SEARCH_PERIOD,scale), start);
            assert!(search_offset(SEARCH_PERIOD/4,scale).0>scale);
            assert!(search_offset(SEARCH_PERIOD*3/4,scale).0 < -scale);
            for ms in (0..1440).step_by(24) {
                let (dx,dy)=search_offset(Duration::from_millis(ms),scale);
                assert!(dx.abs() + 19.*scale*1.11/2. < 18.*scale);
                assert!(dy.abs() + 19.*scale*1.11/2. < 18.*scale);
            }
        }
    }


    #[test]
    fn native_translate_hover_matches_result_without_new_hit_areas(){
        use lyrics::{TranslationEvidence::*,translate::Translator};
        let mut a=test_card();a.set.text_mode=3;a.set.show_text=true;a.set.translation.mode=1;
        a.set.translation.target=0;a.set.translation.online=true;a.set.dual=true;a.set.local_only=false;
        a.snap.title="Городские огни".into();a.snap.artist="Северный берег".into();a.snap.album="Отражения".into();
        let src=Arc::new(lyrics::parse_lrc("[00:01]<00:01>夜空に<00:02>星が輝く"));
        a.lookup=Some(lyrics::Lookup::Synced(src.clone()));
        LAST_LOOKUP.with(|v|*v.borrow_mut()=Some(lyrics::Lookup::Synced(src.clone())));
        assert_eq!(translate_hint_label(1,Some((false,Some((Direct,0)))),Some(Unknown)),"Перевод · источник не указан");
        assert_eq!(translate_hint_label(1,Some((false,Some((Direct,0)))),Some(Approximate)),"Приблизительный перевод");
        let mut localized=Vec::new();
        for (state,evidence,missing,active,expected) in [
            ("direct",Some(Direct),0,false,"Более точный перевод"),
            ("pivot",Some(Approximate),0,false,"Приблизительный перевод"),
            ("mixed",Some(Approximate),1,false,"Приблизительный перевод"),
            ("cache",Some(Unknown),0,false,"Перевод · источник не указан"),
            ("search",None,0,true,"Поиск перевода"),
            ("missing",None,0,false,"Перевод не найден · нажмите для поиска"),
        ]{
            let view=evidence.map(|e|{let mut l=lyrics::parse_lrc("[00:01]На небе сияют звёзды");
                l.translated_by=Some("test");l.translation_evidence=e;Arc::new(l)});
            a.subtitle=view.clone();
            TRANSLATOR.with(|t|*t.borrow_mut()=Translator::fixture_hover(src.clone(),a.set.translation,view,active,missing));
            assert_eq!(a.translation_hint(a.card_translation_state()),Some(expected));
            for scale in [0.75f32,1.,1.25,1.5,2.]{
                a.scale=scale;a.card_hover=None;a.render_card();let hits=a.card_hits.clone();
                a.card_hover=Some(Hit::TranslationInfo);a.render_card();
                assert!(a.card_hits==hits,"a tooltip cannot intercept a click");
                let badge_left=a.card_hits.iter().filter(|h|matches!(h.4,Hit::SyncInfo|Hit::TranslationInfo)).map(|h|h.0).min().unwrap();
                unsafe{
                    let font=make_font(a.px(11.),600,text_face());
                    for lang in [1,2]{
                        let text=loc::local(lang,expected);assert!(lang==2||text!=expected);
                        let actual=mask_text_width(font,text)+a.px(18.);
                        assert!(actual<=badge_left-a.px(12.)-a.px(17.),"tooltip too wide: {text}, scale={scale}");
                    }
                    del_font(font);
                }
                if scale==1.5 && std::env::var_os("WAVEBAR_QA_HOVER").is_some(){
                    if let Some(dir)=std::env::var_os("WAVEBAR_QA_DIR"){
                        // QA runs this single export in its own test process.
                        let old=LANG.load(Ordering::Relaxed);
                        for (language,suffix) in [(2,"ru"),(1,"en")]{
                            LANG.store(language,Ordering::Relaxed);a.render_card();
                            crate::app_tests::save(std::path::PathBuf::from(&dir).join(format!("translate-{state}-{suffix}.bmp")),a.card_buf.as_ref().unwrap());
                        }
                        LANG.store(old,Ordering::Relaxed);
                    }
                }
            }
            localized.push(expected);
        }
        assert_eq!(localized.len(),6);
        TRANSLATOR.with(|t|*t.borrow_mut()=Translator::default());
        LAST_LOOKUP.with(|v|*v.borrow_mut()=None);
    }


    #[test]
    fn p6_shared_player_grid_is_pixel_exact_at_standard_and_custom_dpi() {
        for percent in 75..=400 {
            let scale = percent as f32 / 100.;
            let px = |dip: f32| (dip * scale).round() as i32;
            let g = CardGeometry::new(scale);
            assert_eq!(g.art, px(108.), "{percent}% changed cover size");
            assert_eq!(g.sync.1, g.art_y);
            assert_eq!(g.translate.1, g.art_y);
            assert_eq!((g.sync.0,g.sync.2,g.sync.3),(g.shuffle.0,g.shuffle.2,g.shuffle.3));
            assert_eq!((g.translate.0,g.translate.2,g.translate.3),(g.copy.0,g.copy.2,g.copy.3));
            assert_eq!(g.copy.0+g.copy.2,g.right);
            let p = g.playback[1];
            let lang = g.language_cell(1, 0, px(30.));
            let selected = g.language_tile(1., 0, px(30.), px(3.), px(3.));
            let axis2 = g.pad + g.right;
            assert_eq!(2 * p.0 + p.2, axis2);
            assert_eq!(2 * lang.0 + lang.2, axis2);
            assert_eq!(2 * selected.0 + selected.2, axis2);
            assert_eq!(g.playback[1].0-g.playback[0].0,g.playback[2].0-g.playback[1].0);
            assert!(g.playback[0].0 >= g.pad + g.art + 1);
            let peak = (g.playback[0].2 as f32 * 0.11 / 2.).min(g.prev_expansion_limit());
            assert!(g.playback[0].0 as f32 - peak >= (g.pad+g.art) as f32 + 0.5);
            // Real adjacent hit rectangles are disjoint. Hiding a slot never
            // changes any of the other rectangle coordinates.
            for options in [0,2,4,6] {
                let mut visible = g.playback.to_vec();
                if options & 2 != 0 { visible.push(g.shuffle); }
                if options & 4 != 0 { visible.push(g.copy); }
                assert!(visible.windows(2).all(|p| p[0].0+p[0].2<=p[1].0));
            }
            let cells = [0,1,2].map(|i| g.language_cell(i,0,px(30.)));
            assert_eq!(cells[0].0,g.pad);
            assert_eq!(cells[2].0+cells[2].2,g.right);
            assert_eq!(cells[0].2,cells[2].2);
            for (i, cell) in cells.into_iter().enumerate() {
                let tile = g.language_tile(i as f32,0,px(30.),px(3.),px(3.));
                assert_eq!(tile.0,cell.0+px(3.));
                assert_eq!(tile.2,cell.2-2*px(3.));
            }
            // Slide retains all three resting positions and has no leap
            // when interpolating an unequal middle cell at fractional DPI.
            for i in 0..=64 {
                let tile = g.language_tile(i as f32/32.,0,px(30.),px(3.),px(3.));
                assert!(tile.0>=g.pad && tile.0+tile.2<=g.right && tile.2>0);
            }
        }
        let g=CardGeometry::new(1.);
        assert_eq!((g.art,g.art_y,g.info_top),(108,12,26));
        assert_eq!(g.playback,[(127,107,36,36),(176,107,36,36),(225,107,36,36)]);
        assert_eq!(g.shuffle,(294,107,36,36));
        assert_eq!(g.copy,(335,107,36,36));
        assert_eq!(g.language_x,[17,135,253,371]);
    }

    #[test]
    fn p6_native_frames_keep_cover_and_buttons_fixed_at_eight_dpi() {
        let mut a=test_card();
        a.set.text_mode=3; a.set.show_text=true; a.set.translation.mode=1;
        a.set.dual=false; a.set.local_only=false; a.set.sync_mode=0;
        a.snap.title="作品 — Álbum — Очень длинное название для проверки".into();
        a.snap.artist="音乐测试 · Échantillon".into();
        a.snap.album="Synthetic fixture".into();
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:00]<00:00>Alpha <00:01>Beta"))));
        let mut local=lyrics::parse_lrc("[00:00]Synthetic localized fixture");
        local.translated_by=Some("test");
        a.subtitle=Some(Arc::new(local));
        let color=(211,88,54);
        a.snap.art=Some(Arc::new(media::Art{
            side:4,px:vec![0xffd35836;16],avg:color,palette:[color,color],
        }));
        let crop=|b:&Buf,(x,y,w,h):Area| (y..y+h).flat_map(|j| {
            let start=(j*b.w+x) as usize;
            b.px[start..start+w as usize].iter().copied()
        }).collect::<Vec<_>>();
        let mut rendered=0;
        for scale in [1.,1.25,1.5,1.75,2.,2.25,2.5,3.] {
            a.scale=scale;
            let g=CardGeometry::new(scale);
            let cover=(g.pad,g.art_y,g.art,g.art);
            for extras in [0,2,4,6] {
                a.set.card_options=8|extras;a.card_hover=None;a.card_pressed=None;a.pulse=None;
                a.language_slide=Some(ModeSlide::idle(1,Instant::now()));
                a.card_cache.play_motion=None;
                a.render_card();
                let rect=|h:Hit|a.card_hits.iter().find(|r|r.4==h).map(|p|(p.0,p.1,p.2,p.3));
                for (i,h) in [Hit::Prev,Hit::Toggle,Hit::Next].into_iter().enumerate() {
                    assert_eq!(rect(h),Some(g.playback[i]));
                }
                assert_eq!(rect(Hit::SyncInfo),Some(g.sync));
                assert_eq!(rect(Hit::TranslationInfo),Some(g.translate));
                assert_eq!(rect(Hit::Shuffle),(extras&2!=0).then_some(g.shuffle));
                assert_eq!(rect(Hit::Copy),(extras&4!=0).then_some(g.copy));
                let middle=rect(Hit::Language(1)).unwrap();
                for i in 0..3 {
                    let actual=rect(Hit::Language(i)).unwrap();
                    assert_eq!(actual,g.language_cell(i as usize,middle.1,middle.3));
                    assert!(a.card_hit(actual.0,actual.1+actual.3/2).unwrap().0 == Hit::Language(i), "left edge of segment {i} must hit that segment");
                    assert!(a.card_hit(actual.0+actual.2-1,actual.1+actual.3/2).unwrap().0 == Hit::Language(i), "right edge of segment {i} must hit that segment");
                }
                assert_eq!(middle.0*2+middle.2,g.playback[1].0*2+g.playback[1].2);
                // Compare native circle pixels to a reference drawn on the
                // unmodified native backdrop at exactly the approved axis.
                let current=a.card_buf.as_ref().unwrap();
                let mut reference=a.card_cache.background.as_ref().unwrap().1.clone();
                let accent=mix(color,(255,255,255),0.72);
                let r=g.playback[1];
                play_button::disc(&mut reference,r,accent,0.);
                play_button::glyph(&mut reference,r.0+r.2/2,r.1+r.3/2,
                    a.px(10.),a.px(14.),a.px(2.).max(1),a.px(3.).max(1),r.2%2!=0,
                    0.,0.,(42,25,43));
                assert_eq!(crop(current,r),crop(&reference,r));
                // Independently paint the full segmented bar using the
                // symmetric hit-cell boundaries and compare native pixels.
                let bar=(g.pad,middle.1,g.right-g.pad,middle.3);
                let mut expected=a.card_cache.background.as_ref().unwrap().1.clone();
                let white=(255,255,255);
                let muted=mix((239,233,243),accent,0.24);
                expected.fill_rr(bar.0,bar.1,bar.2,bar.3,a.px(9.) as f32,white,16);
                let inset=a.px(3.);
                let selected=(middle.0+inset,middle.1+inset,middle.2-2*inset,middle.3-2*inset);
                tile(&mut expected,selected,10.*scale,accent,59,0.);
                let font=make_font(a.px(13.),600,text_face());
                for (i,key) in ["Оригинал","Перевод","Оба языка"].into_iter().enumerate() {
                    let rect=g.language_cell(i,middle.1,middle.3);
                    text_at(&mut expected,rect,font,loc::tr(key),if i==1{white}else{muted},DT_CENTER|DT_END_ELLIPSIS);
                }
                del_font(font);
                assert_eq!(crop(current,bar),crop(&expected,bar));
                // No physical cover pixel changes at peak Previous pulse.
                let before=crop(current,cover);
                a.card_pressed=Some(Hit::Prev);
                a.pulse=Some((Hit::Prev,Instant::now()-Duration::from_secs_f32(
                    0.415/4.*CARD_RESPONSE_SCALE),Some(0.09)));
                a.render_card();
                assert_eq!(before,crop(a.card_buf.as_ref().unwrap(),cover));
                a.card_pressed=None;a.pulse=None;a.card_hover=Some(Hit::TranslationInfo);
                a.render_card();
                assert_eq!(before,crop(a.card_buf.as_ref().unwrap(),cover));
                rendered+=1;
            }
        }
        assert_eq!(rendered,32);
        p6_export_native_grid_if_requested();
    }

    /// Explicit QA export only; ordinary test runs never create screenshots.
    fn p6_export_native_grid_if_requested() {
        let Some(dir)=std::env::var_os("WAVEBAR_QA_CARD_GRID_DIR") else { return };
        let dir=std::path::PathBuf::from(dir);
        assert!(dir.is_dir(),"pre-create the isolated QA output directory");
        text_fonts::initialize();
        let mut a=test_card();
        a.set.text_font=22;a.set.ui_theme=2;
        a.set.text_mode=3;a.set.show_text=true;a.set.translation.mode=1;
        a.set.dual=false;a.set.local_only=false;a.set.sync_mode=0;
        a.set.card_buttons=true;a.set.card_progress=true;
        a.snap.title="Кромка".into();a.snap.artist="Студия 04".into();a.snap.album.clear();
        // Entire artwork is a deterministic synthetic folded-paper shape.
        // No real title, copyrighted cover, lyrics, player account, or audio.
        let color=(224,149,110);
        let side=108i32;
        let mut art_pixels=Vec::with_capacity((side*side) as usize);
        for y in 0..side { for x in 0..side {
            let frac=(0.41*x as f32+0.59*y as f32)/(side-1) as f32;
            let mut ink=mix((247,155,83),(65,31,43),frac.powf(0.8));
            if (x-82).pow(2)+(y-34).pow(2)<=41i32.pow(2) { ink=(235,193,144); }
            if x+ y > 75 && x+y <110 && x<80 { ink=(165,69,55); }
            if x>56 && x<86 && y>=12 && y<63 { ink=(249,183,117); }
            if x+y>135 && x+y<157 && x<88 { ink=(78,39,47); }
            art_pixels.push(0xff000000|(u32::from(ink.0)<<16)|(u32::from(ink.1)<<8)|u32::from(ink.2));
        }}
        a.snap.art=Some(Arc::new(media::Art{
            side,px:art_pixels,avg:color,palette:[color,color],
        }));
        a.snap.pos_ms=47_000;a.snap.dur_ms=168_000;a.snap.playing=true;
        a.snap_at=Instant::now();a.card_volume=Some(68);
        a.snap.source="Spotify.exe".into();
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc(
            "[00:00]<00:00>Alpha <00:01>Beta"))));
        let mut local=lyrics::parse_lrc("[00:00]Synthetic localized fixture");
        local.translated_by=Some("test");
        a.subtitle=Some(Arc::new(local));
        let previous=LANG.load(Ordering::Relaxed);
        LANG.store(2,Ordering::Relaxed);
        for scale in [1.,1.5] {
            a.scale=scale;
            for (name,extras) in [("all",6),("hidden",0)] {
                a.set.card_options=8|extras;a.card_hover=None;a.card_pressed=None;a.pulse=None;
                a.language_slide=Some(ModeSlide::idle(1,Instant::now()));
                a.card_cache.play_motion=None;
                a.snap_at=Instant::now();
                a.render_card();
                let g=CardGeometry::new(scale);
                assert_eq!(a.card_buf.as_ref().unwrap().w,g.w);
                crate::app_tests::save(dir.join(format!(
                    "grid-{}-{name}.bmp",(scale*100.) as u32)),a.card_buf.as_ref().unwrap());
            }
        }
        LANG.store(previous,Ordering::Relaxed);
    }


    #[test]
    fn p6_single_sync_uses_right_slot_with_native_hits_and_metadata_reserve() {
        use lyrics::{TranslationEvidence::Direct,translate::Translator};
        let mut a=test_card();
        a.set.text_mode=3;a.set.show_text=true;a.set.text_font=22;a.set.sync_mode=0;
        a.set.card_buttons=true;a.set.card_progress=true;a.set.card_options=14;
        a.set.dual=true;a.set.translation.target=0;a.set.translation.online=true;
        a.set.song_key=Some(0x1234);
        a.snap.title="A long fictional title — 星光 над рекой".into();
        a.snap.artist="Synthetic artist / Исполнитель".into();
        a.snap.album="Fixture album".into();
        a.snap.shuffle=Some(false);
        let color=(211,88,54);
        let side=32;
        let art=(0..side*side).map(|p|{
            let (x,y)=(p%side,p/side);
            let c=if x+y<31{(225,144,102)}else if x>y{(117,59,80)}else{(52,37,64)};
            0xff000000|((c.0 as u32)<<16)|((c.1 as u32)<<8)|c.2 as u32
        }).collect();
        a.snap.art=Some(Arc::new(media::Art{side,px:art,avg:color,palette:[color,color]}));
        let crop=|b:&Buf,(x,y,w,h):Area| (y..y+h).flat_map(|j|{
            let start=(j*b.w+x) as usize;
            b.px[start..start+w as usize].iter().copied()
        }).collect::<Vec<_>>();
        let export=std::env::var_os("WAVEBAR_QA_SINGLE_SYNC_DIR").map(std::path::PathBuf::from);
        if let Some(dir)=&export {assert!(dir.is_dir(),"pre-create isolated screenshot directory");}
        let mut count=0;
        for scale in [0.75f32,1.,1.25,1.5,1.75,2.,2.25,2.5,3.] {
            a.scale=scale;
            let g=CardGeometry::new(scale);
            // Real badge-state inputs: original timing, translation mode,
            // local-only/import, searching and translated worker result.
            for (name,timed,mode,local_only,local_file,searching,worker,expect_sync,expect_tr) in [
                ("both",true,1,false,false,false,1,Some(1),Some(1)),
                ("both-searching",true,1,false,false,true,2,Some(0),Some(0)),
                ("both-failed",true,1,false,false,false,3,Some(1),Some(2)),
                ("sync-only-disabled",true,0,false,false,false,0,Some(1),None),
                ("sync-only-no-result",true,1,false,false,false,0,Some(1),None),
                ("sync-only-local",true,1,true,false,false,0,Some(1),None),
                ("sync-only-import",true,1,false,true,false,0,Some(1),None),
                ("sync-only-searching",true,0,false,false,true,0,Some(0),None),
                ("translate-only",false,1,false,false,false,1,None,Some(1)),
                ("neither",false,0,false,false,false,0,None,None),
            ] {
                a.set.translation.mode=mode;a.set.local_only=local_only;a.sync_searching=searching;
                let mut orig=lyrics::parse_lrc(if timed{
                    "[00:00]<00:00>Alpha <00:01>Beta"
                }else{"[00:00]Alpha Beta"});
                orig.local_file=local_file;
                let orig=Arc::new(orig);
                let mut view=lyrics::parse_lrc("[00:00]A synthetic translated line");
                view.translated_by=Some("test");view.translation_evidence=Direct;
                let view=(worker==1).then(||Arc::new(view));
                a.lookup=Some(lyrics::Lookup::Synced(orig.clone()));a.subtitle=view.clone();
                LAST_LOOKUP.with(|v|*v.borrow_mut()=Some(lyrics::Lookup::Synced(orig.clone())));
                TRANSLATOR.with(|v|*v.borrow_mut()=if worker==0{Translator::default()}else{
                    Translator::fixture_hover(orig.clone(),a.set.translation,view,worker==2,0)
                });
                assert_eq!(a.card_sync_state(),expect_sync,"{name} @ {scale}");
                assert_eq!(a.card_translation_state(),expect_tr,"{name} @ {scale}");
                a.card_hover=None;a.hover_fade=None;a.pulse=None;a.card_pressed=None;
                a.sync_fade=None;a.card_cache.trans_fade=None;
                a.language_slide=Some(ModeSlide::idle(1,Instant::now()));
                a.card_cache.play_motion=None;
                a.render_card();
                let rect=|h:Hit|a.card_hits.iter().find(|r|r.4==h).map(|p|(p.0,p.1,p.2,p.3));
                let sync=expect_sync.map(|_|if expect_tr.is_some(){g.sync}else{g.translate});
                let tr=expect_tr.map(|_|g.translate);
                assert_eq!(rect(Hit::SyncInfo),sync,"{name} @ {scale}");
                assert_eq!(rect(Hit::TranslationInfo),tr,"{name} @ {scale}");
                for (i,h) in [Hit::Prev,Hit::Toggle,Hit::Next].into_iter().enumerate(){
                    assert_eq!(rect(h),Some(g.playback[i]));
                }
                assert_eq!(rect(Hit::Shuffle),Some(g.shuffle));
                assert_eq!(rect(Hit::Copy),Some(g.copy));
                if !local_only {
                    let middle=rect(Hit::Language(1)).unwrap();
                    assert_eq!(middle.0*2+middle.2,g.w);
                }
                let tx=g.pad+g.art+a.px(10.);
                let first=sync.or(tr);
                let width=first.map_or(g.w-a.px(10.)-tx,|r|(r.0-a.px(12.)-tx).max(1));
                assert_eq!(a.card_cache.labels[0].as_ref().unwrap().style.w,width,
                    "{name} metadata reservation @ {scale}");
                if let Some(r)=first {assert!(tx+width<=r.0-a.px(12.));}
                // Compare native tile pixels to the expected glyph on the
                // original backdrop, not a separately calculated hitbox alone.
                let backdrop=a.card_cache.background.as_ref().unwrap().1.clone();
                let accent=mix(color,(255,255,255),0.72);
                let muted=mix((239,233,243),accent,0.24);
                let mut expected=backdrop.clone();
                if let (Some(1),Some(r))=(expect_sync,sync) {
                    tile(&mut expected,r,scale*10.,accent,34,0.);
                    sync_glyph(&mut expected,r,scale,0.,accent,accent,1.);
                    assert_eq!(crop(a.card_buf.as_ref().unwrap(),r),crop(&expected,r),"{name} native Sync pixels @ {scale}");
                }
                if let (Some(state @ (1|2)),Some(r))=(expect_tr,tr) {
                    let light=if state==1{1.}else{0.};
                    let ink=mix(muted,accent,light);
                    tile(&mut expected,r,scale*10.,accent,(19.+15.*light) as u32,0.);
                    translation_icon(&mut expected,(r.0 as f32+r.2 as f32/2.,r.1 as f32+r.3 as f32/2.),19.*scale,ink,state==2);
                    assert_eq!(crop(a.card_buf.as_ref().unwrap(),r),crop(&expected,r),"{name} native Translate pixels @ {scale}");
                }
                // The exact player click route returns a typed action, but
                // never executes an outside provider in this isolated test.
                for (r,visible) in [(g.sync,if expect_tr.is_some(){expect_sync.map(|s|(Hit::SyncInfo,s))}else{None}),
                    (g.translate,expect_tr.map(|s|(Hit::TranslationInfo,s)).or_else(||expect_sync.map(|s|(Hit::SyncInfo,s))))] {
                    let (x,y)=(r.0+r.2/2,r.1+r.3/2);
                    assert!(a.card_hit(x,y).map(|v|v.0)==visible.map(|v|v.0),"{name} hit @ {scale}");
                    let action=a.card_click(x,y);
                    match visible {
                        Some((Hit::SyncInfo,1))=>assert!(matches!(action,Some(CardAction::RetryWords(0x1234)))),
                        Some((Hit::TranslationInfo,1|2))=>assert!(matches!(action,Some(CardAction::RetryTranslation(0x1234)))),
                        _=>assert!(action.is_none(),"{name} hidden/searching slot must not dispatch")
                    }
                }
                let hits=a.card_hits.clone();
                let before=a.card_buf.as_ref().unwrap().clone();
                // Stale Translate hover when the badge disappears: no tooltip
                // or extra hit region may remain over the newly relocated Sync.
                a.card_hover=Some(Hit::TranslationInfo);a.render_card();
                assert!(a.card_hits==hits,"{name} tooltip changed hit areas");
                if expect_tr.is_none() {
                    assert!(a.translation_hint(None).is_none());
                    let band=(tx,0,(g.translate.0-a.px(12.)-tx).max(1),g.info_top);
                    assert_eq!(crop(&before,band),crop(a.card_buf.as_ref().unwrap(),band));
                }
                a.card_hover=None;
                if let Some(dir)=&export {
                    if (scale==1. || scale==1.5) && matches!(name,"both"|"both-failed"|"sync-only-disabled"|"sync-only-searching"|"translate-only"|"neither"){
                        let path=dir.join(format!("sync-slot-{}-{name}.bmp",(scale*100.) as u32));
                        assert!(!path.exists(),"refuse overwrite native screenshot");
                        crate::app_tests::save(path,&before);
                    }
                }
                count+=1;
            }
        }
        // The down/up guard used by card_proc_inner rejects a press on a
        // Translate badge that changes into Sync before mouse-up.
        a.scale=1.;a.set.translation.mode=1;a.set.local_only=false;a.sync_searching=false;
        let source=Arc::new(lyrics::parse_lrc("[00:00]<00:00>Alpha <00:01>Beta"));
        a.lookup=Some(lyrics::Lookup::Synced(source.clone()));
        let mut trans=lyrics::parse_lrc("[00:00]Fixture");
        trans.translated_by=Some("test");a.subtitle=Some(Arc::new(trans));
        TRANSLATOR.with(|t|*t.borrow_mut()=Translator::default());
        LAST_LOOKUP.with(|v|*v.borrow_mut()=Some(lyrics::Lookup::Synced(source)));
        a.render_card();let right=CardGeometry::new(1.).translate;
        let (x,y)=(right.0+right.2/2,right.1+right.3/2);
        assert!(a.start_card_input(x,y));assert!(a.card_pressed==Some(Hit::TranslationInfo));
        a.set.translation.mode=0;a.render_card();
        let pressed=a.release_button();
        assert!(pressed==Some(Hit::TranslationInfo));
        assert!(a.card_hit(x,y).map(|v|v.0)==Some(Hit::SyncInfo));
        assert!(pressed!=a.card_hit(x,y).map(|v|v.0),"mouse-up guard must reject repurposed slot");
        assert!(a.start_card_input(x,y));assert!(a.release_button()==Some(Hit::SyncInfo));
        assert!(matches!(a.card_click(x,y),Some(CardAction::RetryWords(0x1234))));
        TRANSLATOR.with(|t|*t.borrow_mut()=Translator::default());
        LAST_LOOKUP.with(|v|*v.borrow_mut()=None);
        assert_eq!(count,90);
    }

    #[test]
    fn p6_raised_cover_preserves_full_localized_quality_hint() {
        use lyrics::TranslationEvidence::*;
        let keys=[
            translate_hint_label(1,Some((false,Some((Direct,0)))),Some(Direct)),
            translate_hint_label(1,Some((false,Some((Approximate,1)))),Some(Approximate)),
            translate_hint_label(1,Some((false,Some((Unknown,0)))),Some(Unknown)),
            translate_hint_label(0,Some((true,None)),None),
            translate_hint_label(2,None,None),
        ];
        for scale in [0.75,1.,1.25,1.5,1.75,2.,2.25,2.5,3.] {
            let px=|v:f32|(v*scale).round() as i32;
            let g=CardGeometry::new(scale);
            let text_x=g.pad+g.art+px(10.);
            let chip_width=g.sync.0-px(12.)-text_x;
            let height=(g.info_top-px(2.)).max(px(17.));
            let max_size=px(11.).min(height/2).max(1);
            let width=(chip_width-2*px(6.)).max(1);
            assert!(chip_width>0);
            for &locale in loc::IDS.iter().filter(|&&id|id!=0) {
                for &key in &keys {
                    let text=loc::local(locale,key);
                    let layout=fit_card_hint(text,width,max_size,px(8.),height / 2);
                    let font=make_font(layout.size,600,text_face());
                    let parts=[text[..layout.split].trim_end(),text[layout.split..].trim_start()];
                    let fits=parts.iter().all(|part|mask_text_width(font,part)<=width);
                    let row_height=if layout.split<text.len(){height/2}else{height};
                    let readable=parts.iter().filter(|part|!part.is_empty()).all(|part|{
                        let flags=DT_CENTER|DT_SINGLELINE|DT_VCENTER;
                        let ink=|mask:&[u8]|mask.iter().map(|&v|u64::from(v)).sum::<u64>();
                        let normal=ink(&caption_mask(font,part,width,row_height,flags));
                        let generous=ink(&caption_mask(font,part,width,row_height+layout.size*4,flags));
                        generous>0 && normal*100>=generous*98
                    });
                    del_font(font);
                    assert!(fits && readable && layout.size>=px(8.).max(1), "{locale} @ {scale}: {text}");
                }
            }
        }
    }

    #[test]
    fn badges_stay_out_of_metadata(){
        let mut a=test_card();
        a.set.text_mode=3;a.set.show_text=true;a.set.card_options=14;
        a.set.translation.mode=1;a.set.dual=true;a.set.sync_mode=0;
        a.snap.title="言って。".into();a.snap.artist="ヨルシカ".into();a.snap.album="夏草が邪魔をする".into();
        a.lookup=Some(lyrics::Lookup::Synced(Arc::new(lyrics::parse_lrc("[00:00]<00:00>空が<00:01>青い"))));
        let mut tr=lyrics::parse_lrc("[00:00]Небо голубое");tr.translated_by=Some("test");
        a.subtitle=Some(Arc::new(tr));
        for theme in [1,4,7,8,9,10,11] { for scale in [1.,1.25,1.5,2.] {
            if scale==1.5 && theme==1 {a.snap.title="言って。".into();}
            a.scale=scale;a.set.ui_theme=theme;a.render_card();
            let sync=a.card_hits.iter().find(|r|r.4==Hit::SyncInfo).unwrap();
            let trans=a.card_hits.iter().find(|r|r.4==Hit::TranslationInfo).unwrap();
            assert_eq!(sync.1,trans.1);
            assert!(sync.1>0 && sync.1<a.px(17.));
            assert!(sync.0+sync.2<trans.0 && trans.0+trans.2<a.card_buf.as_ref().unwrap().w);
            if scale==1.5 && theme==1{
                if let Some(dir)=std::env::var_os("WAVEBAR_QA_DIR"){crate::app_tests::save(std::path::PathBuf::from(dir).join("badges.bmp"),a.card_buf.as_ref().unwrap());}
            }
            a.snap.title="A long title with a lot of text that must not overlap the badges".into();
        }}
        a.set.translation.mode=0;a.render_card();
        assert!(!a.card_hits.iter().any(|r|r.4==Hit::TranslationInfo));
    }

    fn target(a: &App, hit: Hit) -> (i32, i32, i32) {
        let &(x, y, w, h, _) = a.card_hits.iter().find(|r| r.4 == hit).unwrap();
        (x, y + h / 2, w)
    }

    #[test]
    fn pending_new_range_keeps_seek_interactive_without_claiming_an_unconfirmed_position() {
        let mut a=test_card(); let (tx,rx)=std::sync::mpsc::channel();a.tx=Some(Arc::new(tx));
        a.snap.dur_ms=0;a.snap.pos_ms=0;a.snap.timeline_pending=true;a.snap.position_unknown=true;
        a.snap.playing=true;
        a.snap.shuffle_session=9;a.snap_at=Instant::now()-Duration::from_secs(2);
        a.render_card();let (x,y,w)=target(&a,Hit::Seek);
        assert!(a.start_card_input(x+w/2,y));a.drag_card_to(x+w/2,true);
        assert!(matches!(rx.try_recv(),Ok(Cmd::Seek(k,f,_)) if k.matches(&a.snap) && (0.48..=0.52).contains(&f)));
        assert_eq!(a.pos_ms(),0);assert!(rx.try_recv().is_err());
    }

    #[test]
    fn seek_drag_previews_both_limits_sends_once_and_cancels_on_track_change() {
        let mut a = test_card();
        let (tx, rx) = std::sync::mpsc::channel();
        a.tx = Some(Arc::new(tx));
        let (x, y, w) = target(&a, Hit::Seek);
        assert!(a.start_card_input(x + w / 3, y));
        assert!(a.dragging_card());
        a.drag_card_to(x + w + 100, false);
        assert_eq!(a.thumb(Hit::Seek).unwrap().head,1.);
        assert_eq!(a.cursor_time(), 88_000);
        assert_eq!(a.snap.pos_ms, 71_000);
        assert!(rx.try_recv().is_err());
        a.animate_card_thumb(0.03);
        let m = a.thumb(Hit::Seek).unwrap();
        assert!(m.head > m.tail);
        a.drag_card_to(x - 100, false);
        a.animate_card_thumb(0.04);
        let m = a.thumb(Hit::Seek).unwrap();
        assert!(m.head < m.tail);
        assert_eq!(a.cursor_time(), 0);
        a.render_card();
        assert_eq!(target(&a, Hit::Seek), (x, y, w));
        a.drag_card_to(x + w - 1, true);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Seek(_,fraction,_)) if fraction==1.));
        assert!(rx.try_recv().is_err());
        assert!(!a.dragging_card());
        for _ in 0..100 {
            a.animate_card_thumb(0.016);
        }
        assert!(a.card_slider.is_none());
        assert!(a.start_card_input(x + w / 4, y));
        let mut next = a.snap.clone();
        next.title = "Next song".into();
        next.pos_ms = 0;
        a.on_snapshot(next);
        assert!(!a.dragging_card());
        a.drag_card_to(x + w, true);
        assert!(rx.try_recv().is_err());
        assert_eq!(a.snap.pos_ms, 0);
    }

    #[test]
    fn volume_thumb_reverses_and_settles_without_touching_the_other_controls() {
        let mut a = test_card();
        a.volume = volume::Controller::simulated(50);
        let (x, y, w) = target(&a, Hit::Volume);
        assert!(a.start_card_input(x + w - 1, y));
        assert_eq!(a.volume.value(), Some(100));
        a.animate_card_thumb(0.04);
        let m = a.thumb(Hit::Volume).unwrap();
        assert!(m.head > m.tail);
        a.drag_card_to(x, false);
        assert_eq!(a.volume.value(), Some(0));
        a.animate_card_thumb(0.04);
        let m = a.thumb(Hit::Volume).unwrap();
        assert!(m.head < m.tail);
        a.render_card();
        assert_eq!(target(&a, Hit::Volume), (x, y, w));
        a.drag_card_to(x + w - 1, true);
        for _ in 0..100 {
            a.animate_card_thumb(0.016);
        }
        assert!(a.card_slider.is_none());
        assert_eq!(a.card_volume, Some(100));
        assert_eq!(a.volume.value(), Some(100));
        assert_eq!(a.snap.pos_ms, 71_000);
    }

    #[test]
    fn native_card_capture_keeps_a_drag_on_its_original_track() {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetCapture;
        let mut a = test_card();
        let (tx, rx) = std::sync::mpsc::channel();
        a.tx = Some(Arc::new(tx));
        a.volume = volume::Controller::simulated(50);
        let (sx, sy, sw) = target(&a, Hit::Seek);
        let (vx, vy, vw) = target(&a, Hit::Volume);
        let point = |x: i32, y: i32| LPARAM((x as u16 as isize) | ((y as u16 as isize) << 16));
        unsafe {
            let instance = GetModuleHandleW(None).unwrap();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(card_proc),
                hInstance: instance.into(),
                lpszClassName: w!("NowPlayingCard"),
                ..Default::default()
            };
            RegisterClassExW(&class);
            let hwnd = create_card();
            assert!(!hwnd.0.is_null());
            a.card = hwnd;
            a.card_want = true;
            APPS.with(|apps| apps.borrow_mut().push(a));
            let dispatch = |msg, x, y| {
                let left = if msg == WM_LBUTTONDOWN || msg == WM_MOUSEMOVE {
                    1
                } else {
                    0
                };
                SendMessageW(hwnd, msg, Some(WPARAM(left)), Some(point(x, y)));
            };
            let wheel=|delta:i16|SendMessageW(hwnd,WM_MOUSEWHEEL,Some(WPARAM((delta as u16 as usize)<<16)),Some(point(1,1)));
            wheel(60);
            assert_eq!(with_app(|a|a.card_volume),Some(Some(50)));
            wheel(60);
            assert_eq!(with_app(|a|a.card_volume),Some(Some(52)));
            wheel(-120);
            assert_eq!(with_app(|a|a.card_volume),Some(Some(50)));
            assert!(rx.try_recv().is_err());
            dispatch(WM_LBUTTONDOWN, sx, sy);
            assert_eq!(GetCapture(), hwnd);
            dispatch(WM_MOUSEMOVE, vx + vw - 1, vy);
            assert_eq!(with_app(|a| a.volume.value()), Some(Some(50)));
            assert!(rx.try_recv().is_err());
            dispatch(WM_LBUTTONUP, sx + sw + 10, vy);
            assert_ne!(GetCapture(), hwnd);
            assert!(matches!(rx.try_recv(), Ok(Cmd::Seek(_,fraction,_)) if fraction==1.));
            dispatch(WM_LBUTTONDOWN, vx, vy);
            dispatch(WM_MOUSEMOVE, vx + vw + 20, sy);
            assert_eq!(with_app(|a| a.volume.value()), Some(Some(100)));
            dispatch(WM_LBUTTONUP, vx + vw + 20, sy);
            assert!(rx.try_recv().is_err());
            dispatch(WM_LBUTTONDOWN, sx, sy);
            dispatch(WM_CANCELMODE, 0, 0);
            dispatch(WM_LBUTTONUP, sx, sy);
            assert_ne!(GetCapture(), hwnd);
            assert!(rx.try_recv().is_err());
            DestroyWindow(hwnd).unwrap();
            APPS.with(|apps| apps.borrow_mut().clear());
        }
    }


    #[test]
    fn native_round_play_click_is_prompt_cancellable_and_bound_to_the_pressed_session() {
        let mut a=test_card(); a.snap.playing=true; a.snap.shuffle_session=9;
        let (asked,seen)=std::sync::mpsc::channel::<(bool,Instant)>();
        let (release,gate)=std::sync::mpsc::channel::<bool>();let gate=std::sync::Mutex::new(gate);
        let route=media::play_button::Route::fixture(move|want|{
            let _=asked.send((want,Instant::now()));
            gate.lock().unwrap().recv_timeout(Duration::from_secs(2)).unwrap_or(false)
        });
        a.snap.card_play=Some(route.clone());a.volume=volume::Controller::simulated(50);a.render_card();
        let (x,y,w)=target(&a,Hit::Toggle);let x=x+w/2;
        unsafe{
            let class=WNDCLASSEXW{cbSize:size_of::<WNDCLASSEXW>() as u32,lpfnWndProc:Some(card_proc),
                hInstance:GetModuleHandleW(None).unwrap().into(),lpszClassName:w!("NowPlayingCard"),..Default::default()};
            RegisterClassExW(&class);let hwnd=create_card();assert!(!hwnd.0.is_null());
            a.card=hwnd;a.card_want=true;APPS.with(|v|v.borrow_mut().push(a));
            let dispatch=|m,x:i32,y:i32|{
                let point=LPARAM((x as u16 as isize)|((y as u16 as isize)<<16));
                SendMessageW(hwnd,m,Some(WPARAM(usize::from(m==WM_LBUTTONDOWN))),Some(point));
            };
            dispatch(WM_LBUTTONDOWN,x,y);dispatch(WM_LBUTTONUP,0,0);
            dispatch(WM_LBUTTONDOWN,x,y);dispatch(WM_CANCELMODE,0,0);dispatch(WM_LBUTTONUP,x,y);
            assert!(seen.try_recv().is_err());
            dispatch(WM_LBUTTONDOWN,x,y);let click=Instant::now();dispatch(WM_LBUTTONUP,x,y);
            assert!(!route.display(true,Instant::now()));assert!(with_app(|a|a.snap.playing).unwrap());
            let (want,started)=seen.recv_timeout(Duration::from_secs(1)).unwrap();assert!(!want);
            eprintln!("round click to test transport {:?}; system snapshot still playing",started.duration_since(click));
            // An unresponsive provider must not block input or reverse the latest intention.
            dispatch(WM_LBUTTONDOWN,x,y);dispatch(WM_LBUTTONUP,x,y);assert!(route.display(false,Instant::now()));
            release.send(false).unwrap();
            assert!(seen.recv_timeout(Duration::from_secs(1)).unwrap().0);
            release.send(false).unwrap();
            let start=Instant::now();
            while route.display(false,Instant::now()) && start.elapsed()<Duration::from_secs(1){std::thread::yield_now();}
            assert!(!route.display(false,Instant::now()));
            // The same song/artist may be republished by another GSMTC session during a held press.
            dispatch(WM_LBUTTONDOWN,x,y);
            let (wrong,saw_wrong)=std::sync::mpsc::channel();
            with_app(|a|{a.snap.shuffle_session+=1;a.snap.card_play=Some(media::play_button::Route::fixture(move|w|{let _=wrong.send(w);true}));
                a.render_card();});
            dispatch(WM_LBUTTONUP,x,y);
            assert!(!matches!(saw_wrong.recv_timeout(Duration::from_millis(45)),Ok(_)));
            assert!(seen.try_recv().is_err());DestroyWindow(hwnd).unwrap();APPS.with(|v|v.borrow_mut().clear());
        }
    }


    #[test]
    fn selected_family_reaches_each_card_metadata_row_and_strip_artist_without_a_track_change() {
        let mut a = test_card();
        a.snap.title = "LIVE!".into();
        a.snap.artist = "IVOXYGEN".into();
        a.snap.album = "Ночной эфир".into();
        a.set.text_mode = 0;
        a.set.show_text = true;
        a.strip_h = 48;
        a.update_text_at(0);

        let mut renders: Vec<Vec<Vec<u8>>> = Vec::new();
        let mut geometry = None;
        for (id, face) in [(22,"Rubik"),(32,"Lora"),(28,"Monocraft"),(22,"Rubik")] {
            a.set.text_font = id;
            // Do not clear any cache or change the track between selections.
            a.render_card();
            a.ensure_covers();
            let mut rows = Vec::new();
            let mut boxes = Vec::new();
            for (slot, (text, weight)) in [
                ("LIVE!",700), ("IVOXYGEN",550), ("Ночной эфир",400)
            ].into_iter().enumerate() {
                let row = a.card_cache.labels[slot].as_ref().unwrap();
                assert_eq!((row.style.face.as_ref(), row.style.weight), (face,weight));
                assert_eq!(row.visible, text);
                assert!(row.mask.iter().any(|&v| v >= 128));
                rows.push(row.mask.clone());
                boxes.push((row.style.w,row.style.h,row.style.min,row.style.max));
            }
            let frame = a.card_buf.as_ref().unwrap();
            let g = (frame.w, frame.h, boxes, a.card_hits.clone());
            assert!(geometry.as_ref().is_none_or(|old|old == &g), "font must not move any row, button or control");
            geometry = Some(g);
            for (line, text) in [(1,"IVOXYGEN"), (0,"LIVE!")] {
                let seg = a.segs.iter().find(|seg| seg.line == line).unwrap();
                assert!(seg.text.starts_with(text));
                assert!(seg.a.iter().any(|&v| v >= 128));
                rows.push(seg.a.clone());
            }
            if let Some(previous) = renders.last() {
                assert!(previous.iter().zip(&rows).all(|(old,new)| old != new),
                    "Every row, including artist and album, must actually change masks: {face}");
            }
            renders.push(rows);
        }
        assert_eq!(renders.first(),renders.last(),"returning to Rubik must restore the exact five masks");
    }

    #[test]
    fn japanese_and_accented_card_rows_match_an_oversized_canvas() {
        let mut a = test_card();
        a.set.text_mode = 3;
        a.set.show_text = true;
        a.lookup = Some(lyrics::Lookup::Unavailable);
        let mut failures = Vec::new();
        let mut count = 0;
        for (title, artist, album) in [
            ("かわいくない", "『ユイカ』", ""),
            ("Toc toc", "Patrick Sébastien", "Ça va bouger !"),
            ("ラブソング", "natori", "劇場"),
        ] {
            a.snap.title = title.into();
            a.snap.artist = artist.into();
            a.snap.album = album.into();
            for (id, name) in text_fonts::catalog().iter() {
                let id=*id;
                a.set.text_font = id;
                for scale in [0.75, 1., 1.25, 1.5, 2.] {
                    a.scale = scale;
                    a.render_card();
                    for (i, text) in [title, artist, album].iter().enumerate() {
                        if text.is_empty() {
                            continue;
                        }
                        count += 1;
                        let row = a.card_cache.labels[i].as_ref().unwrap();
                        let style = &row.style;
                        let font = make_font(row.size, style.weight, style.face.as_ref());
                        let padded = cover(
                            font,
                            &row.visible,
                            style.w,
                            style.h + row.size * 4,
                            DT_SINGLELINE | DT_LEFT | DT_VCENTER,
                        );
                        del_font(font);
                        let sum = |data: &[u8]| data.iter().map(|&v| u64::from(v)).sum::<u64>();
                        let missing = sum(&padded) as i64 - sum(&row.mask) as i64;
                        if missing != 0
                            || row.mask[..style.w as usize]
                                .iter()
                                .chain(row.mask.iter().rev().take(style.w as usize))
                                .any(|&a| a != 0)
                        {
                            failures.push(format!("{text}, {name} @ {scale}: {missing}"));
                        }
                    }
                }
            }
        }
        println!("{count} rows inspected");
        assert!(
            failures.is_empty(),
            "{} clipped rows, first cases {:?}",
            failures.len(),
            &failures[..failures.len().min(12)]
        );
    }

    #[test]
    fn card_metadata_adapts_within_the_row_and_matches_copy_alignment() {
        text_fonts::initialize();
        let mut a = test_card();
        a.set.text_font = 24;
        a.set.text_mode = 3;
        a.set.show_text = true;
        a.lookup = Some(lyrics::Lookup::Unavailable);
        for scale in [0.75, 1., 1.25, 1.5, 2.] {
            a.scale = scale;
            a.snap.title = "танцор".into();
            a.render_card();
            let short = a.card_cache.labels[0].as_ref().unwrap();
            assert_eq!(short.size, short.style.max);
            assert_eq!(short.visible, "танцор");
            let short_size = short.size;
            a.snap.title = "The Midnight Summer Festival Extended Mix With Several Artists".into();
            a.render_card();
            let long = a.card_cache.labels[0].as_ref().unwrap();
            assert!(long.size < short_size);
            assert!(a.snap.title.starts_with(&long.visible));
            assert!(!long.visible.ends_with('…'));
            let font = make_font(long.size, long.style.weight, long.style.face.as_ref());
            assert!(mask_text_width(font, &long.visible) <= long.style.w);
            del_font(font);
            let copy = a.card_hits.iter().find(|r| r.4 == Hit::Copy).unwrap();
            let status = a
                .card_hits
                .iter()
                .find(|r| r.4 == Hit::LyricsButton(LyricsAction::Search))
                .unwrap();
            assert_eq!(copy.0 + copy.2, status.0 + status.2);
            assert!(copy.1 >= status.1 + status.3);
        }
    }
}


#[cfg(test)]
#[test]
fn legacy53_both_actions_real_card_and_smart_guard() {
    let mut a=App::new();
    a.set.card_progress=true; a.set.card_buttons=true; a.set.card_options=6;
    a.snap.has_session=true; a.snap.source="Spotify.exe".into();
    a.snap.title="WaveBar".into(); a.snap.artist="Контрольный трек".into(); a.snap.album="Проверка карточки".into();
    a.snap.shuffle_session=1;a.snap.playing=false;
    a.snap.pos_ms=31_000; a.snap.dur_ms=88_000; a.card_volume=Some(50);
    let out=std::env::var_os("WAVEBAR_QA_DIR").map(std::path::PathBuf::from);
    for dpi in [1_f32,1.25,1.5,1.75,2.] {
        a.scale=dpi;
        let mut baseline=None;
        for (mode,shuffle,smart,source,expect) in [("off",false,false,"Spotify.exe",false),("normal",true,false,"Spotify.exe",false),("smart",true,true,"Spotify.exe",true),("other",true,true,"Other.exe",false)] {
            a.snap.source=source.into();a.snap.shuffle=Some(shuffle);a.snap.shuffle_smart=smart;
            assert_eq!(shuffle::smart_visible(&a.snap),expect);
            a.render_card();
            let hits=a.card_hits.clone(); let copy=*hits.iter().find(|r|r.4==Hit::Copy).unwrap(); let shuffle=*hits.iter().find(|r|r.4==Hit::Shuffle).unwrap();
            assert_eq!((copy.2,copy.3,shuffle.2,shuffle.3),(a.px(36.),a.px(36.),a.px(36.),a.px(36.)));
            assert_eq!(copy.1,shuffle.1); assert!(shuffle.0+shuffle.2<copy.0);
            if let Some(first)=baseline.as_ref(){assert!(first==&hits);}else{baseline=Some(hits);}
            if let Some(q)=&out{
                let b=a.card_buf.as_ref().unwrap();
                crate::app_tests::save(q.join(format!("both-{}-{mode}.bmp",(dpi*100.) as u32)),b);
                std::fs::write(q.join(format!("both-{}-rect.txt",(dpi*100.) as u32)),format!("{} {} {} {} {} {}",shuffle.0,shuffle.1,copy.0,copy.1,shuffle.2,copy.2)).unwrap();
            }
        }
    }
}
