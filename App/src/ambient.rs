//! Independent, time-based layers. Draw the background before the cover and text.
use crate::{mix, over, Buf, Rgb, Settings};
use std::f32::consts::TAU;

pub const SPEED: &[&str] = &[
    "×0,35 · медленно",
    "×0,65",
    "×1 · обычно",
    "×1,5",
    "×2,25 · быстро",
];
pub const DENSITY: &[&str] = &["Редкие", "Умеренно", "Плотно", "Очень плотно"];
pub const SIZES: &[&str] = &["Мелкие", "Средние", "Крупные", "Очень крупные"];
pub const BRIGHTNESS: &[&str] = &["Едва заметно", "Мягко", "Выразительно", "Ярко"];
pub const COLORS: &[&str] = &["По обложке", "Лёд", "Закат", "Сирень", "Мята", "Монохром"];
pub const COVER: &[(u32, &str)] = &[
    (0, "Выключен"),
    (1, "Орбиты"),
    (2, "Комета"),
    (3, "Пульс"),
    (4, "Встречные огни"),
    (5, "Неоновая волна"),
    (6, "Созвездие"),
];

fn speed(index: u32) -> f32 {
    [0.35, 0.65, 1., 1.5, 2.25][index.min(4) as usize]
}

fn palette(mode: u32, accent: Rgb, light: bool) -> (Rgb, Rgb) {
    let contrast = if light { (14, 18, 40) } else { (255, 255, 255) };
    let pair = match mode {
        1 => ((66, 166, 255), (148, 255, 246)),
        2 => ((255, 92, 139), (255, 202, 92)),
        3 => ((155, 109, 255), (255, 148, 239)),
        4 => ((49, 233, 174), (196, 255, 122)),
        5 => (contrast, contrast),
        _ => (accent, mix(accent, contrast, 0.6)),
    };
    if light {
        (mix(pair.0, contrast, 0.42), mix(pair.1, contrast, 0.42))
    } else {
        pair
    }
}

// Only the ambient layer fades at the edges. Keep the plate, image and glyphs untouched.
fn edge(b: &Buf, x: i32, y: i32, scale: f32) -> f32 {
    if scale <= 0. {
        return 1.;
    }
    let dx = x.min(b.w - 1 - x) as f32 / (22. * scale).min(b.w as f32 * 0.32);
    let dy = y.min(b.h - 1 - y) as f32 / (5. * scale).min(b.h as f32 * 0.25);
    let k = dx.min(dy).clamp(0., 1.);
    k * k * (3. - 2. * k)
}

// Fractional coordinates avoid the one-pixel jumps of small, slowly moving stars.
fn spot(b: &mut Buf, scale: f32, x: f32, y: f32, radius: f32, color: Rgb, opacity: f32) {
    let span = radius + 1.;
    for yy in ((y - span).floor() as i32).max(0)..((y + span).ceil() as i32).min(b.h) {
        for xx in ((x - span).floor() as i32).max(0)..((x + span).ceil() as i32).min(b.w) {
            let dx = xx as f32 + 0.5 - x;
            let dy = yy as f32 + 0.5 - y;
            let d = (dx * dx + dy * dy).sqrt() - radius;
            let coverage = 0.5 - d;
            let opacity = opacity * edge(b, xx, yy, scale);
            over(
                &mut b.px[(yy * b.w + xx) as usize],
                color,
                (coverage.clamp(0., 1.) * opacity).min(255.) as u32,
            );
        }
    }
}

