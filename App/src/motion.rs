//! Clipped premultiplied layers with subpixel sampling. All durations use wall-clock time.
use crate::Buf;
use std::time::Instant;

pub struct Transition {
    pub from: Buf,
    pub start: Instant,
    pub duration: f32,
    pub style: u32,
    /// Next = right/down, previous = left/up.
    pub direction: i32,
}

pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    // Zero velocity and acceleration at both ends: no initial kick or final snap.
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn spring(t: f32) -> f32 {
    let q = ease(t) - 1.0;
    1.0 + 1.8 * q * q * q + 0.8 * q * q
}

fn blur_strength(strength: u32) -> f32 {
    [0.0, 0.55, 1.0, 1.6][strength.min(3) as usize]
}

fn lerp_pixel(a: u32, b: u32, weight: u32) -> u32 {
    // Interpolate two byte lanes at once, with 8-bit subpixel precision. The gap between
    // channels prevents carries, including the rounding bias, from leaking into a neighbour.
    let rb = ((a & 0x00ff_00ff) * (256 - weight) + (b & 0x00ff_00ff) * weight + 0x0080_0080) >> 8;
    let ag = (((a >> 8) & 0x00ff_00ff) * (256 - weight) + ((b >> 8) & 0x00ff_00ff) * weight + 0x0080_0080) >> 8;
    (rb & 0x00ff_00ff) | ((ag & 0x00ff_00ff) << 8)
}

fn scale_pixel(pixel: u32, alpha: u32) -> u32 {
    // Exact rounded division by 255, again in independent byte lanes.
    let rb = (pixel & 0x00ff_00ff) * alpha + 0x0080_0080;
    let ag = ((pixel >> 8) & 0x00ff_00ff) * alpha + 0x0080_0080;
    let rb = (rb + ((rb >> 8) & 0x00ff_00ff)) >> 8;
    let ag = (ag + ((ag >> 8) & 0x00ff_00ff)) >> 8;
    (rb & 0x00ff_00ff) | ((ag & 0x00ff_00ff) << 8)
}

fn sample(b: &Buf, x: i32, y: i32) -> u32 {
    if x < 0 || x >= b.w || y < 0 || y >= b.h { 0 } else { b.px[(y * b.w + x) as usize] }
}

pub fn layer(dst: &mut Buf, src: &Buf, dx: f32, dy: f32, opacity: f32) {
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    if alpha == 0 { return; }
    let (ix, iy) = (dx.floor() as i32, dy.floor() as i32);
    let (fx, fy) = (((dx - ix as f32) * 256.0).round() as u32, ((dy - iy as f32) * 256.0).round() as u32);
    let x0 = ix.max(0);
    let x1 = (ix + src.w + i32::from(fx != 0)).min(dst.w);
    let y0 = iy.max(0);
    let y1 = (iy + src.h + i32::from(fy != 0)).min(dst.h);
    for y in y0..y1 {
        let sy = y - iy;
        for x in x0..x1 {
            let sx = x - ix;
            let p = match (fx, fy) {
                (0, 0) => sample(src, sx, sy),
                (_, 0) => lerp_pixel(sample(src, sx, sy), sample(src, sx - 1, sy), fx),
                (0, _) => lerp_pixel(sample(src, sx, sy), sample(src, sx, sy - 1), fy),
                _ => lerp_pixel(
                    lerp_pixel(sample(src, sx, sy), sample(src, sx - 1, sy), fx),
                    lerp_pixel(sample(src, sx, sy - 1), sample(src, sx - 1, sy - 1), fx), fy),
            };
            let p = if alpha == 255 { p } else { scale_pixel(p, alpha) };
            let sa = p >> 24;
            if sa == 0 { continue; }
            let d = &mut dst.px[(y * dst.w + x) as usize];
            *d = if sa == 255 || *d == 0 { p } else { p + scale_pixel(*d, 255 - sa) };
        }
    }
}

// Three fractional sliding-window passes approximate a Gaussian shutter. Unlike an
// integer-radius blur, its footprint changes continuously between adjacent frames.
fn directional_blur(src: &Buf, spread: f32, vertical: bool) -> Buf {
    if spread <= 0.01 { return src.clone(); }
    let mut a = Buf::new(src.w, src.h, 0);
    let mut b = Buf::new(src.w, src.h, 0);
    let radius = spread / 2.0;
    blur_pass(src, &mut a, radius, vertical);
    blur_pass(&a, &mut b, radius, vertical);
    blur_pass(&b, &mut a, radius, vertical);
    // A small cross-axis softness removes a harsh streak without washing out glyphs.
    blur_pass(&a, &mut b, (spread * 0.055).min(0.8), !vertical);
    b
}

