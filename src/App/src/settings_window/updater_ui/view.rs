//! Real native child buttons and bounded, keyboard-scrollable plain-text release notes.
use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus,SetFocus,IsWindowEnabled,SetActiveWindow};
use std::cell::{Cell,RefCell};
use windows::Win32::UI::Accessibility::{HIGHCONTRASTW,HCF_HIGHCONTRASTON};
use windows::Win32::UI::Controls::{EM_LINESCROLL,EM_SCROLL,EM_SCROLLCARET,EM_SETRECT,EM_SETRECTNP,EM_SETSEL,STATE_SYSTEM_INVISIBLE,STATE_SYSTEM_UNAVAILABLE,STATE_SYSTEM_PRESSED};
use windows::Win32::UI::Shell::{DefSubclassProc,RemoveWindowSubclass,SetWindowSubclass};
pub(super) const CANCEL:usize=202;
pub(super) const ACCEPT:usize=203;
const NOTES:usize=204;
#[derive(Clone)]
pub(super) struct Snapshot{pub phase:Phase,pub signature_error:bool,pub version:String,pub bytes:u64,pub total:u64,pub start:Instant,pub scale:f32,pub layout:Option<Geometry>}
impl Snapshot{pub fn new()->Self{Self{phase:Phase::Preparing,signature_error:false,version:String::new(),bytes:0,total:0,start:Instant::now(),scale:1.,layout:None}}}
thread_local!{
    static SNAP:RefCell<Option<Snapshot>>=const{RefCell::new(None)};
    static ACTION:Cell<usize>=const{Cell::new(0)};
}
fn snap()->Option<Snapshot>{SNAP.with(|v|v.borrow().clone())}
pub(super) fn take_action()->usize{ACTION.with(|v|v.replace(0))}
fn caption(p:Phase)->&'static str{t(match p{Phase::Preparing=>L::Prepare,Phase::Confirm=>L::Title,Phase::Download=>L::Download,Phase::Verify=>L::Verify,Phase::Handoff=>L::Restart,Phase::Error=>L::Failed,Phase::History=>return loc::tr(history::TITLE)})}

