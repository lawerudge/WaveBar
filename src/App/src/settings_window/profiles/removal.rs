//! Profile-list changes never apply a style or modify a portable .wbp file.
use super::*;
use std::path::Path;
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

#[derive(Default)]
pub(super) struct Catalog {
    raw: std::collections::HashMap<usize,Vec<u8>>,
    hidden: Vec<(usize,Vec<u8>)>,
}
#[derive(Clone,Copy,PartialEq,Eq)]
enum Kind { Legacy, Named, Portable(usize) }
fn kind(slot:usize)->Option<Kind>{
    if (CUSTOM_START..6).contains(&slot){return Some(Kind::Legacy)}
    if (6..6+LIMIT).contains(&slot){return Some(Kind::Named)}
    PERSONAL.checked_sub(slot).filter(|n|*n<=LOCAL_SLOTS).map(Kind::Portable)
}
fn binary(reg:&str,key:&HSTRING)->Option<Vec<u8>>{
    let mut b=vec![0;512];let mut len=b.len() as u32;
    unsafe{RegGetValueW(HKEY_CURRENT_USER,&HSTRING::from(reg),key,RRF_RT_REG_BINARY,None,Some(b.as_mut_ptr().cast()),Some(&mut len)).ok().ok()?;}
    b.truncate(len as usize);Some(b)
}
fn put(reg:&str,key:&HSTRING,bytes:&[u8])->bool{
    unsafe{RegSetKeyValueW(HKEY_CURRENT_USER,&HSTRING::from(reg),key,REG_BINARY.0,Some(bytes.as_ptr().cast()),bytes.len() as u32).is_ok()}
}
fn not_present(reg:&str,key:&HSTRING)->bool{
    unsafe{RegGetValueW(HKEY_CURRENT_USER,&HSTRING::from(reg),key,windows::Win32::System::Registry::RRF_RT_ANY,None,None,None).0==2}
}
fn erase(reg:&str,key:&HSTRING)->bool{
    unsafe{RegDeleteKeyValueW(HKEY_CURRENT_USER,&HSTRING::from(reg),key).is_ok()}
}
fn reg_key(slot:usize)->Option<HSTRING>{
    match kind(slot)?{Kind::Legacy=>Some(key(slot)),Kind::Named=>Some(named_key(slot)),_=>None}
}
// This is one registry VALUE name, not a subkey or filename. Include the
// *entire* executable directory to keep two portable installs independent.
fn marker(root:&Path,p:usize)->Option<HSTRING>{
    if !root.is_absolute() || p>LOCAL_SLOTS{return None}
    let id=format!("HiddenPortable.v1.{p}:{}",root.to_str()?);
    (id.encode_utf16().count()<=16_383).then(||HSTRING::from(id))
}
fn marker_data(raw:&[u8])->Vec<u8>{let mut b=b"WBH1".to_vec();b.extend_from_slice(raw);b}
fn is_hidden(reg:&str,root:&Path,p:usize,raw:&[u8])->bool{
    marker(root,p).and_then(|k|binary(reg,&k)).is_some_and(|b|b==marker_data(raw))
}
fn portable_bytes(root:&Path, p:usize)->Option<Vec<u8>>{
    if p==0{return read_personal_file(&root.join(SNAPSHOT))}
    if p>LOCAL_SLOTS{return None}
    let b=read_small_local(&root.join(format!("WaveBar-Style-{p:02}.wbp")),6+NUMERIC_V3_BYTES,5+128+NUMERIC_V5_BYTES)?;
    parse_local_named(&b)?;Some(b)
}
pub(super) fn portable_raw(name:&str,fields:&[u8])->Vec<u8>{
    let mut b=b"WBS1".to_vec();b.push(name.len() as u8);b.extend_from_slice(name.as_bytes());b.extend_from_slice(fields);b
}
pub(super) fn record(slot:usize,raw:&[u8]){
    if kind(slot).is_some(){VIEW.with(|v|{v.borrow_mut().catalog.raw.insert(slot,raw.to_owned());});}
}
pub(super) fn omitted(reg:&str,root:&Path,slot:usize,raw:&[u8])->bool{
    let Some(Kind::Portable(p))=kind(slot)else{return false};
    if !is_hidden(reg,root,p,raw){return false}
    VIEW.with(|v|v.borrow_mut().catalog.hidden.push((slot,raw.to_owned())));true
}
fn remove_exact(reg:&str,root:Option<&Path>,slot:usize,expected:&[u8])->bool{
    match kind(slot){
        Some(Kind::Legacy|Kind::Named)=>{
            let Some(k)=reg_key(slot)else{return false};
            if expected.is_empty() || binary(reg,&k).as_deref()!=Some(expected){return false}
            // Delete only the one verified value, never a key or adjacent slot.
            (if matches!(kind(slot),Some(Kind::Named)){parse_named(expected).is_some()}else{decode(expected).is_some()}) && erase(reg,&k)
        }
        Some(Kind::Portable(p))=>{
            let Some(root)=root else{return false};
            if portable_bytes(root,p).as_deref()!=Some(expected){return false}
            let Some(k)=marker(root,p)else{return false};
            if !not_present(reg,&k) && !binary(reg,&k).is_some_and(|v|v.starts_with(b"WBH1")){return false}
            put(reg,&k,&marker_data(expected))
        }
        None=>false
    }
}
fn restore_exact(reg:&str,root:Option<&Path>,slot:usize,expected:&[u8])->bool{
    let (Some(root),Some(Kind::Portable(p)))=(root,kind(slot))else{return false};
    if portable_bytes(root,p).as_deref()!=Some(expected) || !is_hidden(reg,root,p,expected){return false}
    marker(root,p).is_some_and(|k|erase(reg,&k))
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Action { Remove, Hide, Restore }
#[derive(Clone)]
struct Target { action:Action, slot:Option<usize>, label:String, records:Vec<(usize,Vec<u8>)> }
pub(super) fn removable(slot:usize)->bool{
    kind(slot).is_some()&&VIEW.with(|v|v.borrow().catalog.raw.contains_key(&slot))
}
unsafe fn selected(list:HWND)->Option<(usize,usize)>{
    let at=send(list,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0;
    if at<0{return None}
    let id=send(list,CB_GETITEMDATA,WPARAM(at as usize),LPARAM(0)).0;
    if id<0{return None}Some((at as usize,id as usize))
}
// Read the list as an index, never as an input. CB_SETCURSEL / CBN_SELCHANGE
// would *apply* the named style before the user has chosen what to remove.
unsafe fn targets(list:HWND)->Vec<Target>{
    let mut result=Vec::new();
    let count=send(list,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0.max(0) as usize;
    for at in 0..count{
        let id=send(list,CB_GETITEMDATA,WPARAM(at),LPARAM(0)).0;
        if id<0{continue}let slot=id as usize;
        let action=match kind(slot){Some(Kind::Named|Kind::Legacy)=>Action::Remove,Some(Kind::Portable(_))=>Action::Hide,None=>continue};
        let raw=VIEW.with(|v|v.borrow().catalog.raw.get(&slot).cloned());
        if let Some(raw)=raw {
            let label=combo_text(list,at);
            if !label.is_empty(){result.push(Target{action,slot:Some(slot),label,records:vec![(slot,raw)]});}
        }
    }
    let hidden=VIEW.with(|v|v.borrow().catalog.hidden.clone());
    if !hidden.is_empty(){result.push(Target{action:Action::Restore,slot:None,label:String::new(),records:hidden});}
    result
}
pub(super) unsafe fn sync_button(hwnd:HWND,_list:HWND){
    let Ok(button)=GetDlgItem(Some(hwnd),MANAGE)else{return};
    let label=loc::tr("Вернуть");
    let on=VIEW.with(|v|!v.borrow().catalog.hidden.is_empty())&&!finder::is_open();
    if window_text(button)!=label{let _=SetWindowTextW(button,&HSTRING::from(label));}
    if IsWindowEnabled(button).as_bool()!=on{let _=EnableWindow(button,on);}
    set_visible(button,on);
}

pub(super) unsafe fn update_after_change(hwnd:HWND,list:HWND,keep:Option<usize>){
    let shown=draft_values().0; // read-only snapshot; never stage/apply or clear these values
    CHOICE_HINT.with(|hint|hint.set(keep));
    fill(list);
    if let Some((at,_))=selected(list){
        VIEW.with(|v|v.borrow_mut().last=Some((shown,at)));
    }
    sync_button(hwnd,list);let _=InvalidateRect(Some(list),None,false);
}
pub(super) unsafe fn click(hwnd:HWND){
    click_with(hwnd,|_,items|items.iter().position(|t|t.action==Action::Restore),
        |title,prompt|popup::confirm_profile_action(hwnd,title,prompt),
        |title,reason|popup::info(hwnd,title,reason))
}
unsafe fn click_with(hwnd:HWND,choose:impl FnOnce(HWND,&[Target])->Option<usize>,
    confirm:impl FnOnce(&str,&str)->bool,failed:impl FnOnce(&str,&str)){
    let Ok(list)=GetDlgItem(Some(hwnd),SELECT)else{return};
    let items=targets(list);
    if items.is_empty(){return}
    let Some(t)=choose(hwnd,&items).and_then(|i|items.get(i))else{return};
    apply_target(hwnd,list,t,confirm,failed);
}
// The target is captured from the visual row before Escape cancels browsing;
// do not let keyboard or pointer selection stage that style as a side effect.
#[cfg(test)]
thread_local!{static INLINE_PROBE:RefCell<(Option<bool>,Vec<String>)>=const{RefCell::new((None,Vec::new()))};}
pub(super) unsafe fn inline(list:HWND,slot:usize){
    #[cfg(test)]
    if let Some(ok)=INLINE_PROBE.with(|v|v.borrow().0){
        inline_with(list,slot,|_,_,body|{INLINE_PROBE.with(|v|v.borrow_mut().1.push(body.to_owned()));ok},
            |_,_,reason|panic!("{reason}"));return;
    }
    inline_with(list,slot,|owner,title,prompt|popup::confirm_profile_action(owner,title,prompt),
        |owner,title,reason|popup::info(owner,title,reason));
}
unsafe fn inline_with(list:HWND,slot:usize,confirm:impl FnOnce(HWND,&str,&str)->bool,
    failed:impl FnOnce(HWND,&str,&str)){
    if GetDlgCtrlID(list)!=SELECT || !removable(slot){return}
    let Some(t)=targets(list).into_iter().find(|t|t.slot==Some(slot))else{return};
    let Ok(owner)=GetParent(list)else{return};
    if send(list,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0==0{return}
    send(list,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0));
    // Native Escape restores the originally selected item and its entire draft.
    if send(list,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0!=0{return}
    apply_target(owner,list,&t,|title,prompt|confirm(owner,title,prompt),|title,reason|failed(owner,title,reason));
}
unsafe fn apply_target(hwnd:HWND,list:HWND,t:&Target,
    confirm:impl FnOnce(&str,&str)->bool,failed:impl FnOnce(&str,&str)){
    let title=loc::tr("Профиль");
    let prompt=match t.action{
        Action::Remove|Action::Hide=>{
            let ask=if t.action==Action::Hide{"Скрыть этот профиль из списка?"}else{"Удалить сохранённый профиль?"};
            let mut msg=format!("{}\n\n«{}»\n\n{}",loc::tr(ask),t.label,loc::tr("Текущий вид и несохранённые изменения останутся."));
            if t.action==Action::Hide{msg.push('\n');msg.push_str(loc::tr("Файл останется в папке приложения. Чтобы снова показать скрытые профили, нажмите «Вернуть» рядом со списком."));}
            msg
        }
        Action::Restore=>format!("{}: {}?\n\n{}",loc::tr("Показать скрытые профили из этой папки"),t.records.len(),
                loc::tr("Текущий вид и несохранённые изменения останутся.")),
    };
    if !confirm(title,&prompt){return}
    let previous=selected(list).map(|p|p.1);
    let ok=with_source(|reg,root|match t.action{
        Action::Remove|Action::Hide=>t.records.first().is_some_and(|(slot,raw)|remove_exact(reg,root,*slot,raw)),
        Action::Restore=>t.records.iter().fold(true,|ok,(id,bytes)|restore_exact(reg,root,*id,bytes)&&ok),
    });
    if !ok{failed(title,loc::tr("Не удалось изменить список профилей. Проверьте, не изменился ли сам профиль."));}
    let keep=if ok && t.action!=Action::Restore && t.slot==previous{None}else{previous};
    update_after_change(hwnd,list,keep);
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::{fs,path::PathBuf};
    struct Fixture{root:PathBuf,reg:String}
    impl Fixture{
        fn new()->Self{
            let tag=format!("WaveBarProfileRemovalQA-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
            let root=std::env::temp_dir().join(&tag);fs::create_dir(&root).unwrap();Self{root,reg:format!(r"Software\{tag}")}
        }
    }
    impl Drop for Fixture{
        fn drop(&mut self){
            TEST_SOURCE.with(|test|*test.borrow_mut()=None);
            // These are uniquely created disposable fixtures, never the application's keys/files.
            if self.reg.starts_with(r"Software\WaveBarProfileRemovalQA-"){
                unsafe{let _=windows::Win32::System::Registry::RegDeleteKeyW(HKEY_CURRENT_USER,&HSTRING::from(self.reg.as_str()));}
            }
            if self.root.parent()==Some(std::env::temp_dir().as_path()) && self.root.file_name().unwrap().to_string_lossy().starts_with("WaveBarProfileRemovalQA-"){
                let _=fs::remove_dir_all(&self.root);
            }
        }
    }
    #[test]
    fn exact_registry_slots_do_not_remove_neighbors_replacements_or_built_ins(){
        let f=Fixture::new();let root=f.root.as_path();let reg=&f.reg;
        let a=encode(&built_in(0));let b=encode(&built_in(2));
        for n in 3..6{assert!(put(reg,&key(n),&a))}
        let named=named_data("Стандартный",&built_in(2)).unwrap();
        let other=named_data("Стандартный",&built_in(1)).unwrap();
        assert!(put(reg,&named_key(6),&named));assert!(put(reg,&named_key(7),&other));
        for id in [0,1,2,ONE_WORD_DARK,CUSTOM,PERSONAL-LOCAL_SLOTS-1,LIMIT+6,usize::MAX]{
            assert!(!remove_exact(reg,Some(root),id,&a));
        }
        assert!(!remove_exact(reg,Some(root),3,&b));
        assert_eq!(read_profile(reg,3),Some(a.clone()));
        assert!(remove_exact(reg,Some(root),4,&a));assert!(read_profile(reg,4).is_none());
        assert_eq!(read_profile(reg,5),Some(a.clone()));
        assert!(remove_exact(reg,Some(root),6,&named));
        assert!(named_slot(reg,6).is_none());assert_eq!(named_slot(reg,7),Some(other));
        assert!(put(reg,&named_key(6),&[7,8]));assert!(!remove_exact(reg,Some(root),6,&[7,8]));
        assert_eq!(binary(reg,&named_key(6)),Some(vec![7,8]));
    }
    #[test]
    fn portable_hide_restore_never_writes_a_file_or_crosses_install_directories(){
        let f=Fixture::new();let dir=&f.root;let reg=&f.reg;
        let alt=dir.join("second");fs::create_dir(&alt).unwrap();
        let payload=encode(&built_in(1));let a=portable_raw("Same",&payload);
        let b=portable_raw("Other",&encode(&built_in(2)));let slot=PERSONAL-1;
        for r in [dir,&alt]{fs::write(r.join("WaveBar-Style-01.wbp"),&a).unwrap();}
        fs::write(dir.join(SNAPSHOT),&payload).unwrap();fs::write(dir.join("notes.wbp"),b"unrelated").unwrap();
        let path=dir.join("WaveBar-Style-01.wbp");
        let stamp=fs::metadata(&path).unwrap().modified().unwrap();
        assert!(remove_exact(reg,Some(dir),slot,&a));assert!(is_hidden(reg,dir,1,&a));assert!(!is_hidden(reg,&alt,1,&a));
        assert!(!remove_exact(reg,Some(dir),slot,&b));assert_eq!(fs::read(&path).unwrap(),a);
        assert!(remove_exact(reg,Some(dir),PERSONAL,&payload));assert!(is_hidden(reg,dir,0,&payload));
        assert!(restore_exact(reg,Some(dir),slot,&a));assert!(!is_hidden(reg,dir,1,&a));assert!(is_hidden(reg,dir,0,&payload));
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(),stamp);
        assert!(remove_exact(reg,Some(dir),slot,&a));fs::write(&path,&b).unwrap();
        assert!(!is_hidden(reg,dir,1,&b));assert!(!restore_exact(reg,Some(dir),slot,&a));
        assert!(!remove_exact(reg,Some(dir),slot,&a));assert_eq!(fs::read(&path).unwrap(),b);
        assert_eq!(fs::read(dir.join("notes.wbp")).unwrap(),b"unrelated");
    }
    #[test]
    fn native_profile_remove_cancel_hide_restore_preserve_applied_and_pending_settings(){
        let f=Fixture::new();let record=named_data("QA профиль",&built_in(2)).unwrap();
        assert!(put(&f.reg,&named_key(6),&record));
        let raw=portable_raw("QA профиль",&encode(&built_in(1)));
        let file=f.root.join("WaveBar-Style-01.wbp");fs::write(&file,&raw).unwrap();
        TEST_SOURCE.with(|test|*test.borrow_mut()=Some((f.reg.clone(),f.root.clone())));
        APPS.with(|v|v.borrow_mut().push(App::new()));
        let hwnd=create_panel(HWND::default()).unwrap();let applied=values().0;
        unsafe{
            let list=GetDlgItem(Some(hwnd),SELECT).unwrap();let manage=GetDlgItem(Some(hwnd),MANAGE).unwrap();
            let index=|id:usize|{
                let count=send(list,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0 as usize;
                (0..count).find(|&at|send(list,CB_GETITEMDATA,WPARAM(at),LPARAM(0)).0 as usize==id)
            };
            let pick=|id:usize|{
                let at=index(id).unwrap();send(list,CB_SETCURSEL,WPARAM(at),LPARAM(0));
                send(hwnd,WM_COMMAND,WPARAM(SELECT as usize|((CBN_SELENDOK as usize)<<16)),LPARAM(list.0 as isize));
            };
            // The management flow starts while an unrelated built-in is active.
            // In particular, capture pending APPEARANCE before choosing a removal target.
            for id in [0,2,ONE_WORD_DARK]{
                pick(id);assert_eq!(selected(list).unwrap().1,id);
                assert!(targets(list).iter().all(|t|t.slot!=Some(id)));
            }
            stage(Field::Offset,265);stage(Field::Size,9);
            let weight=(Field::Weight.value(&built_in(2),false)+1)%3;
            stage(Field::Weight,weight);
            let pending=draft_values();
            assert_eq!(Field::Weight.value(&pending.0,false),weight);
            let previous=selected(list).unwrap().1;
            assert!(!IsWindowEnabled(manage).as_bool()); // Restore is only available after hiding a file.
            let named=|_:HWND,items:&[Target]|items.iter().position(|t|t.action==Action::Remove&&t.slot==Some(6));
            let portable=|_:HWND,items:&[Target]|items.iter().position(|t|t.action==Action::Hide&&t.slot==Some(PERSONAL-1));
            let restore=|_:HWND,items:&[Target]|items.iter().position(|t|t.action==Action::Restore);
            click_with(hwnd,|_,_|None,|_,_|panic!("cancelled target menu opened a prompt"),|_,_|panic!());
            assert_eq!(draft_values(),pending);assert_eq!(selected(list).unwrap().1,previous);
            click_with(hwnd,named,|_,body|{assert!(body.contains("«QA профиль»"));false},|_,_|panic!());
            assert!(index(6).is_some());assert_eq!(draft_values(),pending);assert_eq!(values().0,applied);
            assert_eq!(selected(list).unwrap().1,previous);
            click_with(hwnd,portable,|_,body|{assert!(body.contains("QA профиль"));true},|_,_|panic!());
            assert!(index(PERSONAL-1).is_none());assert_eq!(fs::read(&file).unwrap(),raw);
            assert_eq!(selected(list).unwrap().1,previous);assert_eq!(draft_values(),pending);
            click_with(hwnd,named,|_,_|true,|_,_|panic!());
            assert!(index(6).is_none());assert_eq!(draft_values(),pending);assert_eq!(values().0,applied);
            click_with(hwnd,restore,|_,_|true,|_,_|panic!());
            assert!(index(PERSONAL-1).is_some());assert_eq!(draft_values(),pending);assert_eq!(values().0,applied);

            // Restore is independent of the currently chosen style, even when it
            // is itself removable. Picking here is explicitly for appearance.
            let second=named_data("Second",&built_in(1)).unwrap();assert!(put(&f.reg,&named_key(7),&second));
            update_after_change(hwnd,list,None);pick(7);
            assert_eq!(selected(list).unwrap().1,7);let selected_draft=draft_values();
            click_with(hwnd,portable,|_,_|true,|_,_|panic!());
            assert_eq!(selected(list).unwrap().1,7);
            let options=targets(list);
            assert!(options.iter().any(|t|t.action==Action::Remove&&t.slot==Some(7)));
            assert!(options.iter().any(|t|t.action==Action::Restore));
            click_with(hwnd,restore,|_,_|true,|_,_|panic!());
            assert_eq!(selected(list).unwrap().1,7);assert_eq!(draft_values(),selected_draft);
            assert_eq!(values().0,applied);
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn native_profile_grouping_keeps_real_rows_and_new_personal_before_neutral(){
        let f=Fixture::new();
        assert!(put(&f.reg,&named_key(6),&named_data("QA saved",&built_in(1)).unwrap()));
        fs::write(f.root.join("WaveBar-Style-01.wbp"),portable_raw("QA file",&encode(&built_in(2)))).unwrap();
        TEST_SOURCE.with(|test|*test.borrow_mut()=Some((f.reg.clone(),f.root.clone())));
        APPS.with(|v|v.borrow_mut().push(App::new()));
        let hwnd=create_panel(HWND::default()).unwrap();
        unsafe{
            let list=GetDlgItem(Some(hwnd),SELECT).unwrap();
            let ids=||{
                let count=send(list,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0 as usize;
                (0..count).map(|i|send(list,CB_GETITEMDATA,WPARAM(i),LPARAM(0)).0 as usize).collect::<Vec<_>>()
            };
            let event=|code:usize|send(hwnd,WM_COMMAND,WPARAM(SELECT as usize|(code<<16)),LPARAM(list.0 as isize));
            assert!(!ids().contains(&1));
            assert_eq!(ids().iter().filter(|s|group_key(**s)==Some("Личный")).copied().collect::<Vec<_>>(),[6,PERSONAL-1]);
            assert_eq!(ids().last(),Some(&CUSTOM));
            let items=targets(list);
            assert_eq!(items.len(),2);
            assert!(items.iter().all(|t|t.slot.is_some_and(|s|group_key(s)==Some("Личный"))));
            // No synthetic header can become the next keyboard item.
            let before=draft_values();
            let selected_before=selected(list).unwrap().1;
            event(CBN_DROPDOWN as usize);
            let at=ids().iter().position(|&id|id==6).unwrap();
            send(list,CB_SETCURSEL,WPARAM(at),LPARAM(0));event(CBN_SELCHANGE as usize);
            event(CBN_SELENDCANCEL as usize);event(CBN_CLOSEUP as usize);
            assert_eq!(selected(list).unwrap().1,selected_before);
            assert_eq!(draft_values(),before);
            // Create a real personal row; it stays inside the same group.
            assert!(create(hwnd,"QA added"));
            assert_eq!(ids().iter().filter(|s|group_key(**s)==Some("Личный")).copied().collect::<Vec<_>>(),[6,7,PERSONAL-1]);
            assert_eq!(ids().last(),Some(&CUSTOM));
            assert_eq!(selected(list).unwrap().1,7);
            assert_eq!(draft_values(),before);
            assert!(targets(list).iter().any(|t|t.slot==Some(7)));
            assert_eq!(combo_text(list,ids().iter().position(|&id|id==7).unwrap()),"QA added");
            // Accept the adjacent real built-in and personal items.
            for id in [ONE_WORD_DARK,6]{
                let at=ids().iter().position(|&v|v==id).unwrap();
                send(list,CB_SETCURSEL,WPARAM(at),LPARAM(0));event(CBN_SELENDOK as usize);
                assert_eq!(selected(list).unwrap().1,id);
            }
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    #[ignore="Uses real visible native dropdown and synthetic profile fixture"]
    fn native_profile_inline_x_and_delete_cancel_keep_original_draft(){
        let f=Fixture::new();
        let name="QA длинный личный профиль 123";
        assert!(put(&f.reg,&named_key(6),&named_data(name,&built_in(2)).unwrap()));
        let raw=portable_raw("QA file, not delete",&encode(&built_in(0)));
        let file=f.root.join("WaveBar-Style-01.wbp");fs::write(&file,&raw).unwrap();
        TEST_SOURCE.with(|test|*test.borrow_mut()=Some((f.reg.clone(),f.root.clone())));
        let mut old=App::new();old.set=built_in(1); // retired old dark style must not be reset
        APPS.with(|v|v.borrow_mut().push(old));
        let hwnd=create_panel(HWND::default()).unwrap();
        struct Close(HWND);impl Drop for Close{fn drop(&mut self){unsafe{let _=DestroyWindow(self.0);}}}
        let _close=Close(hwnd);
        unsafe{
            let combo=GetDlgItem(Some(hwnd),SELECT).unwrap();
            let restore=GetDlgItem(Some(hwnd),MANAGE).unwrap();
            let _=ShowWindow(hwnd,SW_SHOWNOACTIVATE);
            let _=SetWindowPos(hwnd,Some(HWND_TOPMOST),0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE);
            let mut info=COMBOBOXINFO{cbSize:size_of::<COMBOBOXINFO>() as u32,..Default::default()};
            GetComboBoxInfo(combo,&mut info).unwrap();let window=info.hwndList;
            let index=|slot:usize|(0..send(combo,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0 as usize)
                .find(|i|send(combo,CB_GETITEMDATA,WPARAM(*i),LPARAM(0)).0 as usize==slot);
            assert!(index(1).is_none());
            assert_eq!(values().0,built_in(1));assert_eq!(draft_values().0,built_in(1));
            assert!(!IsWindowVisible(restore).as_bool());
            for slot in [0,2,ONE_WORD_DARK,CUSTOM]{assert!(!removable(slot))}
            stage(Field::Offset,265);stage(Field::Weight,0);
            let previous=selected(combo).unwrap().1;let pending=draft_values();
            let click_x=|slot:usize,approve:bool| {
                INLINE_PROBE.with(|v|*v.borrow_mut()=(Some(approve),Vec::new()));
                send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));assert!(IsWindowVisible(window).as_bool());
                let at=index(slot).unwrap();send(window,LB_SETTOPINDEX,WPARAM(at),LPARAM(0));
                crate::settings_window::list_scroll::settle_native_popup_opening(window);
                let mut r=RECT::default();assert_ne!(send(window,LB_GETITEMRECT,WPARAM(at),LPARAM(&mut r as *mut _ as isize)).0,-1);
                let x=r.right-UI_SCALE.with(|v|(19.*v.get()).round() as i32);
                let y=(r.top+r.bottom)/2;
                let pt=LPARAM((x as u16 as u32|(y as u16 as u32)<<16) as isize);
                send(window,WM_MOUSEMOVE,WPARAM(0),pt);send(window,WM_LBUTTONDOWN,WPARAM(1),pt);send(window,WM_LBUTTONUP,WPARAM(0),pt);
                assert_eq!(send(combo,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0,0);
                assert_eq!(draft_values(),pending,"X must not apply the clicked style");
                assert_eq!(selected(combo).unwrap().1,previous);
                INLINE_PROBE.with(|v|{let mut b=v.borrow_mut();b.0=None;std::mem::take(&mut b.1)})
            };
            let prompt=click_x(6,false);assert_eq!(prompt.len(),1);assert!(prompt[0].contains(name));
            assert!(index(6).is_some());
            // The same native path supports Delete on the highlighted item.
            INLINE_PROBE.with(|v|*v.borrow_mut()=(Some(false),Vec::new()));
            send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));assert!(IsWindowVisible(window).as_bool());
            let at=index(6).unwrap();send(combo,WM_KEYDOWN,WPARAM(0x24),LPARAM(0));for _ in 0..at{send(combo,WM_KEYDOWN,WPARAM(0x28),LPARAM(0));} let ci=send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0;let li=send(window,LB_GETCURSEL,WPARAM(0),LPARAM(0)).0;assert!(ci==at as isize || li==at as isize,"Home/Down target {at}, combo {ci}, list {li}");
            send(combo,WM_KEYDOWN,WPARAM(0x2e),LPARAM(0));
            INLINE_PROBE.with(|v|{let mut b=v.borrow_mut();b.0=None;assert_eq!(b.1.len(),1);assert!(b.1[0].contains(name));});
            assert_eq!(draft_values(),pending);assert_eq!(selected(combo).unwrap().1,previous);
            let prompt=click_x(6,true);assert_eq!(prompt.len(),1);assert!(index(6).is_none());
            let prompt=click_x(PERSONAL-1,true);assert_eq!(prompt.len(),1);assert!(index(PERSONAL-1).is_none());
            assert_eq!(fs::read(&file).unwrap(),raw);assert!(IsWindowVisible(restore).as_bool());
            // Independent restore action remains reachable after hiding.
            click_with(hwnd,|_,it|it.iter().position(|t|t.action==Action::Restore),|_,_|true,|_,_|panic!());
            assert!(index(PERSONAL-1).is_some());assert_eq!(draft_values(),pending);assert!(!IsWindowVisible(restore).as_bool());
            // Existing real finder EDIT remains a native input field, including
            // focus, caret selection and a standard non-committing cue banner.
            finder::open(hwnd,true);
            let edit=GetDlgItem(Some(hwnd),7310).unwrap();
            assert_eq!(GetFocus(),edit);
            assert_eq!(GetWindowLongW(edit,GWL_STYLE) as u32&WS_BORDER.0,0);
            let mut outer=RECT::default();let mut client=RECT::default();
            GetWindowRect(edit,&mut outer).unwrap();GetClientRect(edit,&mut client).unwrap();
            assert!(client.right<outer.right-outer.left&&client.bottom<outer.bottom-outer.top);
            let mut hint=[0u16;80];assert_ne!(send(edit,0x1502,WPARAM(hint.as_mut_ptr() as usize),LPARAM(hint.len() as isize)).0,0);
            let end=hint.iter().position(|&n|n==0).unwrap_or(hint.len());
            assert_eq!(String::from_utf16_lossy(&hint[..end]),loc::tr("Имя профиля"));
            SetWindowTextW(edit,w!("ABCD")).unwrap();
            send(edit,0xb1,WPARAM(1),LPARAM(3)); // EM_SETSEL
            send(edit,WM_CHAR,WPARAM('x' as usize),LPARAM(0));
            assert_eq!(window_text(edit),"AxD");
            finder::close(hwnd);assert_eq!(draft_values(),pending);
            assert!(index(6).is_none());
        }
    }


    #[test]
    #[ignore="Synthetic real profile dropdown visual regression"]
    fn native_profile_separator_mouse_selection_mask(){
     let f=Fixture::new();
     assert!(put(&f.reg,&named_key(6),&named_data("QA Standard replacement",&built_in(0)).unwrap()));
     assert!(put(&f.reg,&named_key(7),&named_data("QA long personal profile",&built_in(2)).unwrap()));
     fs::write(f.root.join("WaveBar-Style-01.wbp"),portable_raw("QA file",&encode(&built_in(0)))).unwrap();
     TEST_SOURCE.with(|test|*test.borrow_mut()=Some((f.reg.clone(),f.root.clone())));
     APPS.with(|v|v.borrow_mut().push(App::new()));
     let hwnd=create_panel(HWND::default()).unwrap();
     struct Close(HWND);impl Drop for Close{fn drop(&mut self){unsafe{let _=DestroyWindow(self.0);}}}let _close=Close(hwnd);
     let dir=PathBuf::from(std::env::var_os("WAVEBAR_QA_PROFILE_HOVER_DIR").unwrap());assert!(dir.is_dir());
     let full=std::env::var_os("WAVEBAR_QA_PROFILE_HOVER_FULL").is_some();
     unsafe{
      let combo=GetDlgItem(Some(hwnd),SELECT).unwrap();let _=ShowWindow(hwnd,SW_SHOWNOACTIVATE);
      let mut info=COMBOBOXINFO{cbSize:size_of::<COMBOBOXINFO>() as u32,..Default::default()};GetComboBoxInfo(combo,&mut info).unwrap();let list=info.hwndList;
      let at=|id|(0..send(combo,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0 as usize).find(|i|send(combo,CB_GETITEMDATA,WPARAM(*i),LPARAM(0)).0 as usize==id).unwrap();
      let original_font=send(combo,WM_GETFONT,WPARAM(0),LPARAM(0));let old_scale=UI_SCALE.with(|v|v.get());
      for theme in if full{appearance::UI_THEMES.iter().map(|&(id,_)|id).chain(std::iter::once(4)).collect()}else{vec![1]}{
       APPS.with(|a|a.borrow_mut().last_mut().unwrap().set.ui_theme=theme);display_theme(theme);
       for scale in if full{vec![1.0f32,1.25,1.5,2.0]}else{vec![1.0f32]}{
        UI_SCALE.with(|v|v.set(scale));let px=|n:f32|(n*scale).round() as i32;
        let font=make_font(px(16.),400,design::family());send(combo,WM_SETFONT,WPARAM(font.0 as usize),LPARAM(0));send(combo,CB_SETITEMHEIGHT,WPARAM(0),LPARAM(px(32.) as isize));send(combo,CB_SETITEMHEIGHT,WPARAM(usize::MAX),LPARAM(px(40.) as isize));let _=SetWindowPos(combo,Some(HWND_TOP),px(12.),px(10.),px(300.),px(290.),SWP_NOACTIVATE);
        for target in [6,CUSTOM]{let row=at(target);
          let capture=|sel:usize,pointer:i32,tag:&str|{
           send(combo,CB_SETCURSEL,WPARAM(at(sel)),LPARAM(0));send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));assert!(IsWindowVisible(list).as_bool());send(list,LB_SETTOPINDEX,WPARAM(row.saturating_sub(1)),LPARAM(0));crate::settings_window::list_scroll::settle_native_popup_opening(list);
           let mut rr=RECT::default();assert_ne!(send(list,LB_GETITEMRECT,WPARAM(row),LPARAM(&mut rr as *mut _ as isize)).0,-1);let mut r=RECT::default();GetWindowRect(list,&mut r).unwrap();let(w,h)=(r.right-r.left,r.bottom-r.top);assert!(rr.top>=0&&rr.bottom<=h&&rr.right<=w);
           if pointer!=0{
            let x=if pointer==2{rr.right-px(19.)}else{rr.left+px(65.)};let y=(rr.top+rr.bottom)/2;
            let move_to=|y:i32|{send(list,WM_MOUSEMOVE,WPARAM(0),LPARAM((x as u16 as u32|(y as u16 as u32)<<16) as isize));};
            move_to(y);
            if pointer>=3{move_to(y-(rr.bottom-rr.top));}
            if pointer==4{send(list,0x02a3,WPARAM(0),LPARAM(0));} // WM_MOUSELEAVE, same tile cache
           }
           let surface=Surface::new(w,h).unwrap();send(list,WM_PRINTCLIENT,WPARAM(surface.dc.0 as usize),LPARAM(4));let _=GdiFlush();let mut b=Buf::new(w,h,0);let bg=ui_palette().bg;for(i,v)in b.px.iter_mut().enumerate(){let raw=*surface.bits.add(i);let inv=255-(raw>>24);let channel=|shift:u32,back:u8|(((raw>>shift)&255)+(back as u32*inv+127)/255).min(255);*v=0xff000000|(channel(16,bg.0)<<16)|(channel(8,bg.1)<<8)|channel(0,bg.2);}
           crate::app_tests::save(dir.join(format!("profile-hover-{theme}-{}-{target}-{tag}.bmp",(scale*100.) as u32)),&b);
           let rows=(rr.top..rr.bottom).flat_map(|y|b.px[(y*w+rr.left)as usize..(y*w+rr.right)as usize].iter().copied()).collect::<Vec<_>>();let rw=(rr.right-rr.left)as usize;let rh=(rr.bottom-rr.top)as usize;send(combo,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0));assert_eq!(send(combo,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0,0);(rows,rw,rh)
          };
          let (idle,w,h)=capture(0,0,"idle");let (hover,ww,hh)=capture(0,1,"hover");assert_eq!((w,h),(ww,hh));let(selected,ww,hh)=capture(target,0,"selected");assert_eq!((w,h),(ww,hh));let(xhot,_,_)=capture(target,if target==6{2}else{1},"xhot");
          let prev=send(combo,CB_GETITEMDATA,WPARAM(row-1),LPARAM(0)).0 as usize;
          let (prev_sel,_,_)=capture(prev,0,"previous-selected");
          let (prev_hot,_,_)=capture(0,3,"previous-hover");
          let (restored,_,_)=capture(0,4,"mouseleave");
          let p=ui_palette();let rgb=|(r,g,b):Rgb|0xff000000u32|(u32::from(r)<<16)|(u32::from(g)<<8)|u32::from(b);
          let surface=rgb(list_scroll::surface_color(p));let rule=rgb(mix(p.surface,p.muted,0.28));
          let right=w as i32-px(2.);
          let pill=design::profile_pill(RECT{left:0,top:0,right,bottom:h as i32});
          let mut mask=Buf::new(w as i32,h as i32,0);
          mask.fill_rr(pill.left,pill.top,pill.right-pill.left,pill.bottom-pill.top,px(8.) as f32,(255,255,255),255);
          for y in 0..h{for x in 0..w{
           let i=y*w+x;
           let on_rule=y<px(1.) as usize && (px(9.)..right-px(36.)).contains(&(x as i32));
           if on_rule{
            assert_eq!(idle[i],rule,"unrelated group boundary must stay visible");
            assert_eq!(restored[i],rule,"mouseleave must restore a cached boundary");
            assert_eq!(prev_sel[i],surface,"no rule below a selected row");
            assert_eq!(prev_hot[i],surface,"no cached rule below a hovered row");
           }
           if mask.px[i]>>24==0{
            let expected=if on_rule{surface}else{idle[i]};
            for active in [&hover,&selected,&xhot]{assert_eq!(active[i],expected,"ink outside rounded profile at ({x},{y}), theme={theme} scale={scale} row={target}");}
           }
          }}
        }
        send(combo,WM_SETFONT,WPARAM(original_font.0 as usize),LPARAM(0));del_font(font);
       }
      }UI_SCALE.with(|v|v.set(old_scale));
     }
    }

}