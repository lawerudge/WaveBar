//! Text reveal effects. Pure pixel code (no Windows calls) so it can be unit-tested anywhere.
//!
//! A text line is a coverage mask (0..=255 per pixel, as produced by the GDI `cover()` helper) plus
//! the x position of every character boundary. `draw` renders one frame of an effect into a row
//! mask: it really re-samples the glyph pixels each frame (offsets, per-character timing, slicing,
//! blur, scaling), nothing is a pre-baked bitmap.

pub const SPEEDS_MS: [u32; 4] = [250, 450, 700, 1100];
pub const DELAYS_MS: [u32; 5] = [0, 100, 200, 400, 700];

pub const NONE: u32 = 0;
pub const FADE: u32 = 1;
pub const SLIDE_TOP: u32 = 2;
pub const SLIDE_BOTTOM: u32 = 3;
pub const SLIDE_LEFT: u32 = 4;
pub const SLIDE_RIGHT: u32 = 5;
pub const TYPEWRITER: u32 = 6;
pub const WAVE: u32 = 8;
pub const BLUR: u32 = 9;
pub const SCALE: u32 = 11;

pub struct Seg<'a> {
    pub a: &'a [u8],
    pub w: i32,
    pub h: i32,
    /// `edges[i]..edges[i+1]` is the horizontal span of character i; `edges.len() == chars + 1`.
    pub edges: &'a [i32],
}

/// Linear progress 0..=1 of an effect that started `elapsed` s ago, after `delay` s of waiting.
pub fn progress(elapsed: f32, delay: f32, duration: f32) -> f32 {
    ((elapsed - delay) / duration.max(0.05)).clamp(0.0, 1.0)
}

/// True while a reveal is running, or a looped wave keeps moving.
pub fn animating(effect: u32, p: f32, looped: bool) -> bool {
    let effect=crate::effects::sanitize_text(effect);
    effect != NONE && (p < 1.0 || (looped && effect == WAVE))
}

fn ease_out(p: f32) -> f32 {
    let q = 1.0 - p.clamp(0.0, 1.0);
    // A longer, gentler tail avoids the last few pixels snapping into place.
    1.0 - q * q * q * q
}

fn sample(a: &[u8], w: i32, h: i32, x: f32, y: f32) -> f32 {
    if x < -1.0 || y < -1.0 || x > w as f32 || y > h as f32 {
        return 0.0;
    }
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as i32, y0 as i32);
    let px = |xx: i32, yy: i32| -> f32 {
        if xx < 0 || yy < 0 || xx >= w || yy >= h { 0.0 } else { a[(yy * w + xx) as usize] as f32 }
    };
    let top = px(x0, y0) * (1.0 - fx) + px(x0 + 1, y0) * fx;
    let bottom = px(x0, y0 + 1) * (1.0 - fx) + px(x0 + 1, y0 + 1) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// Two separable, fractional box kernels form a soft Gaussian-like blur. Fractional
/// outer taps avoid visible changes when the radius crosses a whole pixel.
fn blurred(seg: &Seg, radius: f32) -> (Vec<u8>, i32, i32, i32) {
    let pad = radius.ceil() as i32 + (radius * 0.5).ceil() as i32;
    let (w, h) = (seg.w + 2 * pad, seg.h + 2 * pad);
    let mut a = vec![0f32; (w * h) as usize];
    for y in 0..seg.h {
        for x in 0..seg.w {
            a[((y + pad) * w + x + pad) as usize] = seg.a[(y * seg.w + x) as usize] as f32;
        }
    }
    let mut tmp = vec![0f32; a.len()];
    for r in [radius, radius * 0.5] {
        let whole = r.floor() as i32;
        let fraction = r - whole as f32;
        let n = (2 * whole + 1) as f32 + 2.0 * fraction;
        for vertical in [false, true] {
            let (lines, len) = if vertical { (w, h) } else { (h, w) };
            for line in 0..lines {
                let at = |v: i32| -> f32 {
                    if v < 0 || v >= len { 0.0 }
                    else { a[if vertical { (v * w + line) as usize } else { (line * w + v) as usize }] }
                };
                let mut sum = 0.0;
                for v in -whole..=whole { sum += at(v); }
                for v in 0..len {
                    let idx = if vertical { v * w + line } else { line * w + v };
                    tmp[idx as usize] = (sum + fraction * (at(v - whole - 1) + at(v + whole + 1))) / n;
                    sum += at(v + whole + 1) - at(v - whole);
                }
            }
            std::mem::swap(&mut a, &mut tmp);
        }
    }
    (a.iter().map(|v| v.round().clamp(0.0, 255.0) as u8).collect(), w, h, pad)
}

