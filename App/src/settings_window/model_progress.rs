//! Visual model preparation progress. Never starts or controls an installer.
use super::*;
use lyrics::translate::ModelProgress;
use windows::Win32::UI::Shell::{DefSubclassProc,RemoveWindowSubclass,SetWindowSubclass};

pub(super) const BAR:i32=7150;
const TIMER:usize=0x5a31;
const TWEEN:f32=0.15;
#[derive(Clone,Copy)]
struct View {hwnd:HWND,model:ModelProgress,from:f32,since:Instant,motion:bool}
thread_local!{static VIEW:std::cell::Cell<Option<View>>=const{std::cell::Cell::new(None)};}
fn goal(model:ModelProgress)->f32{
    match model{ModelProgress::Active{percent:Some(p),..}=>p.min(100) as f32/100.,ModelProgress::Ready=>1.,_=>0.}
}
fn fraction(v:View,now:Instant)->f32{
    let t=(now.saturating_duration_since(v.since).as_secs_f32()/TWEEN).clamp(0.,1.);
    let k=1.-(1.-t).powi(3);
    v.from+(goal(v.model)-v.from)*k
}
fn next(hwnd:HWND,old:Option<View>,model:ModelProgress,now:Instant,animate:bool)->View{
    let from=old.filter(|v|animate&&matches!((v.model,model),
        (ModelProgress::Active{key:a,percent:Some(x)},ModelProgress::Active{key:b,percent:Some(y)})
        if a==b&&y>=x)).map_or(goal(model),|v|fraction(v,now));
    View{hwnd,model,from,since:now,motion:animate}
}
fn caption(model:ModelProgress)->String{
    match model{
        ModelProgress::Hidden=>String::new(),
        ModelProgress::Ready=>loc::tr("Подготовка моделей завершена.").into(),
        ModelProgress::Active{percent:None,..}=>loc::tr("Подготовка моделей").into(),
        ModelProgress::Active{percent:Some(p),..}=>format!("{} · {}%",loc::tr("Подготовка моделей"),p),
    }
}
unsafe fn motion()->bool{
    let mut value=windows::core::BOOL(1);
    let _=SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,Some((&mut value as *mut windows::core::BOOL).cast()),SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    value.as_bool()
}
unsafe fn clock(hwnd:HWND){
    let now=Instant::now();
    let run=IsWindowVisible(hwnd).as_bool()&&VIEW.with(|s|s.get().is_some_and(|v|v.hwnd==hwnd&&v.motion&&
        (matches!(v.model,ModelProgress::Active{percent:None,..}) ||
            (v.from!=goal(v.model)&&now.saturating_duration_since(v.since).as_secs_f32()<TWEEN))));
    if run{SetTimer(Some(hwnd),TIMER,16,None);}else{let _=KillTimer(Some(hwnd),TIMER);}
}
pub(super) fn build(panel:&mut Panel,model:ModelProgress){
    let hwnd=panel.control("STATIC","",BAR,28,344,720,12,0);
    unsafe{
        let _=SetWindowSubclass(hwnd,Some(proc),94,0);
        sync(hwnd,model);
    }
}
pub(super) unsafe fn sync(hwnd:HWND,model:ModelProgress){
    let now=Instant::now();
    let old=VIEW.with(|s|s.get()).filter(|v|v.hwnd==hwnd);
    if old.is_some_and(|v|v.model==model){return}
    let v=next(hwnd,old,model,now,motion()&&IsWindowVisible(hwnd).as_bool());
    VIEW.with(|s|s.set(Some(v)));
    let name=caption(model);
    if window_text(hwnd)!=name{let _=SetWindowTextW(hwnd,&HSTRING::from(name));}
    clock(hwnd);
    let _=InvalidateRect(Some(hwnd),None,false);
}
unsafe fn paint(hwnd:HWND,dc:HDC){
    let mut r=RECT::default();
    if GetClientRect(hwnd,&mut r).is_err()||r.right<=0||r.bottom<=0{return}
    let surface=Surface::new(r.right,r.bottom);
    let dest=surface.as_ref().map_or(dc,|s|s.dc);
    let p=ui_palette();fill(dest,r,p.bg);
    if let Some(v)=VIEW.with(|s|s.get()).filter(|v|v.hwnd==hwnd&&v.model!=ModelProgress::Hidden){
        let now=Instant::now();
        let scale=UI_SCALE.with(|v|v.get());
        let px=|n:f32|(n*scale).round().max(1.) as i32;
        let edge=px(1.);
        design::box_bg(dest,r,p.surface,p.border,r.bottom/2);
        let inner=RECT{left:edge,top:edge,right:r.right-edge,bottom:r.bottom-edge};
        let w=(inner.right-inner.left).max(0);
        let (left,right)=if matches!(v.model,ModelProgress::Active{percent:None,..}){
            // A travelling, constant-width segment signals unknown progress;
            // it never encodes elapsed time as a fictitious completion percentage.
            let span=(w as f32*0.23).round() as i32;
            let position=if v.motion{
                let t=now.saturating_duration_since(v.since).as_secs_f32()%2.2/2.2;
                (1.-(std::f32::consts::TAU*t).cos())/2.
            }else{0.12};
            let x=(position*(w-span).max(0) as f32).round() as i32;
            (inner.left+x,inner.left+x+span)
        }else{(inner.left,inner.left+(fraction(v,now).clamp(0.,1.)*w as f32).round() as i32)};
        if right>left && inner.bottom>inner.top {
            design::box_bg(dest,RECT{left,right,..inner},p.accent,p.accent,(inner.bottom-inner.top)/2);
        }
    }
    if let Some(s)=surface{let _=BitBlt(dc,0,0,r.right,r.bottom,Some(s.dc),0,0,SRCCOPY);}
}
unsafe extern "system" fn proc(hwnd:HWND,msg:u32,wp:WPARAM,lp:LPARAM,id:usize,_:usize)->LRESULT{
    crate::diagnostics::dispatch(||{
        match msg{
            WM_ERASEBKGND=>return LRESULT(1),
            WM_PAINT=>{
                let mut ps=PAINTSTRUCT::default();let dc=BeginPaint(hwnd,&mut ps);
                paint(hwnd,dc);let _=EndPaint(hwnd,&ps);return LRESULT(0)
            }
            WM_PRINTCLIENT if wp.0!=0=>{paint(hwnd,HDC(wp.0 as *mut c_void));return LRESULT(0)}
            WM_TIMER if wp.0==TIMER=>{
                clock(hwnd);let _=InvalidateRect(Some(hwnd),None,false);return LRESULT(0)
            }
            WM_SHOWWINDOW=>{
                let ret=DefSubclassProc(hwnd,msg,wp,lp);
                if wp.0==0{let _=KillTimer(Some(hwnd),TIMER);}else{
                    VIEW.with(|s|if let Some(mut v)=s.get().filter(|v|v.hwnd==hwnd){v.motion=motion();s.set(Some(v));});
                    clock(hwnd);
                }
                return ret
            }
            WM_NCDESTROY=>{
                let _=KillTimer(Some(hwnd),TIMER);
                VIEW.with(|s|if s.get().is_some_and(|v|v.hwnd==hwnd){s.set(None)});
                let _=RemoveWindowSubclass(hwnd,Some(proc),id);
            }
            _=>{}
        }
        DefSubclassProc(hwnd,msg,wp,lp)
    })
}
#[test]
fn model_progress_does_not_invent_completion_or_carry_percent_to_new_task(){
    let now=Instant::now();let h=HWND::default();
    let active=|key,percent|ModelProgress::Active{key,percent};
    let old=next(h,None,active(20,Some(58)),now,true);
    let new=next(h,Some(old),active(20,Some(72)),now,true);
    assert!((fraction(new,now)-0.58).abs()<0.001);
    let mid=fraction(new,now+Duration::from_millis(50));assert!(mid>0.58&&mid<0.72);
    assert!((fraction(new,now+Duration::from_millis(200))-0.72).abs()<0.001);
    let new_task=next(h,Some(new),active(22,Some(4)),now,true);
    assert!((fraction(new_task,now)-0.04).abs()<0.001);
    for model in [ModelProgress::Hidden,active(22,None)]{assert_eq!(goal(model),0.)}
    assert_eq!(goal(ModelProgress::Ready),1.);
}
#[test]
fn native_model_bar_is_below_bulk_button_and_uses_reported_percentage_only(){
    APPS.with(|v|v.borrow_mut().push(App::new()));
    let hwnd=create_panel(HWND::default()).unwrap();
    unsafe{
        transition::switch(MODELS_PAGE);
        let bar=GetDlgItem(Some(hwnd),BAR).unwrap();
        let rect=|h|{let mut b=RECT::default();GetWindowRect(h,&mut b).unwrap();b};
        let button=rect(GetDlgItem(Some(hwnd),full_download::BUTTON).unwrap());
        let b=rect(bar);let status=rect(GetDlgItem(Some(hwnd),TRANSLATION_HEALTH).unwrap());
        assert!(button.bottom<b.top&&b.bottom<status.top);
        let before=values().0;
        sync(bar,ModelProgress::Active{key:2,percent:Some(58)});
        assert!(window_text(bar).contains("58%"));
        assert!(!window_text(bar).contains("МБ")&&!window_text(bar).contains("MB"));
        sync(bar,ModelProgress::Active{key:4,percent:None});
        assert!(!window_text(bar).contains('%'));
        sync(bar,ModelProgress::Ready);assert_eq!(window_text(bar),loc::tr("Подготовка моделей завершена."));
        sync(bar,ModelProgress::Hidden);assert!(window_text(bar).is_empty());
        assert_eq!(values().0,before);
        DestroyWindow(hwnd).unwrap();
    }
}
