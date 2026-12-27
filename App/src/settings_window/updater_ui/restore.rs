//! One-shot cosmetic placement after a healthy updater relaunch. No filesystem/network behavior.
use crate::settings_window::*;
use std::cell::Cell;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor,MDT_EFFECTIVE_DPI};
thread_local!{static CONSUMED:Cell<bool>=const{Cell::new(false)};}
struct Screen{wanted:String,matched:Option<HMONITOR>}
unsafe extern "system" fn visit(mon:HMONITOR,_:HDC,_:*mut RECT,ctx:LPARAM)->windows_core::BOOL{
    let s=&mut *(ctx.0 as *mut Screen);
    let mut mi=MONITORINFOEXW::default();mi.monitorInfo.cbSize=size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(mon,&mut mi.monitorInfo).as_bool(){
        let end=mi.szDevice.iter().position(|v|*v==0).unwrap_or(mi.szDevice.len());
        if String::from_utf16_lossy(&mi.szDevice[..end]).eq_ignore_ascii_case(&s.wanted){s.matched=Some(mon);return false.into()}
    }
    true.into()
}
fn parse(s:&str)->Option<(RECT,RECT,i32)>{
    if s.len()>100{return None}
    let mut a=[0;9];let mut words=s.split(',');
    for v in &mut a{*v=words.next()?.parse::<i32>().ok()?;if !(-1_000_000..=1_000_000).contains(v){return None}}
    if words.next().is_some()||!(48..=768).contains(&a[8]){return None}
    let r=RECT{left:a[0],top:a[1],right:a[2],bottom:a[3]};let w=RECT{left:a[4],top:a[5],right:a[6],bottom:a[7]};
    for z in [r,w]{if !(100..=65536).contains(&(z.right-z.left))||!(80..=65536).contains(&(z.bottom-z.top)){return None}}
    Some((r,w,a[8]))
}
fn map_rect(r:RECT,old:RECT,now:RECT,old_dpi:i32,new_dpi:i32)->Option<RECT>{
    let aw=now.right-now.left;let ah=now.bottom-now.top;if aw<100||ah<80{return None}
    let ratio=f64::from(new_dpi.clamp(48,768))/f64::from(old_dpi);
    let rw=((r.right-r.left) as f64*ratio).round().clamp(1.,aw as f64) as i32;
    let rh=((r.bottom-r.top) as f64*ratio).round().clamp(1.,ah as f64) as i32;
    let (mw,mh)=min_track_in_workarea(now);let rw=rw.max(mw);let rh=rh.max(mh);
    let axis=|a:i32,b:i32,ol:i32,orr:i32,n:i32,avail:i32,size:i32|{
        let relative=(f64::from(a-ol)+f64::from(b-a)*0.5)/f64::from(orr-ol);
        (n+(relative.clamp(0.,1.)*f64::from(avail)-f64::from(size)*0.5).round() as i32).clamp(n,n+avail-size)
    };
    let x=axis(r.left,r.right,old.left,old.right,now.left,aw,rw);let y=axis(r.top,r.bottom,old.top,old.bottom,now.top,ah,rh);
    Some(RECT{left:x,top:y,right:x+rw,bottom:y+rh})
}
pub(in crate::settings_window) unsafe fn hidden_owner(hwnd:HWND){
    if std::env::args_os().nth(1).as_deref()!=Some(std::ffi::OsStr::new("--update-health"))||CONSUMED.with(|v|v.replace(true)){return}
    let Some((r,old,dpi))=std::env::var("WAVEBAR_UPDATE_VIEW_V1").ok().and_then(|s|parse(&s))else{return};
    let wanted=std::env::var("WAVEBAR_UPDATE_DISPLAY_V1").unwrap_or_default();
    let mut screen=Screen{wanted,matched:None};if !screen.wanted.is_empty()&&screen.wanted.len()<=64{let _=EnumDisplayMonitors(None,None,Some(visit),LPARAM(&mut screen as *mut Screen as isize));}
    let mon=screen.matched.unwrap_or_else(||MonitorFromRect(&r,MONITOR_DEFAULTTONEAREST));
    let mut mi=MONITORINFO{cbSize:size_of::<MONITORINFO>() as u32,..Default::default()};if !GetMonitorInfoW(mon,&mut mi).as_bool(){return}
    let(mut dx,mut dy)=(96,96);let _=GetDpiForMonitor(mon,MDT_EFFECTIVE_DPI,&mut dx,&mut dy);
    if let Some(q)=map_rect(r,old,mi.rcWork,dpi,dx as i32){let _=SetWindowPos(hwnd,None,q.left,q.top,q.right-q.left,q.bottom-q.top,SWP_NOACTIVATE|SWP_NOZORDER);}
}
#[cfg(test)]mod tests{use super::*;
#[test]fn restore_uses_actual_workarea_not_cursor(){let (r,w,d)=parse("-1880,40,-380,960,-1920,0,0,1040,96").unwrap();let next=RECT{left:100,top:-2120,right:2020,bottom:-40};
 for dpi in [96,120,144,192]{let a=map_rect(r,w,next,d,dpi).unwrap();assert!(a.left>=next.left&&a.right<=next.right&&a.top>=next.top&&a.bottom<=next.bottom);}
 assert!(parse("1,2").is_none());assert!(parse("0,0,1200,900,0,0,10,10,96").is_none());}}
