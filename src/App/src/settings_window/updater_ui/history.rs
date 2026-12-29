//! Offline summaries of bundled changes, ordered newest first. Historical numbers are data.
use super::*;
pub(in crate::settings_window) const ID:i32=7154;
pub(in crate::settings_window) const TITLE:&str="История обновлений";
pub(super) const WEBSITE:&str="Все выпуски на GitHub";
const RELEASES:&[(&str,&[&str])]=&[
    ("1.2.1",&["Добавлены градиенты текста с готовыми пресетами и настройкой двух цветов.",
        "Историю обновлений теперь можно просматривать в настройках без интернета.",
        "Исправлено отображение WaveBar в некоторых играх и улучшено распознавание полноэкранных окон.",
        "Улучшена обработка смены треков и режимов перемешивания (перемешивание исправлено частично).",
        "Улучшена синхронизация слов и выбор версий WordSync.",
        "Оптимизирован код и уменьшена лишняя фоновая нагрузка.",
        "Улучшен механизм обновления: файлы заменяются в той же папке с сохранением настроек и существующих ярлыков."]),
    ("1.2",&["Ползунок, смена треков и перемешивание быстрее реагируют на действия.",
        "Обложки сменяются плавно, а кнопки воспроизведения остаются по центру.",
        "Подчёркивание караоке остаётся до смены строки; снег и частицы движутся разнообразнее."]),
    ("1.1",&["Перед обновлением можно проверить версию, размер и список изменений, а затем подтвердить установку и перезапуск.",
        "При подключении OBS можно выбрать, показывать ли текст песни. Если отказаться, останется информация о треке."]),
];

// Keep at most one already reviewed, newer release in this session. It is
// display-only: untrusted notes never become markup, links or update commands.
thread_local!{static REVIEWED:RefCell<Option<([u32;3],String)>>=const{RefCell::new(None)};}
pub(super) fn remember(ver:&str,body:&str){
    let Some(n)=super::super::version(ver)else{return};
    if n<=super::super::version(RELEASES[0].0).unwrap() || body.trim().is_empty(){return}
    let body=safe_notes(body);if body.is_empty(){return}
    REVIEWED.with(|v|{let mut v=v.borrow_mut();if v.as_ref().is_none_or(|(old,_)|n>=*old){*v=Some((n,body));}});
}
fn notes(lang:u32)->String{
    let mut out=REVIEWED.with(|v|v.borrow().as_ref().map(|(n,body)|format!("WaveBar {}.{}.{}\r\n{}",n[0],n[1],n[2],body)).unwrap_or_default());
    for (version,entries) in RELEASES{
        if !out.is_empty(){out.push_str("\r\n\r\n");}
        out.push_str("WaveBar ");out.push_str(version);
        if *version=="1.2.1" {out.push_str("\r\n");out.push_str(loc::local(lang,"Багфиксы и микрообновление"));}
        for &entry in *entries{
            out.push_str("\r\n• ");out.push_str(loc::local(lang,entry));
        }
    }
    out
}

