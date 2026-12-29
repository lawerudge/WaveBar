//! A profile changes appearance through the same draft as individual settings.
use super::*;
mod removal;
mod variety;
use windows::Win32::System::Registry::{REG_BINARY, RRF_RT_REG_BINARY};

pub(super) const LABEL:i32=7123;
pub(super) const SELECT: i32 = 7122;
pub(super) const SAVE: i32 = 7124;
pub(super) const MANAGE:i32=7125;
const PATH: &str = r"Software\NowPlayingTaskbar\AppearanceProfiles";
const CUSTOM_START: usize = 3;
const NAMES: &[&str] = &["Стандартный","Тёмный стиль","Одно слово"];
const V2_FIELDS:usize=35;
const V3_FIELDS:usize=40;
const V4_FIELDS:usize=44;
const ONE_WORD_DARK:usize=usize::MAX/4; // independent of all persisted registry slots
const LIMIT:usize=128;
const CUSTOM:usize=usize::MAX/2;
const PERSONAL:usize=CUSTOM-1; // not a registry slot
const SNAPSHOT:&str="WaveBar-My-Style.wbp";
const LOCAL_SLOTS:usize=32;
// Group metadata belongs to the dropdown painting, not to ComboBox strings,
// stable IDs or selection. The final Custom settings row is not a preset.
pub(super) fn group_key(slot:usize)->Option<&'static str>{
    if matches!(slot,0|2|ONE_WORD_DARK) || variety::contains(slot){Some("Встроенный")}
    else if (CUSTOM_START..6+LIMIT).contains(&slot) ||
        PERSONAL.checked_sub(slot).is_some_and(|n|n<=LOCAL_SLOTS){Some("Личный")}
    else{None}
}

#[test]
fn profile_groups_follow_stable_ids_not_names(){
    for slot in [0,2,ONE_WORD_DARK]{assert_eq!(group_key(slot),Some("Встроенный"))}
    assert_eq!(group_key(1),None); // retired ordinary dark style, never reuse its ID
    for slot in [CUSTOM_START,5,6,LIMIT+5,PERSONAL,PERSONAL-1,PERSONAL-LOCAL_SLOTS]{
        assert_eq!(group_key(slot),Some("Личный"))
    }
    for slot in [CUSTOM,6+LIMIT,PERSONAL-LOCAL_SLOTS-1,usize::MAX]{assert_eq!(group_key(slot),None)}
    assert_eq!(loc::local(1,"Встроенный"),"Built-in");
    assert_eq!(loc::local(1,"Личный"),"Personal");
}

