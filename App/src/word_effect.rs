//! A word accent changes only the glyph mask. Text metrics, the cover and hit targets stay fixed.
use crate::{mix, motion::ease, over, Buf, Rgb, TextCover, TextSeg};

pub const STYLES: &[&str] = &["Лёгкий подъём", "Мягкий пульс", "Свечение", "Караоке", "Только цвет", "Подчёркивание"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    pub left: i32,
    pub right: i32,
}

impl Word {
    pub fn from_glyphs(seg: &TextSeg, ink: &[u32], start: usize, end: usize) -> Option<Self> {
        let wide = &seg.wide;
        if start >= end || end > wide.len() { return None; }
        let blank = |u| char::from_u32(u as u32).is_some_and(char::is_whitespace);
        let mut start = start;
        let mut end = end;
        while start < end && blank(wide[start]) { start += 1; }
        while end > start && blank(wide[end - 1]) { end -= 1; }
        if start == end { return None; }
        let before = wide[..start].iter().rposition(|&u| !blank(u)).map_or(0, |i| i + 1);
        let after = wide[end..].iter().position(|&u| !blank(u)).map_or(wide.len(), |i| end + i);
        let edge = |i: usize| seg.edges[i].clamp(0, seg.w);
        // Glyphs can overhang the advance measured by GDI. Cut in the actual gap
        // between words and then trim the excess whitespace from the mask.
        let lo = if before == 0 { 0 } else if before < start {
            gap(ink, edge(before), edge(start), seg.a.len() as i32 / seg.w)
        } else { edge(start) };
        let hi = if after == wide.len() { seg.w } else if end < after {
            gap(ink, edge(end), edge(after), seg.a.len() as i32 / seg.w)
        } else { edge(end) };
        ink_bounds(ink, lo, hi)
    }

    pub fn contains(self, x: i32) -> bool { x >= self.left && x < self.right }
}

fn gap(ink: &[u32], a: i32, b: i32, height: i32) -> i32 {
    let mid = (a + b) / 2;
    let slack = (height / 12).clamp(1, 5);
    let start = (a.min(b) - slack).max(0);
    let end = (a.max(b) + slack).min(ink.len() as i32);
    (start..end).min_by_key(|&x| (ink[x as usize], x.abs_diff(mid))).unwrap_or(mid)
}

pub fn ink_bounds(ink: &[u32], left: i32, right: i32) -> Option<Word> {
    let range = ink.get(left as usize..right as usize)?;
    let start = range.iter().position(|&column| column != 0)?;
    let end = range.iter().rposition(|&column| column != 0)?;
    Some(Word { left: left + start as i32, right: left + end as i32 + 1 })
}

pub struct Accent {
    pub ink: Rgb,
    pub progress: f32,
    lift: f32,
    zoom: f32,
    power: f32,
    style: u32,
}

pub(super) fn stroke_y(h:i32,style:u32,rise:f32)->i32{
    if style==5 {(h as f32*(0.75-0.085*rise)).round() as i32}
    else {(h as f32*(0.79-0.125*rise)) as i32}
}
impl Accent {
    pub fn new(cue: crate::lyrics::Cue, pos: i64, height: i32, colors: crate::appearance::LyricColors, mode: u32, style: u32, dynamics: f32) -> Self {
        let is_word = cue.word.is_some();
        let start = if is_word { cue.word_start } else { cue.start };
        let end = if is_word { cue.word_end } else { cue.end };
        let elapsed = (pos - start).max(0) as f32;
        let duration = (end.unwrap_or(start + 1800) - start).max(1) as f32;
        let progress = (elapsed / duration).clamp(0.0, 1.0);
        let attack = ease(elapsed / (duration * 0.28).clamp(1.0,76.0));
        let release = ease((duration - elapsed) / (duration * 0.32).min(145.0));
        let amount = [0.0, 0.55, 1.0, 1.40][mode.min(3) as usize];
        let beat = 0.26 * (1.0 - ease(elapsed / 340.0));
        let base = if cue.chorus { 0.32 } else { 0.08 };
        let power = ((base + beat + dynamics.clamp(0.0, 1.0) * 0.95) * amount * attack * release).min(1.25);
        let motion = if is_word { power } else { power * 0.55 };
        Self {
            ink: mix(colors.word, colors.strong, power.min(1.0)), progress, power, style,
            lift: if style == 0 { height as f32 * 0.034 * motion } else { 0.0 },
            zoom: if style == 1 { 1.0 + 0.11 * motion } else { 1.0 },
        }
    }

    // Sample fractional vertical motion, adding a little stroke weight on stronger accents.
    pub fn coverage(&self, mask: &TextCover, word: Word, x: i32, y: i32, offset: f32) -> f32 {
        let center = 0.51 * mask.h as f32;
        let sy = (y as f32 - center) / self.zoom + center + self.lift;
        let row = sy.floor() as i32;
        let sample = |yy: i32| {
            if !(0..mask.h).contains(&yy) { return 0.0; }
            let ink = |xx| if word.contains(xx) { mask.a[(yy * mask.w + xx) as usize] as f32 } else { 0.0 };
            let left = ink(x);
            let right = ink(x+1);
            let a = left + (right-left)*offset;
            let bold = if word.contains(x) { (left.max(right)-a)*0.46*self.power } else { 0.0 };
            a + bold
        };
        let a = sample(row);
        a + (sample(row+1)-a)*(sy - row as f32)
    }