fn blur_pass(input: &Buf, output: &mut Buf, radius: f32, vertical: bool) {
        let whole = radius.max(0.0).floor() as i32;
        let fraction = radius.max(0.0) - whole as f32;
        let n = (whole * 2 + 1) as f32 + 2.0 * fraction;
        let (lines, len) = if vertical { (input.w, input.h) } else { (input.h, input.w) };
        for line in 0..lines {
            let get = |v: i32| -> u32 {
                if vertical { sample(input, line, v) } else { sample(input, v, line) }
            };
            let mut sum = [0u32; 4];
            for v in -whole..=whole {
                let p = get(v);
                for (c, s) in sum.iter_mut().enumerate() { *s += (p >> (c * 8)) & 255; }
            }
            for v in 0..len {
                let mut pixel = 0;
                let (left, right) = (get(v - whole - 1), get(v + whole + 1));
                for (c, s) in sum.iter().enumerate() {
                    let fringe = (((left >> (c * 8)) & 255) + ((right >> (c * 8)) & 255)) as f32 * fraction;
                    pixel |= (((*s as f32 + fringe) / n).round() as u32).min(255) << (c * 8);
                }
                let idx = if vertical { v * input.w + line } else { line * input.w + v };
                output.px[idx as usize] = pixel;
                let (old, new) = (get(v - whole), get(v + whole + 1));
                for (c, s) in sum.iter_mut().enumerate() {
                    *s = *s - ((old >> (c * 8)) & 255) + ((new >> (c * 8)) & 255);
                }
            }
        }
}

pub fn transition_with_blur(to: Buf, change: &Transition, strength: u32) -> (Buf, bool) {
    let t = change.start.elapsed().as_secs_f32() / change.duration.max(0.05);
    transition_at_with_blur(to, change, t, strength)
}

#[cfg(test)]
fn transition_at(to: Buf, change: &Transition, t: f32) -> (Buf, bool) {
    transition_at_with_blur(to, change, t, 2)
}

pub fn transition_at_with_blur(to: Buf, change: &Transition, t: f32, strength: u32) -> (Buf, bool) {
    let style = crate::effects::sanitize_change(change.style);
    if t >= 1.0 || style == 0 { return (to, true); }
    let t = t.max(0.0);
    let e = ease(t);
    let dir = if change.direction < 0 { -1.0 } else { 1.0 };
    let mut out = Buf::new(to.w, to.h, 0x0100_0000);
    let old_x = (to.w - change.from.w) as f32 / 2.0;
    match style {
        2 => {
            layer(&mut out, &change.from, old_x, 0.0, 1.0);
            for (pixel, next) in out.px.iter_mut().zip(&to.px) {
                *pixel = lerp_pixel(*pixel, *next, (e * 256.0).round() as u32);
            }
        }
        style => {
            let vertical = style == 3;
            let distance = if vertical { to.h as f32 } else { to.w as f32 };
            let velocity = 30.0 * t * t * (1.0 - t) * (1.0 - t);
            let r = (distance * velocity * 0.016 / change.duration.max(0.05))
                .min(if vertical { 8.0 } else { 18.0 }) * blur_strength(strength);
            let from = directional_blur(&change.from, r, vertical);
            let to = directional_blur(&to, r, vertical);
            let p = if style == 4 { spring(t) } else { e };
            if style == 3 {
                layer(&mut out, &from, old_x, to.h as f32 * p * dir, 1.0 - e * 0.45);
                layer(&mut out, &to, 0.0, -to.h as f32 * (1.0 - p) * dir, 0.55 + e * 0.45);
            } else {
                layer(&mut out, &from, old_x + to.w as f32 * p * dir, 0.0, 1.0 - e * 0.45);
                layer(&mut out, &to, -to.w as f32 * (1.0 - p) * dir, 0.0, 0.55 + e * 0.45);
            }
        }
    }
    (out, false)
}

