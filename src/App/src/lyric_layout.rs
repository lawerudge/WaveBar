use super::*;

impl App {
    pub(super) fn strip_font_px(&self) -> i32 {
        let h = self.strip_h as f32;
        let base = (h * 0.30).clamp(self.px(12.) as f32, self.px(20.) as f32);
        let factor = text_fonts::size_factor(self.set.text_size);
        (base * factor).round().max(7.).min(h * if self.subtitle.is_some(){0.40}else{0.48}).max(1.) as i32
    }

    pub(super) fn effective_motion(&self, lyrics: &lyrics::Lyrics, pos: i64) -> u32 {
        if self.set.strict_motion && (self.set.lyric_timing() >= 2 || !lyrics.actual_words(pos)) {
            3
        } else {
            self.set.line_motion
        }
    }
}

// Measure ink rather than the font's em box. Render with extra headroom for
// fonts with unusually large ascenders. Never crop an accent or a descender.
pub(super) fn centered(font: HFONT, text: &str, w: i32, h: i32, flags: DRAW_TEXT_FORMAT, lyrics: bool) -> Vec<u8> {
    let raw = cover(font, text, w, h * 2, flags);
    let stride = w as usize;
    let mut dst = vec![0u8; (w * h) as usize];
    let ink = |row: &[u8]| row.iter().any(|&v| v > 0);
    let Some(top) = raw.chunks_exact(stride).position(ink) else {
        return dst;
    };
    let bottom = raw.chunks_exact(stride).rposition(ink).unwrap() + 1;
    let ink_h = bottom - top;
    let max_h = ((h as f32 * if lyrics { 0.44 } else { 0.70 }).floor() as usize).max(1);
    let rows = ink_h.min(max_h);
    let mut offset = (h as usize - rows) / 2;
    if !lyrics && rows==ink_h {
        // Use the same reference baseline for the two independently weighted
        // segments. Descenders, punctuation and capitalisation no longer move it.
        let reference=cover(font,"Ha",h*3,h*2,DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_NOCLIP);
        let chunks=reference.chunks_exact((h*3) as usize);
        if let (Some(a),Some(b))=(chunks.clone().position(ink),chunks.clone().rposition(ink)){
            let aligned=top as i32+(h-a as i32-b as i32-1).div_euclid(2);
            offset=aligned.clamp(0,h-rows as i32) as usize;
        }
    }
    if rows == ink_h {
        dst[offset * stride..(offset + rows) * stride].copy_from_slice(&raw[top * stride..bottom * stride]);
    } else {
        let ratio = ink_h as f32 / rows as f32;
        for y in 0..rows {
            let lo = y as f32 * ratio;
            let hi = (y + 1) as f32 * ratio;
            for x in 0..stride {
                let mut sum = 0.;
                for j in lo.floor() as usize..(hi.ceil() as usize).min(ink_h) {
                    let weight = hi.min((j + 1) as f32) - lo.max(j as f32);
                    sum += raw[(top + j) * stride + x] as f32 * weight;
                }
                dst[(offset + y) * stride + x] = (sum / ratio).round() as u8;
            }
        }
    }
    dst
}

fn attenuate(pixel: &mut u32, k: f32) {
    let n = (k.clamp(0., 1.) * 256.) as u32;
    let rb = (((*pixel & 0x00ff00ff) * n) >> 8) & 0x00ff00ff;
    let ag = (((*pixel >> 8) & 0x00ff00ff) * n) & 0xff00ff00;
    *pixel = ag | rb;
}

pub(super) fn wipe(rows: &mut Buf, x0: i32, vis: i32, amount: f32) {
    let feather = (rows.h as f32 * 0.5).min(vis as f32).max(1.);
    let edge = x0 as f32 + (vis as f32 + feather) * amount;
    for row in rows.px.chunks_exact_mut(rows.w as usize) {
        for (x, p) in row.iter_mut().enumerate() {
            if *p != 0 {
                attenuate(p, if amount <= 0. { 0. } else { (edge - x as f32) / feather });
            }
        }
    }
}

pub(super) fn composite(b: &mut Buf, src: &Buf, dy: f32, alpha: f32) {
    if dy >= -0.21 * b.h as f32 {
        motion::layer(b, src, 0., dy, alpha);
        return;
    }
    // Fade only the departing glyphs, before they can touch the taskbar edge.
    let mut faded = src.clone();
    for (y, row) in faded.px.chunks_exact_mut(src.w as usize).enumerate() {
        let k = ((y as f32 + dy - 1.) / (b.h as f32 * 0.16)).clamp(0., 1.);
        if k < 1. {
            for p in row {
                attenuate(p, k);
            }
        }
    }
    motion::layer(b, &faded, 0., dy, alpha);
}

fn travel(pos: i64, start: i64, end: i64) -> f32 {
    let span = ((end - start) as f32 * 0.38).clamp(1., 185.);
    let k = (1. - (end - pos) as f32 / span).clamp(0., 1.);
    k * k * (3. - 2. * k)
}

