//! Stable font identifiers and process-private, embedded fonts.
use std::sync::{Arc,OnceLock};
use windows::Win32::Graphics::Gdi::AddFontMemResourceEx;
pub(crate) mod mixed;

struct BundledFont {
    id: u32,
    label: &'static str,
    face: &'static str,
    files: &'static [&'static [u8]],
    license: &'static str,
    source: &'static str,
}

const BUNDLED: &[BundledFont] = &[
    BundledFont { id:21,label:"Montserrat · встроенный",face:"Montserrat",files:&[include_bytes!("../res/fonts/montserrat/Montserrat[wght].ttf")],license:include_str!("../res/fonts/montserrat/OFL.txt"),source:"https://github.com/google/fonts/tree/main/ofl/montserrat" },
    BundledFont { id:22,label:"Rubik · встроенный",face:"Rubik",files:&[include_bytes!("../res/fonts/rubik/Rubik[wght].ttf")],license:include_str!("../res/fonts/rubik/OFL.txt"),source:"https://github.com/google/fonts/tree/main/ofl/rubik" },
    BundledFont { id:23,label:"Comfortaa · встроенный",face:"Comfortaa",files:&[include_bytes!("../res/fonts/comfortaa/Comfortaa[wght].ttf")],license:include_str!("../res/fonts/comfortaa/OFL.txt"),source:"https://github.com/google/fonts/tree/main/ofl/comfortaa" },
    BundledFont { id:24,label:"Unbounded · встроенный",face:"Unbounded",files:&[include_bytes!("../res/fonts/unbounded/Unbounded[wght].ttf")],license:include_str!("../res/fonts/unbounded/OFL.txt"),source:"https://github.com/google/fonts/tree/main/ofl/unbounded" },
    BundledFont { id:25,label:"Exo 2 · встроенный",face:"Exo 2",files:&[include_bytes!("../res/fonts/exo2/Exo2[wght].ttf")],license:include_str!("../res/fonts/exo2/OFL.txt"),source:"https://github.com/google/fonts/tree/main/ofl/exo2" },
    BundledFont { id:26,label:"Nunito · встроенный",face:"Nunito",files:&[include_bytes!("../res/fonts/nunito/Nunito[wght].ttf")],license:include_str!("../res/fonts/nunito/OFL.txt"),source:"https://github.com/google/fonts/tree/main/ofl/nunito" },
    BundledFont { id:28,label:"Monocraft · стиль Minecraft",face:"Monocraft",files:&[include_bytes!("../res/fonts/monocraft/Monocraft.ttf")],license:include_str!("../res/fonts/monocraft/OFL.txt"),source:"https://github.com/IdreesInc/Monocraft" },
    BundledFont { id:29,label:"Pixelify Sans · пиксельный",face:"Pixelify Sans",files:&[include_bytes!("../res/fonts/pixelifysans/PixelifySans.ttf")],license:include_str!("../res/fonts/pixelifysans/OFL.txt"),source:"https://github.com/google/fonts/tree/main/ofl/pixelifysans" },
    BundledFont {
        id: 30, label: "Geologica · встроенный", face: "Geologica",
        files: &[
            include_bytes!("../res/fonts/geologica/Geologica-Regular.ttf"),
            include_bytes!("../res/fonts/geologica/Geologica-Bold.ttf"),
        ],
        license: include_str!("../res/fonts/geologica/OFL.txt"),
        source: "https://github.com/google/fonts/tree/main/ofl/geologica",
    },
    BundledFont {
        id: 31, label: "Russo One · встроенный", face: "Russo One",
        files: &[include_bytes!("../res/fonts/russoone/RussoOne-Regular.ttf")],
        license: include_str!("../res/fonts/russoone/OFL.txt"),
        source: "https://github.com/google/fonts/tree/main/ofl/russoone",
    },
    // Append new stable IDs; never reuse gaps left by retired families.
    BundledFont {
        id: 32, label: "Lora · с засечками", face: "Lora",
        files: &[include_bytes!("../res/fonts/lora/Lora[wght].ttf")],
        license: include_str!("../res/fonts/lora/OFL.txt"),
        source: "https://github.com/google/fonts/tree/5026800714d07231937d92eb4cceabf06e05d74e/ofl/lora",
    },
    BundledFont {
        id: 33, label: "Cuprum · узкий", face: "Cuprum",
        files: &[include_bytes!("../res/fonts/cuprum/Cuprum[wght].ttf")],
        license: include_str!("../res/fonts/cuprum/OFL.txt"),
        source: "https://github.com/google/fonts/tree/5026800714d07231937d92eb4cceabf06e05d74e/ofl/cuprum",
    },
    BundledFont {
        id: 34, label: "IBM Plex Mono · моноширинный", face: "IBM Plex Mono",
        files: &[
            include_bytes!("../res/fonts/ibmplexmono/IBMPlexMono-Regular.ttf"),
            include_bytes!("../res/fonts/ibmplexmono/IBMPlexMono-Bold.ttf"),
        ],
        license: include_str!("../res/fonts/ibmplexmono/OFL.txt"),
        source: "https://github.com/google/fonts/tree/5026800714d07231937d92eb4cceabf06e05d74e/ofl/ibmplexmono",
    },
];

