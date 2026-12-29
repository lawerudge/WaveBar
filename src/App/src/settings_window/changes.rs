//! Review pending settings without applying them. The real widget is not an edit target.
use super::*;

pub(super) const GO:i32=7391;
pub(super) const UNDO:i32=7392;
const TITLE:i32=7393;

pub(super) fn build(p:&mut Panel){
    p.diff_text.clear();
    p.diff_keys.clear();
    p.raw_control("STATIC","Изменено параметров",TITLE,LEFT,BODY_Y,COLUMN,28,0);
    p.diff=p.raw_control("LISTBOX","Изменения",DIFF,LEFT,BODY_Y+39,CONTENT_RIGHT-LEFT,306,
        WS_TABSTOP.0|WS_VSCROLL.0|WS_BORDER.0|LBS_NOTIFY as u32|LBS_NOINTEGRALHEIGHT as u32|LBS_OWNERDRAWFIXED as u32|LBS_HASSTRINGS as u32);
    let buttons=WS_TABSTOP.0|BS_OWNERDRAW as u32;
    p.raw_control("BUTTON","Перейти к настройке",GO,LEFT,BODY_Y+362,231,37,buttons);
    p.raw_control("BUTTON","Отменить это изменение",UNDO,LEFT+244,BODY_Y+362,266,37,buttons);
}
// A native list keeps keyboard/UIA selection. Draw only the rows: on a
// dark Win32 surface the default unfocused selection can be white on white.
pub(super) unsafe fn row(item:&DrawItem){
    let p=ui_palette();let surface=list_scroll::surface_color(p);
    let selected=item.state&1!=0;
    let bg=if selected{mix(surface,p.accent,if p.light{0.16}else{0.18})}else{surface};
    fill(item.dc,item.rect,bg);
    if item.item_id==u32::MAX{return}
    let id=WPARAM(item.item_id as usize);
    let n=send(item.hwnd,LB_GETTEXTLEN,id,LPARAM(0)).0;
    if !(0..=32767).contains(&n){return}
    let mut buf=vec![0u16;n as usize+1];
    let len=send(item.hwnd,LB_GETTEXT,id,LPARAM(buf.as_mut_ptr() as isize)).0;
    if len<0 || len>n{return}
    let text=String::from_utf16_lossy(&buf[..len as usize]);
    let px=|n:f32|UI_SCALE.with(|v|(n*v.get()).round() as i32);
    if selected{
        fill(item.dc,RECT{left:item.rect.left+px(2.),right:item.rect.left+px(4.).max(2),
            top:item.rect.top+px(5.),bottom:item.rect.bottom-px(5.)},p.accent);
    }
    let h=HGDIOBJ(send(item.hwnd,WM_GETFONT,WPARAM(0),LPARAM(0)).0 as *mut c_void);
    let old=SelectObject(item.dc,h);
    label_dc(item.dc,&text,RECT{left:item.rect.left+px(13.),right:item.rect.right-px(8.),..item.rect},
        p.text,DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS|DT_NOPREFIX);
    SelectObject(item.dc,old);
}
pub(super) unsafe fn show(p:&Panel,b:&mut layout::Batch){
    for id in [TITLE,DIFF,GO,UNDO]{
        if let Ok(h)=GetDlgItem(Some(p.hwnd),id){b.show(h,p.diff_open && !p.expanded_card);}
    }
}
unsafe fn index(list:HWND)->Option<usize>{usize::try_from(send(list,LB_GETCURSEL,WPARAM(0),LPARAM(0)).0).ok()}
pub(super) unsafe fn sync(p:&mut Panel){
    let height=p.px(33).max(17) as isize;
    if send(p.diff,LB_GETITEMHEIGHT,WPARAM(0),LPARAM(0)).0!=height{
        send(p.diff,LB_SETITEMHEIGHT,WPARAM(0),LPARAM(height));
    }
    let summary=p.draft.summary();
    if p.diff_text==summary && p.draft.same_ids(&p.diff_keys) { return; }
    let previous=index(p.diff).unwrap_or(0);
    let selected=p.diff_keys.get(previous).cloned();
    let top=send(p.diff,LB_GETTOPINDEX,WPARAM(0),LPARAM(0)).0.max(0) as usize;
    // Do not toggle WM_SETREDRAW here: Win32 can unhide the list outside review.
    send(p.diff,LB_RESETCONTENT,WPARAM(0),LPARAM(0));
    p.diff_keys.clear();
    let add=|s:&str|{let h=HSTRING::from(s);send(p.diff,LB_ADDSTRING,WPARAM(0),LPARAM(h.as_ptr() as isize)).0};
    for (key,s) in p.draft.entries(){
        let line=s.replace("\r\n","    ");
        if add(&line)>=0{p.diff_keys.push(key);}
    }
    if p.diff_keys.is_empty(){add(loc::tr("Нет изменений"));}else{
        let at=selected.and_then(|key|p.diff_keys.iter().position(|k|*k==key)).unwrap_or_else(||previous.min(p.diff_keys.len()-1));
        send(p.diff,LB_SETCURSEL,WPARAM(at),LPARAM(0));
        send(p.diff,LB_SETTOPINDEX,WPARAM(top.min(at)),LPARAM(0));
    }
    for id in [GO,UNDO]{if let Ok(h)=GetDlgItem(Some(p.hwnd),id){enable(h,!p.diff_keys.is_empty());}}
    p.diff_text=summary;
    let _=InvalidateRect(Some(p.hwnd),None,false);
}

