//! Manual, offline same-host benchmark. Counts real successful layered-window
//! uploads AFTER rasterization. These are submitted frames, not DWM scanouts.
use super::*;
use std::cell::Cell;
use std::ffi::c_void;

thread_local! {
    static WATCH:Cell<usize>=const{Cell::new(0)};
    static PRESENTED:Cell<usize>=const{Cell::new(0)};
}
pub(super) fn note_present(hwnd:HWND,ok:bool) {
    if ok && WATCH.get()!=0 && WATCH.get()==hwnd.0 as usize {PRESENTED.set(PRESENTED.get()+1);}
}

#[repr(C)] #[derive(Default)] struct Counters {
    cb:u32, faults:u32, peak_ws:usize, ws:usize, pq_peak:usize, pq:usize,
    npp_peak:usize,npp:usize,page:usize,peak_page:usize,private_bytes:usize
}
#[repr(C)] #[derive(Default,Clone,Copy)] struct Time {lo:u32,hi:u32}
impl Time {fn ticks(self)->u64{(u64::from(self.hi)<<32)|u64::from(self.lo)}}
#[link(name="kernel32")] extern "system" {
    fn GetCurrentProcess()->*mut c_void;
    fn GetProcessTimes(h:*mut c_void,c:*mut Time,e:*mut Time,k:*mut Time,u:*mut Time)->i32;
    fn K32GetProcessMemoryInfo(h:*mut c_void,c:*mut Counters,size:u32)->i32;
    fn GetProcessHandleCount(h:*mut c_void,n:*mut u32)->i32;
}
#[link(name="user32")] extern "system" {
    fn GetGuiResources(h:*mut c_void,flag:u32)->u32;
    fn MsgWaitForMultipleObjectsEx(n:u32,h:*const *mut c_void,ms:u32,events:u32,flags:u32)->u32;
}
struct Resources{cpu:f64,ws:usize,private:usize,gdi:u32,handles:u32}
fn resources()->Resources{unsafe{
    let h=GetCurrentProcess();let mut c=Time::default();let mut e=c;let mut k=c;let mut u=c;
    assert_ne!(GetProcessTimes(h,&mut c,&mut e,&mut k,&mut u),0);
    let mut m=Counters::default();m.cb=std::mem::size_of::<Counters>() as u32;
    let cb=m.cb;assert_ne!(K32GetProcessMemoryInfo(h,&mut m,cb),0);
    let mut n=0;assert_ne!(GetProcessHandleCount(h,&mut n),0);
    Resources{cpu:(k.ticks()+u.ticks()) as f64/1e7,ws:m.ws,private:m.private_bytes,gdi:GetGuiResources(h,0),handles:n}
}}

fn sample_app(selected:u32,game:bool)->App{
    let mut a=App::new();a.taskbar=Some(placement::Taskbar{hwnd:HWND::default(),
        id:"WaveBar-offscreen-QA".into(),primary:true,rect:RECT{left:0,top:1032,right:1920,bottom:1080},
        client:RECT{left:0,top:0,right:1920,bottom:48},monitor:RECT{left:0,top:0,right:1920,bottom:1080},
        occupied:None,start_left:None,tray_left:Some(1700),dpi:96,refresh_hz:60,visible:!game});
    a.strip_h=48;a.snap.has_session=true;a.snap.playing=true;a.snap.title="A sample track".into();
    a.snap.artist="Frame comparison".into();a.snap.source="SyntheticAudio".into();a.text="A sample track".into();
    let px:Vec<u32>=(0..4096).map(|p|0xff232749u32+(((p%64) as u32)<<8)+((p/64) as u32)).collect();
    let avg=(35,65,84);let palette=appearance::cover_colors(&px,avg);
    a.snap.art=Some(Arc::new(media::Art{side:64,px,avg,palette}));
    a.set.layout.enabled=true;a.set.game_overlay=game;a.game_visible=game;a.set.ambient=5;a.set.holiday=1;
    a.set.frame_limit=selected;a.set.text_mode=0;a.set.show_text=true;a.update_anim_timer();
    a
}
fn q(v:&mut [f64],p:f64)->f64{
    if v.is_empty(){return 0.0;} v.sort_by(f64::total_cmp);v[((v.len()-1) as f64*p).round() as usize]
}