/// AddFontMemResourceEx keeps these fonts private to this process. Windows unloads
/// them at process exit. Register once and retain the original embedded font bytes.
pub fn initialize() -> &'static [u32] {
    static LOADED: OnceLock<Vec<u32>> = OnceLock::new();
    LOADED.get_or_init(|| BUNDLED.iter().filter_map(|font| {
        // Register every weight under one family and keep one entry in the picker.
        font.files.iter().all(|data| {
            let mut count = 0u32;
            let handle = unsafe {
                AddFontMemResourceEx(data.as_ptr().cast(), data.len() as u32, None, &raw mut count)
            };
            !handle.0.is_null() && count > 0
        }).then_some(font.id)
    }).collect())
}

const FONTS: &[(u32, &str)] = &[
    (0, "Автоматически · Segoe UI"),
    (1, "Segoe UI"),
    (2, "Arial"),
    (3, "Calibri"),
    (4, "Verdana"),
    (5, "Tahoma"),
    (6, "Trebuchet MS"),
    (8, "Consolas"),
    (9, "Aptos"),
];

fn standard() -> &'static [(u32, &'static str)] {
    static AVAILABLE: OnceLock<Vec<(u32, &'static str)>> = OnceLock::new();
    AVAILABLE.get_or_init(|| {
        let loaded=initialize();
        let mut fonts=vec![FONTS[0]];
        fonts.extend(BUNDLED.iter().filter(|font|loaded.contains(&font.id)&&crate::face_exists(font.face))
            .map(|font|(font.id,font.label)));
        fonts.extend(FONTS.iter().copied().skip(1).filter(|(_,face)|crate::face_exists(face)));
        fonts
    })
}

/// Lifetime-safe, immutable display name or font face. Embedded/system names
/// remain allocation-free. Private imports are owned only by current consumers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontName {
    Static(&'static str),
    Imported(Arc<str>),
}
impl AsRef<str> for FontName {
    fn as_ref(&self)->&str {
        match self {Self::Static(s)=>s,Self::Imported(s)=>s.as_ref()}
    }
}
impl std::fmt::Display for FontName {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {
        f.write_str(self.as_ref())
    }
}
pub type Catalog = Arc<[(u32,FontName)]>;

mod private;
pub use private::{catalog,import,remove,removal_names};

pub fn sanitize(id: u32) -> u32 {
    if catalog().iter().any(|entry| entry.0 == id) { id } else { 0 }
}

pub fn index(id: u32) -> usize {
    catalog().iter().position(|entry| entry.0 == id).unwrap_or(0)
}

/// Keep the retired slots empty and make normal text substantial at the middle
/// of the size slider. The maximum stays compatible with existing layouts.
pub fn size_factor(size: u32) -> f32 {
    [0.85, 0.94, 1.04, 1.14, 1.24, 1.28, 1.32, 1.35, 1.38, 1.40][size.clamp(1, 10) as usize - 1]
}

pub fn weight(style: u32, title: bool) -> i32 {
    if style == 2 || (style == 1 && title) { 700 } else { 500 }
}

/// A face in the built-in catalog. Only fixed program/UI names use this
/// static-only path; private family names must be held by FontName.
pub fn fixed_face(id:u32)->&'static str {
    if let Some(font)=BUNDLED.iter().find(|font|font.id==id) {
        return if standard().iter().any(|entry|entry.0==id) {font.face} else {crate::text_face()};
    }
    standard().iter().find(|entry|entry.0==id && id!=0)
        .map_or_else(crate::text_face,|entry|entry.1)
}

