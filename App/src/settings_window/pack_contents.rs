//! An informational line in the existing model-settings note. No catalog I/O,
//! draft changes, status updates or downloads take place here.
use super::*;

pub(super) const NOTE:i32=7149;
pub(super) const NORMAL_Y:i32=181;
pub(super) const NORMAL_H:i32=54;
const COMPACT_Y:i32=175;
const COMPACT_H:i32=74;
pub(super) const MODEL_NOTE:&str="Загруженные модели хранятся на этом компьютере.";
pub(super) const NETWORK_NOTE:&str="MyMemory используется, если локальный перевод недоступен. Фрагменты текста песни из сети отправляются в MyMemory через интернет. Импортированные файлы не отправляются. Отключите резерв для полностью офлайн-перевода или при нестабильном интернете. Без сети резерв пропускается.";
const CONTENTS:&str="Языки пакета: {sources} → {target}";
const UNAVAILABLE:&str="Для этого языка подходящего пакета до 500 МБ нет.";

fn language(ui:u32,code:&str)->String{
    let key=match code{"en"=>"английский","ja"=>"японский","ru"=>"русский","zh"=>"упрощённый китайский",
        "uk"=>"украинский","pl"=>"польский","de"=>"немецкий","es"=>"испанский","fr"=>"французский",
        _=>return code.to_ascii_uppercase()};
    loc::local(ui,key).to_owned()
}
fn text_for(mut s:Settings,d:&draft::Draft,ui:u32)->String{
    let note=loc::local(ui,MODEL_NOTE);
    if s.translation_pack.unwrap_or(1)!=1{return note.to_owned();}
    // Apply's existing rule for the draft, without persisting it. A committed
    // "follow interface" pack remains pinned when only the UI language changes.
    draft::accept_preparation_choice(&mut s,d.value(Field::TranslateMode,"").is_some(),
        d.value(Field::TranslationPack,"").is_some(),d.value(Field::TranslateTarget,"").is_some());
    let target=s.translation_pack_target.unwrap_or_else(||lyrics::translate::target_for_app(s.translation.target,s.lang));
    let line=if let Some((to,sources))=lyrics::translate::priority_pack_languages(target){
        let separator=if loc::resolve(ui)==6{"、"}else{", "};
        let sources=sources.iter().map(|s|language(ui,s)).collect::<Vec<_>>().join(separator);
        loc::local(ui,CONTENTS).replace("{sources}",&sources).replace("{target}",&language(ui,to))
    }else{loc::local(ui,UNAVAILABLE).to_owned()};
    format!("{line}\n{note}")
}
pub(super) unsafe fn refresh(panel:&mut Panel,s:Settings){
    let text=text_for(s,&panel.draft,loc::current());
    let Some(b)=panel.bounds.iter_mut().find(|b|b.id==NOTE)else{return;};
    let (page_y,height)=if s.translation_pack.unwrap_or(1)==1{(COMPACT_Y,COMPACT_H)}else{(NORMAL_Y,NORMAL_H)};
    let ctrl=b.hwnd;
    if b.h!=height {
        // Use the existing empty padding around this label, no neighbour moves.
        // Store the new bounds so subsequent DPI/resize uses the same layout.
        b.y=BODY_Y+page_position(MODELS_PAGE as usize,page_y).1;b.h=height;
        let (x,y,w)=(b.x,b.y,b.w);
        let _=SetWindowPos(ctrl,None,panel.inset+panel.px(x),panel.px(y),panel.px(w),panel.px(height),
            SWP_NOZORDER|SWP_NOACTIVATE);
    }
    if window_text(ctrl)!=text{let _=SetWindowTextW(ctrl,&HSTRING::from(text));}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn translation_tab_shows_planned_languages_before_apply(){
        let hwnd=create_panel(HWND::default()).unwrap();
        unsafe {
            // Enter the real Translation group, then dispatch the normal Win32
            // selection notification. Do not Apply: no registry writes/helper.
            let nav=GetDlgItem(Some(hwnd),GROUP_START+page_group(TRANSLATION) as i32).unwrap();
            send(nav,BM_CLICK,WPARAM(0),LPARAM(0));
            send(GetDlgItem(Some(hwnd),100+MODELS_PAGE as i32).unwrap(),BM_CLICK,WPARAM(0),LPARAM(0));
            let select=|field:Field,index:usize|{
                let ctrl=PANEL.with(|state|state.borrow().as_ref().unwrap().bindings.iter()
                    .find(|b|b.field==field).unwrap().hwnd);
                send(ctrl,CB_SETCURSEL,WPARAM(index),LPARAM(0));
                send(hwnd,WM_COMMAND,WPARAM((GetDlgCtrlID(ctrl) as usize)|((CBN_SELENDOK as usize)<<16)),LPARAM(ctrl.0 as isize));
            };
            let note=GetDlgItem(Some(hwnd),NOTE).unwrap();
            assert!(GetWindowLongW(note,GWL_STYLE) as u32 & WS_VISIBLE.0!=0);
            let before=values().0;
            transition::switch(TRANSLATION);
            select(Field::TranslateMode,1);
            transition::switch(MODELS_PAGE);
            select(Field::TranslationPack,1);
            transition::switch(TRANSLATION);
            select(Field::TranslateTarget,0); // target Russian
            transition::switch(MODELS_PAGE);
            let ui=loc::current();
            let ru=loc::local(ui,CONTENTS).replace("{sources}",&["en","ja"].map(|s|language(ui,s)).join(if ui==6{"、"}else{", "})).replace("{target}",&language(ui,"ru"));
            let check_geometry=|compact:bool| {
                let rect=|h|{let mut b=RECT::default();GetWindowRect(h,&mut b).unwrap();b};
                let (combo,scale)=PANEL.with(|state|{let p=state.borrow();let p=p.as_ref().unwrap();
                    (p.bindings.iter().find(|b|b.field==Field::TranslationPack).unwrap().hwnd,p.scale)});
                let note=rect(note);let below=rect(GetDlgItem(Some(hwnd),full_download::BUTTON).unwrap());
                assert!(rect(combo).bottom<=note.top && note.bottom<=below.top,"overlapping controls");
                assert_eq!(note.bottom-note.top,((if compact{COMPACT_H}else{NORMAL_H}) as f32*scale).round() as i32);
            };
            check_geometry(true);
            let text=window_text(note);
            assert_eq!(text.lines().next(),Some(ru.as_str()));
            assert!(text.contains(loc::local(ui,MODEL_NOTE)));
            transition::switch(TRANSLATION);
            select(Field::TranslateTarget,1); // target English
            transition::switch(MODELS_PAGE);
            let text=window_text(note);let top=text.lines().next().unwrap();
            assert!(["ja","ru","zh","en"].iter().all(|s|top.contains(&language(ui,s))));
            assert_ne!(top,ru);
            for preset in [2,0] {
                select(Field::TranslationPack,preset);
                check_geometry(false);
                assert_eq!(window_text(note),loc::local(ui,MODEL_NOTE),"no list for the other presets");
            }
            assert_eq!(values().0,before,"preview must never apply a setting");
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]fn non_mutating_preview_respects_pinned_target_and_unavailable_plan(){
        let mut s=Settings::default();s.lang=1;s.translation.target=lyrics::translate::FOLLOW_APP;
        s.translation_pack=Some(1);s.translation_pack_target=Some(0);
        let d=draft::Draft::default();
        assert_eq!(text_for(s,&d,2).lines().next(),Some("Языки пакета: английский, японский → русский"));
        s.translation_pack_target=Some(7); // unsupported id never claims a download
        assert_eq!(text_for(s,&d,2).lines().next(),Some(UNAVAILABLE));
    }

    #[test]fn every_note_fits_existing_control_with_all_targets_and_interface_languages(){
        unsafe {
            let frame=Surface::new(1,1).unwrap();
            let d=draft::Draft::default();
            for ui in [1,2,3,4,5,6,8,9] {
                for &target in lyrics::translate::IDS {
                    let mut s=Settings::default();s.translation_pack=Some(1);s.translation_pack_target=Some(target);
                    let text=text_for(s,&d,ui);
                    assert!(!text.contains(['{','}']));assert!(text.lines().count()>=2);
                    // Match design::note's smallest permitted text and GDI word-wrap,
                    // using the view's Chinese face rather than the test OS language.
                    for scale in [0.65f32,0.70,1.0,1.25,1.50,2.] {
                        let px=|n:i32|(n as f32*scale).round() as i32;
                        let f=make_font(px(12).max(8)*MASK_SCALE,400,if ui==6{"Microsoft YaHei UI"}else{text_fonts::fixed_face(22)});
                        let old=SelectObject(frame.dc,HGDIOBJ(f.0));let mut wide:Vec<_>=text.encode_utf16().collect();
                        let mut rc=RECT{right:px(COLUMN)*MASK_SCALE,..RECT::default()};
                        DrawTextW(frame.dc,&mut wide,&mut rc,DT_WORDBREAK|DT_NOPREFIX|DT_CALCRECT);
                        SelectObject(frame.dc,old);del_font(f);
                        assert!(rc.bottom>0 && rc.bottom<=px(COMPACT_H)*MASK_SCALE && rc.right<=px(COLUMN)*MASK_SCALE,
                            "clipped compact note, ui={ui} target={target} scale={scale}: {rc:?}");
                    }
                }
            }
        }
    }
}
