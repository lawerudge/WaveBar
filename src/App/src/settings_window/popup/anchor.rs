//! Resolve modal ownership independently of a temporarily borrowed Panel and
//! use physical monitor work areas (not the invisible tray HWND or mouse focus).
use super::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor,MDT_EFFECTIVE_DPI};

#[derive(Clone,Copy)]
pub(super) struct ExitRequest {pub main:HWND,pub invocation:Option<POINT>,pub widget:Option<HWND>}

pub(super) struct Target {pub owner:HWND,pub work:RECT,pub frame:RECT,pub dpi:u32}

fn extent(rect:RECT)->Option<(i64,i64)>{
    let (w,h)=(i64::from(rect.right)-i64::from(rect.left),i64::from(rect.bottom)-i64::from(rect.top));
    (w>0&&h>0).then_some((w,h))
}
pub(super) fn fitted_scale(work:RECT,width:i32,height:i32,dpi:u32)->Option<f32>{
    let (w,h)=extent(work)?;
    if width<=0||height<=0||w<=10||h<=10{return None}
    Some((dpi.max(96) as f32/96.).min((w-10) as f32/width as f32).min((h-10) as f32/height as f32))
}

// Center within the requested frame and clamp to a real work area. Subtract
// origins before division: no sign-dependent +/-1 error on left/top displays.
pub(crate) fn centered_position(work:RECT,frame:RECT,w:i32,h:i32)->Option<(i32,i32)>{
    let (aw,ah)=extent(work)?;
    if w<=0||h<=0||i64::from(w)>aw||i64::from(h)>ah{return None}
    let frame=if extent(frame).is_some(){frame}else{work};
    let position=|lo:i32,hi:i32,start:i32,end:i32,size:i32|{
        let mid=i64::from(start)+(i64::from(end)-i64::from(start)-i64::from(size)).div_euclid(2);
        mid.clamp(i64::from(lo),i64::from(hi)-i64::from(size)) as i32
    };
    Some((position(work.left,work.right,frame.left,frame.right,w),
          position(work.top,work.bottom,frame.top,frame.bottom,h)))
}
pub(super) fn fits(work:RECT,rect:RECT)->bool{
    extent(work).is_some()&&extent(rect).is_some()&&rect.left>=work.left&&rect.top>=work.top&&
        rect.right<=work.right&&rect.bottom<=work.bottom
}
unsafe fn frame(hwnd:HWND)->Option<RECT>{
    if !IsWindow(Some(hwnd)).as_bool()||!IsWindowVisible(hwnd).as_bool()||IsIconic(hwnd).as_bool(){return None}
    let mut r=RECT::default();GetWindowRect(hwnd,&mut r).ok()?;
    extent(r).map(|_|r)
}
unsafe fn monitor_work(monitor:HMONITOR)->Option<RECT>{
    let mut mi=MONITORINFO{cbSize:size_of::<MONITORINFO>() as u32,..Default::default()};
    if !GetMonitorInfoW(monitor,&mut mi).as_bool(){return None}
    extent(mi.rcWork).map(|_|mi.rcWork)
}
unsafe fn live_window(hwnd:HWND)->Option<(RECT,RECT,u32)>{
    let r=frame(hwnd)?;
    let work=monitor_work(MonitorFromWindow(hwnd,MONITOR_DEFAULTTONEAREST))?;
    Some((work,r,GetDpiForWindow(hwnd).max(96)))
}

