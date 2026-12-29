//! Remove a private WaveBar import by its stable family ID, never by the selected row or a path.
use super::*;

pub(super) fn selector()->Option<HWND>{
    PANEL.with(|state|state.try_borrow().ok()?.as_ref()?.bindings.iter()
        .find(|b|b.field==Field::Font).map(|b|b.hwnd))
}

// Only the font selector uses ID + 1; regular and bundled faces are below the private range.
pub(super) fn from_item(data:isize)->Option<u32>{
    let id=u32::try_from(data.checked_sub(1)?).ok()?;
    (0x4000_0000..0x8000_0000).contains(&id).then_some(id)
}
fn surviving_index<T>(pending:Option<u32>,after:&[(u32,T)])->Option<i32>{
    let id=pending?;
    after.iter().position(|e|e.0==id).and_then(|i|i.try_into().ok())
}
unsafe fn focus_selector(owner:HWND){
    if GetForegroundWindow()!=owner{return}
    if let Some(ctrl)=selector().filter(|h|IsWindowVisible(*h).as_bool()){
        let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(ctrl));
    }
}
pub(super) unsafe fn request(combo:HWND,id:u32){
    if selector()!=Some(combo) || send(combo,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0==0{return}
    let Ok(owner)=GetParent(combo)else{return};
    // Escape first: merely hovering/pressing X on another row must never stage or apply it.
    send(combo,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0));
    if send(combo,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0!=0 || selector()!=Some(combo){return}
    let names=text_fonts::removal_names(id);
    #[cfg(test)] let names=tests::fixture_name(id).unwrap_or(names);
    if names.is_empty(){return}
    let prompt=format!("{}\n\n{}\n\n{}",loc::tr("Удалить из WaveBar?"),names,loc::tr("Удаляется только импортированная копия из WaveBar."));
    #[cfg(test)] if tests::record_cancellation(id,&prompt){focus_selector(owner);return}
    if popup::ask(owner,DISPLAY_RELEASE_NAME,&prompt,false)!=IDYES{focus_selector(owner);return}
    // Cancel a stale confirmation if the file/family group changed in the meantime.
    if text_fonts::removal_names(id)!=names{focus_selector(owner);return}
    let before=text_fonts::catalog();
    let pending=PANEL.with(|state|{let state=state.borrow();let p=state.as_ref()?;
        let i=usize::try_from(p.draft.value(Field::Font,&p.monitor)?).ok()?;
        before.get(i).map(|f|f.0)
    });
    let result=text_fonts::remove(id);
    let after=text_fonts::catalog();
    if before.as_ref()!=after.as_ref(){
        with_all(|a|{
            if text_fonts::sanitize(a.set.text_font)!=a.set.text_font {
                a.set.text_font=text_fonts::sanitize(22);
                #[cfg(not(test))] set_dword(SKEY,"TextFont",a.set.text_font);
                a.invalidate();
                a.place();
            }
        });
        // Draft values are row indices. Rebase a surviving private/bundled choice on its ID
        // after removing another family, including multi-face TTC/OTC imports.
        PANEL.with(|state|if let Some(p)=state.borrow_mut().as_mut(){p.clear_font_choice()});
        rebuild();
        if let Some(i)=surviving_index(pending,&after){
            stage(Field::Font,i);
            restart_preview(Some(0));
            refresh();
        }
    }
    if let Err(msg)=result{message(owner,&msg)}
    focus_selector(owner);
}

#[cfg(test)]
mod tests{
    use super::*;
    const FIXTURE_ID:u32=0x4567_89ab;
    thread_local!{static PROBE:RefCell<Option<Vec<String>>>=const{RefCell::new(None)};}
    pub(super) fn fixture_name(id:u32)->Option<String>{
        (id==FIXTURE_ID && PROBE.with(|v|v.borrow().is_some())).then(||"QA private font".to_owned())
    }
    pub(super) fn record_cancellation(id:u32,prompt:&str)->bool{
        if id!=FIXTURE_ID{return false}
        PROBE.with(|v|{let mut p=v.borrow_mut();let Some(out)=p.as_mut()else{return false};
            out.push(prompt.to_owned());true})
    }
    #[test]
    fn only_real_private_id_range_and_surviving_pending_font(){
        for value in [-1,0,1,2,23,35,0x4000_0000]{assert_eq!(from_item(value),None);}
        assert_eq!(from_item(0x4000_0001),Some(0x4000_0000));
        assert_eq!(from_item(FIXTURE_ID as isize+1),Some(FIXTURE_ID));
        let original=[(0,"Auto"),(22,"Rubik"),(0x4000_001a,"A"),(FIXTURE_ID,"B")];
        let survivors=[original[0],original[1],original[3]];
        assert_eq!(surviving_index(Some(FIXTURE_ID),&original),Some(3));
        assert_eq!(surviving_index(Some(FIXTURE_ID),&survivors),Some(2));
        assert_eq!(surviving_index(Some(22),&survivors),Some(1));
        assert_eq!(surviving_index(Some(original[2].0),&survivors),None);
        assert_eq!(surviving_index(None,&survivors),None);
    }

    #[test]
    #[ignore="Global catalog integration; requires a fresh dedicated LOCALAPPDATA and QA marker"]
    fn imported_selection_raster_and_removal_transaction() {
        let local=std::path::PathBuf::from(std::env::var_os("WAVEBAR_QA_FONT_LOCAL").expect("explicit fresh QA root"));
        assert_eq!(local,std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()));
        assert_eq!(std::fs::read_to_string(local.join("font-retention.qa")).unwrap(),"WaveBar font QA only");
        let store=local.join("WaveBar").join("Fonts");
        assert_eq!(crate::storage::root().join("Fonts"),store);
        assert!(!store.exists(),"refusing to alter an existing font catalog");
        let fixture=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("res/fonts/ibmplexmono");
        let regular=fixture.join("IBMPlexMono-Regular.ttf");let bold=fixture.join("IBMPlexMono-Bold.ttf");
        let originals=text_fonts::catalog();
        let id=text_fonts::import(&regular).expect("native private regular face");
        assert!((0x40000000..0x80000000).contains(&id));
        assert_eq!(text_fonts::import(&bold).expect("native private alternate weight"),id);
        let before=text_fonts::catalog();
        assert_eq!(before.iter().filter(|v|v.0==id).count(),1,"one family, two files");
        let index=text_fonts::index(id);assert_eq!(before[index].0,id);
        let mut settings=Settings::default();
        assert!(Field::Font.write(&mut settings,&mut false,index as i32).is_some());
        assert_eq!(Field::Font.value(&settings,false),index as i32);
        assert_eq!(settings.text_font,id);
        assert_eq!(text_fonts::face(id).as_ref(),"IBM Plex Mono");
        let mut app=App::new();app.set=settings;app.snap.has_session=true;
        app.snap.title="Private font 123".into();app.snap.artist="Пример / 中文".into();
        app.render_card();
        assert!(app.card_buf.as_ref().unwrap().px.iter().any(|&v|v!=0),"private font rendered");
        let text=text_fonts::face(id);
        let text_fonts::FontName::Imported(ref name)=text else{panic!("selected name must be owned")};
        let weak=std::sync::Arc::downgrade(name);
        let pending=Some(id);
        text_fonts::remove(id).unwrap();
        let after=text_fonts::catalog();
        assert_eq!(after.as_ref(),originals.as_ref());
        assert!(surviving_index(pending,&after).is_none());
        assert_eq!(text_fonts::sanitize(id),0);
        // Same immutable selection/fallback mechanism used by the remove UI.
        app.set.text_font=text_fonts::sanitize(22);app.invalidate();app.render_card();
        assert_ne!(app.set.text_font,id);
        assert_eq!(text.as_ref(),"IBM Plex Mono","old snapshots remain valid");
        assert!(weak.upgrade().is_some());
        drop(app);drop(before);drop(text);
        assert!(weak.upgrade().is_none(),"public consumers released retired name");
        assert!(std::fs::read_dir(&store).unwrap().next().is_none());
        assert_eq!(text_fonts::import(&regular).unwrap(),id,"persisted ID stable");
        text_fonts::remove(id).unwrap();
    }

    #[test]
    #[ignore="Uses a visible native test dropdown; no files are imported or removed"]
    fn native_font_inline_mouse_and_delete_target_row_without_applying_it(){unsafe{
        let owner=create_panel(HWND::default()).unwrap();
        struct Close(HWND);impl Drop for Close{fn drop(&mut self){unsafe{let _=DestroyWindow(self.0);} PROBE.with(|v|v.borrow_mut().take());}}
        let _close=Close(owner);
        transition::switch(2);
        let combo=selector().unwrap();let _=ShowWindow(owner,SW_SHOWNOACTIVATE);
        let mut info=COMBOBOXINFO{cbSize:size_of::<COMBOBOXINFO>() as u32,..Default::default()};
        GetComboBoxInfo(combo,&mut info).unwrap();let list=info.hwndList;
        assert!(GetDlgItem(Some(owner),7140).is_err(),"no duplicate Remove button");
        let text=HSTRING::from("QA private font");let at=send(combo,CB_ADDSTRING,WPARAM(0),LPARAM(text.as_ptr() as isize)).0;
        assert!(at>=0);send(combo,CB_SETITEMDATA,WPARAM(at as usize),LPARAM(FIXTURE_ID as isize+1));
        let old=send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0;
        stage(Field::Offset,265);let pending=draft_values();
        PROBE.with(|v|*v.borrow_mut()=Some(Vec::new()));
        for keyboard in [false,true]{
            send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));assert!(IsWindowVisible(list).as_bool());
            send(list,LB_SETTOPINDEX,WPARAM(at as usize),LPARAM(0));
            list_scroll::settle_native_popup_opening(list);
            if keyboard{
                send(combo,WM_KEYDOWN,WPARAM(0x23),LPARAM(0)); // End
                send(combo,WM_KEYDOWN,WPARAM(0x2e),LPARAM(0)); // Delete
            }else{
                let mut row=RECT::default();assert_ne!(send(list,LB_GETITEMRECT,WPARAM(at as usize),LPARAM(&mut row as *mut _ as isize)).0,-1);
                let x=row.right-UI_SCALE.with(|v|(19.*v.get()).round() as i32);let y=(row.top+row.bottom)/2;
                let pt=LPARAM((x as u16 as u32|(y as u16 as u32)<<16) as isize);
                for (msg,w) in [(WM_MOUSEMOVE,0),(WM_LBUTTONDOWN,1),(WM_LBUTTONUP,0)]{send(list,msg,WPARAM(w),pt);}
            }
            assert_eq!(send(combo,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0,0);
            assert_eq!(send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,old);
            assert_eq!(draft_values(),pending,"an X must not select the clicked face");
        }
        let prompts=PROBE.with(|v|v.borrow_mut().take().unwrap());
        assert_eq!(prompts.len(),2);assert!(prompts.iter().all(|p|p.contains("QA private font")));
    }}
}