fn target(p:&Panel,f:Field)->Option<(u32,HWND,HWND)>{
    if let Some(b)=p.bindings.iter().find(|b|b.field==f){
        let h=b.choices.iter().find(|(_,v)|*v==b.value).map_or(b.hwnd,|v|v.0);
        let marker=if !b.caption.0.is_null(){b.caption}else{b.hwnd};
        return Some((b.page as u32,h,marker));
    }
    let (page,id)=match f{
        Field::Cover=>return target(p,Field::Shape),Field::Size=>(2,TEXT_SLIDER),Field::X=>(MONITORS,7100),
        // Vertical placement is adjustable via drag/reset, not a dedicated edit.
        Field::Y=>(MONITORS,218),Field::Offset=>(TIMING,7101),Field::SongOffset=>(TIMING,SONG_EDIT),
        Field::TextRgb=>(2,COLOR_TEXT),Field::StartColor=>(4,COLOR_START),Field::EndColor=>(4,COLOR_END),
        Field::LineRgb=>(KARAOKE,COLOR_LINE),Field::WordRgb=>(KARAOKE,COLOR_WORD),
        Field::TextGlowRgb=>(KARAOKE,COLOR_GLOW),Field::GradientFirst=>(2,COLOR_GRADIENT_FIRST),Field::GradientLast=>(2,COLOR_GRADIENT_LAST),_=>return None,
    };
    unsafe{let h=GetDlgItem(Some(p.hwnd),id).ok()?;Some((page,h,h))}
}

pub(super) unsafe fn command(owner:HWND,id:i32,event:usize)->bool{
    if id==DIFF && event!=LBN_DBLCLK as usize {return true;}
    if !matches!(id,DIFF|GO|UNDO) {return false;}
    if id!=DIFF && event!=0 {return true;}
    let selected=PANEL.with(|v|{let v=v.try_borrow().ok()?;let p=v.as_ref()?;
        if !p.diff_open{return None;}
        p.diff_keys.get(index(p.diff)?).cloned()
    });
    let Some(key)=selected else{return true;};
    if id==UNDO{
        let base=values().0;
        let changed=PANEL.with(|v|v.borrow_mut().as_mut().is_some_and(|p|p.draft.remove(&key,base)));
        if changed{refresh();transition::repaint(owner);}
    }else{
        let next=PANEL.with(|v|{
            let v=v.borrow();let p=v.as_ref()?;
            // A navigation click must not switch the user's active display.
            if key.monitor.as_deref().is_some_and(|m|m!=p.monitor && !p.all_monitors) {
                return Some((MONITORS,GetDlgItem(Some(owner),MONITOR).ok()?));
            }
            target(p,key.field).map(|(page,h,_)|(page,h))
        });
        if let Some((page,h))=next{finder::visit(owner,page,true,h);}
    }
    true
}

