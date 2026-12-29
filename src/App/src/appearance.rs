//! Shared palettes for the settings window and the taskbar widget.
use crate::{Rgb, Settings, lum, mix, taskbar_is_light};

/// Score populated hue ranges separately so complementary colors don't average to grey.
pub fn cover_colors(pixels: &[u32], average: Rgb) -> [Rgb; 2] {
    let mut hues = [[0.0f32; 4]; 12];
    for &pixel in pixels {
        let alpha = (pixel >> 24) as f32 / 255.0;
        if alpha < 0.65 { continue; }
        let [r, g, b] = [16,8,0].map(|shift| ((pixel >> shift) & 255) as f32 / alpha);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let chroma = max - min;
        if chroma < 18.0 || max < 35.0 { continue; }
        let hue = if max == r { (g - b) / chroma }
            else if max == g { 2.0 + (b - r) / chroma }
            else { 4.0 + (r - g) / chroma };
        let bin = (hue.rem_euclid(6.0) * 2.0 + 0.5) as usize % 12;
        let weight = chroma * (0.25 + 0.75 * max / 255.0);
        let row = &mut hues[bin];
        row[0] += weight;
        for (sum, channel) in row[1..].iter_mut().zip([r, g, b]) { *sum += channel * weight; }
    }
    let color_at = |i: usize| {
        let [w, r, g, b] = hues[i];
        ((r / w).round() as u8, (g / w).round() as u8, (b / w).round() as u8)
    };
    let main = (0..12).max_by(|&a, &b| hues[a][0].total_cmp(&hues[b][0])).unwrap();
    if hues[main][0] < pixels.len() as f32 * 0.5 { return [average; 2]; }
    let accent = (0..12).filter(|&i| (2..=10).contains(&main.abs_diff(i)))
        .max_by(|&a, &b| hues[a][0].total_cmp(&hues[b][0]))
        .filter(|&i| hues[i][0] >= hues[main][0] * 0.14).unwrap_or(main);
    [color_at(main), color_at(accent)]
}