// Style the real EDIT's non-client vertical scrollbar, not a second control.
// Windows still owns its range, thumb hit rectangle, keyboard, mouse capture,
// wheel, UI Automation/MSAA and text selection. Keep the wide native hit lane;
// just paint a thin rounded accent thumb and subtle arrow affordances inside it.
const NOTES_RAIL_SUBCLASS:usize=97;
#[derive(Clone,Copy,Debug,PartialEq)]
struct NotesRail{lane:RECT,thumb:RECT,track:RECT,arrows:i32}
fn notes_rail_geometry(info:&SCROLLBARINFO,window:RECT,scale:f32)->Option<NotesRail>{
    if info.rgstate[0]&STATE_SYSTEM_INVISIBLE.0!=0{return None}
    let r=info.rcScrollBar;
    // SCROLLBARINFO is in screen coordinates, with thumb offsets within the bar.
    let lane=RECT{left:r.left-window.left,top:r.top-window.top,right:r.right-window.left,bottom:r.bottom-window.top};
    let (w,h)=(lane.right-lane.left,lane.bottom-lane.top);
    if w<3||h<3||lane.left<0||lane.top<0||lane.right>window.right-window.left||lane.bottom>window.bottom-window.top{return None}
    let px=|n:f32|(n*scale).round().max(1.) as i32;
    let arrows=info.dxyLineButton.clamp(0,h/2);
    let center=lane.left+w/2;
    let width=px(5.).clamp(1,(w-2).max(1));let tw=px(2.).min(width);
    let top=info.xyThumbTop.clamp(arrows,h-arrows);
    let bottom=info.xyThumbBottom.clamp(top,h-arrows);
    let thumb=RECT{left:center-width/2,top:lane.top+top,right:center-width/2+width,bottom:lane.top+bottom};
    let track=RECT{left:center-tw/2,top:lane.top+arrows,right:center-tw/2+tw,bottom:lane.bottom-arrows};
    Some(NotesRail{lane,thumb,track,arrows})
}
fn notes_scale()->f32{
    SNAP.with(|v|v.try_borrow().ok().and_then(|v|v.as_ref().map(|s|s.scale))).unwrap_or(1.)
}
unsafe fn notes_high_contrast()->bool{
    let mut hc=HIGHCONTRASTW{cbSize:size_of::<HIGHCONTRASTW>() as u32,..Default::default()};
    SystemParametersInfoW(SPI_GETHIGHCONTRAST,hc.cbSize,Some((&mut hc as *mut HIGHCONTRASTW).cast()),SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok()&&hc.dwFlags.contains(HCF_HIGHCONTRASTON)
}
unsafe fn notes_rail_info(h:HWND)->Option<(SCROLLBARINFO,NotesRail)>{
    if GetWindowLongW(h,GWL_STYLE) as u32&WS_VSCROLL.0==0{return None}
    let mut info=SCROLLBARINFO{cbSize:size_of::<SCROLLBARINFO>() as u32,..Default::default()};
    let mut window=RECT::default();
    GetWindowRect(h,&mut window).ok()?;
    GetScrollBarInfo(h,OBJID_VSCROLL,&mut info).ok()?;
    Some((info,notes_rail_geometry(&info,window,notes_scale())?))
}
unsafe fn paint_notes_rail(h:HWND,dc:HDC)->bool{
    if dc.0.is_null()||notes_high_contrast(){return false}
    let Some((info,g))=notes_rail_info(h)else{return false};
    let p=appearance::palette(UI_THEME.with(|v|v.get()));
    let bg=mix(p.surface,p.accent,0.04); // exactly the EDIT background from WM_CTLCOLORSTATIC
    let saved=SaveDC(dc);if saved==0{return false}
    // Clip to the actual system-owned non-client lane. Never cover glyphs, focus
    // or caret, including on fractional DPI and windows on negative origins.
    IntersectClipRect(dc,g.lane.left,g.lane.top,g.lane.right,g.lane.bottom);
    fill(dc,g.lane,bg);
    if info.rgstate[0]&STATE_SYSTEM_UNAVAILABLE.0==0{
        SelectObject(dc,GetStockObject(DC_BRUSH));SelectObject(dc,GetStockObject(NULL_PEN));
        let capsule=|r:RECT,c:Rgb|{
            if r.right<=r.left||r.bottom<=r.top{return}
            let diameter=(r.right-r.left).min(r.bottom-r.top).max(1);
            SetDCBrushColor(dc,color(c));let _=RoundRect(dc,r.left,r.top,r.right,r.bottom,diameter,diameter);
        };
        capsule(g.track,mix(bg,p.text,0.14));
        capsule(g.thumb,mix(bg,p.accent,if info.rgstate[3]&STATE_SYSTEM_PRESSED.0!=0{1.}else{0.78}));
        // Small subdued marks reveal the two actual native arrow hit targets.
        // On very small rails omit marks rather than overlap the thumb.
        let cx=(g.lane.left+g.lane.right)/2;
        let arm=((2.*notes_scale()).round() as i32).max(1).min((g.lane.right-g.lane.left-1)/2).min((g.arrows-1)/2);
        if arm>0{
            for (index,y,dir) in [(1,g.lane.top+g.arrows/2,-1),(5,g.lane.bottom-g.arrows/2,1)]{
                if info.rgstate[index]&STATE_SYSTEM_INVISIBLE.0!=0{continue}
                let ink=mix(bg,p.muted,if info.rgstate[index]&STATE_SYSTEM_UNAVAILABLE.0!=0{0.32}else{0.78});
                for d in -arm..=arm{let py=y+dir*(arm-d.abs());fill(dc,RECT{left:cx+d,right:cx+d+1,top:py,bottom:py+1},ink);}
            }
        }
    }
    let _=RestoreDC(dc,saved);true
}
unsafe fn redraw_notes_rail(h:HWND)->bool{
    let dc=GetWindowDC(Some(h));if dc.0.is_null(){return false}
    let painted=paint_notes_rail(h,dc);let _=ReleaseDC(Some(h),dc);painted
}
unsafe extern "system" fn notes_rail_proc(h:HWND,msg:u32,wp:WPARAM,lp:LPARAM,id:usize,_:usize)->LRESULT{
    crate::diagnostics::dispatch(||{
        match msg{
            WM_NCPAINT=>{
                // No native white intermediate frame in normal NC repaint.
                // High-contrast or an unavailable geometry deliberately falls back to Windows.
                if redraw_notes_rail(h){return LRESULT(0)}
            }
            WM_PRINT if wp.0!=0=>{
                let ret=DefSubclassProc(h,msg,wp,lp);
                if lp.0 as i32&PRF_NONCLIENT!=0{let _=paint_notes_rail(h,HDC(wp.0 as *mut c_void));}
                return ret
            }
            WM_NCDESTROY=>{let _=RemoveWindowSubclass(h,Some(notes_rail_proc),id);}
            // Native edit/scroll handling stays intact. Paint its updated position and
            // state after input, accessibility commands or native size/theme changes.
            WM_VSCROLL|WM_MOUSEWHEEL|WM_KEYDOWN|WM_KEYUP|WM_CHAR|WM_SETFOCUS|WM_KILLFOCUS|
            WM_NCACTIVATE|WM_NCMOUSEMOVE|WM_NCMOUSELEAVE|WM_NCLBUTTONDOWN|WM_NCLBUTTONUP|
            WM_CAPTURECHANGED|WM_CANCELMODE|WM_ENABLE|WM_THEMECHANGED|WM_SETTINGCHANGE|
            WM_STYLECHANGED|WM_WINDOWPOSCHANGED|WM_SETTEXT|WM_SETFONT|EM_LINESCROLL|EM_SCROLL|
            EM_SCROLLCARET|EM_SETRECT|EM_SETRECTNP|EM_SETSEL=>{
                let ret=DefSubclassProc(h,msg,wp,lp);
                let _=redraw_notes_rail(h);return ret
            }
            _=>{}
        }
        DefSubclassProc(h,msg,wp,lp)
    })
}
#[cfg(test)]
mod rail_geometry_tests{
    use super::*;
    #[test]fn visual_thumb_uses_native_lane_and_exact_y_without_touching_text(){
        for scale in [0.85f32,1.,1.25,1.5,2.,4.]{
            let i=|n:f32|(n*scale).round() as i32;
            for x in [-3000,0,1800]{for y in [-1000,0,550]{
                let window=RECT{left:x,top:y,right:x+i(460.),bottom:y+i(280.)};
                let mut info=SCROLLBARINFO{rcScrollBar:RECT{left:window.right-i(17.),top:y,right:window.right,bottom:window.bottom},dxyLineButton:i(17.),xyThumbTop:i(47.),xyThumbBottom:i(130.),..Default::default()};
                let g=notes_rail_geometry(&info,window,scale).unwrap();
                assert_eq!(g.lane.right,i(460.));assert_eq!((g.thumb.top,g.thumb.bottom),(i(47.),i(130.)));
                assert!(g.thumb.left>g.lane.left&&g.thumb.right<g.lane.right);
                assert_eq!(g.thumb.right-g.thumb.left,i(5.));
                assert_eq!((g.track.top,g.track.bottom),(i(17.),i(280.)-i(17.)));
                info.xyThumbTop=-100;info.xyThumbBottom=i(500.);
                let g=notes_rail_geometry(&info,window,scale).unwrap();
                assert_eq!((g.thumb.top,g.thumb.bottom),(g.track.top,g.track.bottom));
                info.rgstate[0]=STATE_SYSTEM_INVISIBLE.0;
                assert!(notes_rail_geometry(&info,window,scale).is_none());
            }}
        }
    }
}