    #[cfg(test)]
    pub fn glow(&self,b:&mut Buf,x0:i32,width:i32,start:f32,end:f32,rise:f32) {
        self.decoration(b,x0,width,start,end,rise,true);
    }
    pub fn decoration(&self,b:&mut Buf,x0:i32,width:i32,start:f32,end:f32,rise:f32,legacy_backdrop:bool) {
        if self.style==4 {return;}
        if self.style==5 {
            let from=start.max(0.).round() as i32;
            let to=end.min(width as f32).round() as i32;
            // The top row itself moves up by 17% in the compositor. Keep
            // the line in the gap above the translated / upcoming row.
            let y=stroke_y(b.h,self.style,rise);
            if to>from {b.fill_rr(x0+from,y,to-from,(b.h/30).max(1),0.,self.ink,182);}
            return;
        }
        let h = b.h as f32;
        // The contour glow replaces this old word-sized backdrop, but keeps
        // an explicitly selected karaoke underline or vertical glyph effect.
        if legacy_backdrop {
        let radius = h * if self.style == 2 { 0.28 } else { 0.16 };
        let mid = h * 0.5 - self.lift;
        let y_scale = 1.0 / (0.39*h);
        let pad = (b.w - x0 - width).min(x0).max(0);
        let left = ((start-radius).floor() as i32).max(-pad);
        let right = ((end+radius).ceil() as i32).min(width+pad);
        for x in left..right {
            let dx = ((start-x as f32).max(x as f32-end).max(0.0) / radius).min(1.0);
            let strength = (1.0 - dx*dx) * if self.style == 2 { 19.0 + 60.0*self.power } else { 10.0 + 28.0*self.power };
            for y in 0..b.h {
                let dy = (y as f32-mid)*y_scale;
                let k = (1.0-dy*dy).max(0.0);
                over(&mut b.px[(y*b.w+x0+x) as usize], self.ink, (strength*k*k) as u32);
            }
        }
        }
        if self.style != 3 { return; }
        let x1 = start.round().max(0.0) as i32;
        let x2 = (start + (end-start)*self.progress).round().min(width as f32) as i32;
        if x2 > x1 {
            let stroke = (h * if self.style == 3 { 0.067 } else { 0.043 }).round().max(1.0) as i32;
            // Only move the 3.6 karaoke stroke. A raised second row needs
            // another 6 px of clearance on a 48 px taskbar.
            let y = stroke_y(b.h,self.style,rise);
            b.fill_rr(x0+x1, y, x2-x1, stroke, stroke as f32/2.0,
                self.ink, if self.style == 3 { 235 } else { (115.0 + self.power*95.0) as u32 });
        }
    }
}

// Sample the incoming row at its own scale, keeping the baseline and left margin
// continuous until the exact lyric timestamp. No timer state survives a seek.
pub(super) fn next_row(b:&mut Buf,mask:&TextCover,x0:i32,dy:f32,scale:f32,col:Rgb,alpha:f32){
    let center=b.h as f32*0.5;
    let width=((mask.w as f32*scale).ceil() as i32).min(b.w-x0);
    for y in 0..b.h {
        let v=(y as f32-center-dy)/scale+center;
        if v<0. || v>=mask.h as f32 {continue;}
        let j=v as i32;
        let f=v.fract();
        for x in 0..width {
            let u=x as f32/scale;
            let i=u as i32;
            if i>=mask.w {continue;}
            let sample=|row:i32|{
                let p=(row*mask.w+i) as usize;
                let a=mask.a[p] as f32;
                let z=if i+1<mask.w {mask.a[p+1] as f32}else{0.};
                a+(z-a)*u.fract()
            };
            let a=sample(j);
            let z=if j+1<mask.h {sample(j+1)}else{0.};
            over(&mut b.px[(y*b.w+x0+x) as usize],col,((a+(z-a)*f)*alpha).round() as u32);
        }
    }
}

#[test]
fn underline_leaves_the_second_row_clear() {
    let effect = Accent {ink:(255,255,255), progress:0.5, lift:0.,zoom:1.,power:1.,style:5};
    for h in [40,48,60,72,96] {
        let mut b=Buf::new(100,h,0);
        effect.glow(&mut b,0,100,10.,85.,1.);
        let y=b.px.iter().rposition(|&px|px!=0).unwrap() as i32/100;
        let bottom=y-(0.17*h as f32).round() as i32;
        assert!(bottom <= (0.53*h as f32).ceil() as i32);
        let mut single=Buf::new(100,h,0);
        effect.glow(&mut single,0,100,10.,85.,0.);
        assert_ne!(single.px[(h*3/4*100+50) as usize],0);
    }
}

#[test]
fn karaoke_keeps_36_stroke_at_every_scale() {
    for h in [40, 48, 60, 72, 96] {
        let effect = Accent { ink:(250,95,172), progress:0.75, lift:0., zoom:1., power:0.7, style:3 };
        for rise in [0., 0.5, 1.] {
            let mut actual = Buf::new(120, h, 0);
            effect.glow(&mut actual, 10, 100, 8., 88., rise);
            // Recreate the 3.6 glow and its advancing stroke pixel for pixel.
            let mut expected = Buf::new(120, h, 0);
            let glow = Accent { style:0, ..effect };
            glow.glow(&mut expected, 10, 100, 8., 88., rise);
            let stroke = (h as f32 * 0.067).round() as i32;
            let y = (h as f32 * (0.79 - 0.125 * rise)) as i32;
            expected.fill_rr(18, y, 60, stroke, stroke as f32 / 2., effect.ink, 235);
            assert!(actual.px == expected.px, "changed stroke at h={h}, rise={rise}");
        }
    }
}