pub(super) unsafe fn paint_marks(p:&Panel,dc:HDC){
    if p.diff_open||p.draft.is_empty(){return}
    let col=ui_palette().accent;
    for field in p.draft.fields_for(&p.monitor){
        let Some((page,_,mark))=target(p,field) else{continue};
        if page!=p.page || !IsWindowVisible(mark).as_bool(){continue}
        let mut r=RECT::default();if GetWindowRect(mark,&mut r).is_err(){continue}
        let mut pt=POINT{x:r.left,y:r.top+(r.bottom-r.top)/2};
        if !ScreenToClient(p.hwnd,&mut pt).as_bool(){continue}
        // In the row gutter, not inside text, icons, child or focus bounds.
        let d=p.px(5).max(3);let x=pt.x-p.px(9);
        let mark=RECT{left:x,top:pt.y-d/2,right:x+d,bottom:pt.y-d/2+d};
        rounded(dc,mark,col,col,d);
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn native_review_undo_width_not_font_or_live_state(){
        unsafe{
            let owner=create_panel(HWND::default()).unwrap();
            SetWindowPos(owner,None,-28000,-28000,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
            let _=ShowWindow(owner,SW_SHOWNOACTIVATE);
            let saved=values().0;
            let width=MAXW.iter().position(|&n|n==800).unwrap() as i32;
            let next_font=if text_fonts::index(saved.text_font)==0{1}else{0};
            stage(Field::ManualWidth,width);
            stage(Field::Font,next_font);
            refresh();
            let click=|id|{send(GetDlgItem(Some(owner),id).unwrap(),BM_CLICK,WPARAM(0),LPARAM(0));};
            click(DIFF_VIEW);
            let list=GetDlgItem(Some(owner),DIFF).unwrap();
            let at=PANEL.with(|v|v.borrow().as_ref().unwrap().diff_keys.iter().position(|k|k.field==Field::ManualWidth).unwrap());
            send(list,LB_SETCURSEL,WPARAM(at),LPARAM(0));click(UNDO);
            assert_eq!(draft_values().0.max_w,saved.max_w);
            assert_eq!(Field::Font.value(&draft_values().0,false),next_font);
            assert_eq!(values().0,saved);
            assert_eq!(send(list,LB_GETCOUNT,WPARAM(0),LPARAM(0)).0,1);
            // Change list navigation is a genuine focusable field, not a commit.
            click(GO);
            transition::cancel(owner);
            transition::switch(2);
            let target=PANEL.with(|v|target(v.borrow().as_ref().unwrap(),Field::Font).unwrap().1);
            assert!(GetFocus()==target||IsChild(target,GetFocus()).as_bool());
            assert_eq!(values().0,saved);
            DestroyWindow(owner).unwrap();
        }
    }
    #[test] fn same_sample_clock_across_slow_paints_and_different_transition_lengths(){
        let now=Instant::now();
        for t in [0.999f32,1.001,2.799,5.999,65.421]{
            let m=crate::PreviewMoment::new(now,t,Some((62_999,180_000,false)),5800);
            let mut a=crate::SettingsPreview::new();let mut b=crate::SettingsPreview::new();
            let mut settings=Settings::default();settings.duration=220;
            a.render_at(settings,6,m);
            settings.duration=5800;b.render_at(settings,6,m);
            assert_eq!(a.app.pos_ms(),b.app.pos_ms());assert_eq!(a.cycle,b.cycle);
            a.render_at(settings,7,m);assert_eq!(a.app.pos_ms(),62_999);
            assert!(!a.app.snap.playing);
            let m2=crate::PreviewMoment::new(now,t+2.,Some((65_000,180_000,true)),5800);
            b.render_at(settings,7,m2);assert_eq!(b.app.pos_ms(),65_000);
            assert!(b.app.snap.playing);
            assert!(m.scene(2).1==((t/7.3) as u64));
        }
    }
    #[test] fn review_buttons_are_localized_in_ru_and_en(){
        for (ru,en) in [("Перейти к настройке","Go to setting"),("Отменить это изменение","Undo this change")]{
            assert_eq!(loc::local(2,ru),ru);assert_eq!(loc::local(1,ru),en);
        }
    }
}
