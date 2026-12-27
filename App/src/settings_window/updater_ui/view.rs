//! Real native child buttons and bounded, keyboard-scrollable plain-text release notes.
use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus,SetFocus,IsWindowEnabled,SetActiveWindow};
use std::cell::{Cell,RefCell};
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
fn phase_label(p:Phase)->L{match p{Phase::Preparing=>L::Prepare,Phase::Confirm=>L::Title,Phase::Download=>L::Download,Phase::Verify=>L::Verify,Phase::Handoff=>L::Restart,Phase::Error=>L::Failed}}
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
        text(t(phase_label(s.phase)),rect(pad,px(12),r.right-pad,px(52)),21,600,p.text,line);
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
        let caption=if s.phase==Phase::Download{format!("{} {}",t(L::Download),s.version)}else{t(phase_label(s.phase)).into()};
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
        if let Ok(button)=GetDlgItem(Some(self.owner),super::super::NOTICE){let _=SetFocus(Some(button));}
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
            let w=mask_text_width(measure,t(L::Apply))+(36.*scale).round() as i32;
            del_font(measure);self.measure=Some((scale.to_bits(),lang,w));w}};
        let Some(g)=geometry(Box::new(left,top,right-left,bottom-top),scale,s.phase.full(),action_w)else{let _=ShowWindow(self.hwnd,SW_HIDE);return false};
        s.scale=scale;s.layout=Some(g);SNAP.with(|d|*d.borrow_mut()=Some(s.clone()));
        let l=(g,s.phase,scale.to_bits(),UI_THEME.with(|c|c.get()),loc::current());
        let mut actual=RECT::default();let f=g.frame;let misplaced=GetWindowRect(self.hwnd,&mut actual).is_err()||
            (actual.left,actual.top,actual.right,actual.bottom)!=(f.x,f.y,f.x+f.w,f.y+f.h);
        if self.last!=Some(l)||misplaced||!IsWindowVisible(self.hwnd).as_bool(){
            let change=self.last.map(|x|x.1)!=Some(s.phase);self.last=Some(l);
            let f=g.frame;let _=SetWindowPos(self.hwnd,None,f.x,f.y,f.w,f.h,SWP_NOACTIVATE|SWP_NOZORDER|SWP_NOOWNERZORDER);
            rounded_popup(self.hwnd,f.w,f.h,(22.*scale).round() as i32);
            let place=|h,b:Box,vis|{let _=SetWindowPos(h,None,b.x,b.y,b.w,b.h,SWP_NOACTIVATE|SWP_NOZORDER|if vis{SWP_SHOWWINDOW}else{SWP_HIDEWINDOW});};
            place(self.notes,g.notes,s.phase==Phase::Confirm);place(self.go,g.accept,s.phase==Phase::Confirm);
            place(self.can,g.cancel,s.phase!=Phase::Handoff);
            let _=SetWindowTextW(self.can,&HSTRING::from(t(if s.phase==Phase::Error{L::Close}else{L::Cancel})));
            let _=SetWindowTextW(self.go,&HSTRING::from(t(L::Apply)));
            let font=design::font((14.*scale).round() as i32,400);send(self.notes,WM_SETFONT,WPARAM(font.0 as usize),LPARAM(1));
            if !self.font.0.is_null(){del_font(self.font);}self.font=font;
            if s.phase==Phase::Confirm{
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
            if change&&GetForegroundWindow()==self.hwnd&&s.phase!=Phase::Handoff{let _=SetFocus(Some(if s.phase==Phase::Confirm{self.notes}else{self.can}));}
            let _=RedrawWindow(Some(self.hwnd),None,None,RDW_INVALIDATE|RDW_ALLCHILDREN);
        }
        let desc=if s.phase==Phase::Download{format!("{} · {}%",t(L::Download),count(s.bytes,s.total).unwrap_or(0))}else{t(phase_label(s.phase)).to_owned()};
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