fn squeeze(dst: &mut Buf, src: &Buf, sx: f32, sy: f32, tilt: f32) {
    for y in 0..dst.h {
        let dy = y as f32 - dst.h as f32 / 2.0;
        let yy = dy / sy + src.h as f32 / 2.0;
        for x in 0..dst.w {
            let xx = (x as f32 - dst.w as f32 / 2.0 - tilt * dy / dst.h as f32) / sx + src.w as f32 / 2.0;
            dst.px[(y * dst.w + x) as usize] = sample_bilinear(src, xx, yy);
        }
    }
}

fn sample_bilinear(src: &Buf, x: f32, y: f32) -> u32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = ((x.fract().rem_euclid(1.0) * 256.0) as u32, (y.fract().rem_euclid(1.0) * 256.0) as u32);
    lerp_pixel(lerp_pixel(sample(src, ix, iy), sample(src, ix + 1, iy), fx),
        lerp_pixel(sample(src, ix, iy + 1), sample(src, ix + 1, iy + 1), fx), fy)
}

pub fn reveal_with_blur(to: Buf, start: Instant, style: u32, duration: f32, strength: u32) -> (Buf, bool) {
    let t = start.elapsed().as_secs_f32() / duration.max(0.05);
    reveal_at_with_blur(to, t, style, duration, strength)
}

pub fn reveal_at_with_blur(to: Buf, t: f32, style: u32, duration: f32, strength: u32) -> (Buf, bool) {
    let style = crate::effects::sanitize_appear(style);
    if t >= 1.0 || style == 0 { return (to, true); }
    let t = t.max(0.0);
    let e = ease(t);
    let mut out = Buf::new(to.w, to.h, 0x0100_0000);
    if style == 4 {
        let soft = directional_blur(&to, (1.0 - e) * 6.0 * blur_strength(strength), false);
        squeeze(&mut out, &soft, 0.86 + 0.14 * e, 0.86 + 0.14 * e, 0.0);
        let alpha = (e * 255.0).round() as u32;
        for p in &mut out.px { *p = scale_pixel(*p, alpha); }
    } else {
        let dy = match style {
            1 => to.h as f32 * (1.0 - e),
            2 => to.h as f32 * (1.0 - spring(t)),
            _ => 0.0,
        };
        let velocity = 30.0 * t * t * (1.0 - t) * (1.0 - t);
        let spread = if style == 1 || style == 2 {
            (to.h as f32 * velocity * 0.016 / duration.max(0.05)).min(7.0) * blur_strength(strength)
        } else { 0.0 };
        let soft = directional_blur(&to, spread, true);
        layer(&mut out, &soft, 0.0, dy, e);
    }
    (out, false)
}

/// Alternatives for losing a media session. `t` is normalized wall-clock progress.
/// Style 0 gently fades, 3 slides down with a shutter blur, 4 shrinks toward the centre.
#[cfg(test)]
fn idle_exit(from: &Buf, t: f32, style: u32) -> Buf {
    idle_exit_with_blur(from, t, style, 2)
}

