//! Native EDIT: preserve input, selection, IME, accessibility and the caret.
//! Only the surrounding non-client pixels and standard cue banner are styled.
use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::{DefSubclassProc,RemoveWindowSubclass,SetWindowSubclass};

thread_local!{static FOCUSED:std::cell::Cell<Option<HWND>>=const{std::cell::Cell::new(None)};}
fn px(n:i32)->i32{UI_SCALE.with(|v|(n as f32*v.get()).round() as i32).max(1)}
pub(super) unsafe fn attach(h:HWND){
    let _=SetWindowSubclass(h,Some(proc),91,0);
    frame_changed(h);
}
pub(super) unsafe fn cue(h:HWND,name:&str){
    let text=HSTRING::from(name);
    // EM_SETCUEBANNER: show the native hint even with keyboard focus.
    send(h,0x1501,WPARAM(1),LPARAM(text.as_ptr() as isize));
}
unsafe fn frame_changed(h:HWND){
    let _=SetWindowPos(h,None,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE|SWP_FRAMECHANGED);
}
unsafe fn paint_border(h:HWND,dc:HDC){
    let mut r=RECT::default();let mut c=RECT::default();let mut point=POINT::default();
    if GetWindowRect(h,&mut r).is_err()||GetClientRect(h,&mut c).is_err()||!ClientToScreen(h,&mut point).as_bool(){return}
    let outer=RECT{left:0,top:0,right:r.right-r.left,bottom:r.bottom-r.top};
    let x=point.x-r.left;let y=point.y-r.top;
    let saved=SaveDC(dc);if saved==0{return}
    ExcludeClipRect(dc,x,y,x+c.right,y+c.bottom); // do not touch native text or caret
    let p=ui_palette();fill(dc,outer,p.bg);
    design::box_bg(dc,outer,p.surface,if FOCUSED.with(|f|f.get()==Some(h)){p.accent}else{p.border},px(10));
    let _=RestoreDC(dc,saved);
}
unsafe fn redraw(h:HWND){
    let dc=GetWindowDC(Some(h));if !dc.0.is_null(){paint_border(h,dc);let _=ReleaseDC(Some(h),dc);}
    let _=InvalidateRect(Some(h),None,false);
}
unsafe extern "system" fn proc(h:HWND,msg:u32,wp:WPARAM,lp:LPARAM,id:usize,_:usize)->LRESULT{
    crate::diagnostics::dispatch(||{
        match msg{
            WM_NCCALCSIZE if lp.0!=0=>{
                let ret=DefSubclassProc(h,msg,wp,lp);
                let r=if wp.0==0{&mut *(lp.0 as *mut RECT)}else{&mut (*(lp.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0]};
                let x=px(12).min(((r.right-r.left-1)/2).max(0));
                let y=((r.bottom-r.top-px(22))/2).max(0);
                r.left+=x;r.right-=x;r.top+=y;r.bottom-=y;
                return ret
            }
            WM_NCPAINT=>{redraw(h);return LRESULT(0)}
            WM_PRINT if wp.0!=0=>{
                let ret=DefSubclassProc(h,msg,wp,lp);
                if lp.0 as i32 & PRF_NONCLIENT!=0{paint_border(h,HDC(wp.0 as *mut c_void));}
                return ret
            }
            WM_SETFOCUS|WM_KILLFOCUS=>{
                FOCUSED.with(|f|if msg==WM_SETFOCUS{f.set(Some(h))}else if f.get()==Some(h){f.set(None)});
                let ret=DefSubclassProc(h,msg,wp,lp);redraw(h);return ret
            }
            WM_NCLBUTTONDOWN=>{let _=SetFocus(Some(h));return LRESULT(0)}
            WM_SETFONT=>{
                let ret=DefSubclassProc(h,msg,wp,lp);frame_changed(h);return ret
            }
            WM_NCDESTROY=>{
                FOCUSED.with(|f|if f.get()==Some(h){f.set(None)});
                let _=RemoveWindowSubclass(h,Some(proc),id);
            }
            _=>{}
        }
        DefSubclassProc(h,msg,wp,lp)
    })
}