// Opening history is independent of the update state, consent, worker or network.
pub(in crate::settings_window) unsafe fn show(owner:HWND){
    let Some(mut window)=Window::new(owner)else{return};
    let mut view=Snapshot::new();view.phase=Phase::History;
    window.set_notes(&notes(loc::current()));
    if !window.render(&mut view){return}
    let mut msg=MSG::default();
    loop{
        let r=GetMessageW(&mut msg,None,0,0).0;if r<=0{if r==0{PostQuitMessage(msg.wParam.0 as i32)}break}
        if !window.key(&msg){let _=TranslateMessage(&msg);DispatchMessageW(&msg);}
        if !IsWindow(Some(owner)).as_bool() || !IsWindow(Some(window.hwnd)).as_bool(){break}
        match view::take_action(){
            view::CANCEL=>break,
            view::ACCEPT=>{
                // Only this explicit button opens the official release archive.
                ShellExecuteW(Some(window.hwnd),w!("open"),w!("https://github.com/lawerudge/WaveBar/releases"),None,None,SW_SHOWNORMAL);
                break
            }
            _=>{}
        }
        if matches!(msg.message,WM_DPICHANGED|WM_DISPLAYCHANGE|WM_SIZE|WM_WINDOWPOSCHANGED) && !window.render(&mut view){break}
    }
}
#[cfg(test)] mod tests{
 use super::*;
 #[test] fn history_retains_skipped_newer_details_without_starting_an_update(){
  REVIEWED.with(|s|s.borrow_mut().take());
  remember("bad-v1", "invalid");remember("1.2","obsolete");assert!(!notes(1).contains("invalid"));assert!(!notes(1).contains("obsolete"));
  remember("v8.9.9","New release\nDetails \u{202e}here");remember("v2.1","stale");remember("v9.0.0","");
  assert!(notes(2).starts_with("WaveBar 8.9.9\r\nNew release\r\nDetails here"));assert!(!notes(2).contains("stale"));
  REVIEWED.with(|s|s.borrow_mut().take());
 }
 #[test] fn history_is_ordered_localized_nonempty_plain_text_in_all_eight_locales(){
   for lang in [1,2,3,4,5,6,8,9]{
     let out=notes(lang);let versions=out.lines().filter(|s|s.starts_with("WaveBar ") && RELEASES.iter().any(|(v,_)|s==&format!("WaveBar {v}"))).collect::<Vec<_>>();
     assert_eq!(versions,["WaveBar 1.2.1","WaveBar 1.2","WaveBar 1.1"]);
     assert!(!out.contains("https:") && !out.contains('<') && out.len()<4096);
     for &(_,es) in RELEASES {for &e in es{let s=loc::local(lang,e);assert!(!s.is_empty());if lang!=2{assert_ne!(e,s)}}}
     assert!(out.contains(loc::local(lang,RELEASES[0].1[1])));
     assert_eq!(out.matches("• ").count(),RELEASES.iter().map(|(_,e)|e.len()).sum::<usize>());
   }
 }
}

