//! A single native Connections page. The old construction slots are retained
//! deliberately: field HWND IDs are assigned in construction order.
use super::*;

pub(super) const HELP:i32=7331;
pub(super) const BODY:i32=7332;
const NOTICE:i32=7333;
const OBS_Y:i32=682;
const SHIFT:i32=81;
const ONLINE:&str="В режиме синхронных слов за 10 секунд до конца WaveBar отправляет в LRCLIB название и исполнителя следующей песни. При смене трека текст проверяется заново.";
const OFFLINE:&str="Сетевой поиск отключён в разделе «Тексты песен». Очередь доступна для показа следующей песни.";
const READ:&str="Для чтения без переключения экрана оставьте в Spotify панель «Сейчас играет» с блоком «Далее в очереди» или саму очередь.";
const CLOSE_QUEUE:&str="WaveBar закрывает только очередь, которую сам открыл. При взаимодействии с компьютером во время чтения очередь остаётся открытой.";
const NO_ACCESS:&str="При выключенном доступе WaveBar не читает очередь. Тексты для текущего трека по-прежнему загружаются в режиме синхронных слов.";
const SOURCES:[&str;8]=["Последний активный","Spotify","Яндекс Музыка","Apple Music","YouTube Music","SoundCloud","VK","Браузер"];
const QUEUE:[&str;3]=["Выключен","Читать только открытую панель","Разрешить открывать очередь"];

pub(super) fn page(n:u32)->u32 { match n {9|BROWSER_PAGE|OBS_PAGE=>SOURCE_PAGE,other=>other} }

