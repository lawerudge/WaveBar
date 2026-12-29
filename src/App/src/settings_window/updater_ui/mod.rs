//! This dialog never installs as a side effect of the automatic metadata check.
//! Only click -> signed details -> explicit confirmation -> verified handoff.
use crate::settings_window::*;
use crate::{updater_release as release,updater_handoff as handoff};
use std::sync::{Arc,atomic::{AtomicBool,AtomicU64,Ordering},mpsc::{self,Receiver,Sender}};
use std::path::PathBuf;
mod model;mod labels;mod view; pub(super) mod restore; pub(in crate::settings_window) mod history;
use model::{Box,Phase,Geometry,count,geometry,safe_notes};
use labels::{L,t};
use view::{Window,Snapshot};
static BUSY:AtomicBool=AtomicBool::new(false);
struct Lease;
impl Drop for Lease{fn drop(&mut self){BUSY.store(false,Ordering::Release)}}
struct Stop(Arc<AtomicBool>);
impl Drop for Stop{fn drop(&mut self){self.0.store(true,Ordering::Release)}}
#[derive(Clone,Copy,PartialEq,Eq)] enum Command{Download,Commit}
enum Event{Details(String,u64,String),Verify,Ready,Committed,Failed(bool)}
fn await_cmd(rx:&Receiver<Command>,expect:Command,stop:&AtomicBool)->bool{
    while !stop.load(Ordering::Acquire){match rx.recv_timeout(Duration::from_millis(100)){Ok(c)=>return c==expect&&!stop.load(Ordering::Acquire),Err(mpsc::RecvTimeoutError::Disconnected)=>return false,_=>{}}}false
}
fn worker(tag:String,stop:Arc<AtomicBool>,bytes:Arc<AtomicU64>,tx:Sender<Event>,rx:Receiver<Command>){
    let signed=match release::prepare(&tag,env!("CARGO_PKG_VERSION"),&stop){
        Ok(p)=>p,Err(e)=>{if e!=release::Error::Cancelled{let _=tx.send(Event::Failed(matches!(e,release::Error::Unconfigured|release::Error::Signature|release::Error::Digest|release::Error::Invalid|release::Error::Crypto)));}return}
    };
    let total=signed.archive_size();if total==0{return}
    if tx.send(Event::Details(signed.version().into(),total,safe_notes(signed.release_notes()))).is_err()||!await_cmd(&rx,Command::Download,&stop){return}
    let Some(base)=std::env::current_exe().ok().and_then(|v|v.parent().map(PathBuf::from))else{let _=tx.send(Event::Failed(false));return};
    let stage=match release::new_stage_path(&base){Ok(s)=>s,Err(_)=>{let _=tx.send(Event::Failed(false));return}};
    let bundle=match signed.download(&stage,&stop,|n,expected|{if expected==total&&n<=total{bytes.fetch_max(n,Ordering::Relaxed);}}){
        Ok(b)=>b,Err(e)=>{if e!=release::Error::Cancelled{let _=tx.send(Event::Failed(matches!(e,release::Error::Digest|release::Error::Signature|release::Error::Invalid)));}return}
    };
    if stop.load(Ordering::Acquire)||tx.send(Event::Verify).is_err(){bundle.discard_unhanded();return}
    // begin owns nonce/process/time validation, independent old receipt and verified helper copying.
    // Once begin runs, the helper, not the UI worker, owns staged cleanup.
    let ready=match handoff::begin(&stage,&stop){Ok(h)=>h,Err(_)=>{if !stop.load(Ordering::Acquire){let _=tx.send(Event::Failed(false));}return}};
    if tx.send(Event::Ready).is_err()||!await_cmd(&rx,Command::Commit,&stop){return}
    if ready.commit().is_err(){let _=tx.send(Event::Failed(false));return}
    let _=tx.send(Event::Committed);
}
pub(super) unsafe fn show(owner:HWND,tag:&str){
    if BUSY.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).is_err(){return}
    let lease=Arc::new(Lease);
    let Some(mut window)=Window::new(owner)else{return};
    let Some(main)=GetWindow(owner,GW_OWNER).ok()else{return};
    let mut pid=0;GetWindowThreadProcessId(main,Some(&mut pid));
    if pid!=std::process::id()||settings_window::window()!=Some(owner){return}
    let mut v=Snapshot::new();
    if !window.render(&mut v){return}
    let timer=SetTimer(Some(window.hwnd),77,33,None);if timer==0{return}
    let stop=Arc::new(AtomicBool::new(false));let _stop=Stop(stop.clone());
    let bytes=Arc::new(AtomicU64::new(0));
    let (to_worker,from_ui)=mpsc::channel();let (to_ui,from_worker)=mpsc::channel();
    let job_stop=stop.clone();let job_bytes=bytes.clone();let job_lease=lease.clone();let tag=tag.to_owned();
    if std::thread::Builder::new().name("wavebar-verified-update".into()).spawn(move||{let _lease=job_lease;worker(tag,job_stop,job_bytes,to_ui,from_ui);}).is_err(){return}
    let mut authorized=false;let mut commit_sent=false;let mut exited=false;let mut can_poll=true;
    let mut msg=MSG::default();
    loop{
        let r=GetMessageW(&mut msg,None,0,0).0;if r<=0{if r==0{PostQuitMessage(msg.wParam.0 as i32)}break}
        let tick=msg.hwnd==window.hwnd && msg.message==WM_TIMER && msg.wParam.0==77;
        if !tick && !window.key(&msg){
            let _=TranslateMessage(&msg);DispatchMessageW(&msg);
        }
        if !IsWindow(Some(owner)).as_bool()||!IsWindow(Some(window.hwnd)).as_bool(){break}
        let action=view::take_action();
        if action==view::CANCEL && !commit_sent{break}
        if !tick && action==0{continue}
        if action==view::ACCEPT&&v.phase==Phase::Confirm&&!authorized{
            // Resolve unsaved edits BEFORE the worker is allowed to create/download any package.
            if !confirm_close(owner){break}
            authorized=true;v.phase=Phase::Download;
            if to_worker.send(Command::Download).is_err(){v.phase=Phase::Error;can_poll=false}
        }
        if can_poll{loop{match from_worker.try_recv(){
            Ok(Event::Details(ver,size,notes)) if v.phase==Phase::Preparing=>{v.phase=Phase::Confirm;v.version=format!("v{}",ver.trim_start_matches('v'));v.total=size;history::remember(&ver,&notes);window.set_notes(&notes);}
            Ok(Event::Verify) if authorized=>v.phase=Phase::Verify,
            Ok(Event::Ready) if authorized&&!commit_sent=>{
                // If placement is no longer visible, abort before the irreversible boundary.
                if !window.render(&mut v) || !IsWindow(Some(main)).as_bool(){return}
                commit_sent=true;v.phase=Phase::Handoff;
                if to_worker.send(Command::Commit).is_err(){v.phase=Phase::Error;can_poll=false;commit_sent=false;}
            }
            Ok(Event::Committed) if authorized&&commit_sent=>{exited=true;break}
            Ok(Event::Failed(signature))=>{v.phase=Phase::Error;v.signature_error=signature;can_poll=false;commit_sent=false;break}
            Ok(_)=>{v.phase=Phase::Error;can_poll=false;break}
            Err(mpsc::TryRecvError::Disconnected)=>{v.phase=Phase::Error;can_poll=false;commit_sent=false;break}
            Err(mpsc::TryRecvError::Empty)=>break
        }}}
        v.bytes=bytes.load(Ordering::Relaxed);
        if exited || !window.render(&mut v){break}
    }
    let _=KillTimer(Some(window.hwnd),77);
    drop(window);
    if exited && IsWindow(Some(main)).as_bool(){
        // Same orderly shutdown as the tray action, no kill or forced OS shutdown:
        // main's WM_DESTROY releases timers, tray icon, runtime and posts WM_QUIT.
        with_all(|a|{let _=DestroyWindow(a.strip);let _=DestroyWindow(a.game_strip);let _=DestroyWindow(a.card);});
        let _=DestroyWindow(main);
    }
}