fn mib(n:u64)->String{format!("{}.{:01} MiB",n/1_048_576,(n%1_048_576)*10/1_048_576)}
unsafe fn paint(dc:HDC,r:RECT,s:&Snapshot){
    let p=appearance::palette(UI_THEME.with(|v|v.get()));
    let px=|n:i32|(n as f32*s.scale).round() as i32;
    let rect=|x:i32,y:i32,x2:i32,y2:i32|RECT{left:x,top:y,right:x2,bottom:y2};
    let text=|str_:&str,r:RECT,size:i32,weight:i32,c,flags|design::styled(dc,str_,r,c,flags|DT_NOPREFIX,px(size),weight);
    let line=DT_LEFT|DT_VCENTER|DT_SINGLELINE|DT_END_ELLIPSIS;
    fill(dc,r,p.surface);
    let Some(g)=s.layout else{return};
    design::box_bg(dc,r,p.surface,p.border,px(14));
    let pad=px(if s.phase.full(){20}else{14});
    if s.phase.full(){
        text(caption(s.phase),rect(pad,px(12),r.right-pad,px(52)),21,600,p.text,line);
        if s.phase==Phase::History{return}
        if s.phase==Phase::Error{
            text(t(if s.signature_error{L::Untrusted}else{L::Safe}),rect(pad,px(70),r.right-pad,g.cancel.y-px(10)),15,400,p.text,DT_LEFT|DT_WORDBREAK);
            return
        }
        let gap=px(6);let w=(r.right-2*pad-2*gap)/3;
        for (i,(k,value)) in [(L::Current,format!("v{}",env!("CARGO_PKG_VERSION"))),(L::New,s.version.clone()),(L::Size,mib(s.total))].iter().enumerate(){
            let x=pad+i as i32*(w+gap);let tile=rect(x,px(56),x+w,px(105));
            design::box_bg(dc,tile,mix(p.surface,p.accent,0.055),p.border,px(8));
            text(t(*k),rect(x+px(6),px(58),x+w-px(6),px(80)),11,400,p.muted,line);
            text(value,rect(x+px(6),px(80),x+w-px(6),px(103)),14,600,p.text,line);
        }
        text(t(L::Notes),rect(pad,px(108),r.right-pad,g.notes.y),15,600,p.text,line);
        text(t(L::Keep),rect(pad,g.notes.y+g.notes.h+px(8),r.right-pad,g.cancel.y-px(4)),14,400,p.muted,DT_WORDBREAK|DT_LEFT);
    }else{
        let text_right=g.cancel.x-px(12);
        let mut left=pad;
        if r.right>=px(500){
            let h=px(32);let _=DrawIconEx(dc,pad,(r.bottom-h)/2,app_icon(h),h,h,0,None,DI_NORMAL);
            left+=px(44);
        }
        let caption=if s.phase==Phase::Download{format!("{} {}",t(L::Download),s.version)}else{caption(s.phase).into()};
        let progress=if s.phase==Phase::Download{count(s.bytes,s.total).map(|p|format!("{} / {}  ·  {p}%",mib(s.bytes),mib(s.total)))}else{None};
        text(&caption,rect(left,px(8),text_right,px(49)),17,600,p.text,line);
        if let Some(value)=progress{text(&value,rect(left,px(43),text_right,px(70)),13,400,p.muted,line);}
        let tr=rect(left,(r.bottom-px(18)).max(px(64)),text_right,r.bottom-px(11));
        design::box_bg(dc,tr,p.border,p.border,px(3));
        let width=(tr.right-tr.left).max(0);
        let (a,b)=if s.phase==Phase::Download{(0,((width as u128*s.bytes.min(s.total) as u128)/s.total.max(1) as u128) as i32)}else{
            let l=width/4;let wave=(s.start.elapsed().as_millis()%1800) as f32/900.;
            let f=if wave<=1.{wave}else{2.-wave};let a=((width-l) as f32*f) as i32;(a,a+l)
        };
        if b>a{design::box_bg(dc,rect(tr.left+a,tr.top,tr.left+b,tr.bottom),p.accent,p.accent,px(3));}
    }
}
unsafe extern "system" fn proc_(h:HWND,msg:u32,wp:WPARAM,lp:LPARAM)->LRESULT{
    crate::diagnostics::dispatch(||{
        match msg{
            WM_PAINT|WM_PRINTCLIENT=>{
                let mut ps=PAINTSTRUCT::default();let dc=if msg==WM_PAINT{BeginPaint(h,&mut ps)}else{HDC(wp.0 as *mut _)};
                let mut r=RECT::default();let _=GetClientRect(h,&mut r);
                if let Some(s)=snap(){if let Some(buf)=Surface::new(r.right,r.bottom){
                    paint(buf.dc,r,&s);let _=BitBlt(dc,0,0,r.right,r.bottom,Some(buf.dc),0,0,SRCCOPY);
                }else{paint(dc,r,&s)}}
                if msg==WM_PAINT{let _=EndPaint(h,&ps);} LRESULT(0)
            }
            WM_ERASEBKGND=>LRESULT(1),
            WM_CTLCOLORSTATIC|WM_CTLCOLOREDIT=>{
                let dc=HDC(wp.0 as *mut _);let p=appearance::palette(UI_THEME.with(|v|v.get()));
                let bg=mix(p.surface,p.accent,0.04);SetTextColor(dc,color(p.text));SetBkColor(dc,color(bg));SetDCBrushColor(dc,color(bg));LRESULT(GetStockObject(DC_BRUSH).0 as isize)
            }
            WM_DRAWITEM if lp.0!=0=>{
                let item=&*(lp.0 as *const DrawItem);if let Some(s)=snap(){paint_button_frame(item,|item|{
                    let p=appearance::palette(UI_THEME.with(|v|v.get()));let primary=item.control_id as usize==ACCEPT;
                    let focused=(item.state&16)!=0||GetFocus()==item.hwnd;let pressed=(item.state&1)!=0;
                    let base=if primary{p.accent}else{mix(p.surface,p.text,0.055)};
                    let ink=if primary{if lum(p.accent)>145.{(12,18,23)}else{(255,255,255)}}else{p.text};
                    let r=item.rect;fill(item.dc,r,p.surface);let br=if focused{p.text}else if primary{p.accent}else{p.border};
                    design::box_bg(item.dc,r,if pressed{mix(base,p.text,0.12)}else{base},br,(9.*s.scale) as i32);
                    let label=window_text(item.hwnd);let fs=(14.*s.scale).round() as i32;let font=design::font(fs,500);
                    if mask_text_width(font,&label)<=r.right-r.left-(8.*s.scale).round() as i32{
                        design::styled(item.dc,&label,r,ink,DT_CENTER|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX,fs,500);
                    }else{
                        let gap=(4.*s.scale).round() as i32;
                        let mut rect=RECT{left:r.left+gap,top:0,right:r.right-gap,bottom:r.bottom};
                        let old=SelectObject(item.dc,HGDIOBJ(font.0));let mut u:Vec<u16>=label.encode_utf16().collect();
                        DrawTextW(item.dc,&mut u,&mut rect,DT_CENTER|DT_WORDBREAK|DT_NOPREFIX|DT_CALCRECT);SelectObject(item.dc,old);
                        let height=rect.bottom.max(1);let top=(r.top+(r.bottom-r.top-height)/2).max(r.top);
                        design::styled(item.dc,&label,RECT{left:r.left+gap,right:r.right-gap,top,bottom:r.bottom},ink,DT_CENTER|DT_WORDBREAK|DT_NOPREFIX,fs,500);
                    }
                    del_font(font);
                });}LRESULT(1)
            }
            WM_COMMAND=>{if wp.0>>16==BN_CLICKED as usize && matches!(wp.0&65535,ACCEPT|CANCEL){ACTION.with(|c|c.set(wp.0&65535));}LRESULT(0)}
            WM_CLOSE=>{ACTION.with(|c|c.set(CANCEL));LRESULT(0)}
            WM_DPICHANGED=>LRESULT(0), // owner is authoritative; never accept an independent screen origin.
            _=>DefWindowProcW(h,msg,wp,lp)
        }
    })
}
pub(super) struct Window{pub hwnd:HWND,owner:HWND,can:HWND,go:HWND,notes:HWND,enabled:bool,font:HFONT,last:Option<(Geometry,Phase,u32,u32,u32)>,last_text:String,measure:Option<(u32,u32,i32)>,foreground:bool}
impl Drop for Window{fn drop(&mut self){unsafe{
    clear_props(self.owner);
    if self.enabled && IsWindow(Some(self.owner)).as_bool(){let _=EnableWindow(self.owner,true);}
    if IsWindow(Some(self.hwnd)).as_bool(){let _=DestroyWindow(self.hwnd);}
    if !self.font.0.is_null(){del_font(self.font);}
    SNAP.with(|v|*v.borrow_mut()=None);
    if self.enabled && IsWindowVisible(self.owner).as_bool() && GetForegroundWindow()==self.owner{
        let source=if self.last.is_some_and(|(_,p,_,_,_)|p==Phase::History){history::ID}else{super::super::NOTICE};
        if let Ok(button)=GetDlgItem(Some(self.owner),source){let _=SetFocus(Some(button));}
    }
}}}
unsafe fn clear_props(owner:HWND){
    for k in [w!("WaveBar.Update.Ui.Lang1"),w!("WaveBar.Update.Ui.Theme1"),w!("WaveBar.Update.Ui.Scale1"),w!("WaveBar.Update.Ui.Panel1")]{let _=RemovePropW(owner,k);}
}
unsafe fn progress_props(owner:HWND,win:HWND,scale:f32){
    let raw=UI_THEME.with(|c|c.get());let theme=if raw==0{if appearance::palette(raw).light{5}else{2}}else{raw};
    for (k,v) in [(w!("WaveBar.Update.Ui.Lang1"),loc::current() as usize+1),(w!("WaveBar.Update.Ui.Theme1"),theme as usize+1),
                (w!("WaveBar.Update.Ui.Scale1"),(scale*1000.).round() as usize),(w!("WaveBar.Update.Ui.Panel1"),win.0 as usize)]{
        let _=SetPropW(owner,k,Some(windows::Win32::Foundation::HANDLE(v as *mut _)));
    }
}
impl Window{
    pub unsafe fn new(owner:HWND)->Option<Self>{
        if !IsWindowEnabled(owner).as_bool() || popup::anchor::settings_work_area(owner).is_none(){return None}
        let ins=GetModuleHandleW(None).ok()?;let class=w!("WaveBarUpdateReview11");
        RegisterClassExW(&WNDCLASSEXW{cbSize:size_of::<WNDCLASSEXW>() as u32,hInstance:ins.into(),lpszClassName:class,lpfnWndProc:Some(proc_),hCursor:LoadCursorW(None,IDC_ARROW).unwrap_or_default(),..Default::default()});
        let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_CONTROLPARENT,class,&HSTRING::from(t(L::Title)),WS_POPUP|WS_CLIPCHILDREN,0,0,1,1,Some(owner),None,Some(ins.into()),None).ok()?;
        let controls=(||{let child=|kind:PCWSTR,txt:&str,id:usize,style:WINDOW_STYLE|CreateWindowExW(WINDOW_EX_STYLE(0),kind,&HSTRING::from(txt),WS_CHILD|WS_TABSTOP|style,0,0,1,1,Some(hwnd),Some(HMENU(id as *mut _)),Some(ins.into()),None).ok();
            let notes=child(w!("EDIT"),"",NOTES,WINDOW_STYLE((ES_READONLY|ES_MULTILINE|ES_AUTOVSCROLL) as u32)|WS_VSCROLL)?;
            let can=child(w!("BUTTON"),t(L::Cancel),CANCEL,WINDOW_STYLE(BS_OWNERDRAW as u32))?;let go=child(w!("BUTTON"),t(L::Apply),ACCEPT,WINDOW_STYLE(BS_OWNERDRAW as u32))?;
            Some((notes,can,go))})();
        let Some((notes,can,go))=controls else{let _=DestroyWindow(hwnd);return None};
        let _=SetWindowSubclass(notes,Some(notes_rail_proc),NOTES_RAIL_SUBCLASS,0);
        let foreground=GetForegroundWindow()==owner;ACTION.with(|c|c.set(0));let _=EnableWindow(owner,false);
        Some(Self{hwnd,owner,notes,can,go,enabled:true,font:HFONT::default(),last:None,last_text:String::new(),measure:None,foreground})
    }
    pub unsafe fn set_notes(&mut self,s:&str){let _=SetWindowTextW(self.notes,&HSTRING::from(if s.is_empty(){t(L::NoNotes)}else{s}));}
    pub unsafe fn render(&mut self,s:&mut Snapshot)->bool{
        let Some((work,_,dpi))=popup::anchor::settings_work_area(self.owner)else{let _=ShowWindow(self.hwnd,SW_HIDE);return false;};
        let mut r=RECT::default();if GetClientRect(self.owner,&mut r).is_err(){return false}
        let mut origin=POINT::default();if !ClientToScreen(self.owner,&mut origin).as_bool(){return false}
        let (left,top)=(work.left.max(origin.x),work.top.max(origin.y));let (right,bottom)=(work.right.min(origin.x+r.right),work.bottom.min(origin.y+r.bottom));
        // Re-read effective settings scale on each layout generation (includes app zoom and constrained-window scaling).
        let scale=PANEL.with(|v|v.try_borrow().ok()?.as_ref().map(|p|p.scale)).unwrap_or(dpi as f32/96.).clamp(0.5,4.);
        let lang=loc::current();
        let action_w=match self.measure{Some((s,l,w))if s==scale.to_bits()&&l==lang=>w,_=>{
            let measure=design::font((14.*scale).round() as i32,500);
            let w=mask_text_width(measure,if s.phase==Phase::History{loc::tr(history::WEBSITE)}else{t(L::Apply)})+(36.*scale).round() as i32;
            del_font(measure);self.measure=Some((scale.to_bits(),lang,w));w}};
        let Some(mut g)=geometry(Box::new(left,top,right-left,bottom-top),scale,s.phase.full(),action_w)else{let _=ShowWindow(self.hwnd,SW_HIDE);return false};
        if s.phase==Phase::History{
            let gap=(12.*scale).round() as i32;
            g.notes.y=(58.*scale).round() as i32;g.notes.h=g.cancel.y-gap-g.notes.y;
        }
        s.scale=scale;s.layout=Some(g);SNAP.with(|d|*d.borrow_mut()=Some(s.clone()));
        let l=(g,s.phase,scale.to_bits(),UI_THEME.with(|c|c.get()),loc::current());
        let mut actual=RECT::default();let f=g.frame;let misplaced=GetWindowRect(self.hwnd,&mut actual).is_err()||
            (actual.left,actual.top,actual.right,actual.bottom)!=(f.x,f.y,f.x+f.w,f.y+f.h);
        if self.last!=Some(l)||misplaced||!IsWindowVisible(self.hwnd).as_bool(){
            let change=self.last.map(|x|x.1)!=Some(s.phase);self.last=Some(l);
            let f=g.frame;let _=SetWindowPos(self.hwnd,None,f.x,f.y,f.w,f.h,SWP_NOACTIVATE|SWP_NOZORDER|SWP_NOOWNERZORDER);
            rounded_popup(self.hwnd,f.w,f.h,(22.*scale).round() as i32);
            let place=|h,b:Box,vis|{let _=SetWindowPos(h,None,b.x,b.y,b.w,b.h,SWP_NOACTIVATE|SWP_NOZORDER|if vis{SWP_SHOWWINDOW}else{SWP_HIDEWINDOW});};
            let has_notes=matches!(s.phase,Phase::Confirm|Phase::History);
            place(self.notes,g.notes,has_notes);place(self.go,g.accept,has_notes);
            place(self.can,g.cancel,s.phase!=Phase::Handoff);
            let _=SetWindowTextW(self.can,&HSTRING::from(t(if matches!(s.phase,Phase::Error|Phase::History){L::Close}else{L::Cancel})));
            let _=SetWindowTextW(self.go,&HSTRING::from(if s.phase==Phase::History{loc::tr(history::WEBSITE)}else{t(L::Apply)}));
            let font=design::font((14.*scale).round() as i32,400);send(self.notes,WM_SETFONT,WPARAM(font.0 as usize),LPARAM(1));
            if !self.font.0.is_null(){del_font(self.font);}self.font=font;
            if has_notes{
                // No always-white, disabled scrollbar for a short note. Long notes retain
                // native keyboard, caret and scroll semantics; the rail is only shown on overflow.
                let pad=(8.*scale).round() as i32;
                let format=RECT{left:pad,top:pad,right:(g.notes.w-pad).max(pad+1),bottom:(g.notes.h-pad).max(pad+1)};
                send(self.notes,0x00b4,WPARAM(0),LPARAM(&format as *const RECT as isize)); // EM_SETRECTNP
                let dc=GetDC(Some(self.notes));let prev=SelectObject(dc,HGDIOBJ(font.0));let mut tm=TEXTMETRICW::default();
                let _=GetTextMetricsW(dc,&mut tm);SelectObject(dc,prev);ReleaseDC(Some(self.notes),dc);
                let lines=send(self.notes,0x00ba,WPARAM(0),LPARAM(0)).0 as i32; // EM_GETLINECOUNT
                let need=lines.saturating_mul(tm.tmHeight.max(1))>format.bottom-format.top;
                let _=windows::Win32::UI::Controls::ShowScrollBar(self.notes,SB_VERT,need);
                let final_pad=if need{GetSystemMetrics(SM_CXVSCROLL)}else{0};
                let format=RECT{right:(g.notes.w-pad-final_pad).max(pad+1),..format};
                send(self.notes,0x00b3,WPARAM(0),LPARAM(&format as *const RECT as isize)); // EM_SETRECT
            }
            let _=ShowWindow(self.hwnd,SW_SHOWNOACTIVATE);
            if s.phase.full(){clear_props(self.owner)}else{progress_props(self.owner,self.hwnd,scale)}
            if change&&(GetForegroundWindow()==self.owner || self.foreground){let _=SetActiveWindow(self.hwnd);self.foreground=false;}
            if change&&GetForegroundWindow()==self.hwnd&&s.phase!=Phase::Handoff{let _=SetFocus(Some(if has_notes{self.notes}else{self.can}));}
            let _=RedrawWindow(Some(self.hwnd),None,None,RDW_INVALIDATE|RDW_ALLCHILDREN);
            if has_notes{let _=redraw_notes_rail(self.notes);}
        }
        let desc=if s.phase==Phase::Download{format!("{} · {}%",t(L::Download),count(s.bytes,s.total).unwrap_or(0))}else{caption(s.phase).to_owned()};
        if self.last_text!=desc{let _=SetWindowTextW(self.hwnd,&HSTRING::from(&desc));self.last_text=desc;}
        if !s.phase.full(){let _=InvalidateRect(Some(self.hwnd),None,false);}
        true
    }
    pub unsafe fn key(&self,m:&MSG)->bool{
        if m.hwnd!=self.hwnd && !IsChild(self.hwnd,m.hwnd).as_bool(){return false}
        if m.message==WM_KEYDOWN && m.wParam.0==27{ACTION.with(|c|c.set(CANCEL));return true}
        if m.message==WM_KEYDOWN && m.wParam.0==13{if m.hwnd==self.go || m.hwnd==self.can{send(m.hwnd,BM_CLICK,WPARAM(0),LPARAM(0));}return true}
        IsDialogMessageW(self.hwnd,m).as_bool()
    }
}