pub fn idle_exit_with_blur(from: &Buf, t: f32, style: u32, strength: u32) -> Buf {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 || style == 1 { return from.clone(); }
    let mut out = Buf::new(from.w, from.h, 0x0100_0000);
    if t >= 1.0 || style == 2 { return out; }
    let e = ease(t);
    match style {
        3 => {
            let velocity = 30.0 * t * t * (1.0 - t) * (1.0 - t);
            let soft = directional_blur(from, velocity * 3.5 * blur_strength(strength), true);
            layer(&mut out, &soft, 0.0, from.h as f32 * e, 1.0 - e);
        }
        4 => {
            let soft = directional_blur(from, e * 4.0 * blur_strength(strength), false);
            squeeze(&mut out, &soft, 1.0 - 0.18 * e, 1.0 - 0.18 * e, 0.0);
            let alpha = ((1.0 - e) * 255.0).round() as u32;
            for p in &mut out.px { *p = scale_pixel(*p, alpha); }
        }
        _ => layer(&mut out, from, 0.0, 0.0, 1.0 - e),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removed_motion_ids_render_their_safe_replacements() {
        let src=Buf::new(60,20,0xff804020);
        for retired in [5,6] {
            assert_eq!(reveal_at_with_blur(src.clone(),0.4,retired,0.65,2).0.px,
                reveal_at_with_blur(src.clone(),0.4,3,0.65,2).0.px);
        }
        for retired in [5,6,7] {
            let mut change=Transition{from:Buf::new(60,20,0xff208040),start:Instant::now(),duration:0.65,style:retired,direction:1};
            let removed=transition_at(src.clone(),&change,0.4).0;
            change.style=2;assert_eq!(removed.px,transition_at(src.clone(),&change,0.4).0.px);
        }
        for retired in [1,2,3] {
            let mut frame=src.clone();crate::ambient::background(&mut frame,&crate::Settings{ambient:retired,..Default::default()},1.4,(255,255,255),false,1.0);assert_eq!(frame.px,src.px);
        }
    }
    #[test]
    fn fractional_motion_preserves_premultiplied_alpha_and_clips() {
        let src = Buf::new(1, 1, 0xffff_ffff);
        let mut dst = Buf::new(2, 1, 0);
        layer(&mut dst, &src, 0.5, 0.0, 1.0);
        assert_eq!(dst.px, vec![0x8080_8080, 0x8080_8080]);
        let mut clipped = Buf::new(1, 1, 0);
        layer(&mut clipped, &src, -2.0, 0.0, 1.0);
        assert_eq!(clipped.px, vec![0]);
    }
    #[test]
    fn blur_has_no_color_fringe() {
        let src = Buf::new(5, 5, 0x8080_0000);
        let b = directional_blur(&src, 2.35, false);
        for p in b.px { assert_eq!(p >> 24, (p >> 16) & 255); }
    }
    #[test]
    fn fractional_blur_does_not_step_at_a_whole_radius() {
        let mut src = Buf::new(31, 3, 0);
        src.px[46] = 0xffff_ffff;
        let a = directional_blur(&src, 1.999, false);
        let b = directional_blur(&src, 2.001, false);
        for (a, b) in a.px.iter().zip(&b.px) {
            assert!(((*a >> 24) as i32 - (*b >> 24) as i32).abs() <= 1);
        }
    }
    #[test]
    fn easing_has_a_soft_start_and_stop() {
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert!(ease(0.01) < 0.00002);
        assert!(1.0 - ease(0.99) < 0.00002);
        for i in 0..100 { assert!(ease(i as f32 / 100.0) <= ease((i + 1) as f32 / 100.0)); }
    }
    #[test]
    fn dissolve_preserves_opaque_pixels_and_endpoints() {
        let to = Buf::new(20, 8, 0xffff_0000);
        let change = Transition { from: Buf::new(20, 8, 0xff00_00ff), start: Instant::now(),
            duration: 0.65, style: 2, direction: 1 };
        let (mid, _) = transition_at(to.clone(), &change, 0.5);
        assert!(mid.px.iter().all(|p| p >> 24 == 255));
        assert_eq!(transition_at(to.clone(), &change, 0.0).0.px, change.from.px);
        assert_eq!(transition_at(to.clone(), &change, 1.0).0.px, to.px);
    }
    #[test]
    fn every_reveal_arrives_empty_and_finishes_crisp() {
        let src = Buf::new(60, 20, 0xff80_4000);
        for style in 1..=6 {
            assert!(reveal_at_with_blur(src.clone(), 0.0, style, 0.65, 3).0.px.iter().all(|p| p >> 24 <= 1), "style {style}");
            assert_eq!(reveal_at_with_blur(src.clone(), 1.0, style, 0.65, 3).0.px, src.px);
        }
    }
    #[test]
    fn idle_alternatives_have_clean_endpoints_and_valid_premultiplied_pixels() {
        let src = Buf::new(60, 20, 0x8040_2000);
        for style in [0, 3, 4] {
            assert_eq!(idle_exit(&src, 0.0, style).px, src.px);
            assert!(idle_exit(&src, 1.0, style).px.iter().all(|p| p >> 24 <= 1));
            for p in idle_exit_with_blur(&src, 0.45, style, 3).px {
                let a = p >> 24;
                assert!((p & 255) <= a && ((p >> 8) & 255) <= a && ((p >> 16) & 255) <= a);
            }
        }
    }
    #[test]
    fn reversing_navigation_reverses_the_slide() {
        let to = Buf::new(100, 10, 0xffff_0000);
        let mut change = Transition { from: Buf::new(100,10,0xff00_00ff), start: Instant::now(),
            duration: 0.4, style: 1, direction: 1 };
        let (right, _) = transition_at(to.clone(), &change, 0.25);
        change.direction = -1;
        let (left, _) = transition_at(to, &change, 0.25);
        assert!((right.px[595] & 255) > (left.px[595] & 255) + 80);
        assert!((left.px[505] & 255) > (right.px[505] & 255) + 80);
    }
}