#[cfg(test)]
mod native_ui_tests{
    use super::*;
    #[test] #[ignore="requires isolated desktop + registry fixtures"]
    fn native_review_progress_controls_and_bounds(){unsafe{
        let dir=std::env::var_os("WAVEBAR_QA_UPDATE_FRAMES").map(std::path::PathBuf::from).expect("private capture directory");
        assert!(dir.is_dir()&&std::env::var_os("WAVEBAR_QA_HIVE_DIR").is_some());
        // No release worker, helper, network, download, install or production executable.
        let owner=create_panel(HWND::default()).unwrap();let _=ShowWindow(owner,SW_SHOWNOACTIVATE);
        let mut win=Window::new(owner).expect("actual settings HWND");let mut s=Snapshot::new();s.version="v1.2".into();s.total=28311552;s.bytes=s.total*47/100;
        let old=LANG.load(Ordering::Relaxed);let old_theme=UI_THEME.with(|v|v.get());
        for lang in [1,2,3,4,5,6,8,9]{LANG.store(lang,Ordering::Relaxed);
            for theme in [2,3,5,7,8,9,10,11,12]{UI_THEME.with(|v|v.set(theme));let mut previous=None;
                for phase in [Phase::Confirm,Phase::Preparing,Phase::Download,Phase::Verify,Phase::Handoff]{
                    s.phase=phase;
                    win.set_notes(if lang==2{"Поведение при запуске\r\n\r\nПример описания изменений для проверки окна.\r\n\r\nНастройки и личные файлы сохраняются."}else{"Startup improvements\r\n\r\nSample release notes for this window preview."});
                    assert!(win.render(&mut s));let geo=s.layout.unwrap();
                    assert_eq!(GetWindow(win.hwnd,GW_OWNER).unwrap(),owner);
                    let mut r=RECT::default();GetWindowRect(win.hwnd,&mut r).unwrap();
                    assert_eq!((r.left,r.top,r.right-r.left,r.bottom-r.top),(geo.frame.x,geo.frame.y,geo.frame.w,geo.frame.h));
                    let go=GetDlgItem(Some(win.hwnd),view::ACCEPT as i32).unwrap();
                    let cancel=GetDlgItem(Some(win.hwnd),view::CANCEL as i32).unwrap();
                    assert_eq!(IsWindowVisible(go).as_bool(),phase==Phase::Confirm);assert_eq!(IsWindowVisible(cancel).as_bool(),phase!=Phase::Handoff);
                    if !phase.full(){if let Some(p)=previous{assert_eq!(p,geo.frame)}previous=Some(geo.frame);}
                    if phase==Phase::Confirm{send(go,BM_CLICK,WPARAM(0),LPARAM(0));assert_eq!(view::take_action(),view::ACCEPT);}
                    if phase!=Phase::Handoff{send(cancel,BM_CLICK,WPARAM(0),LPARAM(0));assert_eq!(view::take_action(),view::CANCEL);}
                    if (lang==2&&theme==2)||(lang==1&&theme==10){
                        let dst=Surface::new(geo.frame.w,geo.frame.h).unwrap();
                        let _=send(win.hwnd,WM_PRINT,WPARAM(dst.dc.0 as usize),LPARAM((PRF_CLIENT|PRF_CHILDREN|PRF_ERASEBKGND) as isize));
                        GdiFlush();
                        let n=(geo.frame.w*geo.frame.h) as usize;
                        let pixels=std::slice::from_raw_parts(dst.bits,n);
                        assert!(pixels.iter().copied().collect::<std::collections::HashSet<_>>().len()>40);
                        let raw=std::slice::from_raw_parts(dst.bits.cast::<u8>(),n*4);
                        std::fs::write(dir.join(format!("{lang}-{theme}-{phase:?}-{}x{}.bgra",geo.frame.w,geo.frame.h)),raw).unwrap();
                    }
                }
            }
        }
        LANG.store(old,Ordering::Relaxed);UI_THEME.with(|t|t.set(old_theme));drop(win);DestroyWindow(owner).unwrap();
    }}
}