fn label(p:&mut Panel,text:&str,id:i32,x:i32,y:i32,w:i32,h:i32)->HWND {
    p.raw_control("STATIC",text,id,x,y,w,h,0)
}
fn button(p:&mut Panel,text:&str,id:i32,x:i32,y:i32,w:i32)->HWND {
    p.raw_control("BUTTON",text,id,x,y,w,34,WS_TABSTOP.0|BS_OWNERDRAW as u32)
}
fn combo(p:&mut Panel,text:&str,field:Field,items:&[&str],caption:HWND,x:i32,y:i32,w:i32) {
    let h=p.raw_control("COMBOBOX","",FIRST+p.bindings.len() as i32,x,y,w,284,
        WS_TABSTOP.0|WS_VSCROLL.0|CBS_DROPDOWNLIST as u32|0x0010|0x0200);
    for title in items {let local=HSTRING::from(loc::tr(title));unsafe{send(h,CB_ADDSTRING,WPARAM(0),LPARAM(local.as_ptr() as isize));}}
    p.bind(h,text,field,items.len());p.bindings.last_mut().unwrap().caption=caption;
}
fn check(p:&mut Panel,text:&str,field:Field,y:i32) {
    let h=button(p,text,FIRST+p.bindings.len() as i32,487,y,741);
    p.bind(h,text,field,0);
}
fn intro(p:&mut Panel,title:&str,hint:&str,y:i32) {
    label(p,title,SECTION,89,y,384,24);
    label(p,hint,0,89,y+26,387,34);
}
pub(super) fn build(p:&mut Panel,slot:u32,s:&Settings) {
    match slot {
        SOURCE_PAGE=>{
            let caption=label(p,"Источник музыки",SECTION,56,334,660,25);
            label(p,"Какой плеер использовать для виджета",0,56,362,660,24);
            combo(p,"Источник музыки",Field::Service,&SOURCES,caption,918,342,309);
            label(p,"Экспериментальные подключения",SECTION,LEFT,419,595,27);
        }
        BROWSER_PAGE=>{
            intro(p,"Браузер","Музыкальные сайты и расширение WaveBar",465);
            button(p,"Музыка в браузере",BROWSER_SETUP,879,470,192);
            button(p,"Свои домены",DOMAINS,1083,470,145);
        }
        9=>{
            intro(p,"Очередь Spotify","Следующая песня и предзагрузка текста",538);
            let cap=label(p,"Доступ к очереди",0,487,540,405,26);
            combo(p,"Доступ к очереди",Field::QueueMode,&QUEUE,cap,928,536,300);
            check(p,"Показывать «Далее» за 3 секунды до конца",Field::NextLabel,573);
            label(p,if s.local_only{OFFLINE}else{ONLINE},NOTICE,487,609,741,44);
            button(p,"Как работает предзагрузка",HELP,487,651,306);
            p.raw_control("EDIT","",BODY,487,689,741,69,WS_TABSTOP.0|WS_VSCROLL.0|ES_MULTILINE as u32|ES_READONLY as u32|ES_AUTOVSCROLL as u32);
        }
        OBS_PAGE=>{
            intro(p,"OBS","Источник «Браузер» · 1000 × 96",OBS_Y+15);
            check(p,"Выводить виджет в OBS",Field::Obs,OBS_Y+10);
            label(p,"Только на этом компьютере",0,487,OBS_Y+53,400,24);
            button(p,"Скопировать ссылку",OBS_COPY,1045,OBS_Y+45,183);
        }
        _=>unreachable!()
    }
}
// Keep native Tab/read order consistent with the new vertical ordering, without
// regenerating HWND/automation IDs or disturbing the other settings pages.
pub(super) unsafe fn tab_order(p:&Panel) {
    let source=p.bounds.iter().filter(|b|b.page==Some(SOURCE_PAGE as usize));
    let mut sorted=source.collect::<Vec<_>>();
    sorted.sort_by_key(|b|(b.y/8,b.x));
    for pair in sorted.windows(2){
        let _=SetWindowPos(pair[1].hwnd,Some(pair[0].hwnd),0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_NOREDRAW);
    }
}
pub(super) fn notice(local:bool)->&'static str{loc::tr(if local{OFFLINE}else{ONLINE})}
fn detail_text(local:bool)->String{
    let mut notes=vec![READ,CLOSE_QUEUE];if !local{notes.push(NO_ACCESS);}
    notes.into_iter().map(loc::tr).collect::<Vec<_>>().join("\r\n\r\n")
}
pub(super) unsafe fn refresh(p:&Panel,s:&Settings,applied:&Settings){
    let ctrl=|id|GetDlgItem(Some(p.hwnd),id).ok();
    if let Some(b)=ctrl(OBS_COPY){enable(b,applied.obs&&s.obs);}
    if let Some(h)=ctrl(NOTICE){let text=notice(s.local_only);if window_text(h)!=text{let _=SetWindowTextW(h,&HSTRING::from(text));}}
    if p.connection_help{
        if let Some(h)=ctrl(BODY){let text=detail_text(s.local_only);if window_text(h)!=text{let _=SetWindowTextW(h,&HSTRING::from(text));}}
    }
}
pub(super) unsafe fn toggle(hwnd:HWND){
    PANEL.with(|state|{let mut p=state.borrow_mut();let Some(p)=p.as_mut()else{return};
        if p.page!=SOURCE_PAGE||p.diff_open{return}
        p.connection_help=!p.connection_help;
        let delta=if p.connection_help{SHIFT}else{-SHIFT};
        let edit=GetDlgItem(Some(hwnd),BODY).unwrap_or_default();
        let mut batch=layout::Batch::default();
        for b in &mut p.bounds{
            if b.page==Some(SOURCE_PAGE as usize)&&b.id!=BODY&&b.y>=OBS_Y+10{
                b.y+=delta;
                let px=|v:i32|(v as f32*p.scale).round() as i32;
                batch.place(b.hwnd,p.inset+px(b.x),px(b.y),px(b.w),px(b.h));
            }
        }
        batch.show(edit,p.connection_help);batch.commit();
        if let Ok(btn)=GetDlgItem(Some(hwnd),HELP){
            let next=if p.connection_help{"Свернуть пояснение"}else{"Как работает предзагрузка"};
            let _=SetWindowTextW(btn,&HSTRING::from(loc::tr(next)));
        }
        let _=RedrawWindow(Some(hwnd),None,None,RDW_INVALIDATE|RDW_ALLCHILDREN);
    });
    super::refresh();
}
pub(super) unsafe fn decorate(p:&Panel,dc:HDC,c:appearance::Palette){
    let px=|n:i32|p.px(n);
    let r=|x:i32,y:i32,w:i32,h:i32|RECT{left:p.inset+px(SIDE+x),top:px(y),right:p.inset+px(SIDE+x+w),bottom:px(y+h)};
    design::box_bg(dc,r(LEFT,322,CONTENT_RIGHT-LEFT,76),c.bg,c.border,px(10));
    let offset=if p.connection_help{SHIFT}else{0};
    for y in [528,OBS_Y+6+offset]{fill(dc,r(LEFT,y,CONTENT_RIGHT-LEFT,1),c.border);}
    for (ico,y) in [(Icon::Widget,472),(Icon::Lyrics,544),(Icon::Card,OBS_Y+20+offset)]{
        let tile=mix(c.surface,c.accent,0.12); design::box_bg(dc,r(LEFT+2,y,35,35),tile,tile,px(8));
        let z=r(LEFT+10,y+8,19,19);design::icon(dc,ico,z.left,z.top,px(19),mix(c.accent,c.text,0.22));
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn native_connections_details_scroll_and_controls_fit_at_minimum_and_double_size(){
        unsafe{
            let _=SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let owner=create_panel(HWND::default()).unwrap();transition::switch(SOURCE_PAGE);
            let get=|id|GetDlgItem(Some(owner),id).unwrap();
            let rect=|h|{let mut r=RECT::default();GetWindowRect(h,&mut r).unwrap();r};
            let shown=|h|GetWindowLongW(h,GWL_STYLE) as u32 & WS_VISIBLE.0!=0;
            let edit=get(BODY);let footer=get(DIFF_VIEW);let copy=get(OBS_COPY);
            let before=draft_values().0;
            for (w,h) in [(1000,616),(1504,926),(3008,1852)]{
                SetWindowPos(owner,None,-28000,-28000,w,h,SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
                let closed=rect(copy);assert!(!shown(edit));
                send(get(HELP),BM_CLICK,WPARAM(0),LPARAM(0));
                assert!(shown(edit));assert!(rect(edit).bottom<=rect(copy).top);
                let top=rect(footer).top-PANEL.with(|v|v.borrow().as_ref().unwrap().px(18));
                assert!(rect(copy).bottom<top,"{w}x{h}: OBS crosses footer");
                assert!(GetWindowLongW(edit,GWL_STYLE) as u32 & WS_VSCROLL.0!=0);
                assert!(GetWindowLongW(edit,GWL_STYLE) as u32 & ES_READONLY as u32!=0);
                // Standard Win32 edit messages: scroll to the final acknowledgement,
                // read the actual viewport, then return to the start.
                send(edit,0x00b6,WPARAM(0),LPARAM(100)); // EM_LINESCROLL
                assert!(send(edit,0x00ce,WPARAM(0),LPARAM(0)).0>0,"{w}x{h}: details did not scroll");
                send(edit,0x00b6,WPARAM(0),LPARAM(-100));assert_eq!(send(edit,0x00ce,WPARAM(0),LPARAM(0)).0,0);
                send(get(HELP),BM_CLICK,WPARAM(0),LPARAM(0));
                assert!(!shown(edit));assert_eq!(rect(copy),closed);
            }
            assert!(draft_values().0==before);
            stage(Field::LocalOnly,1);super::super::refresh();
            assert_eq!(window_text(get(NOTICE)),loc::tr(OFFLINE));
            assert!(!window_text(get(NOTICE)).contains("LRCLIB"));
            DestroyWindow(owner).unwrap();
        }
    }
}
