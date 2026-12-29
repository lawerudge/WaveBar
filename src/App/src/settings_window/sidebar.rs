//! Native BUTTON still owns hit testing, capture, focus, Space and BN_CLICKED.
//! It can send *several* synchronous ODA_SELECT/FOCUS requests inside one
//! mouse-up, before WM_COMMAND commits the page. These are state notifications,
//! not separate presentable frames. Only WM_PAINT presents our complete image.
use super::*;

pub(super) fn group(id:i32)->bool {(GROUP_START..GROUP_START+GROUPS.len() as i32).contains(&id)}
pub(super) const TIMER:usize=0x75d;
thread_local! {
    static INTENT:std::cell::Cell<Option<usize>>=const{std::cell::Cell::new(None)};
    static VISUAL:RefCell<std::collections::HashMap<isize,Tint>>=RefCell::new(Default::default());
}
pub(super) fn selected(page:u32)->usize {INTENT.with(|i|i.get()).unwrap_or_else(||page_group(page))}
pub(super) fn intent(hwnd:HWND,current:u32,pending:Option<u32>){
    let current=page_group(current);
    let next=pending.map(page_group);
    let old=INTENT.with(|i|i.replace(next)).unwrap_or(current);
    for group in [old,next.unwrap_or(current)] {
        unsafe{if let Ok(tab)=GetDlgItem(Some(hwnd),GROUP_START+group as i32){
            let _=InvalidateRect(Some(tab),None,false);
        }}
    }
}

#[derive(Clone,Copy)]
struct Channel{from:f32,to:bool,at:Instant}
impl Channel{
    fn new(to:bool,now:Instant)->Self{Self{from:u8::from(to) as f32,to,at:now}}
    fn sample(self,now:Instant,secs:f32)->f32{
        let t=(now.saturating_duration_since(self.at).as_secs_f32()/secs).clamp(0.,1.);
        self.from+(u8::from(self.to) as f32-self.from)*(t*t*(3.-2.*t))
    }
    fn aim(&mut self,to:bool,now:Instant,secs:f32)->bool{
        if self.to==to {return false}
        *self=Self{from:self.sample(now,secs),to,at:now};true
    }
}
struct Tint {on:Channel, hold:Channel}
pub(super) unsafe fn tint(hwnd:HWND,selected:bool,down:bool)->(f32,f32){
    let now=Instant::now();
    let (a,b,changed)=VISUAL.with(|s|{
        let mut s=s.borrow_mut();let t=s.entry(hwnd.0 as isize)
            .or_insert_with(||Tint{on:Channel::new(selected,now),hold:Channel::new(false,now)});
        // Retarget from the currently displayed colour, including interrupted
        // changes. The independent physical response/bounce is left untouched.
        let a=t.on.aim(selected,now,0.060);
        let b=t.hold.aim(down,now,if t.hold.to{0.130}else{0.320});
        (t.on.sample(now,0.060),t.hold.sample(now,if down{0.130}else{0.320}),a||b)
    });
    if changed {animate(hwnd,TIMER);SetTimer(Some(hwnd),TIMER,16,Some(timer));}
    (a,b)
}
unsafe extern "system" fn timer(hwnd:HWND,_:u32,_:usize,_:u32){frame(hwnd);}
pub(super) unsafe fn frame(hwnd:HWND){
    let done=VISUAL.with(|s|s.borrow().get(&(hwnd.0 as isize)).is_none_or(|t|
        t.on.at.elapsed()>=Duration::from_millis(60) && t.hold.at.elapsed()>=Duration::from_millis(320)));
    if done {stop_motion(hwnd,TIMER);let _=KillTimer(Some(hwnd),TIMER);}
    let _=InvalidateRect(Some(hwnd),None,false);
}

pub(super) unsafe fn coalesce(lp:LPARAM)->bool{
    if lp.0==0{return false}
    let i=&*(lp.0 as *const DrawItem);
    if i.control_type!=4 || !group(i.control_id as i32){return false}
    // Preserve even a down+up pair occurring before the next presentation.
    progress(i.hwnd,i.state&1!=0,false);
    let _=InvalidateRect(Some(i.hwnd),None,false);
    true
}
pub(super) unsafe fn handle(hwnd:HWND,msg:u32,wp:WPARAM)->Option<LRESULT>{
    let id=GetDlgCtrlID(hwnd);
    if !group(id){return None}
    match msg {
        WM_ERASEBKGND=>Some(LRESULT(1)),
        WM_NCDESTROY=>{
            VISUAL.with(|s|s.borrow_mut().remove(&(hwnd.0 as isize)));
            SWITCHES.with(|s|s.borrow_mut().remove(&motion_id(hwnd,false)));
            for timer in [TIMER,SWITCH_TIMER]{stop_motion(hwnd,timer);let _=KillTimer(Some(hwnd),timer);}
            None
        }
        WM_PAINT|WM_PRINTCLIENT=>{
            let mut ps=PAINTSTRUCT::default();
            let dc=if msg==WM_PAINT{BeginPaint(hwnd,&mut ps)}else{HDC(wp.0 as *mut c_void)};
            let mut rc=RECT::default();let _=GetClientRect(hwnd,&mut rc);
            let busy=PANEL.with(|p|p.try_borrow().is_err());
            if !dc.is_invalid() && !busy {
                let pressed=send(hwnd,BM_GETSTATE,WPARAM(0),LPARAM(0)).0 & 4!=0;
                let disabled=GetWindowLongW(hwnd,GWL_STYLE) as u32 & WS_DISABLED.0!=0;
                let state=u32::from(pressed) | if disabled{4}else{0} | if GetFocus()==hwnd{0x10}else{0};
                let item=DrawItem{control_type:4,control_id:id as u32,item_id:0,action:1,state,hwnd,dc,rect:rc,data:0};
                paint_button_frame(&item,|frame|paint_control(frame,dc));
            }
            if msg==WM_PAINT{let _=EndPaint(hwnd,&ps);if busy{let _=InvalidateRect(Some(hwnd),None,false);}}
            Some(LRESULT(0))
        }
        _=>None,
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn interrupted_colour_transitions_never_rewind_or_flash(){
        let t=Instant::now();let at=|ms|t+Duration::from_millis(ms);
        let mut c=Channel::new(false,t);
        assert!(c.aim(true,t,0.06));
        let mid=c.sample(at(25),0.06);
        assert!(mid>0. && mid<1.);
        assert!(c.aim(false,at(25),0.06));
        assert_eq!(mid,c.sample(at(25),0.06));
        let mut last=mid;
        for i in 25..500 {let x=c.sample(at(i),0.06);assert!(x<=last);last=x;}
        assert_eq!(last,0.);
        assert!(!c.aim(false,at(500),0.06));
    }
}