/// Resamples `seg` into `dst` (a `dw`x`dh` row mask) with its left edge at `x0`. `map` turns a
/// destination pixel (relative to the segment origin) into the source position and an opacity.
fn warp(dst: &mut [u8], dw: i32, dh: i32, x0: i32, seg: &Seg, pad: i32, map: &dyn Fn(i32, i32) -> (f32, f32, f32)) {
    warp_motion(dst, dw, dh, x0, 0, seg, pad, (0.0, 0.0), map);
}

fn warp_motion(dst: &mut [u8], dw: i32, dh: i32, x0: i32, y0: i32, seg: &Seg, pad: i32,
    shutter: (f32, f32), map: &dyn Fn(i32, i32) -> (f32, f32, f32)) {
    let moving = shutter.0.abs() + shutter.1.abs() > 0.05;
    for dy in -pad..seg.h + pad {
        let oy = y0 + dy;
        if oy < 0 || oy >= dh { continue; }
        for dx in -pad..seg.w + pad {
            let ox = x0 + dx;
            if ox < 0 || ox >= dw { continue; }
            let (sx, sy, alpha) = map(dx, dy);
            if alpha <= 0.002 { continue; }
            let coverage = if moving {
                let mut sum = 0.0;
                for (offset, weight) in [(-1.0, 1.0), (-0.5, 2.0), (0.0, 3.0), (0.5, 2.0), (1.0, 1.0)] {
                    sum += sample(seg.a, seg.w, seg.h, sx + shutter.0 * offset, sy + shutter.1 * offset) * weight;
                }
                sum / 9.0
            } else { sample(seg.a, seg.w, seg.h, sx, sy) };
            let v = (coverage * alpha.min(1.0)).round() as u8;
            let slot = &mut dst[(oy * dw + ox) as usize];
            if v > *slot { *slot = v; }
        }
    }
}

