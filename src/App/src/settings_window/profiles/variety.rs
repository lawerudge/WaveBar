//! Curated built-ins use only the ordinary, versioned appearance fields.
//! IDs never depend on dropdown order, translations, or the user's saved slots.
use super::{Settings, ONE_WORD_DARK, FIELDS};

const MINIMAL:usize=ONE_WORD_DARK+1;
const KARAOKE:usize=ONE_WORD_DARK+2;
const ATMOSPHERE:usize=ONE_WORD_DARK+3;
pub(super) const ROWS:&[(usize,&str)]=&[
    (MINIMAL,"Минимализм"), (KARAOKE,"Караоке"), (ATMOSPHERE,"Атмосфера"),
];
pub(super) fn contains(slot:usize)->bool { ROWS.iter().any(|&(id,_)|id==slot) }

// Approved V4 appearance snapshots in FIELDS order, excluding Font and Size.
// No names, device identifiers or other personal settings are part of the built-ins.
const MINIMAL_STYLE:[i32;42]=[
    2,0,0,0,0,0,2,2,0,0,1511967,3547214,0,1,2,2,1,1,0,0,1,0,0,0,2,
    0,1,0,0,1,1,16777215,0,0,16774126,16750194,4,0,0,0,16777215,1,
];
const KARAOKE_STYLE:[i32;42]=[
    2,0,1,0,2,3,2,2,2,0,1511967,3547214,0,1,2,2,1,1,0,0,1,3,2,0,2,
    0,1,0,0,1,1,16777215,0,0,13358561,6220500,4,0,0,0,16777215,1,
];
pub(super) fn settings(slot:usize)->Option<Settings> {
    if !contains(slot){return None}
    if let Some(style)=match slot{MINIMAL=>Some(&MINIMAL_STYLE),KARAOKE=>Some(&KARAOKE_STYLE),_=>None}{
        let mut s=Settings::default();
        for (&field,&value) in FIELDS[2..].iter().zip(style){field.write(&mut s,&mut false,value)?;}
        return Some(s)
    }
    // Plain text is the common base: no hidden glow, seasonal override, or
    // equalizer when switching away from One Word / a personal profile.
    let mut s=Settings{
        show_text:true,text_mode:3,single_word:false,text_glow:false,
        eq:false,cover:false,ring:false,cover_fx:0,ambient:0,holiday:1,
        expression:0,text_weight:0,gradient:false,plate:false,strip_theme:0,
        ..Settings::default()
    };
    for layer in &mut s.fx {layer.effect=0;}
    match slot {
        ATMOSPHERE=>{
            // The low-intensity aurora is behind the glyphs, *not* text glow.
            s.plate=true;s.strip_theme=7;s.gradient=true;
            s.custom_color=0x1A1D30;s.custom_color_end=0x31304A;
            s.cover=true;s.cover_shape=0;s.text_weight=1;
            s.ambient=9;s.bg_color=3;s.bg_speed=0;s.bg_density=0;
            s.bg_size=0;s.bg_brightness=0;
        }
        _=>unreachable!(),
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_window::Field;
    use super::super::{built_in,encode,group_key,local_label,matches_fields,style_fields,CUSTOM,PERSONAL};

    #[test]
    fn new_profiles_are_distinct_protected_and_keep_global_choices(){
        let ids=[0,2,ONE_WORD_DARK,MINIMAL,KARAOKE,ATMOSPHERE];
        let styles=ids.map(|id|style_fields(&encode(&built_in(id))).unwrap());
        for (i,&id) in ids.iter().enumerate(){
            assert_eq!(group_key(id),Some("Встроенный"));
            for other in &styles[..i]{assert_ne!(&styles[i],other);}
        }
        let mut current=Settings{text_font:450002,text_size:9,
            sync_mode:3,queue_mode:2,local_only:true,lyrics_offset:-350,..Settings::default()};
        for &(id,name) in ROWS {
            let style=built_in(id);
            let fields=style_fields(&encode(&style)).unwrap();
            for &(f,v) in &fields {f.write(&mut current,&mut false,v).unwrap();}
            assert!(matches_fields(&current,&fields));
            assert_eq!((current.text_font,current.text_size,current.text_weight),(450002,9,style.text_weight));
            assert_eq!((current.sync_mode,current.queue_mode,current.local_only,current.lyrics_offset),(3,2,true,-350));
            assert!(!current.single_word && !current.text_glow && current.show_text && !current.eq);
            assert!(!crate::loc::local(1,name).is_empty() && crate::loc::local(1,name)!=name);
            assert!(id>super::super::LIMIT+6 && id<PERSONAL-super::super::LOCAL_SLOTS && id!=CUSTOM);
            assert_ne!(local_label(name,1,&std::collections::HashSet::from([name.to_lowercase()])),name);
        }
        let m=built_in(MINIMAL);assert!(!m.plate&&!m.cover&&m.ambient==0&&m.expression==0&&m.text_weight==2);
        let k=built_in(KARAOKE);assert!(k.plate&&k.cover&&k.lyric_style==3&&k.ink_mode==0&&k.expression==2);
        assert_ne!(k.line_rgb,k.word_rgb);
        let a=built_in(ATMOSPHERE);assert!(a.plate&&a.cover&&a.gradient&&a.ambient==9&&a.bg_brightness==0);
    }

    #[test]
    fn approved_snapshots_preserve_all_42_appearance_parameters(){
        for (id,source) in [(MINIMAL,&MINIMAL_STYLE),(KARAOKE,&KARAOKE_STYLE)] {
            let style=built_in(id);
            let actual=style_fields(&encode(&style)).unwrap();
            // The 42 approved visual parameters stay byte-for-byte identical.
            // V5 adds only three defaulted fields to the end of the format.
            assert_eq!(actual.len(),45);
            for (&(f,a),(expected_f,expected)) in actual[..42].iter().zip(FIELDS[2..44].iter().zip(source)){
                assert_eq!((f,a),(*expected_f,*expected));
            }
            assert_eq!(&actual[42..],&[(Field::TextGradient,0),
                (Field::GradientFirst,crate::word_gradient::FIRST_COLOR as i32),
                (Field::GradientLast,crate::word_gradient::LAST_COLOR as i32)]);
        }
    }

    #[test]
    fn synthetic_strip_previews_show_three_different_styles(){
        use crate::{PreviewMoment,SettingsPreview};
        let now=std::time::Instant::now();
        let mut samples=Vec::new();
        for &(id,_) in ROWS {
            let mut s=built_in(id);
            // Equal fixed width and one authored cue, with no live media/lookup.
            s.auto_width=false;s.max_w=400;s.translation.mode=0;
            let f=SettingsPreview::new().render_at(s,6,PreviewMoment::new(now,1.45,None,s.duration));
            assert!(f.px.iter().any(|p|*p>>24>0));
            assert!(samples.iter().all(|other| other!=&f.px));
            // Opt-in QA artifact generation: only a pre-existing, explicitly
            // supplied folder, static filenames, create_new (never overwrite).
            if let Some(dir)=std::env::var_os("WAVEBAR_QA_VARIETY_PREVIEWS"){
                use std::io::Write;
                let file=match id{MINIMAL=>"minimal.ppm",KARAOKE=>"karaoke.ppm",_=>"atmosphere.ppm"};
                let mut out=std::fs::OpenOptions::new().write(true).create_new(true)
                    .open(std::path::Path::new(&dir).join(file)).unwrap();
                write!(out,"P6\n{} {}\n255\n",f.w,f.h).unwrap();
                let mut rgb=Vec::with_capacity(f.px.len()*3);
                let bg=crate::appearance::strip_colors(&Settings{strip_theme:0,..s}).0;
                for p in &f.px {
                    let inv=255-(p>>24);
                    for (shift,base) in [(16,bg.0),(8,bg.1),(0,bg.2)]{
                        rgb.push((((p>>shift)&255)+(base as u32*inv/255)).min(255) as u8);
                    }
                }
                out.write_all(&rgb).unwrap();
            }
            samples.push(f.px);
        }
    }
}