#[test]
#[ignore="Isolated offscreen Win32 raster benchmark; run individually, optimized, single thread"]
fn rendered_rate_cpu_memory_matrix(){unsafe{
    // PM_REMOVE filters the fixture host WM_FRAME, never a user's app window.
    let runs=std::env::var("WAVEBAR_BENCH_REPEATS").ok().and_then(|s|s.parse::<usize>().ok()).unwrap_or(3).clamp(1,5);
    let warmup=Duration::from_millis(450);let length=Duration::from_secs(2);
    for pass in 0..runs {for selected in [0,60,144,240,360] {for game in [false,true] {
        let host=CreateWindowExW(WINDOW_EX_STYLE(0),w!("STATIC"),w!(""),WS_POPUP,-30000,-30000,1920,48,None,None,None,None).unwrap();
        let surface=CreateWindowExW(WS_EX_LAYERED|WS_EX_NOACTIVATE,w!("STATIC"),w!(""),
            if game{WS_POPUP}else{WS_CHILD},0,0,1,1,(!game).then_some(host),None,None,None).unwrap();
        let a=sample_app(selected,game);let effective=a.frame_hz();
        APPS.with(|v|v.borrow_mut().push(a));CLOCK.with(|v|*v.borrow_mut()=Some(frame_clock::FrameClock::new(host,WM_FRAME)));
        WATCH.set(surface.0 as usize);PRESENTED.set(0);refresh_clock();
        let mut last_tick=Instant::now();let wall0=last_tick;
        let mut sampled=None;let mut last_accept=None;let mut times=Vec::new();let mut paint=Vec::new();
        let mut requested=0; let mut raster=0;let mut msg=MSG::default();
        loop {
            let now=Instant::now();
            if sampled.is_none() && now.duration_since(wall0)>=warmup {
                sampled=Some((resources(),now));PRESENTED.set(0);requested=0;raster=0;last_accept=None;
            }
            if sampled.as_ref().is_some_and(|(_,t)|now.duration_since(*t)>=length){break;}
            if !PeekMessageW(&mut msg,Some(host),WM_FRAME,WM_FRAME,PM_REMOVE).as_bool(){
                MsgWaitForMultipleObjectsEx(0,std::ptr::null(),15,8,4); continue;
            }
            requested+=1;main_proc_inner(host,msg.message,msg.wParam,msg.lParam);
            with_all(|a|{
                if a.last_frame<=last_tick{return;}last_tick=a.last_frame;
                let t=Instant::now();let b=a.frame();raster+=1;
                let old=PRESENTED.get();
                present(surface,&b.px,b.w,b.h,game.then_some(POINT{x:-30000,y:-30000}),255);
                if sampled.is_some() && PRESENTED.get()>old {
                    let end=Instant::now();paint.push(end.duration_since(t).as_secs_f64()*1000.);
                    if let Some(prev)=last_accept{times.push(end.duration_since(prev).as_secs_f64()*1000.);}
                    last_accept=Some(end);
                }
            });
        }
        let end=Instant::now();let r=resources();let (b,start)=sampled.unwrap();let duration=end.duration_since(start).as_secs_f64();
        let accepted=PRESENTED.get();
        println!("WBFRAME pass={} game={} virtual_monitor_hz=60 setting={} target={} seconds={:.3} wakeups={} raster={} uploads={} raster_fps={:.2} upload_fps={:.2} p50_interval_ms={:.3} p95_interval_ms={:.3} p95_paint_ms={:.3} cpu_one_core_pct={:.1} rss_bytes={} rss_delta={} private_bytes={} private_delta={} gdi_delta={} handles_delta={}",
            pass+1,game,selected,effective,duration,requested,raster,accepted,raster as f64/duration,accepted as f64/duration,q(&mut times,0.5),q(&mut times,0.95),
            q(&mut paint,0.95),(r.cpu-b.cpu)*100./duration,r.ws,r.ws as i64-b.ws as i64,r.private,r.private as i64-b.private as i64,
            r.gdi as i64-b.gdi as i64,r.handles as i64-b.handles as i64);
        WATCH.set(0);CLOCK.with(|v|v.borrow_mut().take());APPS.with(|v|v.borrow_mut().clear());
        SURFACES.with(|v|v.borrow_mut().remove(&(surface.0 as isize)));DestroyWindow(surface).unwrap();DestroyWindow(host).unwrap();
        assert!(raster>0 && accepted>0,"not a real accepted frame");assert_eq!(accepted,raster,"failed layered uploads; report explicitly");
    }}}
}}