pub(crate) fn luminance(rgb: Rgb) -> f32 {
    let linear = |channel: u8| {
        let v = f32::from(channel) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126*linear(rgb.0) + 0.7152*linear(rgb.1) + 0.0722*linear(rgb.2)
}

#[derive(Clone, Copy)]
pub struct LyricColors {
    pub text: Rgb,
    pub word: Rgb,
    pub strong: Rgb,
}

pub fn lyric_colors(art: Option<[Rgb; 2]>, background: Rgb, chorus: bool) -> LyricColors {
    let bg = luminance(background);
    let light = bg > 0.179;
    let neutral = if light { (0,0,0) } else { (255,255,255) };
    let contrast = |color| {
        let fg = luminance(color);
        (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05)
    };
    let adjust = |color, minimum| {
        let target = contrast(neutral).min(minimum);
        if contrast(color) >= target && (luminance(color) > bg) != light { return color; }
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..10 {
            let mid = (low + high) / 2.0;
            let candidate = mix(color, neutral, mid);
            if contrast(candidate) >= target && (luminance(candidate) > bg) != light { high = mid; }
            else { low = mid; }
        }
        mix(color, neutral, high)
    };
    let [base, secondary] = art.unwrap_or([(85,215,189), (247,179,93)]);
    let selected = if chorus { secondary } else { base };
    LyricColors {
        text: adjust(mix(base, neutral, 0.42), 4.6),
        word: adjust(selected, 5.2),
        strong: adjust(mix(selected, neutral, 0.36), 7.0),
    }
}

/// The title colour never substitutes for the album in karaoke.
pub fn karaoke_palette(s: &Settings, cover: Option<[Rgb; 2]>, bg: Rgb) -> LyricColors {
    if s.ink_mode==4 { return LyricColors{text:rgb(s.line_rgb), word:rgb(s.word_rgb), strong:rgb(s.word_rgb)}; }
    color_only(cover, bg, s.ink_mode, s.ink_strength, s.expression)
}

/// Lift muted cover-derived foregrounds without rotating hue or tinting neutral art.
fn cover_foreground((r,g,b): Rgb) -> Rgb {
    let max = f32::from(r.max(g).max(b));
    let min = f32::from(r.min(g).min(b));
    let span = max - min;
    if max >= 209.0 || span <= 15.0 { return (r,g,b); }
    let confidence = ((span - 15.0) / 20.0).min(1.0);
    let room = (209.0 - max) * confidence;
    let peak = max + room;
    let saturation = span / max;
    let saturation = saturation + (1.0 - saturation) * (room / 175.0).min(1.0);
    let low = peak * (1.0 - saturation);
    let channel = |c:u8| (low + (peak - low) * (f32::from(c) - min) / span).round() as u8;
    (channel(r),channel(g),channel(b))
}

/// Keep the current word distinct even on a monochrome cover.
pub fn color_only(art:Option<[Rgb;2]>,background:Rgb,mode:u32,contrast:u32,expression:u32)->LyricColors {
    let light=luminance(background)>0.179;
    let neutral=if light {(0,0,0)}else{(255,255,255)};
    let base=art.map_or((54,180,236),|a|a[0]);
    let corrected = if mode==0 && art.is_some() { cover_foreground(base) } else { base };
    // Preserve the established accent path, including its neutral fallback, unless a muted hue was actually lifted.
    let cover_accent = corrected != base;
    let base = corrected;
    let (r,g,b)=base;
    let min=r.min(g).min(b);
    let span=r.max(g).max(b)-min;
    let vivid=if cover_accent {base}else if span<15 {(55,175,250)}else{
        let sat=|c| (30.+220.*(c-min) as f32/span as f32) as u8;
        (sat(r),sat(g),sat(b))
    };
    let other=(255-vivid.0,255-vivid.1,255-vivid.2);
    let (rest,active)=match mode{
        1=>(mix(base,neutral,0.2),mix(vivid,neutral,0.78)),
        2=>(vivid,other),
        3=>((59,155,255),(255,67,77)),
        _=>(mix(base,neutral,0.80),vivid)
    };
    let adapt=|rgb:Rgb,required:f32|{
        let bg=luminance(background);
        let mut ink=rgb;
        for i in 0..=32{
            ink=mix(rgb,neutral,i as f32/32.);
            let fg=luminance(ink);
            if (fg.max(bg)+0.05)/(fg.min(bg)+0.05)>=required && (fg>bg)!=light {break;}
        }
        ink
    };
    let level=[0.26f32,0.50,0.81,1.][contrast.min(3) as usize];
    let level=(level*[0.0,0.83,1.,1.16][expression.min(3) as usize]).min(1.0_f32);
    let text=adapt(mix(rest,background,0.03+0.31*level),4.6);
    let word=adapt(mix(text,active,0.28+0.72*level),4.8+level*0.8);
    let word=if expression==0 {text}else{word};
    LyricColors{text,word,strong:mix(word,neutral,0.09)}
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Rgb,
    pub surface: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    pub border: Rgb,
    pub light: bool,
}

impl Palette {
    /// Distinguish an editable number from the canvas, without strengthening unrelated control borders.
    pub fn numeric_edit_outline(self, enabled: bool, focused: bool) -> Rgb {
        if !enabled { return self.border; }
        if focused { return self.accent; }
        mix(self.border, self.muted, if self.light { 0.72 } else { 0.53 })
    }
}

// The old white, light and grey settings IDs (4..=6) are retired.
pub const UI_THEMES: &[(u32, &str)] = &[
    (0, "Как в Windows"), (1, "Чёрный"), (2, "Тёмный"), (3, "Тёмно-фиолетовый"),
    (7, "Океан"), (8, "Хвоя"), (9, "Аква"), (10, "Сакура"), (11, "Неон"),
];

pub fn theme_index(id: u32) -> u32 {
    UI_THEMES.iter().position(|&(v, _)| v == id).unwrap_or(0) as u32
}
pub fn theme_id(index: u32) -> u32 {
    UI_THEMES.get(index as usize).map_or(0, |&(v, _)| v)
}

pub fn palette(theme: u32) -> Palette {
    let theme = if theme == 0 { if taskbar_is_light() { 5 } else { 2 } } else { theme };
    match theme {
        7 => Palette { bg:(8,17,32), surface:(16,31,53), text:(237,246,255), muted:(154,181,212), accent:(102,194,255), border:(38,64,92), light:false },
        8 => Palette { bg:(9,22,18), surface:(17,36,29), text:(237,248,238), muted:(158,187,172), accent:(149,231,157), border:(41,70,55), light:false },
        9 => Palette { bg:(4,31,38), surface:(9,51,60), text:(229,255,253), muted:(147,199,202), accent:(56,245,219), border:(28,86,94), light:false },
        10 => Palette { bg:(255,246,249), surface:(255,255,255), text:(54,31,50), muted:(114,81,104), accent:(163,41,98), border:(228,200,215), light:true },
        11 => Palette { bg:(21,12,29), surface:(40,21,48), text:(255,240,253), muted:(204,164,203), accent:(255,104,181), border:(82,43,82), light:false },
        4 | 5 => Palette { bg: if theme == 4 {(255,255,255)} else {(247,248,252)}, surface:(255,255,255), text:(32,35,60), muted:(102,107,131), accent:(96,78,208), border:(220,224,236), light:true },
        6 => Palette { bg:(45,49,54), surface:(58,64,70), text:(240,248,250), muted:(174,193,202), accent:(73,235,203), border:(75,89,96), light:false },
        1 => Palette { bg:(4,7,11), surface:(16,20,28), text:(241,248,250), muted:(149,171,180), accent:(43,239,202), border:(33,47,57), light:false },
        3 => Palette { bg:(19,13,32), surface:(32,22,50), text:(247,241,255), muted:(181,164,207), accent:(90,238,212), border:(63,43,87), light:false },
        _ => Palette { bg:(12,15,24), surface:(22,27,38), text:(239,246,247), muted:(153,171,181), accent:(43,236,201), border:(40,53,63), light:false },
    }
}

pub fn rgb(value: u32) -> Rgb { (((value >> 16) & 255) as u8, ((value >> 8) & 255) as u8, (value & 255) as u8) }

/// Choose a palette once for the title, the lyric line and the word accents.
/// Keep the original shade for manual colors, except for legibility on the panel.
pub fn text_palette(s: &Settings, art: Option<[Rgb; 2]>) -> Option<[Rgb; 2]> {
    match s.text_color {
        2 => Some(art.unwrap_or([(225, 77, 104), (52, 141, 238)]).map(|(r,g,b)| {
            if r.max(g).max(b)-r.min(g).min(b)<15 {return (66, 208, 171);}
            // Rotate the cover hue by 150 degrees: scarlet becomes mint green.
            let (r,g,b)=(r as i32,g as i32,b as i32);
            let sum=r.max(g).max(b)+r.min(g).min(b);
            ((sum-(r+g)/2) as u8,(sum-(g+b)/2) as u8,(sum-(b+r)/2) as u8)
        })),
        3 => Some([rgb(s.text_rgb);2]),
        0 | 1 => art.map(|colors| colors.map(cover_foreground)),
        _ => art,
    }
}

pub fn strip_colors(s: &Settings) -> (Rgb, Rgb, bool) {
    match s.strip_theme {
        0 => {let c=if taskbar_is_light(){(243,243,243)}else{(24,24,24)};(c,c,false)},
        1 => ((0,0,0),(0,0,0),false),
        2 => ((17,18,24),(27,29,39),s.gradient),
        3 => ((17,10,31),(65,30,95),true),
        4 => ((255,255,255),(255,255,255),false),
        5 => ((240,242,248),(222,228,243),s.gradient),
        6 => ((73,77,87),(50,54,64),s.gradient),
        _ => (rgb(s.custom_color),rgb(s.custom_color_end),s.gradient),
    }
}

pub fn strip_light(s: &Settings) -> bool {
    let (a,b,gradient)=strip_colors(s);
    if gradient {(lum(a)+lum(b))*0.5>155.0} else {lum(a)>155.0}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_themes_keep_legacy_ids_and_contrast() {
        let contrast = |a,b| {
            let (x,y) = (luminance(a),luminance(b));
            (x.max(y)+0.05)/(x.min(y)+0.05)
        };
        for (i,&(id,name)) in UI_THEMES.iter().enumerate() {
            assert_eq!(theme_index(id),i as u32);
            assert_eq!(theme_id(i as u32),id);
            if id < 7 {continue}
            let p = palette(id);
            for bg in [p.bg,p.surface] {
                for fg in [p.text,p.muted,p.accent] {
                    assert!(contrast(fg,bg)>=4.5, "{name}");
                }
            }
            for language in [1,3,4,5,6,8,9] {
                assert_ne!(crate::loc::local(language,name),name);
            }
        }
        for old in [4,5,6,99] {assert_eq!(theme_index(old),0);}
    }

    #[test]
    fn editable_numeric_outline_is_legible_on_canvas_and_field_in_every_palette() {
        // Explicit palettes include both outcomes of Windows Auto without depending on the user's theme.
        for id in 1..=11 {
            let p = palette(id);
            let ink = p.numeric_edit_outline(true, false);
            for adjacent in [p.bg, p.surface] {
                let (a,b) = (luminance(ink),luminance(adjacent));
                assert!((a.max(b)+0.05)/(a.min(b)+0.05) >= 3.0, "palette {id}, {ink:?}, {adjacent:?}");
            }
            assert_eq!(p.numeric_edit_outline(true, true), p.accent);
            assert_eq!(p.numeric_edit_outline(false, false), p.border);
            assert_eq!(p.numeric_edit_outline(false, true), p.border);
        }
    }

    #[test]
    fn cover_foreground_lifts_muted_hues_without_tinting_neutrals_or_already_bright_colors() {
        let gold = cover_foreground((0x52,0x44,0x2c));
        assert!(gold.0.abs_diff(0xd1)<=2 && gold.1.abs_diff(0x8d)<=2 && gold.2.abs_diff(0x1f)<=2, "{gold:?}");
        for (r,g,b) in [(82,68,44),(82,44,68),(68,82,44),(44,82,68),(68,44,82),(44,68,82), (110,91,120)] {
            let (x,y,z)=cover_foreground((r,g,b));
            let before=[r,g,b];let after=[x,y,z];
            assert!(x.max(y).max(z)>r.max(g).max(b));
            for i in 0..3 {for j in 0..3 {assert_eq!(before[i].cmp(&before[j]),after[i].cmp(&after[j]));}}
        }
        for c in [(0,0,0),(95,95,95),(255,255,255),(65,70,72),(230,32,63),(106,221,197),(237,226,223)] {
            assert_eq!(cover_foreground(c),c);
        }
    }

    #[test]
    fn cover_foreground_is_selected_only_for_cover_text_and_accent() {
        let raw=(0x52,0x44,0x2c);
        let cover=cover_colors(&[0xff52442c;64],raw);
        assert_eq!(cover,[raw;2],"raw artwork palette must be preserved");
        let boosted=cover_foreground(raw);
        let mut s=Settings::default();
        for mode in [0,1] {
            s.text_color=mode;
            assert_eq!(text_palette(&s,Some(cover)),Some([boosted;2]));
            assert_eq!(text_palette(&s,None),None);
        }
        let active=color_only(Some(cover),(12,15,24),0,3,3);
        assert_eq!(active.word,boosted);
        s.text_color=2;
        assert_eq!(text_palette(&s,Some(cover)),Some([(51,70,63);2]));
        s.text_color=3;s.text_rgb=0xffffff;
        assert_eq!(text_palette(&s,Some(cover)),Some([(255,255,255);2]));
        s.text_rgb=0x52442c;
        assert_eq!(text_palette(&s,Some(cover)),Some([raw;2]));
        s.ink_mode=4;s.line_rgb=0x52442c;s.word_rgb=0xffffff;
        let manual=karaoke_palette(&s,Some(cover),(12,15,24));
        assert_eq!((manual.text,manual.word,manual.strong),(raw,(255,255,255),(255,255,255)));
    }

    #[test]
    fn cover_foreground_preserves_bright_and_neutral_word_accents() {
        let bg=(12,15,24);
        for (raw,expected) in [((0x20,0xdf,0xd7),(0x1e,0xfa,0xf0)),((0xec,0x5d,0xa4),(0xfb,0x3a,0x9a)),((0x80,0x80,0x80),(0x37,0xaf,0xfa)),((0x41,0x46,0x48),(0x37,0xaf,0xfa))] {
            assert_eq!(cover_foreground(raw),raw);
            assert_eq!(color_only(Some([raw;2]),bg,0,3,3).word,expected);
        }
    }

    #[test]
    fn cover_foreground_keeps_real_text_contrast_in_both_backgrounds() {
        let contrast=|a,b| {let (a,b)=(luminance(a),luminance(b));(a.max(b)+0.05)/(a.min(b)+0.05)};
        let s=Settings{text_color:1,..Settings::default()};
        for raw in [(82,68,44),(44,65,112),(46,104,75),(114,68,113),(120,120,120),(236,93,164),(32,223,215)] {
            for bg in [(12,15,24),(230,229,224)] {
                let regular=lyric_colors(text_palette(&s,Some([raw;2])),bg,false);
                let active=color_only(Some([raw;2]),bg,0,3,3);
                for color in [regular.text,regular.word,regular.strong,active.text,active.word] {
                    assert!(contrast(color,bg)>=4.5,"{raw:?} on {bg:?}: {color:?}");
                }
                if raw.0==raw.1 && raw.1==raw.2 {
                    assert_eq!((regular.word.0,regular.word.1),(regular.word.1,regular.word.2));
                }
            }
        }
    }

    #[test]
    fn custom_and_contrasting_palettes_do_not_replace_the_cover() {
        let mut s=Settings::default();
        let art=Some([(240,15,15);2]);
        s.text_color=1;
        assert_eq!(text_palette(&s,art),art);
        s.text_color=2;
        let (r,g,b)=text_palette(&s,art).unwrap()[0];
        assert!(g>r && g>b);
        s.text_color=3;
        s.text_rgb=0x8866ff;
        assert_eq!(text_palette(&s,None),Some([(136,102,255);2]));
    }
    #[test]
    fn karaoke_uses_album_even_with_black_metadata() {
        let mut s = Settings {text_color:3, text_rgb:0, expression:3, ink_strength:3, lyric_style:4, ..Settings::default()};
        let red = cover_colors(&[0xffed182a;64], (237,24,42));
        let bg = (0,0,0);
        s.ink_mode = 0;
        let c = karaoke_palette(&s,Some(red),bg);
        assert!(c.word.0>c.word.2);
        s.ink_mode = 2;
        let c = karaoke_palette(&s,Some(red),bg);
        assert!(c.text.0>c.text.2 && c.word.2>c.word.0);
        s.ink_mode = 3;
        let c = karaoke_palette(&s,Some(red),bg);
        assert!(c.text.2>c.text.0 && c.word.0>c.word.2);
        assert_eq!(text_palette(&s,Some(red)),Some([bg;2]));
    }

    #[test]
    fn color_only_distinguishes_active_word_on_grey_covers(){
        for bg in [(16,17,26),(244,244,244)]{
            let c=color_only(Some([(130,130,130);2]),bg,3,3,3);
            assert!(c.text.2>c.text.0 && c.word.0>c.word.2);
            assert_ne!(c.word,c.text);
        }
    }

    #[test]
    fn artwork_keeps_distinct_colors_and_lyrics_are_legible_in_both_themes() {
        // A red cover with a smaller blue area and neutral border keeps both tones.
        let pixels = [0xffe62026; 64].into_iter().chain([0xff2263d4; 32])
            .chain([0xffeeeeee; 40]).collect::<Vec<_>>();
        let art = cover_colors(&pixels, (120,120,120));
        assert!(art[0].0 > art[0].2 + 50 && art[1].2 > art[1].0 + 50);
        for background in [(12,15,24), (230,229,224)] {
            for chorus in [false,true] {
                let colors = lyric_colors(Some(art), background, chorus);
                for ink in [colors.text, colors.word, colors.strong] {
                    let (bg, fg) = (luminance(background), luminance(ink));
                    assert!((bg.max(fg)+0.05)/(bg.min(fg)+0.05) >= 4.5);
                }
                assert_eq!(colors.word.2 > colors.word.0, chorus);
            }
        }
    }
    #[test]
    fn every_explicit_palette_has_legible_foreground() {
        for theme in 1..7 {let p=palette(theme);assert!((lum(p.text)-lum(p.bg)).abs()>140.0);}
    }
    #[test]
    fn custom_gradient_and_contrast_are_used() {
        let mut s=Settings::default();s.strip_theme=7;s.custom_color=0xffffff;s.custom_color_end=0xf0f0f0;s.gradient=true;
        assert_eq!(strip_colors(&s),((255,255,255),(240,240,240),true));assert!(strip_light(&s));
        s.custom_color=0;s.custom_color_end=0x201030;assert!(!strip_light(&s));
    }
}