const NUMERIC_V3_BYTES:usize=1+4*V3_FIELDS;
const NUMERIC_V4_BYTES:usize=1+4*V4_FIELDS;
const NUMERIC_V5_BYTES:usize=1+4*FIELDS.len();
// The label is an opaque STATIC child window. Keep its *entire* client area
// out of the rounded selector at fractional DPI, not just its visible text.
// All values are logical units scaled by Panel::px. Expand to the left only:
// the save action stays in the same position, including at a fractional DPI.
const SAVE_X:i32=1030;
const SELECT_W:i32=300;
const SELECT_X:i32=SAVE_X-10-SELECT_W;
const LABEL_GAP:i32=8;
const LABEL_W:i32=87;
const LABEL_X:i32=SELECT_X-LABEL_GAP-LABEL_W;
thread_local!{static CHOICE_HINT:std::cell::Cell<Option<usize>>=const{std::cell::Cell::new(None)};}
#[derive(Default)]
struct ProfileView {
    // List index and canonical field values. Legacy presets only compare their stored fields.
    entries:Vec<(usize,Vec<(Field,i32)>)>,
    last:Option<(Settings,usize)>, neutral:usize,
    catalog:removal::Catalog,
}
thread_local!{static VIEW:RefCell<ProfileView>=RefCell::new(ProfileView::default());}
fn matches_fields(s:&Settings,fields:&[(Field,i32)])->bool{
    !fields.is_empty() && fields.iter().all(|&(f,v)|f.value(s,false)==v)
}
// Font family/size are global user preferences. Keep their slots in every
// versioned serialization, but never stage or use them to identify a style.
fn global_type(field:Field)->bool{matches!(field,Field::Font|Field::Size)}
fn style_fields(data:&[u8])->Option<Vec<(Field,i32)>>{
    let mut fields:Vec<_>=decode(data)?.into_iter().filter(|(f,_)|!global_type(*f)).collect();
    if data[0]<4 {
        // Legacy snapshots predate glow. Applying one after One Word must
        // reproduce its old appearance, not inherit the previous style's halo.
        fields.extend([(Field::TextGlow,0),(Field::TextGlowMode,0),
            (Field::TextGlowRgb,0xFFFFFF),(Field::TextGlowIntensity,1)]);
    }
    if data[0]<5 {
        // Pre-gradient profiles retain their original texture and appearance.
        fields.extend([(Field::TextGradient,0),(Field::GradientFirst,crate::word_gradient::FIRST_COLOR as i32),
            (Field::GradientLast,crate::word_gradient::LAST_COLOR as i32)]);
    }
    Some(fields)
}
fn remember_entry(at:usize, data:&[u8]){
    if let Some(fields)=style_fields(data){VIEW.with(|v|{let mut v=v.borrow_mut();v.last=None;v.entries.push((at,fields));});}
}
pub(super) unsafe fn sync(panel:HWND,s:&Settings) {
    let Ok(list)=GetDlgItem(Some(panel),SELECT) else{return};
    if send(list,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0!=0{return}
    let current=send(list,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0 as usize;
    let selected=VIEW.with(|v|{
        let mut v=v.borrow_mut();
        if v.last.as_ref().is_some_and(|(previous,choice)|previous==s&&*choice==current){return current}
        let selected=v.entries.iter().find(|(i,f)|*i==current&&matches_fields(s,f))
            .or_else(||v.entries.iter().find(|(_,f)|matches_fields(s,f))).map_or(v.neutral,|p|p.0);
        v.last=Some((*s,selected));selected
    });
    if current!=selected {send(list,CB_SETCURSEL,WPARAM(selected),LPARAM(0));let _=InvalidateRect(Some(list),None,false);}
    removal::sync_button(panel,list);
}

// The order of these fields is the version 2 format. Font stores the stable ID.
const FIELDS: &[Field] = &[
    Field::Font,
    Field::Size,
    Field::Weight,
    Field::Color,
    Field::Cover,
    Field::Ring,
    Field::Shape,
    Field::CoverFx,
    Field::CoverSpeed,
    Field::Orbits,
    Field::StripTheme,
    Field::Gradient,
    Field::StartColor,
    Field::EndColor,
    Field::Ambient,
    Field::Holiday,
    Field::BgSpeed,
    Field::Density,
    Field::BgSize,
    Field::Brightness,
    Field::BgColor,
    Field::Eq,
    Field::MarqSpeed,
    Field::LyricStyle,
    Field::Expression,
    Field::InkMode,
    Field::InkStrength,
    Field::Fx(0, 0),
    Field::Fx(0, 1),
    Field::Fx(0, 2),
    Field::Fx(1, 0),
    Field::Fx(1, 1),
    Field::Fx(1, 2),
    Field::TextRgb,
    Field::FxLoop,
    Field::SingleWord, Field::LineRgb, Field::WordRgb, Field::Text, Field::Mirror,
    // V4 extends (but never reorders) the original 40 numeric V3 slots.
    Field::TextGlow,Field::TextGlowMode,Field::TextGlowRgb,Field::TextGlowIntensity,
    // V5 appends three settings; no earlier numeric position changes.
    Field::TextGradient,Field::GradientFirst,Field::GradientLast,
];

fn encode(s: &Settings) -> Vec<u8> {
    let mut bytes = vec![5];
    for &field in FIELDS {
        let value = if field == Field::Font {
            s.text_font as i32
        } else {
            field.value(s, false)
        };
        bytes.extend(value.to_le_bytes());
    }
    bytes
}

fn decode(bytes: &[u8]) -> Option<Vec<(Field, i32)>> {
    // Keep old saved profiles readable. Skip retired slots and fold the
    // old background switch into the transparent option.
    if bytes.len()==1+38*4 && bytes[0]==1 {
        let old=bytes[1..].as_chunks::<4>().0;
        let mut v2=vec![2];
        for i in 0..38 {
            match i {
                10 | 34..=36 => continue,
                11 if old[10]==[0;4] => v2.extend([0;4]),
                3 if old[i]==2i32.to_le_bytes() => v2.extend([0;4]),
                37 => {v2.extend(Settings::default().text_rgb.to_le_bytes());v2.extend(old[i]);}
                _ => v2.extend(old[i]),
            }
        }
        return decode(&v2);
    }
    if !matches!(bytes.split_first(),Some((&2,b)) if b.len()==V2_FIELDS*4)
        && !matches!(bytes.split_first(),Some((&3,b)) if b.len()==V3_FIELDS*4)
        && !matches!(bytes.split_first(),Some((&4,b)) if b.len()==V4_FIELDS*4)
        && !matches!(bytes.split_first(),Some((&5,b)) if b.len()==FIELDS.len()*4) {
        return None;
    }
    let parts = bytes[1..].as_chunks::<4>().0;
    let fonts = text_fonts::catalog();
    Some(
        FIELDS
            .iter()
            .zip(parts)
            .filter_map(|(&field, &data)| {
                let value = i32::from_le_bytes(data);
                if field == Field::Font {
                    // A removed custom font should not replace the user's current face.
                    return Some((
                        field,
                        fonts.iter().position(|(id, _)| *id == value as u32)? as i32,
                    ));
                }
                let mut valid = Settings::default();
                field.write(&mut valid, &mut false, value)?;
                (field.value(&valid, false) == value).then_some((field, value))
            })
            .collect(),
    )
}

fn key(slot: usize) -> HSTRING {
    HSTRING::from(format!("Slot{}", slot + 1 - CUSTOM_START))
}

fn read_profile(path: &str, slot: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; 1 + FIELDS.len().max(38) * 4];
    let mut size = bytes.len() as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            &key(slot),
            RRF_RT_REG_BINARY,
            None,
            Some(bytes.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    bytes.truncate(size as usize);
    Some(bytes)
}

#[cfg(test)]
fn save(path: &str, slot: usize, s: &Settings) -> bool {
    let bytes = encode(s);
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            &key(slot),
            REG_BINARY.0,
            Some(bytes.as_ptr().cast()),
            bytes.len() as u32,
        )
        .is_ok()
    }
}

fn built_in(slot: usize) -> Settings {
    if let Some(s)=variety::settings(slot){return s}
    let mut s = Settings::default();
    // The approved replacement for Standard changes only appearance; keep ID 0
    // and leave Settings::default (including first-run behavior) unchanged.
    if slot==0 {
        s.cover_shape=2;
        s.cover_fx=0;
        s.eq=false;
        s.lyric_style=3;
        s.text_glow=true;
        s.text_glow_mode=1;
        s.text_glow_intensity=0;
    }
    if matches!(slot,1|2|ONE_WORD_DARK) {
        s.text_font=22;
        s.text_size=7;
        s.text_weight=2;
        s.eq=false;
        s.cover=true;
        s.cover_shape=0;
        s.cover_fx=5;
        s.ring=true;
        s.text_mode=3;
        s.show_text=true;
        // Dark is a whole-line style. Only the dedicated preset opts in to
        // rendering one timed word; language, timing policy and sources stay put.
        s.single_word=matches!(slot,2|ONE_WORD_DARK);
        s.lyric_style=4;
        s.expression=3;
        s.ink_mode=1;
        s.ink_strength=3;
        s.plate=matches!(slot,1|ONE_WORD_DARK);
        s.strip_theme=if s.plate{1}else{0}; // 1 is solid true black, 0 transparent
        if s.single_word{
            s.text_glow=true;s.text_glow_mode=0;s.text_glow_rgb=0xFFFFFF;s.text_glow_intensity=0;
        }
    }
    s
}