fn flake(b: &mut Buf, scale: f32, x: f32, y: f32, r: f32, angle: f32, a: f32) {
    let white = (255, 255, 255);
    let steps = r.ceil().clamp(2., 16.) as i32;
    spot(b, scale, x, y, 0.86 * scale, white, a);
    for arm in 0..6 {
        let ang = angle + arm as f32 * TAU / 6.;
        let (sy, sx) = ang.sin_cos();
        for j in 1..=steps {
            let d = j as f32 * r / steps as f32;
            spot(
                b,
                scale,
                x + sx * d,
                y + sy * d,
                scale * 0.55,
                white,
                a * 0.76,
            );
        }
        if r >= 4. {
            for sign in [-1., 1.] {
                let (dy, dx) = (ang + sign * 0.97).sin_cos();
                for j in 1..=(steps / 3) {
                    let d = j as f32 * r / steps as f32;
                    spot(
                        b,
                        scale,
                        x + sx * r * 0.56 + dx * d,
                        y + sy * r * 0.56 + dy * d,
                        scale * 0.48,
                        white,
                        a * 0.7,
                    );
                }
            }
        }
    }
}

// Small seasonal motifs move behind the type. All use the strip's soft edge mask.
pub fn festive(b: &mut Buf, theme: u32, t: f32, s: f32) {
    if theme < 2 {
        return;
    }
    let col = crate::holidays::accent(theme).unwrap_or((255, 255, 255));
    for n in 0..(b.w as f32 / (s * 68.)).round().clamp(1., 32.) as usize {
        let k = n as f32;
        let x = (0.12 + k * 0.618).fract() * b.w as f32 + s * 4. * (k + t * 0.6).sin();
        let y = (0.52 + 0.29 * (k * 3.68 + t * 0.76).sin()) * b.h as f32;
        let a = 90. + 50. * (t + k * 2.).cos();
        match theme {
            2 => {
                for sign in [-1., 1.] {
                    for j in 0..5 {
                        let d = j as f32 * s;
                        let v = (1. - j as f32 / 5.) * a;
                        spot(b, s, x + d * sign, y, s * 0.65, (255, 235, 167), v);
                        spot(b, s, x, y + sign * d * 1.35, s * 0.65, (255, 245, 206), v);
                    }
                }
            }
            3 => {
                for i in 0..32 {
                    let u = TAU * i as f32 / 32.;
                    let dy =
                        13. * u.cos() - 5. * (2. * u).cos() - 2. * (3. * u).cos() - (4. * u).cos();
                    spot(
                        b,
                        s,
                        x + 5. * s * u.sin().powi(3),
                        y - s * 0.31 * dy,
                        0.86 * s,
                        col,
                        a,
                    );
                }
            }
            4 => {
                for j in 0..5 {
                    let (dy, dx) = (TAU * j as f32 / 5. + t * 0.32 + k).sin_cos();
                    spot(
                        b,
                        s,
                        x + dx * 3. * s,
                        y + dy * 3. * s,
                        1.9 * s,
                        (255, 178, 211),
                        a,
                    );
                }
                spot(b, s, x, y, 1.45 * s, (255, 234, 143), a + 35.);
            }
            5 => {
                for j in [-1., 0., 1.] {
                    spot(b, s, x + j * 2.7 * s, y, s * 3.8, col, a);
                }
                for j in [-1., 1.] {
                    spot(b, s, x + j * 2. * s, y - s, s * 0.95, (46, 25, 48), a + 60.)
                }
                spot(b, s, x + s, y - 4. * s, s * 1.2, (130, 218, 122), a);
            }
            _ => {}
        }
    }
}