/// Draws one frame. `p` is the linear progress 0..=1, `clock` runs in seconds and drives looped
/// motion, `alpha` (0..=255) scales the whole line (dim secondary text).
pub fn draw(dst: &mut [u8], dw: i32, dh: i32, x0: i32, seg: &Seg, effect: u32, p: f32, clock: f32, looped: bool, alpha: u32) {
    let effect=crate::effects::sanitize_text(effect);
    let k = alpha.min(255) as f32 / 255.0;
    let (w, h) = (seg.w, seg.h);
    let hf = h as f32;
    let e = ease_out(p);
    let chars = seg.edges.len().saturating_sub(1).max(1);
    let still = |dst: &mut [u8]| warp(dst, dw, dh, x0, seg, 0, &|x, y| (x as f32, y as f32, k));
    if effect == NONE || (p >= 1.0 && !(looped && effect == WAVE)) {
        return still(dst);
    }
    if p <= 0.0 && !looped {
        return;
    }
    match effect {
        FADE => warp(dst, dw, dh, x0, seg, 0, &|x, y| (x as f32, y as f32, k * e)),
        SLIDE_TOP | SLIDE_BOTTOM => {
            let dist = hf * 0.9 * (1.0 - e) * if effect == SLIDE_TOP { -1.0 } else { 1.0 };
            warp_motion(dst, dw, dh, x0, 0, seg, 0, (0.0, hf * 0.16 * (1.0 - e)),
                &|x, y| (x as f32, y as f32 - dist, k * e));
        }
        SLIDE_LEFT | SLIDE_RIGHT => {
            let dist = hf * 1.6 * (1.0 - e) * if effect == SLIDE_LEFT { -1.0 } else { 1.0 };
            warp_motion(dst, dw, dh, x0, 0, seg, hf as i32 * 2, (hf * 0.28 * (1.0 - e), 0.0),
                &|x, y| (x as f32 - dist, y as f32, k * e));
        }
        TYPEWRITER => {
            let shown = p * chars as f32;
            let whole = (shown.floor() as usize).min(chars);
            let part = shown - whole as f32;
            let edge = |i: usize| seg.edges.get(i).copied().unwrap_or(w) as f32;
            let (full, next) = (edge(whole), edge(whole + 1));
            warp(dst, dw, dh, x0, seg, 0, &|x, y| {
                let xf = x as f32;
                let a = if xf < full { 1.0 } else if whole < chars && xf < next { part } else { 0.0 };
                (x as f32, y as f32, k * a)
            });
        }
        WAVE => {
            let mut owner = vec![0usize; w.max(1) as usize];
            for i in 0..chars {
                let (a, b) = (seg.edges[i].max(0), seg.edges.get(i + 1).copied().unwrap_or(w).min(w));
                for x in a..b.max(a) { if (x as usize) < owner.len() { owner[x as usize] = i; } }
            }
            warp(dst, dw, dh, x0, seg, hf as i32, &|x, y| {
                let i = owner[x.clamp(0, w.max(1) - 1) as usize];
                // Each character starts a little after its left neighbour.
                let local = ((p * 1.6) - i as f32 / chars as f32 * 0.6).clamp(0.0, 1.0);
                let enter = ease_out(local);
                let mut dy = (1.0 - enter) * hf * 0.55 - (local * std::f32::consts::PI).sin() * hf * 0.12 * (1.0 - local);
                if looped {
                    let blend = ease_out(((p - 0.7) / 0.3).clamp(0.0, 1.0));
                    dy += (clock * 2.6 + i as f32 * 0.55).sin() * hf * 0.07 * blend;
                }
                (x as f32, y as f32 - dy, k * enter)
            });
        }
        BLUR => {
            let r = (1.0 - e) * 8.0;
            if r < 0.01 {
                return warp(dst, dw, dh, x0, seg, 0, &|x, y| (x as f32, y as f32, k * e));
            }
            let (b, bw, bh, pad) = blurred(seg, r);
            let padded = Seg { a: &b, w: bw, h: bh, edges: seg.edges };
            let gain = 1.0 + r * 0.12;
            warp_motion(dst, dw, dh, x0 - pad, -pad, &padded, 0, (0.0, 0.0),
                &|x, y| (x as f32, y as f32, k * e * gain));
        }
        SCALE => {
            let s = 0.72 + 0.28 * e;
            let (cx, cy) = (w as f32 / 2.0, hf / 2.0);
            warp(dst, dw, dh, x0, seg, hf as i32, &|x, y| {
                (cx + (x as f32 - cx) / s, cy + (y as f32 - cy) / s, k * e)
            });
        }
        _ => still(dst),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block() -> (Vec<u8>, i32, i32, Vec<i32>) {
        let (w, h) = (40, 20);
        let mut a = vec![0u8; (w * h) as usize];
        for y in 6..14 { for x in 2..38 { a[(y * w + x) as usize] = 255; } }
        (a, w, h, (0..=8).map(|i| i * 5).collect())
    }
    fn frame(effect: u32, p: f32, looped: bool) -> Vec<u8> {
        let (a, w, h, edges) = block();
        let seg = Seg { a: &a, w, h, edges: &edges };
        let mut dst = vec![0u8; (60 * h) as usize];
        draw(&mut dst, 60, h, 10, &seg, effect, p, 0.37, looped, 255);
        dst
    }
    fn sum(v: &[u8]) -> u64 { v.iter().map(|x| *x as u64).sum() }

    #[test]
    fn every_effect_ends_on_the_plain_text() {
        let plain = frame(NONE, 1.0, false);
        for &(e,_) in crate::effects::TEXT.iter().skip(1) { assert_eq!(frame(e, 1.0, false), plain, "effect {e}"); }
    }

    #[test]
    fn every_effect_starts_empty_or_nearly() {
        for &(e,_) in crate::effects::TEXT.iter().skip(1) { assert!(sum(&frame(e, 0.0, false)) < 255 * 200, "effect {e}"); }
    }

    #[test]
    fn effects_change_between_start_and_end() {
        let plain = sum(&frame(NONE, 1.0, false));
        for &(e,_) in crate::effects::TEXT.iter().skip(1) {
            let mid = frame(e, 0.5, false);
            assert!(mid != frame(e, 1.0, false), "effect {e} identical to final at p=0.5");
            assert!(sum(&mid) > 0, "effect {e} blank at p=0.5");
            assert!(sum(&mid) <= plain * 2, "effect {e} too bright");
        }
    }

    #[test]
    fn typewriter_reveals_left_to_right() {
        let a = frame(TYPEWRITER, 0.25, false);
        let cols: Vec<usize> = (0..60).filter(|x| (0..20).any(|y| a[y * 60 + x] > 0)).collect();
        assert_eq!(*cols.first().unwrap(), 12);
        assert!(*cols.last().unwrap() <= 10 + 10 + 1);
    }

    #[test]
    fn slides_move_in_the_named_direction() {
        let centre = |v: &[u8]| { let mut s = 0f64; let mut n = 0f64; for y in 0..20 { for x in 0..60 { let c = v[y * 60 + x] as f64; s += c * y as f64; n += c; } } s / n };
        let from_top = centre(&frame(SLIDE_TOP, 0.4, false));
        let from_bottom = centre(&frame(SLIDE_BOTTOM, 0.4, false));
        assert!(from_top < 10.0 && from_bottom > 10.0, "{from_top} {from_bottom}");
        let cx = |v: &[u8]| { let mut s = 0f64; let mut n = 0f64; for y in 0..20 { for x in 0..60 { let c = v[y * 60 + x] as f64; s += c * x as f64; n += c; } } s / n };
        assert!(cx(&frame(SLIDE_LEFT, 0.4, false)) < cx(&frame(SLIDE_RIGHT, 0.4, false)));
    }

    #[test]
    fn looped_wave_keeps_moving_but_plain_does_not() {
        assert!(animating(WAVE, 1.0, true) && !animating(WAVE, 1.0, false) && !animating(FADE, 1.0, true));
        assert!(frame(WAVE, 1.0, true) != frame(NONE, 1.0, false));
    }

    #[test]
    fn progress_honours_delay() {
        assert_eq!(progress(0.1, 0.2, 0.5), 0.0);
        assert!((progress(0.45, 0.2, 0.5) - 0.5).abs() < 1e-6);
        assert_eq!(progress(2.0, 0.2, 0.5), 1.0);
    }

    #[test]
    fn dim_alpha_scales_the_line() {
        let (a, w, h, edges) = block();
        let seg = Seg { a: &a, w, h, edges: &edges };
        let mut dst = vec![0u8; (60 * h) as usize];
        draw(&mut dst, 60, h, 10, &seg, FADE, 1.0, 0.0, false, 128);
        assert_eq!(*dst.iter().max().unwrap(), 128);
    }

    #[test]
    fn blur_reveal_keeps_the_text_baseline() {
        let centre_y = |v: &[u8]| {
            let (mut sum, mut count) = (0.0f64, 0.0f64);
            for y in 0..20 { for x in 0..60 {
                let a = v[y * 60 + x] as f64;
                sum += a * y as f64;
                count += a;
            } }
            sum / count
        };
        let plain = centre_y(&frame(NONE, 1.0, false));
        for p in [0.25, 0.5, 0.75] {
            assert!((centre_y(&frame(BLUR, p, false)) - plain).abs() < 0.05);
        }
    }

    #[test]
    fn shutter_sampling_preserves_subpixel_coverage_and_clips() {
        let a = [255u8];
        let seg = Seg { a: &a, w: 1, h: 1, edges: &[0, 1] };
        let mut dst = vec![0u8; 3];
        warp_motion(&mut dst, 3, 1, 0, 0, &seg, 2, (0.0, 0.0),
            &|x, y| (x as f32 - 0.5, y as f32, 1.0));
        assert_eq!(dst, vec![128, 128, 0]);
    }

    #[test]
    fn looped_wave_has_no_jump_when_reveal_finishes() {
        let (a, w, h, edges) = block();
        let seg = Seg { a: &a, w, h, edges: &edges };
        let mut before = vec![0u8; (60 * h) as usize];
        let mut after = before.clone();
        draw(&mut before, 60, h, 10, &seg, WAVE, 0.9999, 0.37, true, 255);
        draw(&mut after, 60, h, 10, &seg, WAVE, 1.0, 0.37, true, 255);
        assert!(before.iter().zip(&after).all(|(a, b)| (*a as i32 - *b as i32).abs() <= 1));
    }

    #[test]
    fn retired_text_effects_become_a_quiet_fade() {
        for removed in [7,10] {
            for p in [0.0,0.3,0.8,1.0] {assert_eq!(frame(removed,p,true),frame(FADE,p,true));}
            assert!(!animating(removed,1.0,true));
        }
    }
}