// Optional personal sidecar, kept out of the public distribution. Only the
// fixed-size V3, V4 and V5 numeric appearance formats are accepted, not JSON,
// paths, names of other files, persistence settings or executable content.
fn read_small_local(path:&std::path::Path,min:usize,max:usize)->Option<Vec<u8>>{
    use std::{io::Read,os::windows::fs::{MetadataExt,OpenOptionsExt}};
    let parent=std::fs::symlink_metadata(path.parent()?).ok()?;
    if !parent.is_dir() || parent.file_attributes()&0x400!=0{return None}
    // Do not follow a reparse point even if the entry was replaced before open.
    let f=std::fs::OpenOptions::new().read(true).custom_flags(0x0020_0000).open(path).ok()?;
    let m=f.metadata().ok()?;let len=usize::try_from(m.len()).ok()?;
    if !m.is_file() || m.file_attributes()&0x400!=0 || !(min..=max).contains(&len){return None}
    let mut b=Vec::with_capacity(len);
    f.take((max+1) as u64).read_to_end(&mut b).ok()?;
    (b.len()==len).then_some(b)
}
fn valid_numeric_style(b:&[u8])->bool{
    let n=match (b.first().copied(),b.len()){
        (Some(3),NUMERIC_V3_BYTES)=>V3_FIELDS,
        (Some(4),NUMERIC_V4_BYTES)=>V4_FIELDS,
        (Some(5),NUMERIC_V5_BYTES)=>FIELDS.len(),
        _=>return false,
    };
    let Some(fields)=decode(b)else{return false};
    // A once-installed custom font need not exist on this PC: it is not part
    // of applying or matching a style. Still reject other malformed fields.
    fields.iter().any(|(f,_)|*f==Field::Size)
        && fields.iter().filter(|(f,_)|!global_type(*f)).count()==n-2
}
fn read_personal_file(path:&std::path::Path)->Option<Vec<u8>> {
    let b=read_small_local(path,NUMERIC_V3_BYTES,NUMERIC_V5_BYTES)?;
    valid_numeric_style(&b).then_some(b)
}
fn parse_local_named(data:&[u8])->Option<(&str,&[u8])>{
    let header=data.strip_prefix(b"WBS1")?;
    let (&n,rest)=header.split_first()?;
    let name=std::str::from_utf8(rest.get(..n as usize)?).ok()?;
    if name.is_empty() || name.trim()!=name || name.chars().count()>32 || name=="." || name==".."
        || name.chars().any(|c|c.is_control() || "<>:|?*/\\\"".contains(c)
            || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')){return None}
    let payload=&rest[n as usize..];valid_numeric_style(payload).then_some((name,payload))
}
fn local_styles(root:&std::path::Path)->Vec<(usize,String,Vec<u8>)>{
    let mut out=Vec::new();
    for i in 1..=LOCAL_SLOTS {
        // Only these literal, numbered immediate siblings of the EXE are read.
        // Names inside files are display data; input cannot select a path.
        let path=root.join(format!("WaveBar-Style-{i:02}.wbp"));
        let Some(b)=read_small_local(&path,6+NUMERIC_V3_BYTES,5+128+NUMERIC_V5_BYTES)else{continue};
        if let Some((name,data))=parse_local_named(&b){out.push((i,name.to_owned(),data.to_vec()));}
    }
    out
}
fn local_label(name:&str,slot:usize,used:&std::collections::HashSet<String>)->String{
    if !used.contains(&name.to_lowercase()){return name.to_owned()}
    for n in 1usize.. {
        let alternative=if n==1{format!("{name} · №{slot:02}")}else{format!("{name} · №{slot:02}.{n}")};
        if !used.contains(&alternative.to_lowercase()){return alternative}
    }
    unreachable!()
}
#[cfg(test)]
thread_local!{static TEST_SOURCE:RefCell<Option<(String,std::path::PathBuf)>>=const{RefCell::new(None)};}
fn with_source<T>(f:impl FnOnce(&str,Option<&std::path::Path>)->T)->T{
    #[cfg(test)]
    if let Some((reg,root))=TEST_SOURCE.with(|test|test.borrow().clone()){return f(&reg,Some(&root))}
    let exe=std::env::current_exe().ok();f(PATH,exe.as_deref().and_then(std::path::Path::parent))
}

// A name and profile are one REG_BINARY value. Slots 1–3 stay untouched.
fn named_key(i:usize)->HSTRING{HSTRING::from(format!("NamedProfile{i}"))}
fn named_data(name:&str,settings:&Settings)->Option<Vec<u8>>{
    let name=name.trim();
    if name.is_empty() || name.chars().count()>32 || name.chars().any(char::is_control){return None}
    let mut bytes=vec![name.len() as u8];
    bytes.extend(name.as_bytes());bytes.extend(encode(settings));Some(bytes)
}
fn parse_named(data:&[u8])->Option<(&str,&[u8])>{
    let (&n,rest)=data.split_first()?;
    let name=std::str::from_utf8(rest.get(..n as usize)?).ok()?;
    if name.is_empty()||name.chars().count()>32||name.chars().any(char::is_control){return None}
    let payload=&rest[n as usize..];decode(payload)?;Some((name,payload))
}
fn named_slot(reg:&str,slot:usize)->Option<Vec<u8>>{
    let mut buf=vec![0u8;512];let mut len=buf.len() as u32;
    unsafe{RegGetValueW(HKEY_CURRENT_USER,&HSTRING::from(reg),&named_key(slot),RRF_RT_REG_BINARY,None,Some(buf.as_mut_ptr().cast()),Some(&mut len)).ok().ok()?;}
    buf.truncate(len as usize);Some(buf)
}
unsafe fn add(list:HWND,name:&str,slot:usize)->usize{
    let text=HSTRING::from(name);
    let at=send(list,CB_ADDSTRING,WPARAM(0),LPARAM(text.as_ptr() as isize)).0 as usize;
    send(list,CB_SETITEMDATA,WPARAM(at),LPARAM(slot as isize));at
}
pub(super) fn build(panel: &mut Panel) {
    let style = WS_TABSTOP.0 | BS_OWNERDRAW as u32;
    panel.raw_control("STATIC", "Профиль", LABEL, LABEL_X, 109, LABEL_W, 29, 0);
    let list=panel.raw_control("COMBOBOX","",SELECT,SELECT_X,101,SELECT_W,280,WS_TABSTOP.0|WS_VSCROLL.0|CBS_DROPDOWNLIST as u32|0x0010|0x0200);
    panel.raw_control("BUTTON","Создать",SAVE,SAVE_X,101,122,46,style);
    panel.raw_control("BUTTON","Вернуть",MANAGE,SAVE_X+130,101,84,46,style);
    unsafe {fill(list);removal::sync_button(panel.hwnd,list);}
}
unsafe fn fill(list:HWND){
    send(list,CB_RESETCONTENT,WPARAM(0),LPARAM(0));
    with_source(|reg,root|{
        VIEW.with(|v|*v.borrow_mut()=ProfileView::default());
        for (i,name) in NAMES.iter().enumerate(){if i==1{continue}let at=add(list,loc::tr(name),i);remember_entry(at,&encode(&built_in(i)));}
        let dark=add(list,loc::tr("Одно слово · тёмный"),ONE_WORD_DARK);
        remember_entry(dark,&encode(&built_in(ONE_WORD_DARK)));
        for &(id,name) in variety::ROWS{let at=add(list,loc::tr(name),id);remember_entry(at,&encode(&built_in(id)));}
        for i in CUSTOM_START..6{
            if let Some(data)=read_profile(reg,i).filter(|data|decode(data).is_some()){
                removal::record(i,&data);
                let at=add(list,&format!("{} {}",loc::tr("Сохранённый"),i-2),i);remember_entry(at,&data);
            }
        }
        for i in 6..LIMIT+6{
            let Some(data)=named_slot(reg,i) else{continue};
            if let Some((name,fields))=parse_named(&data){removal::record(i,&data);let at=add(list,name,i);remember_entry(at,fields);}
        }
        if let Some(dir)=root{if let Some(data)=read_personal_file(&dir.join(SNAPSHOT)){
            if !removal::omitted(reg,dir,PERSONAL,&data){
            removal::record(PERSONAL,&data);
            let name=loc::tr("Мой стиль");
            let n=send(list,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0.max(0) as usize;
            // Do not rename or shadow an existing individually saved profile.
            let name=if (0..n).any(|i|combo_text(list,i).to_lowercase()==name.to_lowercase()){
                loc::tr("Мой стиль (снимок)")
            }else{name};
            let at=add(list,name,PERSONAL);remember_entry(at,&data);
        }}}
        if let Some(root)=root{
            let n=send(list,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0.max(0) as usize;
            let mut used:std::collections::HashSet<_>=(0..n).map(|i|combo_text(list,i).to_lowercase()).collect();
            used.insert(loc::tr("Пользовательские настройки").to_lowercase());
            for (slot,name,data) in local_styles(root){
                let raw=removal::portable_raw(&name,&data);
                if removal::omitted(reg,root,PERSONAL-slot,&raw){continue}
                removal::record(PERSONAL-slot,&raw);
                let label=local_label(&name,slot,&used);used.insert(label.to_lowercase());
                let at=add(list,&label,PERSONAL-slot);remember_entry(at,&data);
            }
        }
        let neutral=add(list,loc::tr("Пользовательские настройки"),CUSTOM);
        VIEW.with(|v|v.borrow_mut().neutral=neutral);
        // Equal visual profiles can both legitimately match (e.g. a snapshot of
        // Standard). Preserve the user's explicit choice across panel reopen;
        // sync still rejects it when the values no longer match. No registry I/O.
        let choice=CHOICE_HINT.with(|choice|choice.get()).and_then(|slot|(0..neutral).find(|i|
            send(list,CB_GETITEMDATA,WPARAM(*i),LPARAM(0)).0 as usize==slot)).unwrap_or(neutral);
        send(list,CB_SETCURSEL,WPARAM(choice),LPARAM(0));
    });
}
pub(super) unsafe fn create(hwnd:HWND,name:&str)->bool{
    let name=name.trim();
    let Some(bytes)=named_data(name,&draft_values().0)else{message(hwnd,"Введите название до 32 символов.");return false};
    let Ok(list)=GetDlgItem(Some(hwnd),SELECT)else{return false};
    let n=send(list,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0.max(0) as usize;
    if (0..n).any(|i|combo_text(list,i).to_lowercase()==name.to_lowercase()){message(hwnd,"Профиль с таким названием уже есть.");return false}
    let result=with_source(|reg,_|{
        let slot=(6..LIMIT+6).find(|i|RegGetValueW(HKEY_CURRENT_USER,&HSTRING::from(reg),&named_key(*i),RRF_RT_REG_BINARY,None,None,None).0==2)
            .ok_or("Не удалось создать профиль.")?;
        RegSetKeyValueW(HKEY_CURRENT_USER,&HSTRING::from(reg),&named_key(slot),REG_BINARY.0,Some(bytes.as_ptr().cast()),bytes.len() as u32)
            .ok().map_err(|_|"Не удалось сохранить профиль.")?;
        Ok::<usize,&str>(slot)
    });
    let slot=match result{Ok(slot)=>slot,Err(msg)=>{message(hwnd,msg);return false}};
    // Rebuild only after saving, so the new personal row precedes the neutral
    // custom-settings entry; the dropdown never changes when merely opened.
    removal::update_after_change(hwnd,list,Some(slot));true
}
pub(super) fn removable(slot:usize)->bool{removal::removable(slot)}
pub(super) unsafe fn request_inline(combo:HWND,slot:usize){removal::inline(combo,slot)}
pub(super) unsafe fn sync_restore(owner:HWND){if let Ok(combo)=GetDlgItem(Some(owner),SELECT){removal::sync_button(owner,combo);}}
pub(super) fn handle(hwnd: HWND, id: i32, event: usize) -> bool {
    if id==SAVE {if event==0{unsafe{finder::open(hwnd,true)}}return true}
    if id==MANAGE {if event==0{unsafe{removal::click(hwnd)}}return true}
    if id!=SELECT{return false}
    if event!=CBN_SELENDOK as usize && event!=CBN_SELCHANGE as usize {return true}
    let Ok(list)=(unsafe{GetDlgItem(Some(hwnd),SELECT)})else{return true};
    let at=unsafe{send(list,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0};
    if at<0{return true}
    let at=at as usize;
    let slot=unsafe{send(list,CB_GETITEMDATA,WPARAM(at),LPARAM(0)).0 as usize};
    if slot==CUSTOM {refresh();return true}
    // Select the exact already-decoded payload which was displayed, not a
    // fresh registry read. Batch into one draft; Apply and Cancel still own
    // persistence, and unrelated pending edits remain intact.
    let fields=VIEW.with(|v|v.borrow().entries.iter().find(|(i,_)|*i==at).map(|(_,f)|f.clone()));
    if let Some(fields)=fields{
        let saved=values();
        PANEL.with(|state|if let Some(panel)=state.borrow_mut().as_mut(){
            let monitor=panel.monitor.clone();
            for &(field,value) in &fields {panel.stage(field,value,&monitor,saved);}
            let shown=panel.draft.overlay(&monitor,saved).0;
            if !shown.cover && !shown.show_text {
                if fields.contains(&(Field::Text,0)){panel.stage(Field::Cover,1,&monitor,saved)}
                else{panel.stage(Field::Text,4,&monitor,saved)}
            }
        });
        CHOICE_HINT.with(|v|v.set(Some(slot)));
        restart_preview(Some(0));refresh()
    }
    true
}

#[test]
fn profile_label_cannot_clip_the_selector_at_fractional_dpi(){
    // raw_control scales left and width separately. Previously 720 + 96 > 815:
    // a STATIC child clipped the left straight edge only through the middle.
    for scale in [0.75f32,1.,1.10,1.25,1.50,1.75,2.,2.25,3.] {
        let px=|v:i32|(v as f32*scale).round() as i32;
        assert!(px(SELECT_X)-px(LABEL_X)-px(LABEL_W)>=px(LABEL_GAP)-1);
    }
}
#[test]
fn neutral_profile_caption_fits_between_preview_and_save_at_fractional_scales() {
    // Match the native combo's 13-DIP text inset and 32-DIP chevron reservation.
    for scale in [0.69f32, 0.75, 1., 1.10, 1.25, 1.50, 1.75, 2.] {
        let px=|v:i32|(v as f32 * scale).round() as i32;
        assert!(px(LABEL_X) > px(LEFT + 550)); // right edge of the preview-title area
        assert!(px(SAVE_X) - px(SELECT_X) - px(SELECT_W) >= px(10)-1);
        let font=make_font(px(16).max(8),400,text_fonts::fixed_face(22));
        let room=px(SELECT_W)-px(13)-px(32);
        for caption in ["Пользовательские настройки","Custom settings"] {
            let measured=mask_text_width(font,caption);
            assert!(measured>0 && measured+1<=room,"{scale}: {caption} needs {measured}, available {room}");
        }
        del_font(font);
    }
}
#[test]
fn one_word_is_exclusive_and_visual_profiles_leave_behavior_alone(){
    for (slot,one,dark) in [(0,false,false),(1,false,true),(2,true,false),(ONE_WORD_DARK,true,true)] {
        let mut target=Settings{sync_mode:3,queue_mode:2,local_only:true,service:5,lyrics_offset:375,..Settings::default()};
        for (field,value) in decode(&encode(&built_in(slot))).unwrap(){field.write(&mut target,&mut false,value);}
        assert_eq!((target.single_word,target.plate),(one,dark));
        if one{assert!(target.show_text && target.text_mode==3)}
        assert_eq!((target.sync_mode,target.queue_mode,target.local_only,target.service,target.lyrics_offset),(3,2,true,5,375));
    }
}
#[test]
fn personal_sidecar_accepts_only_complete_numeric_appearance_data(){
    use std::fs;
    let p=std::env::temp_dir().join(format!("wb-personal-{}-{}.wbp",std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let data=encode(&Settings{single_word:false,text_rgb:0xabc123,..Settings::default()});
    fs::write(&p,&data).unwrap();
    assert_eq!(read_personal_file(&p).as_deref(),Some(data.as_slice()));
    let mut broken=data.clone();broken.push(0);fs::write(&p,&broken).unwrap();
    assert!(read_personal_file(&p).is_none());
    let mut bad_field=data;bad_field[5..9].copy_from_slice(&999i32.to_le_bytes());fs::write(&p,bad_field).unwrap();
    assert!(read_personal_file(&p).is_none());
    fs::remove_file(&p).unwrap();assert!(read_personal_file(&p).is_none());
}
#[test]
fn every_style_format_preserves_global_font_and_size_and_applies_weight(){
    let source=Settings{text_font:22,text_size:2,text_weight:2,..Settings::default()};
    let raw=encode(&source);
    let mut old=raw[..1+4*V2_FIELDS].to_vec();old[0]=2;
    let mut portable=raw.clone();portable[1..5].copy_from_slice(&450001i32.to_le_bytes()); // custom font absent on test PC
    let mut named=b"WBS1".to_vec();named.extend(named_data("A",&source).unwrap());
    let record=named_data("Old named",&source).unwrap();
    let mut forms=vec![raw.clone(),old,parse_named(&record).unwrap().1.to_vec(),portable.clone(),
        parse_local_named(&named).unwrap().1.to_vec()];
    for slot in [0,1,2,ONE_WORD_DARK]{forms.push(encode(&built_in(slot)));}
    assert!(valid_numeric_style(&portable));
    for payload in forms {
        let fields=style_fields(&payload).unwrap();
        assert!(!fields.iter().any(|(f,_)|global_type(*f)));
        let mut target=Settings{text_font:450002,text_size:10,text_weight:0,..Settings::default()};
        for &(f,v) in &fields {f.write(&mut target,&mut false,v);}
        assert_eq!((target.text_font,target.text_size,target.text_weight),(450002,10,2));
        target.text_font=123456;target.text_size=1;assert!(matches_fields(&target,&fields));
        target.text_weight=0;assert!(!matches_fields(&target,&fields));
    }
}
#[test]
fn named_portables_use_fixed_slots_and_independent_labels(){
    use std::fs;
    let root=std::env::temp_dir().join(format!("wb-local-styles-{}-{}",std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&root).unwrap();
    let make=|n:&str,s:Settings|{
        let mut data=b"WBS1".to_vec();data.push(n.len() as u8);data.extend(n.as_bytes());data.extend(encode(&s));data
    };
    fs::write(root.join("WaveBar-Style-01.wbp"),make("Тёплый",built_in(0))).unwrap();
    fs::write(root.join("WaveBar-Style-02.wbp"),make("Тёплый",built_in(2))).unwrap();
    fs::write(root.join("WaveBar-Style-03.wbp"),b"damaged").unwrap();
    fs::write(root.join("WaveBar-Style-04.wbp"),make("../не путь",built_in(0))).unwrap();
    fs::write(root.join("WaveBar-Style-32.wbp"),make("🌙",built_in(1))).unwrap();
    fs::write(root.join("WaveBar-Style-33.wbp"),make("not read",built_in(0))).unwrap();
    let first=local_styles(&root);assert_eq!(first.iter().map(|(i,_,_)|*i).collect::<Vec<_>>(),[1,2,32]);
    assert_ne!(first[0].2,first[1].2);
    let existing=std::collections::HashSet::from(["тёплый".to_owned(),"тёплый · №02".to_owned()]);
    assert_eq!(local_label(&first[1].1,2,&existing),"Тёплый · №02.2");
    assert_eq!(first,local_styles(&root)); // neither disk nor names modified
    for i in [1,2,3,4,32,33]{fs::remove_file(root.join(format!("WaveBar-Style-{i:02}.wbp"))).unwrap();}
    fs::remove_dir(&root).unwrap();
}
#[test]
fn native_profile_choice_preserves_global_draft_and_cancel_restores_it(){
    let mut app=App::new();app.set.text_font=450002;app.set.text_size=8;app.set.text_weight=0;
    APPS.with(|v|v.borrow_mut().push(app));
    let hwnd=create_panel(HWND::default()).unwrap();
    unsafe{
        let list=GetDlgItem(Some(hwnd),SELECT).unwrap();
        let event=|code:usize|send(hwnd,WM_COMMAND,WPARAM(SELECT as usize|((code as usize)<<16)),LPARAM(list.0 as isize));
        let committed=values().0;
        stage(Field::Size,10);stage(Field::Offset,175);let previous=draft_values().0;
        let desired=Settings{text_font:22,text_size:2,text_weight:2,single_word:true,..Settings::default()};
        let r=encode(&desired);let mut legacy=r[..1+4*V2_FIELDS].to_vec();legacy[0]=2;
        let old=add(list,"QA legacy",8130);remember_entry(old,&legacy);
        let mut named=b"WBS1".to_vec();named.extend(named_data("QA portable",&desired).unwrap());
        let (_,payload)=parse_local_named(&named).unwrap();
        let new=add(list,"QA portable",8131);remember_entry(new,payload);
        // A canceled browse must restore the exact *existing* draft, including
        // changes made before the picker opened.
        event(CBN_DROPDOWN as usize);send(list,CB_SETCURSEL,WPARAM(old),LPARAM(0));event(CBN_SELCHANGE as usize);
        event(CBN_SELENDCANCEL as usize);event(CBN_CLOSEUP as usize);assert_eq!(draft_values().0,previous);
        for at in [old,new]{
            send(list,CB_SETCURSEL,WPARAM(at),LPARAM(0));event(CBN_SELENDOK as usize);
            let d=draft_values().0;
            assert_eq!((d.text_font,d.text_size,d.text_weight,d.lyrics_offset),(450002,10,2,175));
            assert_eq!(values().0,committed);
        }
        let n=send(list,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0 as usize;
        let dark=(0..n).find(|i|send(list,CB_GETITEMDATA,WPARAM(*i),LPARAM(0)).0 as usize==ONE_WORD_DARK).unwrap();
        let clear=(0..n).find(|i|send(list,CB_GETITEMDATA,WPARAM(*i),LPARAM(0)).0 as usize==2).unwrap();
        assert!(!(0..n).any(|i|send(list,CB_GETITEMDATA,WPARAM(i),LPARAM(0)).0 as usize==1));
        // Retiring the ordinary dark choice does not delete that appearance:
        // a saved copy of its payload still applies exact visual fields.
        let saved_dark=add(list,"QA former dark",8132);remember_entry(saved_dark,&encode(&built_in(1)));
        for (idx,word,black,glow) in [(clear,true,false,true),(dark,true,true,true),(saved_dark,false,true,false),(old,false,false,false)]{
            send(list,CB_SETCURSEL,WPARAM(idx),LPARAM(0));event(CBN_SELENDOK as usize);
            let d=draft_values().0;assert_eq!((d.single_word,d.plate,d.text_glow),(word,black,glow));
            assert_eq!((d.text_font,d.text_size,d.lyrics_offset),(450002,10,175));
        }
        let cancel=GetDlgItem(Some(hwnd),CANCEL_ALL).unwrap();send(cancel,BM_CLICK,WPARAM(0),LPARAM(0));
        assert_eq!(draft_values().0,committed);assert_eq!(values().0,committed);
        DestroyWindow(hwnd).unwrap();
    }
}
#[test]
fn white_glow_presets_differ_only_in_background_and_legacy_snapshots_stay_unlit(){
    let clear=built_in(2);let mut dark=built_in(ONE_WORD_DARK);
    for s in [&clear,&dark]{
        assert!(s.single_word && s.text_glow);
        assert_eq!((s.text_glow_mode,s.text_glow_rgb,s.text_glow_intensity),(0,0xFFFFFF,0));
    }
    assert_eq!((clear.plate,clear.strip_theme),(false,0));
    assert_eq!((dark.plate,dark.strip_theme),(true,1));
    dark.plate=false;dark.strip_theme=0;assert_eq!(clear,dark);
    let custom=Settings{text_glow:true,text_glow_mode:2,text_glow_rgb:0xA1B2C3,text_glow_intensity:2,..Settings::default()};
    let raw=encode(&custom);assert_eq!((raw[0],raw.len()),(5,189));
    let mut legacy=raw[..NUMERIC_V3_BYTES].to_vec();legacy[0]=3;
    let mut named=b"WBS1".to_vec();named.extend([1,b'X']);named.extend_from_slice(&legacy);
    assert!(valid_numeric_style(&legacy) && parse_local_named(&named).is_some());
    let mut target=clear;
    for &(f,v) in &style_fields(&legacy).unwrap(){f.write(&mut target,&mut false,v);}
    assert_eq!((target.text_glow,target.text_glow_mode,target.text_glow_rgb,target.text_glow_intensity),(false,0,0xFFFFFF,1));
    for &(f,v) in &style_fields(&raw).unwrap(){f.write(&mut target,&mut false,v);}
    assert_eq!((target.text_glow,target.text_glow_mode,target.text_glow_rgb,target.text_glow_intensity),(true,2,0xA1B2C3,2));
    let mut wrong=raw;let at=1+4*V3_FIELDS;wrong[at..at+4].copy_from_slice(&5i32.to_le_bytes());assert!(!valid_numeric_style(&wrong));
}
#[test]
fn gradient_profile_versions_keep_legacy_defaults_and_validate_new_values(){
    use crate::word_gradient::{FIRST_COLOR,LAST_COLOR};
    let mut source=Settings::default();source.text_gradient=2;source.gradient_first=0x237AF0;source.gradient_last=0xFEC0AE;
    let raw=encode(&source);assert_eq!((raw[0],raw.len()),(5,NUMERIC_V5_BYTES));
    let mut target=Settings::default();
    for &(f,v) in &style_fields(&raw).unwrap(){f.write(&mut target,&mut false,v);}
    assert_eq!(target,source);
    let mut old=raw[..NUMERIC_V4_BYTES].to_vec();old[0]=4;
    assert!(valid_numeric_style(&old));
    let sidecar=named_data("QA gradients",&source).unwrap();
    assert_eq!(parse_named(&sidecar).unwrap().1,raw);
    let mut portable=b"WBS1".to_vec();portable.extend_from_slice(&sidecar);
    assert_eq!(parse_local_named(&portable).unwrap().1,raw);
    let mut broken=raw.clone();broken[NUMERIC_V4_BYTES..NUMERIC_V4_BYTES+4].copy_from_slice(&999i32.to_le_bytes());
    assert!(!valid_numeric_style(&broken));
    for &(f,v) in &style_fields(&old).unwrap(){f.write(&mut target,&mut false,v);}
    assert_eq!((target.text_gradient,target.gradient_first,target.gradient_last),(0,FIRST_COLOR,LAST_COLOR));
}
#[test]
fn v2_and_named_profiles(){
    let s=built_in(2);
    let mut old=encode(&s);old.truncate(1+4*V2_FIELDS);old[0]=2;
    assert_eq!(decode(&old).unwrap().len(),V2_FIELDS);
    let data=named_data(" Мой 夜 ",&s).unwrap();
    let (name,b)=parse_named(&data).unwrap();assert_eq!(name,"Мой 夜");
    assert_eq!(b,encode(&s));assert!(named_data(" ",&s).is_none());
    assert!(parse_named(&data[..3]).is_none());
    assert!(s.single_word && s.strip_theme==0 && built_in(1).strip_theme==1);
}
#[test]
fn saved_profiles_keep_their_font_across_catalog_changes() {
    for (id, face) in [(22, "Rubik"), (29, "Pixelify Sans"), (30, "Geologica"), (31, "Russo One")] {
        let source = Settings { text_font: id, ..Settings::default() };
        let mut target = Settings { text_font: 0, ..Settings::default() };
        for (field, value) in decode(&encode(&source)).unwrap() {
            field.write(&mut target, &mut false, value);
        }
        assert_eq!(target.text_font, id);
        assert_eq!(text_fonts::face(target.text_font).as_ref(), face);
    }
}

#[test]
fn profiles_change_only_appearance_and_reject_invalid_data() {
    let source = built_in(2);
    let mut target = Settings {
        song_offset: 250,
        lyrics_offset: -50,
        local_only: true,
        queue_mode: 2,
        ..Settings::default()
    };
    for (field, value) in decode(&encode(&source)).unwrap() {
        field.write(&mut target, &mut false, value);
    }
    assert_eq!(
        (target.song_offset, target.lyrics_offset, target.queue_mode),
        (250, -50, 2)
    );
    assert!(target.local_only);
    assert_eq!(target.ambient, source.ambient);
    assert!(decode(&[2, 0]).is_none());
}

#[test]
#[ignore = "Uses a temporary HKCU key separate from user settings"]
fn custom_profiles_round_trip_without_touching_other_slots() {
    let path = format!(
        r"Software\WaveBar-Profile-Test-{}-{:x}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let calm = built_in(1);
    let karaoke = built_in(2);
    assert!(read_profile(&path, CUSTOM_START).is_none());
    assert!(save(&path, CUSTOM_START, &calm));
    assert!(save(&path, CUSTOM_START + 1, &karaoke));
    let before = read_profile(&path, CUSTOM_START).unwrap();
    let after = read_profile(&path, CUSTOM_START + 1).unwrap();
    let deleted = unsafe {
        windows::Win32::System::Registry::RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(path))
    }
    .is_ok();
    assert!(deleted);
    assert_eq!(before, encode(&calm));
    assert_eq!(after, encode(&karaoke));
}

#[test]
fn old_profile_keeps_its_colors_and_effects() {
    let mut bytes=vec![1];
    let mut values=[0i32;38];
    values[0]=22;
    values[1]=7;
    values[10]=0;
    values[11]=6;
    values[13]=0xff6633;
    values[37]=1;
    for value in values {bytes.extend(value.to_le_bytes());}
    let mut s=Settings::default();
    for (field,value) in decode(&bytes).unwrap() {
        field.write(&mut s,&mut false,value);
    }
    assert!(s.fx_loop && !s.plate && s.strip_theme==0);
    assert_eq!(s.custom_color,0xff6633);
    assert_eq!((s.text_font,s.text_size),(22,7));
}


#[test]
fn standard_uses_approved_visual_values_without_changing_global_draft(){
    // Only the visual numeric fields of the explicitly provided replacement.
    // Font family/size and personal names or registry identifiers are absent.
    let visual:[i32;42]=[
        2,0,1,1,2,0,2,2,0,1,0x17121F,0x36204E,3,0,2,2,1,1,0,0,
        1,3,2,0,2,4,1,0,3,1,1,0xFFFFFF,0,0,0xFFF3EE,0xFF9672,4,
        0,1,1,0xFFFFFF,0
    ];
    let mut payload=encode(&Settings::default());
    for (i,&v) in visual.iter().enumerate(){
        let pos=1+4*(i+2);
        payload[pos..pos+4].copy_from_slice(&v.to_le_bytes());
    }
    assert!(valid_numeric_style(&payload));
    assert_eq!(style_fields(&payload),style_fields(&encode(&built_in(0))));
    assert_eq!(group_key(0),Some("Встроенный"));
    assert_eq!(group_key(1),None); // retired dark-style ID is still reserved
    let mut app=App::new();
    app.set.text_font=29;app.set.text_size=8;app.set.text_weight=0;
    APPS.with(|v|v.borrow_mut().push(app));
    let hwnd=create_panel(HWND::default()).unwrap();
    unsafe{
        let list=GetDlgItem(Some(hwnd),SELECT).unwrap();
        let event=|code:usize|send(hwnd,WM_COMMAND,WPARAM(SELECT as usize|(code<<16)),LPARAM(list.0 as isize));
        let committed=values().0;
        stage(Field::Size,9);stage(Field::Offset,175);
        let count=send(list,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0 as usize;
        let standard=(0..count).find(|&at|send(list,CB_GETITEMDATA,WPARAM(at),LPARAM(0)).0==0).unwrap();
        send(list,CB_SETCURSEL,WPARAM(standard),LPARAM(0));event(CBN_SELENDOK as usize);
        let built_in_draft=draft_values().0;
        assert_eq!((built_in_draft.text_font,built_in_draft.text_size,built_in_draft.text_weight,built_in_draft.lyrics_offset),(29,9,2,175));
        assert_eq!(values().0,committed);

        let personal=add(list,"QA approved visual snapshot",8129);remember_entry(personal,&payload);
        send(list,CB_SETCURSEL,WPARAM(personal),LPARAM(0));event(CBN_SELENDOK as usize);
        let snapshot_draft=draft_values().0;
        assert_eq!(snapshot_draft,built_in_draft);
        // Same read-only synthetic preview used by the settings panel.
        let now=std::time::Instant::now();
        for elapsed in [0.4,1.45,3.8]{
            let moment=crate::PreviewMoment::new(now,elapsed,None,built_in_draft.duration);
            let a=crate::SettingsPreview::new().render_at(built_in_draft,6,moment);
            let b=crate::SettingsPreview::new().render_at(snapshot_draft,6,moment);
            assert!(a.w==b.w&&a.h==b.h&&a.px==b.px,"native frame differs at {elapsed}");
        }
        let cancel=GetDlgItem(Some(hwnd),CANCEL_ALL).unwrap();
        send(cancel,BM_CLICK,WPARAM(0),LPARAM(0));
        assert_eq!(values().0,committed);assert_eq!(draft_values().0,committed);
        DestroyWindow(hwnd).unwrap();
    }
}