pub fn face(id: u32) -> FontName {
    if id<0x40000000 {return FontName::Static(fixed_face(id));}
    catalog().iter().find(|entry|entry.0==id).map(|entry|entry.1.clone())
        .unwrap_or_else(||FontName::Static(crate::text_face()))
}

/// Copyright and full license texts are embedded in the EXE as well as the source archive.
pub fn license_text() -> String {
    let mut text=format!("{} — Bundled fonts\r\n\r\nFont files are included unchanged.\r\nEach font retains its original SIL Open Font License 1.1.\r\n\r\n",crate::RELEASE_NAME);
    for font in BUNDLED {
        text.push_str(&format!("=== {} ===\r\n{}\r\n\r\n{}\r\n\r\n",font.face,font.source,font.license.replace("\r\n","\n").replace('\n',"\r\n")));
    }
    text
}

pub fn write_licenses() -> std::io::Result<std::path::PathBuf> {
    let directory=crate::storage::root();std::fs::create_dir_all(&directory)?;
    let path=directory.join(format!("{}-Font-Licenses.txt",crate::RELEASE_NAME.replace(' ',"-")));
    std::fs::write(&path,format!("\u{feff}{}",license_text()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unavailable_fonts_fall_back_and_available_identifiers_are_stable() {
        assert_eq!(catalog()[0].0, 0);
        assert_eq!(sanitize(u32::MAX), 0);
        assert_eq!(face(u32::MAX).as_ref(), crate::text_face());
        for (position, (id, name)) in catalog().iter().enumerate() {
            let id=*id;
            assert_eq!(sanitize(id), id);
            assert_eq!(index(id), position);
            if id != 0 { assert!(crate::face_exists(face(id).as_ref())); }
            if id>0&&id<20 { assert_eq!(face(id).as_ref(),name.as_ref()); }
        }
    }

    #[test]
    fn all_embedded_faces_load_and_have_real_russian_glyphs_at_normal_and_bold_weights() {
        use windows::Win32::Graphics::Gdi::*;
        let loaded=initialize();assert_eq!(loaded.len(),BUNDLED.len());
        let text:Vec<u16>="Съешь ещё этих мягких французских булок, да выпей чаю. Ёжик — Midnight City".encode_utf16().collect();
        for font in BUNDLED {
            assert!(catalog().iter().any(|entry|entry.0==font.id),"{} did not resolve",font.face);
            assert_eq!(face(font.id).as_ref(),font.face);
            let mut masks=Vec::new();
            for weight in [500,700] { unsafe {
                let f=crate::make_font(18,weight,font.face);let dc=CreateCompatibleDC(None);
                let old=SelectObject(dc,HGDIOBJ(f.0));let mut glyphs=vec![0u16;text.len()];
                let result=GetGlyphIndicesW(dc,windows::core::PCWSTR(text.as_ptr()),text.len() as i32,glyphs.as_mut_ptr(),1);
                let mut metric=TEXTMETRICW::default();let _=GetTextMetricsW(dc,&mut metric);
                SelectObject(dc,old);let _=DeleteDC(dc);
                assert_ne!(result,u32::MAX,"{}",font.face);
                assert!(!glyphs.contains(&u16::MAX),"{} lacks a Russian glyph",font.face);
                let mask=crate::cover(f,"Ночной город · Midnight City",600,32,DT_LEFT|DT_VCENTER|DT_SINGLELINE);
                crate::del_font(f);assert!(mask.iter().any(|&pixel|pixel>180),"{} is empty",font.face);
                println!("{} requested weight {}, native weight {}",font.face,weight,metric.tmWeight);
                masks.push(mask);
            }}
            assert_ne!(masks[0],masks[1],"{} has no visible weight change",font.face);
        }
    }

    #[test]
    fn embedded_fonts_keep_stable_ids_and_their_original_license_notices() {
        let notices=license_text();
        assert_eq!(BUNDLED.iter().map(|font| font.id).collect::<Vec<_>>(), [21, 22, 23, 24, 25, 26, 28, 29, 30, 31, 32, 33, 34]);
        for font in BUNDLED {
            assert!(font.license.contains("Copyright"));assert!(font.license.contains("SIL OPEN FONT LICENSE"));
            assert!(notices.contains(font.license.lines().next().unwrap()));
            assert_eq!(sanitize(font.id),font.id);assert_eq!(catalog()[self::index(font.id)].0,font.id);
        }
        for id in [7, 10, 11, 20, 27] { assert_eq!(sanitize(id), 0); }
    }

    #[test]
    fn added_lyric_fonts_remain_distinct_in_the_picker_and_typeset_real_lyrics() {
        use windows::Win32::Graphics::Gdi::{DT_LEFT, DT_SINGLELINE, DT_VCENTER};
        let entries = catalog();
        let mut widths = Vec::new();
        // Compare rendered glyphs, not just string lengths or font family names.
        // If this installation has CJK fallback for the UI, the added Latin /
        // Cyrillic faces must not turn Japanese or Chinese characters into tofu.
        let asian = |font, a: &str, b: &str| {
            let draw = |text| crate::cover(font,text,48,40,DT_LEFT|DT_VCENTER|DT_SINGLELINE);
            draw(a) != draw(b)
        };
        let default = crate::make_font(18,500,crate::text_face());
        let pairs = [("日","月"), ("カ","ナ"), ("漢","曲")];
        let system_fallback = pairs.map(|(a,b)| asian(default,a,b));
        crate::del_font(default);
        for (id, name, ru, en) in [
            (32,"Lora","Lora · с засечками","Lora · serif"),
            (33,"Cuprum","Cuprum · узкий","Cuprum · narrow"),
            (34,"IBM Plex Mono","IBM Plex Mono · моноширинный","IBM Plex Mono · monospace"),
        ] {
            let (persisted,label) = &entries[index(id)];
            assert_eq!(*persisted,id);
            assert_eq!(face(*persisted).as_ref(),name);
            assert_eq!(crate::loc::local(2,label.as_ref()),ru);
            assert_eq!(crate::loc::local(1,label.as_ref()),en);
            for weight in [500,700] {
                let font = crate::make_font(18,weight,name);
                if weight == 500 { widths.push(crate::text_width(font,"Вечером над рекой загораются огни")); }
                if id == 34 { assert_eq!(crate::text_width(font,"iiii"),crate::text_width(font,"WWWW")); }
                for ((a,b),available) in pairs.into_iter().zip(system_fallback) {
                    if available { assert!(asian(font,a,b),"{name} {weight}: fallback for {a} and {b}"); }
                }
                crate::del_font(font);
            }
        }
        assert!(widths[1] < widths[0] && widths[1] < widths[2], "narrow family lost its fit: {widths:?}");
    }

    #[test]
    fn small_font_masks_have_smooth_gray_edges() {
        use windows::Win32::Graphics::Gdi::*;
        for (id, name) in catalog().iter() {
            let id=*id;
            let font = crate::make_font(12, weight(2, true), face(id).as_ref());
            let mask = crate::cover(font, "Эти буквы · Curves 123", 320, 24,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            crate::del_font(font);
            assert!(mask.iter().any(|&a| a > 180), "{name}: empty mask");
            let gray = mask.iter().filter(|&&a| a > 0 && a < 255).count();
            assert!(gray > 15, "{name}: only {gray} fractional edge pixels");
            println!("{name}: {gray} fractional edge pixels");
        }
    }

    #[test]
    fn the_middle_of_the_size_slider_uses_the_previous_large_size() {
        assert_eq!(size_factor(5), 1.24);
        assert_eq!(size_factor(10), 1.40);
        assert!(size_factor(1) > 0.68);
        assert_eq!(weight(2, false), 700);
    }
}

#[cfg(test)]
mod mixed_script_regressions {
    use super::*;
    use windows::Win32::Graphics::Gdi::*;
    #[test]
    #[ignore="explicit native mask proof; WAVEBAR_MIXED_FONT_EXPORT_DIR must name an existing private QA directory"]
    fn export_mixed_font_reference_masks() {
        let path=std::env::var_os("WAVEBAR_MIXED_FONT_EXPORT_DIR").expect("isolated QA directory");
        let path=std::path::PathBuf::from(path);
        assert!(path.is_dir());
        let flags=DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_NOCLIP;
        let h=48;
        let w=500;
        for id in [0,22,32,33,34] {
            let f=crate::make_font(22,500,face(id).as_ref());
            for (index,line) in ["HELLO", "HELLO 日本語", "HELLO 日本語 Привет", "HELLO 日本語 中文 한국어", "HELLO 日本語 中文 한국어 😀"].into_iter().enumerate() {
                let pixels=crate::lyric_layout::centered(f,line,w,h,flags,true);
                let mut out=format!("P6\n{w} {h}\n255\n").into_bytes();
                for a in pixels {
                    let mix=|b:u32,c:u32|((b*(255-u32::from(a))+c*u32::from(a)+127)/255) as u8;
                    out.extend([mix(19,235),mix(24,240),mix(30,242)]);
                }
                std::fs::write(path.join(format!("{id}-{index}.ppm")),out).unwrap();
            }
            crate::del_font(f);
        }
    }
    #[test]
    fn mixed_fallback_preserves_real_glyph_distinctions() {
        let flags=DT_LEFT|DT_VCENTER|DT_SINGLELINE;
        let pairs=[("HELLO 日本語 日","HELLO 日本語 月"),("HELLO 日本語 カ","HELLO 日本語 ナ"),
            ("HELLO 日本語 汉","HELLO 日本語 字"),("HELLO 日本語 한","HELLO 日本語 국"),
            ("HELLO 日本語 😀","HELLO 日本語 😂"),("HELLO 日本語 e\u{301}","HELLO 日本語 e"),
            ("HELLO 日本語 は\u{3099}","HELLO 日本語 は")];
        let system=crate::make_font(22,500,crate::text_face());
        let supported=pairs.map(|(a,b)|crate::cover(system,a,500,60,flags)!=crate::cover(system,b,500,60,flags));
        crate::del_font(system);
        for id in [0,22,32,33,34]{
            let f=crate::make_font(22,500,face(id).as_ref());
            for ((a,b),available) in pairs.into_iter().zip(supported){
                if available {
                    let one=crate::cover(f,a,500,60,flags);
                    let two=crate::cover(f,b,500,60,flags);
                    assert_ne!(one,two,"{} must not replace real mixed glyphs with the same missing glyph: {a} / {b}",face(id));
                }
            }
            crate::del_font(f);
        }
    }
    #[test]
    fn mixed_narrow_ellipsis_uses_the_same_shaped_prefix() {
        let f=crate::make_font(22,500,face(22).as_ref());
        let flags=DT_LEFT|DT_VCENTER|DT_SINGLELINE;
        let full="HELLO 日本語 中文 한국어";
        let expected="HELLO 日本語…";
        let w=crate::mask_text_width(f,expected)+2;
        let got=crate::cover(f,full,w,56,flags|DT_END_ELLIPSIS);
        let target=crate::cover(f,expected,w,56,flags);
        crate::del_font(f);
        assert!(target.iter().any(|&a|a>0));
        assert_eq!(got,target,"narrow mixed hint must preserve its shaped prefix and ellipsis");
    }
    #[test]
    fn mixed_script_keeps_latin_ink_and_word_edges() {
        let flags=DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_NOCLIP;
        let mut failures=Vec::new();
        for id in [0,22,32,33,34] {
            for factor in [1,2] {
                let font=crate::make_font(22*factor,500,face(id).as_ref());
                let h=48*factor;
                let prefix="HELLO";
                let plain_w=crate::mask_text_width(font,prefix)+1;
                let ink_h=|mask:&[u8],w:i32,lo:i32,hi:i32|->usize {
                    let mut visible=mask.chunks_exact(w as usize).enumerate().filter(|(_,r)|
                        r[lo.max(0) as usize..hi.min(w) as usize].iter().any(|&a|a>16)).map(|(i,_)|i);
                    let Some(top)=visible.next() else {return 0;};
                    visible.last().unwrap_or(top)-top+1
                };
                let plain=crate::lyric_layout::centered(font,prefix,plain_w,h,flags,true);
                let reference=ink_h(&plain,plain_w,0,plain_w);
                for mixed in ["HELLO 日本語", "HELLO 日本語 Привет", "HELLO 日本語 中文 한국어", "HELLO 日本語 中文 한국어 😀", "HELLO e\u{301} は\u{3099} 日本語"] {
                    let wide:Vec<u16>=mixed.encode_utf16().collect();
                    let w=crate::mask_text_width(font,mixed)+1;
                    let a=crate::lyric_layout::centered(font,mixed,w,h,flags,true);
                    let edges=crate::char_edges(font,&wide);
                    let observed=ink_h(&a,w,0,edges[5]);
                    if observed+(factor as usize) < reference || observed>reference+(factor as usize) {
                        failures.push(format!("{} DPI {}: {} -> {} ({mixed})",face(id),100*factor,reference,observed));
                    }
                    assert_eq!(edges.len(),wide.len()+1);
                    assert!(edges.windows(2).all(|p|p[0]<=p[1]),"non-monotone mixed edges: {mixed}");
                    assert!(edges[wide.len()].abs_diff(w)<=2,"measure != run edges: {mixed}");
                    let mut columns=vec![0u32;w as usize];
                    for row in a.chunks_exact(w as usize) {
                        for (count,&alpha) in columns.iter_mut().zip(row) {*count += u32::from(alpha);}
                    }
                    let mut at=0;
                    let mut right=0;
                    for word in mixed.split(' ') {
                        let end=at+word.encode_utf16().count();
                        let seg=crate::TextSeg{line:0,text:mixed.into(),w,a:a.clone(),edges:edges.clone(),wide:wide.clone(),start:std::time::Instant::now()};
                        let b=crate::word_effect::Word::from_glyphs(&seg,&columns,at,end)
                            .unwrap_or_else(||panic!("missing visible word: {} {mixed} {word}",face(id)));
                        assert!(b.left>=right && b.right>b.left,"mixed words overlap: {} {mixed} {word}",face(id));
                        right=b.right; at=end+1;
                    }
                }
                crate::del_font(font);
            }
        }
        assert!(failures.is_empty(),"Latin ink changes with CJK fallback: {}",failures.join("; "));
    }
}