// A single virtual line runs under the cover edge. Its position depends on
// word onsets, never the number of frames drawn. A sustained word stays put.
pub(super) fn flow_row(
    b: &mut Buf,
    tc: &TextCover,
    hint: Option<&TextCover>,
    seg: &TextSeg,
    x0: i32,
    vis: i32,
    gap: i32,
    color: Rgb,
    accent: Rgb,
    word: Option<word_effect::Word>,
    from: usize,
    to: usize,
    cue: lyrics::Cue,
    pos: i64,
    next_at: i64,
    glow: Option<crate::glyph_glow::Style>,
    gradient: Option<crate::word_gradient::Context<'_>>,
) {
    let edge = |i: usize| if i >= seg.wide.len() { tc.w + gap } else { seg.edges.get(i).copied().unwrap_or(0) };
    let start = edge(from);
    let end = edge(to);
    let progress = if cue.word.is_some() {
        travel(pos, cue.word_start, cue.word_end.unwrap_or(next_at).max(cue.word_start + 1))
    } else if !cue.timed_words && next_at > pos {
        travel(pos, cue.start, next_at)
    } else {
        0.
    };
    let off = start as f32 + (end - start) as f32 * progress;
    let gradient=gradient.zip(word).and_then(|(context,m)|context.ramp(m,tc.ink_y,x0,vis,off));
    let arrival = if next_at > pos { travel(pos, cue.start, next_at) } else { 0. };
    let origin = tc.w + gap;
    let fade = (gap as f32 * 1.25).max(1.);
    let exit_alpha=|x:i32| if progress>0. {
        (x as f32/fade).min(1.).max(1.-(progress*std::f32::consts::PI).sin())
    }else{1.};
    if let (Some(word),Some(style))=(word,glow) {
        crate::glyph_glow::paint(b,tc,word,x0,vis,off,0,None,style,|x|exit_alpha(x)*((vis-x) as f32/fade).min(1.));
    }
    let frac = off.fract();
    let left = off.floor() as i32;
    for x in 0..vis.min(b.w - x0) {
        let sx = left + x;
        let next = sx >= origin;
        let (mask, col, src, alpha) = if next {
            let Some(hint) = hint else {
                break;
            };
            (hint, color, sx - origin, 0.68 + arrival * 0.32)
        } else {
            (tc, if word.is_some_and(|w| w.contains(sx)) { accent } else { color }, sx, 1.)
        };
        if src < 0 || src >= mask.w {
            continue;
        }
        let exit = if next {1.} else {exit_alpha(x)};
        let alpha = alpha * exit * ((vis - x) as f32 / fade).min(1.);
        for y in 0..b.h {
            let at = (y * mask.w + src) as usize;
            let a = mask.a[at] as f32;
            let z = if src + 1 < mask.w { mask.a[at + 1] as f32 } else { 0. };
            let opacity=((a + (z-a)*frac)*alpha).round() as u32;
            let col=if opacity>0 && !next && word.is_some_and(|w|w.contains(sx)) {gradient.as_ref().map_or(col,|r|r.sample(sx as f32+frac,y,x0+x))}else{col};
            over(&mut b.px[(y * b.w + x0 + x) as usize], col, opacity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn held_word_moves_only_at_the_end() {
        assert_eq!(travel(4100, 1000, 4500), 0.);
        assert!(travel(4420, 1000, 4500) > 0.5);
        assert_eq!(travel(4500, 1000, 4500), 1.);
    }
    #[test]
    fn text_reveals_from_left() {
        let mut b = Buf::new(240, 48, 0xffffffff);
        wipe(&mut b, 30, 200, 0.5);
        assert_eq!(b.px[68], 0xffffffff);
        assert_eq!(b.px[166], 0);
    }
    #[test]
    fn track_baseline_is_independent_of_lowercase_descenders(){
        for id in [0,22,24] {
            let font=make_font(22,500,text_fonts::face(id).as_ref());
            let ink=|s|centered(font,s,350,48,DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_NOCLIP,false);
            let one=ink("HAT");
            let two=ink("HAT gyp");
            del_font(font);
            for (a,b) in one.chunks_exact(350).zip(two.chunks_exact(350)){
                assert_eq!(&a[..24],&b[..24],"font {id}");
            }
        }
    }
    #[test]
    fn all_fonts_are_centered_and_fit_both_rows() {
        for (id, label) in text_fonts::catalog().iter() {
            let id=*id;
            let font = make_font(23, 600, text_fonts::face(id).as_ref());
            let ink = centered(font, "Ёжик · Night рыба", 400, 48, DT_LEFT | DT_VCENTER | DT_SINGLELINE, true);
            del_font(font);
            let visible = |r: &[u8]| r.iter().any(|a| *a > 0);
            let a = ink.chunks_exact(400).position(visible).unwrap();
            let b = ink.chunks_exact(400).rposition(visible).unwrap();
            assert!((a + b).abs_diff(47) <= 1 && b - a < 22, "{label}: {a} {b}");
        }
    }
}