pub fn background(
    b: &mut Buf,
    settings: &Settings,
    time: f32,
    accent: Rgb,
    light: bool,
    scale: f32,
) {
    let style = crate::effects::sanitize_ambient(settings.ambient);
    if style == 0 {
        return;
    }
    let t = time * speed(settings.bg_speed);
    let density = [0.5, 1.0, 1.75, 2.6][settings.bg_density as usize];
    let size = scale * [0.72, 1.0, 1.45, 2.0][settings.bg_size as usize];
    let alpha = [0.44, 0.8, 1.25, 1.8][settings.bg_brightness as usize];
    let (a, z) = palette(settings.bg_color, accent, light);
    let (w, h) = (b.w as f32, b.h as f32);
    if style == 9 {
        // Stacked ribbons, with the brightest ridge at the lower edge of each band.
        for n in 0..(2 + settings.bg_density) {
            let k = n as f32;
            let col = mix(a, z, k / (1 + settings.bg_density) as f32);
            let band = (7. * size).min(h * 0.55);
            for x in 0..b.w {
                let u = x as f32 / scale;
                let wave = (u * 0.026 + t * (0.62 + 0.12 * k) + k * 1.6).sin();
                let y = h * (0.58 + 0.24 * wave + 0.10 * (u * 0.057 - t + k).cos());
                for yy in ((y - band * 1.7) as i32).max(0)..((y + band).ceil() as i32).min(b.h) {
                    let d = (yy as f32 - y) / band;
                    let fade = (1.0 - if d < 0.0 { -d / 1.7 } else { d }).max(0.);
                    let k = edge(b, x, yy, scale);
                    over(
                        &mut b.px[(yy * b.w + x) as usize],
                        col,
                        (fade * fade * alpha * 51. * k) as u32,
                    );
                }
            }
        }
        return;
    }
    let count = (w / (scale * if style == 6 { 65. } else { 21. }) * density)
        .round()
        .clamp(2., 112.) as u32;
    for i in 0..count {
        let n = i as f32;
        let seed = (n * 0.618034 + 0.19).fract();
        let phase = (n * 0.414214 + 0.51).fract();
        let depth = (n * 0.754878 + 0.69).fract();
        let color = mix(a, z, depth);
        let r = size * (0.7 + 0.75 * depth);
        let blink = 0.55 + 0.45 * (t * (1.3 + phase) + seed * TAU).cos();
        let v = (t * (0.09 + 0.075 * depth) + phase).fract();
        let fade = alpha * (v * std::f32::consts::PI).sin();
        match style {
            5 => {
                let x = w * (seed + t * (0.025 + 0.032 * depth)).fract();
                let y = h * (0.5 + 0.40 * (phase * TAU + t * 0.43).sin());
                spot(b, scale, x, y, r, color, (45. + 72. * blink) * alpha);
                if depth > 0.72 {
                    spot(b, scale, x, y, 2.6 * r, color, 16. * alpha * blink);
                }
            }
            6 => {
                let p = (t * (0.29 + 0.08 * depth) + phase).fract();
                let x = (w + 48. * size) * p;
                let y = h * (0.1 + 0.58 * seed + 0.28 * p);
                for j in (0..15).rev() {
                    let k = j as f32 / 15.;
                    spot(
                        b,
                        scale,
                        x - k * 39. * size,
                        y - k * 8. * size,
                        r * (1. - k * 0.65),
                        color,
                        alpha * 95. * (1. - k).powi(2),
                    );
                }
            }
            7 => {
                let x = w * seed + (t * 0.73 + phase * TAU).sin() * 10. * scale;
                let y = h * (0.5 + 0.35 * (t * (0.6 + depth) + phase * TAU).cos());
                spot(b, scale, x, y, r * 4., color, alpha * 13. * blink);
                spot(b, scale, x, y, r * 2., color, alpha * 35. * blink);
                spot(b, scale, x, y, r, color, alpha * 132. * blink);
            }
            8 => {
                let x =
                    w * seed + scale * ((v * TAU + n).sin() * (5. + depth * 6.) + 11. * (v - 0.5));
                let y = h * v;
                let opacity = fade * (100. + depth * 92.);
                if depth < 0.52 {
                    spot(b, scale, x, y, r * 0.9, (255, 255, 255), opacity);
                } else {
                    flake(
                        b,
                        scale,
                        x,
                        y,
                        r * (2.5 + depth),
                        phase * TAU + t * (depth - 0.77) * 2.,
                        opacity,
                    );
                }
            }
            10 => {
                let d = (r * 2.).round().max(1.) as i32;
                let (x, y) = ((w * seed) as i32, (h * (1. - v)) as i32);
                for yy in y..(y + d).min(b.h) {
                    for xx in x..(x + d).min(b.w) {
                        let k = edge(b, xx, yy, scale);
                        over(
                            &mut b.px[(yy * b.w + xx) as usize],
                            color,
                            (fade * 91. * k) as u32,
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

// Four equal straight runs joined by quarter circles, at constant speed.
fn square_orbit(angle: f32, r: f32, round: f32) -> (f32, f32) {
    let corner = round.min(r * 0.45);
    let half = r - corner;
    let length = 2. * half + corner * TAU / 4.;
    let along = (angle / TAU * 4. + half / length).rem_euclid(4.);
    let d = along.fract() * length;
    let (x, y) = if d < 2. * half {
        (r, d - half)
    } else {
        let theta = (d - 2. * half) / corner;
        (half + corner * theta.cos(), half + corner * theta.sin())
    };
    match along as u32 {
        0 => (x, y),
        1 => (-y, x),
        2 => (-x, -y),
        _ => (y, -x),
    }
}

pub fn corner(shape: u32, r: f32, scale: f32) -> f32 {
    match shape {
        1 => (3. * scale).min(r * 0.45),
        2 => r,
        _ => (7. * scale).min(r * 0.45),
    }
}

pub fn cover(
    b: &mut Buf,
    settings: &Settings,
    t: f32,
    accent: Rgb,
    scale: f32,
    x: i32,
    y: i32,
    side: i32,
) {
    if settings.cover_fx == 0 {
        return;
    }
    let t = t * speed(settings.cover_speed);
    let (cx, cy) = (x as f32 + side as f32 / 2., y as f32 + side as f32 / 2.);
    let radius = (side as f32 * 0.5 - scale * 1.35).max(1.);
    let shine = mix(accent, (255, 255, 255), 0.50);
    let path = |a: f32, r: f32| {
        let (dx, dy) = if settings.cover_shape == 2 {
            (r * a.cos(), r * a.sin())
        } else {
            square_orbit(a, r, corner(settings.cover_shape, r, scale))
        };
        (cx + dx, cy + dy)
    };
    match settings.cover_fx {
        3 | 5 => {
            // Fixed spacing along the outline keeps the corners as bright as the sides.
            let count = (8. * radius / scale).ceil() as i32;
            let pulse = 0.5 + 0.5 * (t * 3.1).sin();
            for i in 0..count {
                let a = TAU * i as f32 / count as f32;
                let wave = if settings.cover_fx == 3 {
                    pulse
                } else {
                    (0.5 + 0.5 * (a * 2. - t * 3.).cos()).powi(3)
                };
                let inset = if settings.cover_fx == 3 {
                    (1. - pulse) * scale * 1.5
                } else {
                    0.
                };
                let (x, y) = path(a, (radius - inset).max(1.));
                spot(
                    b,
                    0.,
                    x,
                    y,
                    scale * 0.86,
                    mix(accent, shine, wave),
                    32. + wave * 126.,
                );
                if wave > 0.42 {
                    spot(b, 0., x, y, 2.1 * scale, accent, wave * 19.);
                }
            }
        }
        6 => {
            for i in 0..16 {
                let a = TAU * i as f32 / 16.;
                let (x, y) = path(a + t * 0.17, radius);
                let flash = (0.5 + 0.5 * (t * 2.7 + a * 5.).sin()).powi(3);
                spot(
                    b,
                    0.,
                    x,
                    y,
                    scale * (0.68 + flash * 0.98),
                    mix(accent, shine, flash),
                    75. + 174. * flash,
                );
                if flash > 0.35 {
                    spot(b, 0., x, y, scale * 3., accent, flash * 55.);
                }
            }
        }
        mode => {
            let count = match mode {
                1 => settings.orbit_count + 1,
                4 => 2,
                _ => 1,
            };
            let steps = match mode {
                1 => 1,
                4 => 15,
                _ => 24,
            };
            for i in 0..count {
                let dir = if mode == 4 && i == 1 { -1. } else { 1. };
                let phase = i as f32 * TAU / count as f32;
                for j in (0..steps).rev() {
                    let k = j as f32 / steps as f32;
                    let a = phase + dir * (t * 1.5 - k * if mode == 4 { 0.91 } else { 1.42 });
                    let (x, y) = path(a, radius);
                    if j == 0 {
                        spot(b, 0., x, y, 3.2 * scale, accent, 45.);
                    }
                    let head = if dir > 0. {
                        shine
                    } else {
                        mix(accent, (124, 209, 255), 0.68)
                    };
                    spot(
                        b,
                        0.,
                        x,
                        y,
                        (1.64 - 1.1 * k) * scale,
                        mix(head, accent, k),
                        224. * (1. - k),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_cover_styles_follow_square_and_circle() {
        for id in 1..=6 {
            let draw = |cover_shape, ring, time| {
                let mut b = Buf::new(60, 60, 0);
                let s = Settings {
                    cover_fx: id,
                    cover_shape,
                    ring,
                    ..Default::default()
                };
                cover(&mut b, &s, time, (255, 177, 70), 1., 8, 8, 44);
                assert_eq!(b.px[30 * 60 + 30], 0);
                b.px
            };
            assert_ne!(draw(1, false, 0.43), draw(2, false, 0.43), "shape {}", id);
            assert_eq!(
                draw(1, false, 0.43),
                draw(1, true, 0.43),
                "ring must preserve the path"
            );
            assert_ne!(draw(1, false, 0.43), draw(1, false, 1.3), "motion {}", id);
        }
    }
    #[test]
    fn square_orbit_tracks_edges_and_rounds_the_corner() {
        let p = |a| square_orbit(a, 20., 3.);
        assert!((p(0.).0 - 20.).abs() < 0.01 && p(0.).1.abs() < 0.01);
        let (x, y) = p(TAU / 8.);
        assert!(x > 19. && y > 19.);
        assert!((p(TAU / 4.).1 - 20.).abs() < 0.01);
    }
    #[test]
    fn background_disappears_smoothly_at_all_edges() {
        let base = 0xff19314b;
        for style in 5..=10 {
            let mut b = Buf::new(340, 48, base);
            let settings = Settings {
                ambient: style,
                bg_brightness: 3,
                bg_density: 3,
                bg_size: 3,
                ..Default::default()
            };
            for i in 0..15 {
                background(
                    &mut b,
                    &settings,
                    i as f32 * 0.17,
                    (255, 210, 120),
                    false,
                    1.,
                );
            }
            assert!(b.px.iter().any(|&p| p != base));
            assert!(b
                .px
                .chunks_exact(340)
                .all(|row| row[0] == base && row[339] == base));
            assert!(b.px[..340]
                .iter()
                .chain(&b.px[340 * 47..])
                .all(|&p| p == base));
            assert!(
                edge(&b, 338, 24, 1.) < edge(&b, 333, 24, 1.)
                    && edge(&b, 333, 24, 1.) < edge(&b, 317, 24, 1.)
            );
        }
    }

    #[test]
    fn snow_is_white_even_with_a_coloured_palette() {
        let mut b = Buf::new(420, 48, 0);
        background(
            &mut b,
            &Settings {
                ambient: 8,
                bg_color: 3,
                ..Default::default()
            },
            0.23,
            (200, 40, 40),
            false,
            1.,
        );
        assert!(b.px.iter().any(|&p| p != 0));
        assert!(b
            .px
            .iter()
            .all(|&p| p & 255 == (p >> 8) & 255 && p & 255 == (p >> 16) & 255));
    }
    #[test]
    fn backgrounds_move_and_keep_valid_alpha() {
        for &(style, _) in &crate::effects::AMBIENT[1..] {
            let render = |t| {
                let mut b = Buf::new(220, 48, 0);
                background(
                    &mut b,
                    &Settings {
                        ambient: style,
                        ..Settings::default()
                    },
                    t,
                    (0, 220, 170),
                    false,
                    1.,
                );
                b.px
            };
            let pixels = render(1.0);
            assert_ne!(pixels, render(1.45));
            assert!(pixels.iter().all(|&p| [0, 8, 16]
                .iter()
                .all(|&shift| ((p >> shift) & 255) <= p >> 24)));
        }
    }
}
