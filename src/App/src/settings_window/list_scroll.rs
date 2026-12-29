//! Native ComboBox bridge. Windows owns the accessible items, selection, keyboard
//! and notification protocol; the actual dropdown HWND presents one RGBA viewport.
//! Never paint a second overlay, scroll a screen DC, or use a native row as an
//! animation step. See viewport.rs (geometry/input) and frame.rs (atomic frames).
use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture,TrackMouseEvent,TRACKMOUSEEVENT,TME_LEAVE};
use windows::Win32::UI::Shell::{DefSubclassProc,RemoveWindowSubclass,SetWindowSubclass};
mod viewport;
use viewport::{Metrics, View};
mod frame;
mod inline_action;
#[cfg(test)] #[path="list_scroll/tests.rs"] mod flyout_tests;
#[cfg(test)] pub(super) use flyout_tests::{check_drag,check_wheel_settle,settle_native_popup_opening};
unsafe fn system_wheel_lines()->u32 {
    let mut lines=3u32;
    if SystemParametersInfoW(SPI_GETWHEELSCROLLLINES,0,Some((&mut lines as *mut u32).cast()),SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_err(){3}else{lines}
}
pub(super) const ROW_DIP:i32=32;
pub(super) const GAP_DIP:f32=6.;
const TIMER:usize=0x5753;
const OPEN_SECONDS:f64=0.200;
// Keep the nominal 200ms clock, but cap the spatial reveal actually
// submitted: a slow native show or coalesced timer must not skip the
// beginning of the first row, or jump over a large part of the list.
const OPEN_MAX_HEIGHT_STEP:f64=0.12; // fraction of menu height per accepted frame
const OPEN_REBASE:f64=0.20; // 40ms of timeline loss before rebasing
fn opening_ease(t:f64)->f64 {let t=t.clamp(0.,1.);t*t*(3.-2.*t)}
fn opening_time(progress:f64)->f64 {
    if progress<=0.{return 0.}if progress>=1.{return 1.}
    let(mut low,mut high)=(0.,1.);
    for _ in 0..32{let mid=(low+high)*0.5;if opening_ease(mid)<progress{low=mid}else{high=mid}}
    (low+high)*0.5
}
const OPEN_FAILSAFE:f64=0.800;
#[derive(Clone,Copy,Default)]
struct OpeningClock {
    epoch:Option<Instant>,
    presented:f64,
    last_progress:Option<Instant>,
}
impl OpeningClock {
    fn expired(self,opened:Instant,now:Instant)->bool {
        now.saturating_duration_since(self.last_progress.unwrap_or(opened)).as_secs_f64()>=OPEN_FAILSAFE
    }
    fn phase(self,opened:Instant,now:Instant,current:f64,reduced:bool,m:Metrics)->f64 {
        // Reduced motion and deliberate keyboard navigation still snap. If
        // the native layer never accepts a frame, stop retries after a bounded
        // interval rather than keeping a hidden pointer mask/timer alive.
        if reduced||current>=1.||self.expired(opened,now){return 1.}
        let Some(epoch)=self.epoch else{return current};
        let wanted=(now.saturating_duration_since(epoch).as_secs_f64()/OPEN_SECONDS).clamp(0.,1.);
        current.max(opening_ease(wanted).min(frame::next_reveal_limit(m,self.presented)))
    }
    fn accepted(&mut self,now:Instant,phase:f64) {
        if let Some(epoch)=self.epoch {
            // Hover/repaint of the same pixels must not restart the clock.
            if phase<=self.presented{return}
            let wanted=now.saturating_duration_since(epoch).as_secs_f64()/OPEN_SECONDS;
            if phase<1.&&opening_ease(wanted-OPEN_REBASE)>phase {
                // Rebase by *time*, not by eased spatial progress: a
                // sustained dispatch/ULW stall must not accelerate the mask.
                self.epoch=now.checked_sub(Duration::from_secs_f64(opening_time(phase)*OPEN_SECONDS));
            }
        }else{
            // The first successful visible ULW is the presentation epoch,
            // not SWP_SHOWWINDOW / pre-composition.
            self.epoch=now.checked_sub(Duration::from_secs_f64(opening_time(phase)*OPEN_SECONDS));
        }
        self.presented=phase;
        self.last_progress=Some(now);
    }
}
const KEY_BEFORE:u32=WM_APP+181;
const KEY_AFTER:u32=WM_APP+182;
#[derive(Clone,Copy)]
struct Session {
    list:HWND, combo:HWND,m:Metrics,view:View,selected:i32,hot:Option<i32>,cursor:Option<(i32,i32)>,
    captured:bool,profile:bool,font:bool,inline_down:Option<usize>,blocked_press:bool,up:bool,start:Instant,last:Instant,reveal:f64,opening:OpeningClock,reduced:bool,revision:u64,
}
// Full resolved palette, not the theme ID (Windows and an explicit
// theme can legitimately resolve to identical colours).
type PaletteKey=(Rgb,Rgb,Rgb,Rgb,Rgb,Rgb,bool);
fn palette_key(p:appearance::Palette)->PaletteKey{(p.bg,p.surface,p.text,p.muted,p.accent,p.border,p.light)}
thread_local! {
    static SESSION:std::cell::Cell<Option<Session>>=const{std::cell::Cell::new(None)};
    static CLOCK:std::cell::Cell<Option<HWND>>=const{std::cell::Cell::new(None)};
    static BACK:RefCell<Option<frame::Frames>>=const{RefCell::new(None)};
    static BUSY:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    static RAW:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    static LAST:std::cell::Cell<Option<(HWND,u64)>>=const{std::cell::Cell::new(None)};
    // Only the palette of a successful visible submission belongs here.
    static LAST_PALETTE:std::cell::Cell<Option<PaletteKey>>=const{std::cell::Cell::new(None)};
    static ALLOW:std::cell::Cell<bool>=const{std::cell::Cell::new(true)};
    // ComboLBox has a process-local CS_DROPSHADOW. SysShadow is a
    // separate full-height native window, not part of our ULW alpha mask.
    // Own only the bit we remove, and only while a custom list is open.
    static SHADOW_OWNER:std::cell::Cell<Option<HWND>>=const{std::cell::Cell::new(None)};
}
fn px(n:f32)->i32 {UI_SCALE.with(|v|(n*v.get()).round() as i32).max(1)}
pub(super) fn surface_color(p:appearance::Palette)->Rgb {mix(p.surface,p.text,0.045)}
pub(super) fn gutter_width()->i32 {px(18.)}
pub(super) fn content_pad()->i32 {px(5.)}
fn rail_spacing(compact:bool)->(i32,i32){
    if compact{(px(14.),px(3.))}else{(gutter_width(),content_pad())}
}
pub(super) fn field_motion()->bool{ALLOW.with(|v|v.get())}
unsafe fn read_motion()->bool{
    #[cfg(test)] if flyout_tests::force_shadow_probe_reduced(){ALLOW.with(|v|v.set(false));return false}
    let mut value=windows::core::BOOL(1);
    let _=SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,Some((&mut value as *mut windows::core::BOOL).cast()),SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    ALLOW.with(|v|v.set(value.as_bool()));value.as_bool()
}
fn session(list:HWND)->Option<Session>{SESSION.with(|v|v.get()).filter(|s|s.list==list)}
fn update(list:HWND,f:impl FnOnce(&mut Session)){
    if let Some(mut s)=session(list) {f(&mut s);s.revision=s.revision.wrapping_add(1);SESSION.with(|v|v.set(Some(s)));}
}
unsafe fn clock(list:HWND,run:bool){
    if run&&CLOCK.with(|v|v.get())!=Some(list) {
        if let Some(old)=CLOCK.with(|v|v.replace(Some(list))){stop_motion(old,TIMER);let _=KillTimer(Some(old),TIMER);}
        animate(list,TIMER);SetTimer(Some(list),TIMER,10,None);
    }else if !run&&CLOCK.with(|v|v.get())==Some(list){
        CLOCK.with(|v|v.set(None));stop_motion(list,TIMER);let _=KillTimer(Some(list),TIMER);
    }
}
unsafe fn suspend_native_shadow(list:HWND){
    let style=GetClassLongW(list,GCL_STYLE);
    if style&CS_DROPSHADOW.0!=0 {
        let old=SetClassLongW(list,GCL_STYLE,(style&!CS_DROPSHADOW.0) as i32);
        if old&CS_DROPSHADOW.0!=0&&GetClassLongW(list,GCL_STYLE)&CS_DROPSHADOW.0==0 {
            SHADOW_OWNER.with(|v|v.set(Some(list)));
        }
    }else if SHADOW_OWNER.with(|v|v.get().is_some()){
        // If native show replaces another custom list before its hide
        // notification, transfer that class-bit lease, never invent one.
        SHADOW_OWNER.with(|v|v.set(Some(list)));
    }
}
unsafe fn restore_native_shadow(list:HWND){
    if SHADOW_OWNER.with(|v|v.get())==Some(list){
        let style=GetClassLongW(list,GCL_STYLE);
        if style&CS_DROPSHADOW.0==0 {SetClassLongW(list,GCL_STYLE,(style|CS_DROPSHADOW.0) as i32);}
        if GetClassLongW(list,GCL_STYLE)&CS_DROPSHADOW.0!=0 {SHADOW_OWNER.with(|v|v.set(None));}
    }
}
unsafe fn close(list:HWND){
    context_help::hide_for(list);clock(list,false);if session(list).is_some(){
        SESSION.with(|v|v.set(None));BACK.with(|v|v.borrow_mut().take());LAST.with(|v|v.set(None));LAST_PALETTE.with(|v|v.set(None));
    }
}
// The profile row inset, hit rect and painted X use the same physical lane.
// Its last pixels never touch the rail or native popup border.
fn row_end(s:Session)->i32 {s.m.right()-if s.profile||s.font{px(2.)}else{0}}
fn x_left(right:i32)->i32{right-px(32.)}
fn presented_hit(mut s:Session,x:i32,y:i32)->bool{
    // A desired phase is not yet a hit surface if ULW rejected that frame.
    // Keep the accepted geometry clickable during a normal successful reveal.
    s.reveal=s.reveal.min(s.opening.presented);
    frame::interactive(s,x,y)
}
fn row_hit(s:Session,x:i32,y:i32)->Option<i32>{
    // Compose hover for the frame being drawn. Native input is separately
    // gated by presented_hit, so a failed submission cannot select that row.
    frame::interactive(s,x,y).then(||s.m.hit(x,y,s.view.offset)).flatten()
}
unsafe fn inline_slot(s:Session,row:i32)->Option<usize>{
    if row<0 || (!s.profile && !s.font){return None}
    let item=send(s.combo,CB_GETITEMDATA,WPARAM(row as usize),LPARAM(0)).0;
    if s.font {font_removal::from_item(item).map(|id|id as usize)}
    else {(item>=0 && profiles::removable(item as usize)).then_some(item as usize)}
}
unsafe fn request_action(combo:HWND,target:usize){
    if GetDlgCtrlID(combo)==profiles::SELECT {profiles::request_inline(combo,target)}
    else if let Ok(id)=u32::try_from(target){font_removal::request(combo,id)}
}
unsafe fn inline_hit(s:Session,x:i32,y:i32)->Option<usize>{
    if !s.profile && !s.font{return None}
    let row=row_hit(s,x,y)?;
    let top=s.m.y(row,s.view.offset);
    let bounds=RECT{left:s.m.pad,top,right:row_end(s),bottom:top+s.m.row};
    if !inline_action::geometry(bounds).contains(x,y){return None}
    inline_slot(s,row)
}
pub(super) unsafe fn over_action(combo:HWND,x:i32,y:i32)->bool{
    SESSION.with(|v|v.get()).filter(|s|s.combo==combo)
        .is_some_and(|s|presented_hit(s,x,y) && inline_hit(s,x,y).is_some())
}
pub(super) unsafe fn inline_delete_key(combo:HWND)->bool{
    let profile=GetDlgCtrlID(combo)==profiles::SELECT;
    if (!profile && font_removal::selector()!=Some(combo)) || send(combo,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0==0{return false}
    let at=SESSION.with(|v|v.get()).filter(|s|s.combo==combo)
        .and_then(|s|s.cursor.is_none().then_some(s.hot).flatten()).map(|i|i as isize).unwrap_or_else(||send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0);
    if at>=0{
        let item=send(combo,CB_GETITEMDATA,WPARAM(at as usize),LPARAM(0)).0;
        let target=if profile{(item>=0 && profiles::removable(item as usize)).then_some(item as usize)}
            else{font_removal::from_item(item).map(|id|id as usize)};
        if let Some(target)=target{request_action(combo,target);}
    }
    true
}
fn hover(s:&mut Session){if let Some((x,y))=s.cursor {s.hot=row_hit(*s,x,y);}}
fn pointer(list:HWND,at:Option<(i32,i32)>,hot:Option<i32>){
    if let Some(mut s)=session(list){
        let hit=|pos:Option<(i32,i32)>|pos.and_then(|(x,y)|unsafe{inline_hit(s,x,y)});
        // Inline keyboard focus depends on the input mode as well as row and X hover.
        if s.hot!=hot || hit(s.cursor)!=hit(at) || ((s.profile || s.font) && s.cursor.is_none()!=at.is_none()){s.hot=hot;s.revision=s.revision.wrapping_add(1);}
        s.cursor=at;SESSION.with(|v|v.set(Some(s)));
    }
}
unsafe fn draw(list:HWND,print:Option<HDC>){
    let Some(s)=session(list)else{return};
    let p=ui_palette();let key=palette_key(p);
    if print.is_none() && ((LAST.with(|v|v.get())==Some((list,s.revision))&&LAST_PALETTE.with(|v|v.get())==Some(key))||!IsWindowVisible(list).as_bool()){return}
    if BUSY.with(|v|v.replace(true)){return}
    struct Guard;impl Drop for Guard{fn drop(&mut self){BUSY.with(|v|v.set(false));}}
    let _guard=Guard;
    let stored=BACK.with(|v|v.borrow_mut().take());
    if let Some(mut frame)=stored.filter(|f|f.sized(s.m)).or_else(||frame::Frames::new(s.m)){
        frame.compose(s,p);
        if session(list).is_none_or(|live|live.start!=s.start){return}
        // A nested native message can change the parent palette while the
        // frame is composed. Never submit that stale frame as current.
        if print.is_none()&&palette_key(ui_palette())!=key{
            if IsWindowVisible(list).as_bool(){let _=InvalidateRect(Some(list),None,false);}
            return
        }
        if let Some(dc)=print {frame.print(dc)}
        else if IsWindowVisible(list).as_bool()&&GetWindowLongW(list,GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0==0 {
            if frame.submit(s){
                // Only a successful visible submission of this actual session
                // moves its accepted-frame clock. WM_PRINTCLIENT and stale
                // frames do not start or progress the opening.
                if let Some(mut live)=session(list).filter(|live|live.start==s.start&&IsWindowVisible(list).as_bool()) {
                    live.opening.accepted(Instant::now(),s.reveal);
                    SESSION.with(|v|v.set(Some(live)));
                    LAST.with(|v|v.set(Some((list,s.revision))));
                    LAST_PALETTE.with(|v|v.set(Some(key)));
                }
            }
        }
        if session(list).is_some_and(|live|live.start==s.start){BACK.with(|v|*v.borrow_mut()=Some(frame));}
    }
}
pub(super) unsafe fn sync_theme(combo:HWND,changed:bool){
    if let Some(s)=SESSION.with(|v|v.get()).filter(|s|s.combo==combo){
        // No changes to geometry, contents, selection, or opening clock.
        // The usual draw guard also suppresses duplicate accepted frames.
        if LAST_PALETTE.with(|v|v.get())!=Some(palette_key(ui_palette())){
            draw(s.list,None);
            if session(s.list).is_some_and(|live|live.start==s.start)&&LAST_PALETTE.with(|v|v.get())!=Some(palette_key(ui_palette())){
                // BUSY or a rejected ULW must not consume the palette update.
                // WM_PAINT and the existing parent hover tick retry it.
                let _=InvalidateRect(Some(s.list),None,false);
            }
        }
    }else if changed{
        // Preserve the native fallback when no custom viewport is active.
        let mut info=COMBOBOXINFO{cbSize:size_of::<COMBOBOXINFO>() as u32,..Default::default()};
        if GetComboBoxInfo(combo,&mut info).is_ok(){let _=InvalidateRect(Some(info.hwndList),None,false);}
    }
}
unsafe fn redraw(list:HWND){
    if session(list).is_some_and(|s|s.reduced&&s.view.moving()){update(list,|s|s.view.advance(0.,true));}
    if let Some(s)=session(list){
        let pending=|s:Session|s.view.moving()||s.reveal<1.||(!s.reduced&&s.opening.presented<1.);
        clock(list,pending(s));draw(list,None);
        if let Some(live)=session(list){
            if !live.reduced&&live.reveal>=1.&&live.opening.presented<1.&&live.opening.expired(live.start,Instant::now()) {
                // Terminal full-frame retry also failed. Preserve the last
                // displayed hit mask, then close native dropdown rather than
                // leaving an invisible interactive list or an endless timer.
                update(list,|s|s.reveal=s.opening.presented);
                send(live.combo,CB_SHOWDROPDOWN,WPARAM(0),LPARAM(0));
            }else{
                // Reaching phase=1 is not success until the native layer
                // accepted that final frame. Keep retries alive on transient
                // failure, but stop immediately after accepted completion.
                clock(list,pending(live));
            }
        }else{clock(list,false);}
    }
}
unsafe fn advance(list:HWND){
    let Some(old)=session(list)else{clock(list,false);return};
    if old.view.moving()||old.reveal<1. {
        update(list,|s|{
            let now=Instant::now();let dt=now.duration_since(s.last).as_secs_f64();s.last=now;
            s.view.advance(dt,s.reduced);
            s.reveal=s.opening.phase(s.start,now,s.reveal,s.reduced,s.m);
            hover(s);
        });
    }
    redraw(list);
}
pub(super) unsafe fn attach(combo:HWND){
    let mut i=COMBOBOXINFO{cbSize:size_of::<COMBOBOXINFO>() as u32,..Default::default()};
    if GetComboBoxInfo(combo,&mut i).is_err(){return} let list=i.hwndList;
    if SetWindowSubclass(list,Some(proc),3,combo.0 as usize).as_bool(){
        let style=GetWindowLongW(list,GWL_STYLE) as u32;
        SetWindowLongW(list,GWL_STYLE,((style & !style_bits(combo))|LBS_NOINTEGRALHEIGHT as u32) as i32);
        let style=GetWindowLongW(list,GWL_EXSTYLE) as u32;
        SetWindowLongW(list,GWL_EXSTYLE,(style & !edge_bits(combo)) as i32);
        let _=SetWindowPos(list,None,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE|SWP_FRAMECHANGED);
    }
}
const STYLE_BITS:u32=WS_VSCROLL.0|WS_BORDER.0|WS_DLGFRAME.0;
const EDGE_BITS:u32=WS_EX_CLIENTEDGE.0|WS_EX_STATICEDGE.0|WS_EX_WINDOWEDGE.0;
unsafe fn style_bits(combo:HWND)->u32{
    STYLE_BITS|if GetDlgCtrlID(combo)==profiles::SELECT{WS_HSCROLL.0|WS_THICKFRAME.0}else{0}
}
unsafe fn edge_bits(combo:HWND)->u32{
    EDGE_BITS|if GetDlgCtrlID(combo)==profiles::SELECT{WS_EX_DLGMODALFRAME.0}else{0}
}
// The rule belongs to the top of row, so either neighbouring pill can mask it.
fn profile_boundary_touches(row:i32,selected:i32,hot:Option<i32>)->bool {
    row>0 && [row-1,row].into_iter().any(|i|i==selected||Some(i)==hot)
}
#[test]
fn profile_rule_hides_only_its_two_neighbours(){
    let hidden=|selected,hot|(0..8).filter(|&i|profile_boundary_touches(i,selected,hot)).collect::<Vec<_>>();
    assert!(hidden(-1,None).is_empty());
    assert_eq!(hidden(0,None),[1]);
    assert_eq!(hidden(2,None),[2,3]);
    assert_eq!(hidden(-1,Some(4)),[4,5]);
    assert_eq!(hidden(2,Some(5)),[2,3,5,6]);
    assert_eq!(hidden(7,Some(7)),[7]);
}
pub(super) unsafe fn native_profile_boundary_touches(combo:HWND,row:i32,row_hot:bool)->bool {
    if let Some(s)=SESSION.with(|v|v.get()).filter(|s|s.combo==combo) {
        return profile_boundary_touches(row,s.selected,if row_hot{Some(row)}else{s.hot})
    }
    let selected=if DROPPED.with(|v|v.get()==Some(combo)){OPEN_INDEX.with(|v|v.get() as i32)}else{-1};
    let hot=if row_hot{row}else{send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0 as i32};
    profile_boundary_touches(row,selected,Some(hot))
}
pub(super) fn visible_gutter(combo:HWND)->i32 {
    SESSION.with(|v|v.get()).filter(|s|s.combo==combo&&s.m.scrolling()).map_or(0,|s|s.m.rail_gutter)
}
pub(super) unsafe fn defer_row(item:&DrawItem)->bool{
    SESSION.with(|v|v.get()).is_some_and(|s|s.combo==item.hwnd&&WindowFromDC(item.dc)==s.list)
}
pub(super) unsafe fn combo_key(combo:HWND,before:bool) {
    if let Some(s)=SESSION.with(|v|v.get()).filter(|s|s.combo==combo) {
        send(s.list,if before{KEY_BEFORE}else{KEY_AFTER},WPARAM(0),LPARAM(0));
    }
}
fn fit(field:RECT,bounds:RECT,wanted:i32,gap:i32)->Option<(RECT,bool)> {
    let width=(field.right-field.left).min(bounds.right-bounds.left);
    let above_edge=(field.top-gap).min(bounds.bottom);let below_edge=(field.bottom+gap).max(bounds.top);
    let (a,b)=(above_edge-bounds.top,bounds.bottom-below_edge);let up=b<wanted&&a>b;
    let h=wanted.min(if up{a}else{b});if width<=0||h<=0{return None}
    let left=field.left.clamp(bounds.left,bounds.right-width);let top=if up{above_edge-h}else{below_edge};
    Some((RECT{left,top,right:left+width,bottom:top+h},up))
}
// The closed field retains its original bounds. Only this metadata-heavy popup
// is sized from its real row font; fit() shifts it left when the field is near an edge.
unsafe fn version_width(combo:HWND,count:i32,field_width:i32)->i32{
    let f=HFONT(send(combo,WM_GETFONT,WPARAM(0),LPARAM(0)).0 as _);
    // Outer insets, option padding, selection check and the independent scroll rail.
    let reserve=2*content_pad()+2*px(9.)+px(20.)+gutter_width()+px(3.);
    (0..count.min(34)).map(|i|{
        let name=combo_text(combo,i as usize);
        mask_text_width(f,lyrics::variants::compact_caption(&name)).saturating_add(reserve)
    }).max().unwrap_or(field_width).min(px(420.)).max(field_width)
}
unsafe fn version_overflow(s:Session,index:i32){
    if GetDlgCtrlID(s.combo)!=VERSIONS || index<0 || index>=s.m.count || s.view.moving(){return}
    let name=combo_text(s.combo,index as usize);
    let f=HFONT(send(s.combo,WM_GETFONT,WPARAM(0),LPARAM(0)).0 as _);
    let w=row_end(s)-s.m.pad-2*px(9.)-if index==s.selected{px(20.)}else{0};
    // Every real edition has details excluded from its compact visual row, even
    // when the entire short row fits. Automatic/saved rows keep the overflow-only behavior.
    let detail=lyrics::variants::full_caption(&name);
    if detail.is_none()&&mask_text_width(f,&name)<=w {context_help::hide_for(s.list);return}
    let body=detail.unwrap_or(&name);
    if let Ok(owner)=GetParent(s.combo){
        let mut pt=POINT{x:s.m.pad+px(9.),y:(s.m.y(index,s.view.offset)+s.m.row).min(s.m.h)+px(2.)};
        let _=ClientToScreen(s.list,&mut pt);context_help::show_row(owner,s.list,body,pt.x,pt.y);
    }
}
unsafe fn begin(list:HWND,combo:HWND,pos:&mut WINDOWPOS) {
    let mut field=RECT::default();let mut bounds=RECT::default();
    if GetWindowRect(combo,&mut field).is_err()||!GetParent(combo).is_ok_and(|p|GetWindowRect(p,&mut bounds).is_ok()){return}
    let mut mi=MONITORINFO{cbSize:size_of::<MONITORINFO>() as u32,..Default::default()};
    if GetMonitorInfoW(MonitorFromWindow(combo,MONITOR_DEFAULTTONEAREST),&mut mi).as_bool(){
        let a=mi.rcWork;bounds=RECT{left:bounds.left.max(a.left),top:bounds.top.max(a.top),right:bounds.right.min(a.right),bottom:bounds.bottom.min(a.bottom)};
    }
    bounds.top+=px(5.);bounds.bottom-=px(5.);
    let count=send(combo,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0.max(0) as i32;
    let row=(send(combo,CB_GETITEMHEIGHT,WPARAM(0),LPARAM(0)).0 as i32).max(1);
    let pad=content_pad();let wanted=2*pad+row*count.clamp(1,8);
    if GetDlgCtrlID(combo)==VERSIONS {field.right=field.left.saturating_add(version_width(combo,count,field.right-field.left));}
    let Some((r,up))=fit(field,bounds,wanted,px(GAP_DIP)).filter(|(r,_)|r.bottom-r.top>=wanted.min(row+2*pad))
        else{let _=PostMessageW(Some(combo),CB_SHOWDROPDOWN,WPARAM(0),LPARAM(0));pos.flags &= !SWP_SHOWWINDOW;return};
    let (w,h)=(r.right-r.left,r.bottom-r.top);(pos.x,pos.y,pos.cx,pos.cy)=(r.left,r.top,w,h);pos.flags &= !(SWP_NOMOVE|SWP_NOSIZE);
    if let Some(old)=SESSION.with(|v|v.get()) {close(old.list);}
    let profile=GetDlgCtrlID(combo)==profiles::SELECT;
    let font=font_removal::selector()==Some(combo);
    let (rail_gutter,rail_pad)=rail_spacing(profile||font);
    let m=Metrics{w,h,pad,row,count,gutter:gutter_width(),rail_gutter,rail_pad};
    let selected=send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0 as i32;
    let raw_top=DefSubclassProc(list,LB_GETTOPINDEX,WPARAM(0),LPARAM(0)).0.max(0) as i32;
    let mut view=View::new(m,raw_top);view.ensure(m,selected);
    let reduced=!read_motion();let now=Instant::now();
    SESSION.with(|v|v.set(Some(Session{list,combo,m,view,selected,hot:None,cursor:None,captured:false,profile,font,inline_down:None,blocked_press:false,up,start:now,last:now,reveal:if reduced{1.}else{0.},opening:OpeningClock::default(),reduced,revision:1})));
    let ex=GetWindowLongW(list,GWL_EXSTYLE) as u32;
    if ex&WS_EX_TRANSPARENT.0==0 {
        // Suppress the native rectangular shadow *before* show. Only the
        // antialiased accepted C frame may cover the parent/footer.
        suspend_native_shadow(list);
        // Reset any previous constant-alpha convention before using ULW_ALPHA.
        if ex&WS_EX_LAYERED.0!=0 {SetWindowLongW(list,GWL_EXSTYLE,(ex & !WS_EX_LAYERED.0) as i32);}
        SetWindowLongW(list,GWL_EXSTYLE,(ex|WS_EX_LAYERED.0) as i32);
        let no_round=1i32;let no_border=0xfffffffeu32;
        let _=set_dwm_attribute(list,33,&no_round as *const _ as *const c_void,4);
        let _=set_dwm_attribute(list,34,&no_border as *const _ as *const c_void,4);
        // No binary SetWindowRgn: ULW_ALPHA is both the antialiased visual
        // silhouette and zero-alpha mouse hit mask, including its corners.
    }
    clock(list,!reduced);
}
unsafe fn native(list:HWND,msg:u32,wp:WPARAM,lp:LPARAM)->LRESULT {
    let last=RAW.with(|v|v.replace(true));let ret=DefSubclassProc(list,msg,wp,lp);RAW.with(|v|v.set(last));ret
}
unsafe fn sync_top(s:Session)->i32{
    let expected=s.m.first(s.view.offset);
    let mut n=native(s.list,LB_GETTOPINDEX,WPARAM(0),LPARAM(0)).0 as i32;
    if n!=expected {native(s.list,LB_SETTOPINDEX,WPARAM(expected as usize),LPARAM(0));n=native(s.list,LB_GETTOPINDEX,WPARAM(0),LPARAM(0)).0 as i32;}
    n
}
fn pack(x:i32,y:i32)->LPARAM {LPARAM(((x as u16 as u32)|((y as u16 as u32)<<16)) as isize)}
unsafe fn finish_key(list:HWND){
    let idx=native(list,LB_GETCURSEL,WPARAM(0),LPARAM(0)).0 as i32;
    update(list,|s|{s.cursor=None;s.hot=(idx>=0).then_some(idx);s.view.ensure(s.m,idx);});
    redraw(list);
}
unsafe extern "system" fn proc(list:HWND,msg:u32,wp:WPARAM,lp:LPARAM,id:usize,owner:usize)->LRESULT{
    crate::diagnostics::dispatch(||{
        let combo=HWND(owner as *mut c_void);
        if RAW.with(|v|v.get())&&matches!(msg,LB_GETTOPINDEX|LB_SETTOPINDEX|LB_GETITEMRECT|LB_ITEMFROMPOINT|LB_SETCARETINDEX|LB_SETCURSEL){return DefSubclassProc(list,msg,wp,lp)}
        if msg==WM_STYLECHANGING&&lp.0!=0 {
            let style=&mut *(lp.0 as *mut STYLESTRUCT);
            if wp.0 as i32==GWL_STYLE.0 {style.styleNew=(style.styleNew & !style_bits(combo))|LBS_NOINTEGRALHEIGHT as u32}
            if wp.0 as i32==GWL_EXSTYLE.0 {style.styleNew &= !edge_bits(combo)}
        }
        if msg==WM_WINDOWPOSCHANGING&&lp.0!=0 {
            let p=&mut *(lp.0 as *mut WINDOWPOS);if p.flags.contains(SWP_SHOWWINDOW)&&!BUSY.with(|v|v.get()){begin(list,combo,p);}
        }
        if msg==WM_NCDESTROY {restore_native_shadow(list);close(list);let _=RemoveWindowSubclass(list,Some(proc),id);return DefSubclassProc(list,msg,wp,lp)}
        // WM_SHOWWINDOW can clear SESSION before the actual hide-position
        // notification. Restore the owned class bit after native hide even
        // in that case, never in the middle of the visible reveal.
        if msg==WM_WINDOWPOSCHANGED&&lp.0!=0&&(*(lp.0 as *const WINDOWPOS)).flags.contains(SWP_HIDEWINDOW){
            let ret=DefSubclassProc(list,msg,wp,lp);close(list);restore_native_shadow(list);return ret
        }
        if msg==WM_SHOWWINDOW&&wp.0==0 {
            close(list);let ret=DefSubclassProc(list,msg,wp,lp);
            if !IsWindowVisible(list).as_bool(){restore_native_shadow(list);}return ret
        }
        // A native theme can send non-client paint even before the first
        // layered frame. The profile popup has no native border at any stage.
        if GetDlgCtrlID(combo)==profiles::SELECT && matches!(msg,WM_NCPAINT|WM_NCACTIVATE){
            return LRESULT(if msg==WM_NCACTIVATE{1}else{0});
        }
        let Some(s)=session(list)else{return DefSubclassProc(list,msg,wp,lp)};
        match msg {
            WM_TIMER if wp.0==TIMER=>{advance(list);return LRESULT(0)}
            WM_ERASEBKGND=>return LRESULT(1),
            WM_NCPAINT=>return LRESULT(0),
            WM_PAINT=>{let mut p=PAINTSTRUCT::default();BeginPaint(list,&mut p);let _=EndPaint(list,&p);draw(list,None);return LRESULT(0)}
            WM_PRINT|WM_PRINTCLIENT if wp.0!=0=>{draw(list,Some(HDC(wp.0 as *mut c_void)));return LRESULT(0)}
            WM_WINDOWPOSCHANGED if lp.0!=0=>{
                let p=*(lp.0 as *const WINDOWPOS);
                let ret=DefSubclassProc(list,msg,wp,lp);
                if !BUSY.with(|v|v.get()) && (p.flags.contains(SWP_SHOWWINDOW)||!p.flags.contains(SWP_NOSIZE)){
                    let mut r=RECT::default();
                    if GetClientRect(list,&mut r).is_ok()&&r.right>0&&r.bottom>0&&(s.m.w,s.m.h)!=(r.right,r.bottom){
                        update(list,|s|{s.m.w=r.right;s.m.h=r.bottom;s.view.set(s.m,s.view.offset);});
                    }
                    // Some native themes constrain a list size during show.
                    // Anchor the actual rectangle after the native adjustment;
                    // a shorter upward list must not leave a second unwanted gap.
                    let mut win=RECT::default();let mut field=RECT::default();
                    if GetWindowRect(list,&mut win).is_ok()&&GetWindowRect(combo,&mut field).is_ok() {
                        let top=if s.up{field.top-px(GAP_DIP)-(win.bottom-win.top)}else{field.bottom+px(GAP_DIP)};
                        if win.top!=top {
                            let _=SetWindowPos(list,None,win.left,top,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);
                        }
                    }
                    redraw(list);
                }return ret
            }
            WM_MOUSEWHEEL =>{
                context_help::hide_for(list);
                // Fractional wheel deltas are not truncated to detents or rows.
                let delta=(wp.0>>16) as i16 as f64;
                let lines=system_wheel_lines();
                update(list,|s|{let now=Instant::now();s.view.advance(now.duration_since(s.last).as_secs_f64(),s.reduced);s.last=now;
                    s.view.wheel(s.m,delta,s.reduced,lines);hover(s);});
                redraw(list);return LRESULT(0)
            }
            LB_GETTOPINDEX=>return LRESULT(s.m.first(s.view.offset) as isize),
            LB_SETTOPINDEX=>{
                let i=wp.0 as i32;if !(0..s.m.count).contains(&i){return LRESULT(-1)}
                update(list,|s|{s.view.set(s.m,i as f64*s.m.row as f64);hover(s);});redraw(list);return LRESULT(0)
            }
            LB_GETITEMRECT if lp.0!=0=>{
                let i=wp.0 as i32;if !(0..s.m.count).contains(&i){return LRESULT(-1)}
                let y=s.m.y(i,s.view.offset);*(lp.0 as *mut RECT)=RECT{left:s.m.pad,top:y,right:s.m.right(),bottom:y+s.m.row};
                return LRESULT(0)
            }
            LB_ITEMFROMPOINT=>{
                let (x,y)=(lp.0 as i16 as i32,(lp.0>>16) as i16 as i32);
                if presented_hit(s,x,y){if let Some(i)=row_hit(s,x,y){return LRESULT(i as isize)}}
                return LRESULT(1<<16)
            }
            WM_THEMECHANGED|WM_SETTINGCHANGE|WM_DPICHANGED|WM_SETFONT|
            LB_ADDSTRING|LB_INSERTSTRING|LB_DELETESTRING|LB_RESETCONTENT|LB_SETITEMHEIGHT=>{
                let ret=native(list,msg,wp,lp);
                if session(list).is_some(){
                    let row=(send(combo,CB_GETITEMHEIGHT,WPARAM(0),LPARAM(0)).0 as i32).max(1);
                    let count=(send(combo,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0 as i32).max(0);
                    let reduced=!read_motion();
                    BACK.with(|v|v.borrow_mut().take());
                    update(list,|s|{let line=s.view.offset/s.m.row as f64;
                        s.m.pad=content_pad();s.m.gutter=gutter_width();s.m.row=row;s.m.count=count;
                        (s.m.rail_gutter,s.m.rail_pad)=rail_spacing(s.profile||s.font);
                        s.view.set(s.m,line*row as f64);s.reduced=reduced;if reduced{s.reveal=1.}hover(s);
                    });redraw(list);
                }return ret
            }
            WM_GETOBJECT=>{sync_top(s);return native(list,msg,wp,lp)}
            KEY_BEFORE=>{update(list,|s|{s.view.set(s.m,s.view.offset);s.reveal=1.;});sync_top(s);redraw(list);return LRESULT(0)}
            KEY_AFTER=>{finish_key(list);if let Some(s)=session(list){if let Some(i)=s.hot{version_overflow(s,i);}}return LRESULT(0)}
            WM_KEYDOWN|WM_CHAR=>{
                if msg==WM_KEYDOWN && wp.0==0x2e && inline_delete_key(combo){return LRESULT(0)}
                // Direct list Escape must also leave the accepted reveal
                // intact while native cancellation/selection handling runs.
                if wp.0!=0x1b{update(list,|s|{s.view.set(s.m,s.view.offset);s.reveal=1.;});sync_top(s);redraw(list);}
                let ret=native(list,msg,wp,lp);if session(list).is_some(){finish_key(list);
                    if let Some(s)=session(list){if let Some(i)=s.hot{version_overflow(s,i);}}}return ret
            }
            LB_SETCURSEL|LB_SETCARETINDEX=>{
                let ret=native(list,msg,wp,lp);if ret.0>=0&&session(list).is_some(){finish_key(list);}return ret
            }
            WM_VSCROLL=>{
                context_help::hide_for(list);
                let part=wp.0 as u16 as u32;let base=s.view.offset;let r=s.m.row as f64;let page=s.m.content_h() as f64;
                let to=match part {0=>base-r,1=>base+r,2=>base-page,3=>base+page,4|5=>(wp.0>>16) as u16 as f64*r,
                    6=>0.,7=>s.m.max(),_=>base};
                update(list,|s|{s.view.set(s.m,to);hover(s);});redraw(list);return LRESULT(0)
            }
            0x02a1 if GetDlgCtrlID(combo)==VERSIONS=>{ // WM_MOUSEHOVER
                if let Some((x,y))=s.cursor {if presented_hit(s,x,y){if let Some(i)=row_hit(s,x,y){version_overflow(s,i);}}}return LRESULT(0)
            }
            0x02a3=>{context_help::hide_for(list);pointer(list,None,None);redraw(list);return LRESULT(0)} // WM_MOUSELEAVE
            WM_CANCELMODE|WM_CAPTURECHANGED=>{
                if s.view.grab.is_some() || s.inline_down.is_some() || s.blocked_press{update(list,|s|{s.view.grab=None;s.captured=false;s.inline_down=None;s.blocked_press=false;});redraw(list);}
            }
            WM_MOUSEMOVE|WM_LBUTTONDOWN|WM_LBUTTONDBLCLK|WM_LBUTTONUP|WM_NCLBUTTONDOWN|WM_NCLBUTTONDBLCLK|WM_NCLBUTTONUP=>{
                let mut pt=POINT{x:lp.0 as i16 as i32,y:(lp.0>>16) as i16 as i32};
                if matches!(msg,WM_NCLBUTTONDOWN|WM_NCLBUTTONDBLCLK|WM_NCLBUTTONUP){let _=ScreenToClient(list,&mut pt);}
                let (x,y)=(pt.x,pt.y);
                if GetDlgCtrlID(combo)==VERSIONS{
                    if msg==WM_MOUSEMOVE&&wp.0&1==0&&s.view.grab.is_none(){
                        let hit=row_hit(s,x,y);if hit!=s.hot{context_help::hide_for(list);}
                        let mut t=TRACKMOUSEEVENT{cbSize:size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags:windows::Win32::UI::Input::KeyboardAndMouse::TME_HOVER|TME_LEAVE,
                            hwndTrack:list,dwHoverTime:500};
                        let _=TrackMouseEvent(&mut t);
                    }else{context_help::hide_for(list);}
                }
                if msg==WM_MOUSEMOVE&&s.cursor.is_none()&&s.view.grab.is_none(){
                    let mut track=TRACKMOUSEEVENT{cbSize:size_of::<TRACKMOUSEEVENT>() as u32,dwFlags:TME_LEAVE,hwndTrack:list,..Default::default()};
                    let _=TrackMouseEvent(&mut track);
                }
                let down=matches!(msg,WM_LBUTTONDOWN|WM_LBUTTONDBLCLK|WM_NCLBUTTONDOWN|WM_NCLBUTTONDBLCLK);
                let up=matches!(msg,WM_LBUTTONUP|WM_NCLBUTTONUP);
                // A layered popup can still receive captured mouse messages for
                // clear pixels. The reveal's actual premultiplied-alpha mask
                // gates hit detection, including matching up after a blocked down.
                let inside=x>=0&&x<s.m.w&&y>=0&&y<s.m.h;
                if s.blocked_press || (inside && s.view.grab.is_none() &&
                    s.inline_down.is_none() && !presented_hit(s,x,y)) {
                    if down || up {update(list,|s|s.blocked_press=down);}
                    pointer(list,if msg==WM_MOUSEMOVE&&inside&&!s.blocked_press&&wp.0&1==0 {Some((x,y))}else{None},None);redraw(list);
                    if up && !s.blocked_press {return native(list,WM_CANCELMODE,WPARAM(0),LPARAM(0))}
                    return LRESULT(0)
                }
                let target=inline_hit(s,x,y);
                if s.view.grab.is_none() && (s.inline_down.is_some() ||
                    (target.is_some() && (down || (msg==WM_MOUSEMOVE && wp.0&1==0)))) {
                    if down{update(list,|s|{s.view.set(s.m,s.view.offset);s.inline_down=target;});}
                    pointer(list,Some((x,y)),row_hit(s,x,y));redraw(list);
                    if up{
                        let activate=s.inline_down.filter(|slot|Some(*slot)==target);
                        update(list,|s|s.inline_down=None);redraw(list);
                        if let Some(slot)=activate{request_action(combo,slot);}
                    }
                    // Neither hover nor a click on X is forwarded to the native
                    // listbox. That would browse/apply the neighbouring style.
                    return LRESULT(0)
                }
                if s.view.grab.is_some() {
                    let capture=s.captured;
                    let mut v=s.view;v.drag(s.m,y);if !up&&v.offset==s.view.offset{return LRESULT(0)}
                    update(list,|s|{s.view=v;if up{s.view.grab=None;s.captured=false;}s.cursor=None;s.hot=None;});
                    if up&&capture&&GetCapture()==list{let _=ReleaseCapture();}
                    redraw(list);return LRESULT(0)
                }
                if s.m.thumb_box(x,y){
                    if down{let capture=GetCapture()!=list;if capture{let _=SetCapture(list);}
                        update(list,|s|{s.view.begin(s.m,y);s.captured=capture;s.cursor=None;s.hot=None;s.last=Instant::now();});}
                    else {pointer(list,Some((x,y)),None);}
                    redraw(list);return LRESULT(0)
                }
                if let Some(row)=row_hit(s,x,y) {
                    if down {update(list,|s|{s.view.set(s.m,s.view.offset);});}
                    pointer(list,Some((x,y)),Some(row));
                    redraw(list);
                    // Preserve native selection/commit/cancel notifications while
                    // mapping this exact visible pixel to its actual native item.
                    let top=sync_top(s);let native_y=((row-top)*s.m.row+s.m.row/2).clamp(0,s.m.h-1);
                    return native(list,msg,wp,pack(x.clamp(0,s.m.w-1),native_y))
                }
                if x>=0&&x<s.m.w&&y>=0&&y<s.m.h {
                    pointer(list,Some((x,y)),None);redraw(list);return LRESULT(0)
                }
            }
            _=>{}
        }
        DefSubclassProc(list,msg,wp,lp)
    })
}

    #[test]
    fn same_row_pointer_mode_invalidates_inline_keyboard_outline_only_when_changed(){
        struct Reset(Option<Session>,f32);
        impl Drop for Reset {fn drop(&mut self){
            SESSION.with(|v|v.set(self.0));
            UI_SCALE.with(|v|v.set(self.1));
        }}
        let _reset=Reset(SESSION.with(|v|v.get()),UI_SCALE.with(|v|v.replace(1.)));
        for (profile,font) in [(true,false),(false,true),(false,false)]{
            let (rail_gutter,rail_pad)=rail_spacing(profile||font);
            let m=Metrics{w:320,h:274,pad:5,row:if font{33}else{32},count:12,gutter:18,rail_gutter,rail_pad};
            let list=HWND::default();let now=Instant::now();
            let state=Session{list,combo:HWND::default(),m,view:View::new(m,0),selected:1,
                hot:Some(1),cursor:None,captured:false,profile,font,inline_down:None,
                blocked_press:false,up:false,start:now,last:now,reveal:1.,opening:OpeningClock::default(),
                reduced:true,revision:7};
            SESSION.with(|v|v.set(Some(state)));
            let y=m.y(1,0.)+m.row/2;let first=(m.pad+10,y);let second=(m.pad+18,y);
            assert!(!inline_action::geometry(RECT{left:m.pad,top:m.y(1,0.),right:row_end(state),bottom:m.y(2,0.)}).contains(first.0,first.1));
            // No HWND calls: both points are in the label lane, not the X.
            let delta=u64::from(profile||font);
            pointer(list,Some(first),Some(1));
            assert_eq!(session(list).unwrap().revision,7+delta);
            assert_eq!(session(list).unwrap().cursor,Some(first));
            pointer(list,Some(second),Some(1));
            assert_eq!(session(list).unwrap().revision,7+delta);
            pointer(list,None,Some(1));
            assert_eq!(session(list).unwrap().revision,7+2*delta);
            assert!(session(list).unwrap().cursor.is_none());
        }
    }

    #[test]
    fn profile_inline_lane_is_inside_row_and_outside_scrollbar_at_four_dpis(){
        let old=UI_SCALE.with(|v|v.get());
        for scale in [1.0,1.25,1.5,2.0]{
            UI_SCALE.with(|v|v.set(scale));
            let (rail_gutter,rail_pad)=rail_spacing(true);
            let m=Metrics{w:px(300.),h:px(260.),pad:content_pad(),row:px(32.),count:12,gutter:gutter_width(),rail_gutter,rail_pad};
            let right=m.right()-px(2.);
            let left=x_left(right);
            assert!(left>=m.pad+px(110.));
            assert!(m.hit(left+px(7.),m.pad+m.row/2,0.).is_some());
            assert!(right-px(3.)>left);
            assert!(right<m.right() && !m.thumb_box(right-1,m.pad+4));
            assert!(m.thumb_box(m.right(),m.pad+4));
        }
        UI_SCALE.with(|v|v.set(old));
    }