// Shared anchor for a future settings-owned updater; callers can center in
// target.frame (app) with target.work as clamp, or in target.work (screen).
pub(crate) unsafe fn settings_work_area(hwnd:HWND)->Option<(RECT,RECT,u32)>{
    live_window(hwnd)
}
pub(super) unsafe fn owned_target(owner:HWND)->Option<Target>{
    let work=monitor_work(MonitorFromWindow(owner,MONITOR_DEFAULTTONEAREST))?;
    Some(Target{owner,work,frame:frame(owner).unwrap_or(work),dpi:GetDpiForWindow(owner).max(96)})
}
pub(crate) unsafe fn owned_settings(main:HWND)->Option<HWND>{
    let accepts=|h:&HWND|IsWindow(Some(*h)).as_bool() &&
        GetWindowThreadProcessId(*h,None)==GetCurrentThreadId() &&
        (*h==main || GetWindow(*h,GW_OWNER).ok()==Some(main));
    // PANEL.try_borrow() can fail inside a nested Windows menu dispatch.
    // The actual class HWND is still available; verify its ownership/thread.
    super::super::window().filter(&accepts).or_else(||
        FindWindowW(w!("NowPlayingSettings"),None).ok().filter(accepts))
}
unsafe fn work_at_point(point:POINT,flags:MONITOR_FROM_FLAGS)->Option<(RECT,u32)>{
    let monitor=MonitorFromPoint(point,flags);let work=monitor_work(monitor)?;
    let(mut dx,mut dy)=(96,96);
    // No target HWND exists for a tray point. Query that display, not main's
    // DPI; WaveBar runs per-monitor aware. Fall back safely if the display
    // disappears between calls.
    if GetDpiForMonitor(monitor,MDT_EFFECTIVE_DPI,&mut dx,&mut dy).is_err(){
        let _=monitor_work(monitor)?;
        dx=96;
    }
    Some((work,dx.max(96)))
}
pub(super) unsafe fn exit_target(request:ExitRequest)->Option<Target>{
    let main=request.main;
    let screen=|owner,work,dpi|Target{owner,work,frame:work,dpi};
    // The visible settings HWND wins even when the menu was invoked on a
    // different taskbar. Never restore/reposition a minimized panel.
    if let Some(settings)=owned_settings(main){
        if let Some((work,_,dpi))=settings_work_area(settings){return Some(screen(settings,work,dpi))}
    }
    if let Some((work,_,dpi))=live_window(main){return Some(screen(main,work,dpi))}
    // With no visible settings the invocation screen is most meaningful:
    // it was captured before TrackPopupMenu, never from a later cursor move.
    if let Some(point)=request.invocation{
        if let Some((work,dpi))=work_at_point(point,MONITOR_DEFAULTTONEAREST){return Some(screen(main,work,dpi))}
    }
    if let Some(widget)=request.widget{
        if let Some((work,_,dpi))=live_window(widget){return Some(screen(main,work,dpi))}
    }
    let(work,dpi)=work_at_point(POINT::default(),MONITOR_DEFAULTTOPRIMARY)?;
    Some(screen(main,work,dpi))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(left:i32,top:i32,right:i32,bottom:i32)->RECT{RECT{left,top,right,bottom}}
    #[test]
    fn notice_work_center_is_invariant_to_negative_origins_and_taskbars(){
        for work in [
            rect(0,0,1920,1040),rect(-1920,0,0,1040),rect(0,-900,1600,-40),
            rect(-2000,-1080,-40,-20),rect(1920,40,3840,1080),rect(-40,-20,760,565),
            rect(-2000,40,-1600,320),rect(i32::MIN+20,0,i32::MIN+1020,600),
            rect(i32::MAX-1000,-1400,i32::MAX-20,-800),
        ]{
            for dpi in [96,120,144,168,192]{
                let s=fitted_scale(work,432,182,dpi).unwrap();
                let (w,h)=((432.*s).round()as i32,(182.*s).round()as i32);
                let(x,y)=centered_position(work,work,w,h).unwrap();
                assert!(x>=work.left && y>=work.top && i64::from(x)+i64::from(w)<=i64::from(work.right) &&
                    i64::from(y)+i64::from(h)<=i64::from(work.bottom));
                assert!((i64::from(x)*2+i64::from(w)-i64::from(work.left)-i64::from(work.right)).abs()<=1);
                assert!((i64::from(y)*2+i64::from(h)-i64::from(work.top)-i64::from(work.bottom)).abs()<=1);
                for frame in [rect(-30000,-30000,-29000,-29000),rect(30000,30000,31000,31000),RECT::default()]{
                    let(x,y)=centered_position(work,frame,w,h).unwrap();
                    assert!(x>=work.left&&y>=work.top&&x<=work.right-w&&y<=work.bottom-h);
                }
            }
        }
        let work=rect(-1920,0,0,1040);
        assert_eq!(centered_position(work,work,432,182),Some((-1176,429)));
        assert!(fitted_scale(rect(0,0,0,0),432,182,96).is_none());
        assert!(centered_position(work,work,1921,200).is_none());
        assert!(fits(work,rect(-1176,429,-744,611)));
        assert!(!fits(rect(0,0,1920,1040),rect(-1176,429,-744,611)));
        assert!(!fits(work,rect(-1921,0,-1,100)));
    }
    #[test]
    #[ignore="Actual HWND ownership and monitor queries on a private QA desktop"]
    fn tray_exit_prefers_live_settings_even_when_panel_is_borrowed(){unsafe{
        assert!(std::env::var_os("WAVEBAR_QA_HIVE_DIR").is_some());
        let main=CreateWindowExW(WS_EX_TOOLWINDOW,w!("STATIC"),w!(""),WS_POPUP,0,0,0,0,None,None,None,None).unwrap();
        let panel=create_panel(main).unwrap();let _=ShowWindow(panel,SW_SHOWNOACTIVATE);
        let work=monitor_work(MonitorFromWindow(panel,MONITOR_DEFAULTTONEAREST)).unwrap();
        let request=ExitRequest{main,invocation:Some(POINT{x:work.left.saturating_sub(1),y:work.top}),widget:None};
        PANEL.with(|state|{
            let _borrow=state.borrow_mut();
            assert!(super::super::super::window().is_none());
            let target=exit_target(request).unwrap();
            assert_eq!(target.owner,panel);assert_eq!(target.work,work);assert_eq!(target.frame,work);
            assert_eq!(target.dpi,GetDpiForWindow(panel).max(96));
        });
        let _=ShowWindow(panel,SW_MINIMIZE);
        let fallback=exit_target(request).unwrap();
        assert_eq!(fallback.owner,main);assert_eq!(fallback.frame,fallback.work);
        assert!(IsIconic(panel).as_bool()); // the resolver must not restore it
        let _=DestroyWindow(panel);let _=DestroyWindow(main);
    }}
}