#[cfg(test)] mod native_entry{
 use super::*;
 use std::cell::{Cell,RefCell};
 thread_local!{static OWNER:Cell<isize>=const{Cell::new(0)};static SEEN:RefCell<Option<(bool,bool,bool,bool,bool,bool)>>=const{RefCell::new(None)};}
 // This callback runs on the same isolated UI thread inside the real modal loop.
 unsafe extern "system" fn inspect(_:HWND,_:u32,id:usize,_:u32){
    let _=KillTimer(None,id);
    let owner=HWND(OWNER.get() as *mut _);
    if let Ok(dialog)=FindWindowW(w!("WaveBarUpdateReview11"),PCWSTR::null()){
       if GetWindow(dialog,GW_OWNER).ok()==Some(owner){
         if let (Ok(edit),Ok(close),Ok(web))=(GetDlgItem(Some(dialog),204),GetDlgItem(Some(dialog),202),GetDlgItem(Some(dialog),203)){
           let body=window_text(edit);
           let display=window_text(dialog)==loc::tr(TITLE) && window_text(web)==loc::tr(WEBSITE);
           let read=GetWindowLongW(edit,GWL_STYLE) as u32 & ES_READONLY as u32!=0 && GetWindowLongW(edit,GWL_STYLE) as u32 & ES_MULTILINE as u32!=0;
           let tabbable=[edit,close,web].iter().all(|&h|IsWindowVisible(h).as_bool() && (GetWindowLongW(h,GWL_STYLE) as u32 & WS_TABSTOP.0)!=0);
           let mut eb=RECT::default();let mut cb=RECT::default();let mut r=RECT::default();
           let fits=GetWindowRect(edit,&mut eb).is_ok()&&GetWindowRect(close,&mut cb).is_ok()&&GetClientRect(dialog,&mut r).is_ok()&&eb.top<eb.bottom&&eb.bottom<cb.top&&eb.left<eb.right;
           let lines=send(edit,0xba,WPARAM(0),LPARAM(0)).0;
           let scroll_ok=if body.starts_with("WaveBar 9.0.0") {
             send(edit,0x00b6,WPARAM(0),LPARAM(100)); // EM_LINESCROLL
             let first=send(edit,0x00ce,WPARAM(0),LPARAM(0)).0; // EM_GETFIRSTVISIBLELINE
             send(edit,0x00b6,WPARAM(0),LPARAM(-100));first>0
           }else{true};
           // Optional capture of this actual GUI, not a reconstruction.
           if let (Some(dir),Some(dst))=(std::env::var_os("WAVEBAR_QA_UPDATE_FRAMES"),Surface::new(r.right,r.bottom)){
             send(dialog,WM_PRINT,WPARAM(dst.dc.0 as usize),LPARAM((PRF_CLIENT|PRF_CHILDREN|PRF_ERASEBKGND) as isize));let _=GdiFlush();
             let raw=std::slice::from_raw_parts(dst.bits.cast::<u8>(),(r.right*r.bottom*4) as usize);
             let _=std::fs::write(std::path::PathBuf::from(dir).join(format!("history-{}-{}x{}.bgra",loc::current(),r.right,r.bottom)),raw);
           }
           SEEN.with(|c|*c.borrow_mut()=Some((display,body==notes(loc::current()),read,tabbable,fits,lines>=8 && scroll_ok)));
           let _=PostMessageW(Some(edit),WM_KEYDOWN,WPARAM(27),LPARAM(0));return;
         }
       }
       let _=PostMessageW(Some(dialog),WM_CLOSE,WPARAM(0),LPARAM(0));return;
    }
    PostQuitMessage(0);
 }
 #[test] #[ignore="requires isolated Windows desktop + private hive"]
 fn history_reopens_from_settings_with_no_update_or_dismissed_notice(){unsafe{
    assert!(std::env::var_os("WAVEBAR_QA_HIVE_DIR").is_some());
    let owner=create_panel(HWND::default()).unwrap();let _=ShowWindow(owner,SW_SHOWNOACTIVATE);
    OWNER.set(owner.0 as isize);
    let nav=GetDlgItem(Some(owner),GROUP_START+page_group(8) as i32).unwrap();
    send(nav,BM_CLICK,WPARAM(0),LPARAM(0));
    let btn=GetDlgItem(Some(owner),ID).unwrap();
    let check=GetDlgItem(Some(owner),CHECK_UPDATE).unwrap();
    // A real page switch animates for 170 ms. Pump the actual timer before using its controls.
    let until=Instant::now()+Duration::from_secs(3);
    while !IsWindowVisible(btn).as_bool() && Instant::now()<until {
      let mut m=MSG::default();
      while PeekMessageW(&mut m,None,0,0,PM_REMOVE).as_bool(){let _=TranslateMessage(&m);DispatchMessageW(&m);}
      std::thread::sleep(Duration::from_millis(5));
    }
    let old=LANG.load(Ordering::Relaxed);
    for (i,lang) in [1,2,3,4,5,6,8,9].into_iter().enumerate(){
      LANG.store(lang,Ordering::Relaxed);
      REVIEWED.with(|v|v.borrow_mut().take());
      if i==0{remember("9.0.0",&"A displayed preview line.\n".repeat(75));}
      let tag=if i%2==0{None}else{Some("v9.9.9".to_string())};
      crate::settings_window::updates::STATE.with(|v|{let mut s=v.borrow_mut();s.tag=tag.clone();});
      let mut a=RECT::default();let mut b=RECT::default();GetWindowRect(check,&mut a).unwrap();GetWindowRect(btn,&mut b).unwrap();
      assert!(IsWindowVisible(btn).as_bool() && a.bottom<=b.top && a.left==b.left,"visible={} check={a:?}, history={b:?}",IsWindowVisible(btn).as_bool());
      assert!(GetWindowLongW(btn,GWL_STYLE) as u32 & WS_TABSTOP.0!=0);
      SEEN.with(|c|c.borrow_mut().take());let timer=SetTimer(None,0,50,Some(inspect));assert_ne!(timer,0);
      send(btn,BM_CLICK,WPARAM(0),LPARAM(0));let _=KillTimer(None,timer);
      assert_eq!(SEEN.with(|c|c.borrow_mut().take()),Some((true,true,true,true,true,true)),"lang {lang}");
      assert!(windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(owner).as_bool());
      crate::settings_window::updates::STATE.with(|v|{let s=v.borrow();assert_eq!(s.tag,tag);assert!(s.pending.is_none());});
    }
    crate::settings_window::updates::STATE.with(|v|v.borrow_mut().tag=None);
    LANG.store(old,Ordering::Relaxed);DestroyWindow(owner).unwrap();
 }}
}
