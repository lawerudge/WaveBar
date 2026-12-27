use super::*;
fn rect(left:i32,top:i32,right:i32,bottom:i32)->RECT {RECT{left,top,right,bottom}}
fn metrics(scale:i32)->Metrics{Metrics{w:320*scale,h:274*scale,pad:5*scale,row:33*scale,count:37,gutter:18*scale,rail_gutter:18*scale,rail_pad:5*scale}}
#[test]
fn compact_font_and_profile_rail_tightens_only_gaps_preserving_hit_and_thumb_dimensions(){
    struct Reset(f32);impl Drop for Reset{fn drop(&mut self){UI_SCALE.with(|v|v.set(self.0));}}
    let _reset=Reset(UI_SCALE.with(|v|v.get()));
    for scale in [0.6,0.85,1.,1.25,1.5,1.75,2.,2.5,3.]{
        UI_SCALE.with(|v|v.set(scale));
        for (width,step) in [(300.,32.),(320.,33.)] {
            let pad=content_pad();let gutter=gutter_width();
            let (old_gutter,old_pad)=rail_spacing(false);
            let (rail_gutter,rail_pad)=rail_spacing(true);
            let row=px(step);
            let old=Metrics{w:px(width),h:2*pad+8*row,pad,row,count:22,gutter,rail_gutter:old_gutter,rail_pad:old_pad};
            let tight=Metrics{rail_gutter,rail_pad,..old};
            assert_eq!(old.content_h(),tight.content_h());
            assert_eq!(old.max(),tight.max());
            assert_eq!(old.thumb_len(),tight.thumb_len());
            assert_eq!(tight.right()-old.right(),old_gutter-rail_gutter);
            let y=pad+row*4+row/2;
            assert_eq!((0..old.w).filter(|x|old.thumb_box(*x,y)).count(),gutter as usize);
            assert_eq!((0..tight.w).filter(|x|tight.thumb_box(*x,y)).count(),gutter as usize);
            assert!(tight.hit(tight.right()-1,y,0.).is_some());
            assert!(tight.hit(tight.right(),y,0.).is_none());
            let action=inline_action::geometry(RECT{left:pad,top:pad+4*row,right:tight.right()-px(2.),bottom:pad+5*row});
            assert!(action.bounds.right<tight.right() && !tight.thumb_box(action.bounds.right-1,y));
            assert_eq!(tight.thumb(0.),rail_pad as f64);
            assert_eq!(tight.thumb(tight.max()).round() as i32+tight.thumb_len(),tight.h-rail_pad);
            for pressure in [0.,0.5,1.] {
                let (x,w)=tight.thumb_horizontal(pressure);
                let (ox,ow)=old.thumb_horizontal(pressure);
                assert_eq!(w,ow);
                assert!(x-tight.right()<=ox-old.right());
                assert!(tight.w-x-w<=old.w-ox-ow);
                for q in x..x+w{assert!(tight.thumb_box(q,y));}
                for top in [tight.rail_pad,tight.h-tight.rail_pad-tight.thumb_len()]{
                    for yy in top..top+tight.thumb_len(){for xx in x..x+w{
                        let thumb=frame::edge_alpha(xx,yy,x,top,x+w,top+tight.thumb_len(),(w/2) as f32);
                        let outer=frame::edge_alpha(xx,yy,0,0,tight.w,tight.h,px(12.) as f32);
                        assert!(thumb<=outer,"thumb clipped at scale {scale} pressure {pressure}");
                    }}
                }
            }
            let mut view=View::new(tight,3);
            let before=view.offset;let top=tight.thumb(before);
            let touch=top.round() as i32+3;
            view.begin(tight,touch);
            assert!((view.offset-before).abs()<1e-8);
            view.drag(tight,touch+5);
            assert!((tight.thumb(view.offset)-top-5.).abs()<1e-7);
            view.drag(tight,tight.h-1);
            assert_eq!(view.offset,tight.max());
            view.drag(tight,0);
            assert_eq!(view.offset,0.);
            let no_scroll=Metrics{count:4,..tight};
            assert!(!no_scroll.scrolling());
            assert_eq!(no_scroll.right(),no_scroll.w-no_scroll.pad);
            assert!(!no_scroll.thumb_box(no_scroll.right(),y));
        }
    }
}

#[test]
fn native_menu_opens_on_the_side_with_room() {
    let b=rect(0,0,320,400);
    let (a,up)=fit(rect(20,40,220,72),b,180,6).unwrap();assert!(!up);assert_eq!((a.top,a.bottom),(78,258));
    let (a,up)=fit(rect(20,300,220,332),b,180,6).unwrap();assert!(up);assert_eq!((a.top,a.bottom),(114,294));
}
#[test]
fn tall_or_wide_menu_stays_off_the_field_and_inside_the_viewport(){
    let (r,up)=fit(rect(-20,110,180,142),rect(0,0,320,250),800,6).unwrap();
    assert!(up);assert_eq!((r.left,r.top,r.right,r.bottom),(0,0,200,104));
    assert!(fit(rect(0,10,40,42),rect(0,9,40,43),180,6).is_none());
}
#[test]
fn thumb_motion_has_intermediate_frames_at_30_60_and_120_hz() {
    let m=metrics(1);let mut final_px=None;
    for hz in [30,60,120]{
        let mut v=View::new(m,2);v.wheel(m,-120.,false,3);
        let mut between=0;
        for _ in 0..hz/5 {v.advance(1./hz as f64,false);if v.offset.round() as i32%m.row!=0{between+=1}}
        assert!(between>=5);assert!(final_px.is_none_or(|a:f64|(a-v.offset).abs()<0.01));final_px=Some(v.offset);
    }
}
#[test]
fn fast_wheel_drag_reversal_has_one_offset_no_duplicate_rows_and_pixel_hit_agreement(){
    for scale in [1,2,3]{
        let m=metrics(scale);let mut v=View::new(m,4);
        for frame in 0..160 {
            if frame%11==0{v.wheel(m,if frame%22==0{-98.}else{127.}, false,3);}
            if frame==55{v.begin(m,m.thumb(v.offset).round() as i32+3);}
            if (56..83).contains(&frame){v.drag(m,13+((frame*37)%85)*scale);}
            if frame==83{v.grab=None;}
            v.advance(1./120.,false);
            assert!((0.0..=m.max()).contains(&v.offset));
            let mut last=None;
            for y in 0..m.h {
                let hit=m.hit(m.pad+5,y,v.offset);
                if y<m.pad||y>=m.h-m.pad{assert_eq!(hit,None);continue}
                let i=hit.unwrap();assert!(y>=m.y(i,v.offset)&&y<m.y(i,v.offset)+m.row);
                if let Some(old)=last{assert!(i==old||i==old+1)}last=Some(i);
            }
            let thumb=m.thumb(v.offset);let recovered=(thumb-m.rail_pad as f64)*m.max()/m.travel() as f64;
            assert!((recovered-v.offset).abs()<1e-8);
        }
        let nn=v.offset;v.wheel(m,-30.,true,3);assert_eq!(v.offset,v.target);assert!(v.offset>=nn);
    }
}
#[test]
fn boundary_track_presses_rebase_the_grab_only_once(){
    let m=metrics(1);for (y,dir) in [(0,1),(m.h-1,-1)]{
        let mut v=View::new(m,8);v.begin(m,y);let start=m.thumb(v.offset);
        v.drag(m,y+dir);assert!((m.thumb(v.offset)-start-dir as f64).abs()<1e-7);
        v.drag(m,y-15*dir);assert_eq!(m.thumb(v.offset),start);
    }
}
#[test]
fn antialiases_all_four_outer_arcs_and_keeps_interior_padding(){
    for scale in [1,2,3] {
        let m=metrics(scale);let r=12*scale;let mut mixed=0;
        for y in 0..r{for x in 0..r{
            let a=frame::edge_alpha(x,y,0,0,m.w,m.h,r as f32);
            for (xx,yy) in [(m.w-1-x,y),(x,m.h-1-y),(m.w-1-x,m.h-1-y)]{
                assert_eq!(frame::edge_alpha(xx,yy,0,0,m.w,m.h,r as f32),a);
            }
            if a>0&&a<255{mixed+=1}
        }}
        assert!(mixed>=5*scale);assert_eq!(frame::edge_alpha(0,0,0,0,m.w,m.h,r as f32),0);
        assert!(m.hit(m.pad+4,m.pad-1,0.).is_none());assert_eq!(m.y(0,0.),m.pad);
        assert_eq!(m.y(m.count-1,m.max())+m.row,m.h-m.pad);
    }
}
pub(crate) unsafe fn check_wheel_settle(list:HWND,before:isize) {
    let mut intermediate=false;
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(6));
        send(list,WM_TIMER,WPARAM(TIMER),LPARAM(0));
        let s=session(list).unwrap();intermediate|=s.view.offset.round() as i32%s.m.row!=0;
        if !s.view.moving(){break}
    }
    let s=session(list).unwrap();
    if system_wheel_lines()==0{assert_eq!(s.m.first(s.view.offset) as isize,before);return}
    assert!(s.reduced||intermediate,"wheel never displayed a sub-row offset");
    assert!(s.m.first(s.view.offset) as isize>before);assert_eq!(s.view.offset,s.view.target);
}
pub(crate) unsafe fn check_drag(control:HWND,list:HWND,_popup:RECT) {
    // The hidden geometry fixture deliberately uses WS_EX_TRANSPARENT and
    // alpha=0, so no native presentation can ever occur. Model an accepted
    // full opening only in that test fixture, never in the real visible path.
    if GetWindowLongW(list,GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0 {
        update(list,|s|{s.reveal=1.;s.opening.accepted(Instant::now(),1.);});redraw(list);
    }else{settle_native_popup_opening(list);}
    let s=session(list).expect("an actual scroll viewport");
    let m=s.m;assert!(m.scrolling());let x=m.right()+m.gutter/2;
    let selected=send(control,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0;
    let shown=m.thumb(s.view.offset);let touch=shown.round() as i32+3;
    send(list,WM_LBUTTONDOWN,WPARAM(1),pack(x,touch));
    assert!((m.thumb(session(list).unwrap().view.offset)-shown).abs()<0.01);
    let dir=if shown+5.<=((m.rail_pad+m.travel())as f64){1}else{-1};
    for k in 1..=4 {
        send(list,WM_MOUSEMOVE,WPARAM(1),pack(x,touch+k*dir));
        let v=session(list).unwrap().view;
        assert!((m.thumb(v.offset)-shown-(k*dir) as f64).abs()<0.015);
    }
    send(list,WM_LBUTTONUP,WPARAM(0),pack(x,touch+4*dir));
    let edge=m.rail_pad-1;send(list,WM_LBUTTONDOWN,WPARAM(1),pack(x,edge));
    for (dy,expected) in [(1,m.rail_pad+1),(-12,m.rail_pad),(2,m.rail_pad+2)]{
        send(list,WM_MOUSEMOVE,WPARAM(1),pack(x,edge+dy));
        assert_eq!(m.thumb(session(list).unwrap().view.offset).round() as i32,expected);
    }
    send(list,WM_MOUSEMOVE,WPARAM(1),pack(x,m.h-1));send(list,WM_LBUTTONUP,WPARAM(0),pack(x,m.h-1));
    let v=session(list).unwrap().view;assert_eq!(v.offset,m.max());
    assert_eq!(send(control,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,selected);
    assert_ne!(send(control,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0,0);
}
struct Close(HWND);
impl Drop for Close{fn drop(&mut self){unsafe{let _=DestroyWindow(self.0);}}}
unsafe fn with_font(body:impl FnOnce(HWND,HWND,HWND)){
    let panel=create_panel(HWND::default()).unwrap();let _close=Close(panel);
    let combo=PANEL.with(|p|{let mut p=p.borrow_mut();let p=p.as_mut().unwrap();
        let b=p.bindings.iter().find(|b|b.field==Field::Font).unwrap();let h=b.hwnd;p.page=b.page as _;p.show_page();h});
    let _=ShowWindow(panel,SW_SHOWNOACTIVATE);
    let _=SetWindowPos(panel,Some(HWND_TOPMOST),0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE);
    let mut info=COMBOBOXINFO{cbSize:size_of::<COMBOBOXINFO>() as u32,..Default::default()};
    GetComboBoxInfo(combo,&mut info).unwrap();let list=info.hwndList;
    send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));assert!(IsWindowVisible(list).as_bool());
    body(panel,combo,list);send(combo,CB_SHOWDROPDOWN,WPARAM(0),LPARAM(0));
}
// Old foreground fixtures must let the real opening clock finish. Sleeping
// 205ms and forcing one timer is precisely the coalesced-frame defect now
// prevented. Keep the existing foreground row/pixel assertions unchanged.
unsafe fn pump_native_popup_for(ms:u64){
    let deadline=Instant::now()+Duration::from_millis(ms);
    while Instant::now()<deadline{
        let mut msg=MSG::default();
        for _ in 0..200{
            if !PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){break}
            assert_ne!(msg.message,WM_QUIT);
            let _=TranslateMessage(&msg);DispatchMessageW(&msg);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
pub(crate) unsafe fn settle_native_popup_opening(list:HWND){
    let deadline=Instant::now()+Duration::from_millis(850);
    while Instant::now()<deadline&&session(list).is_some_and(|s|s.opening.presented<1.){
        pump_native_popup_for(8);
    }
    let final_session=session(list).expect("native popup remained open");
    assert_eq!(final_session.reveal,1.);assert_eq!(final_session.opening.presented,1.);
    assert_eq!(LAST.with(|v|v.get()),Some((list,final_session.revision)));
}

#[test]
#[ignore="Opens an actual, visible native settings dropdown on Windows"]
fn real_font_dropdown_keeps_text_and_all_four_corner_masks() { unsafe {
    with_font(|panel,combo,list|{
        assert_eq!(GetWindowLongW(list,GWL_EXSTYLE) as u32 & (WS_EX_TRANSPARENT.0|EDGE_BITS),0);
        let s=session(list).unwrap();let m=s.m;assert!(m.h>2*m.row);
        for delay in [0,55,175] {
            pump_native_popup_for(delay);
            if delay==175{settle_native_popup_opening(list);}
            let im=Surface::new(m.w,m.h).unwrap();send(list,WM_PRINTCLIENT,WPARAM(im.dc.0 as usize),LPARAM(4));let _=GdiFlush();
            let live=session(list).unwrap();
            BACK.with(|cached|{
                let cached=cached.borrow();let f=cached.as_ref().unwrap();
                for y in 0..m.h {
                    for x in [0,px(6.),m.w/2,m.w-1-px(6.),m.w-1] {
                        assert_eq!(f.pixel(x,y)>>24,frame::coverage(live,x,y),"alpha mismatch at ({x},{y})");
                    }
                }
                for &(x,y) in &[(0,0),(m.w-1,0),(0,m.h-1),(m.w-1,m.h-1)] {assert_eq!(f.pixel(x,y),0);}
                if live.reveal>=1. {
                    for (u,v,dx,dy) in [(0,0,1,1),(m.w-1,0,-1,1),(0,m.h-1,1,-1),(m.w-1,m.h-1,-1,-1)] {
                        let mut aa=0;
                        for i in 0..px(12.){for j in 0..px(12.){let a=f.pixel(u+dx*i,v+dy*j)>>24;if a>0&&a<255{aa+=1}}}
                        assert!(aa>=3,"corner fell back to a binary HRGN");
                    }
                }
            });
            if live.reveal>=1. {
                let bg=surface_color(ui_palette());let mut ink=0;
                for y in m.pad+m.row+m.row/4..m.pad+2*m.row-m.row/4{for x in 14..m.w/2{
                    let c=*im.bits.add((y*m.w+x) as usize);
                    if rgb_distance(c,((bg.0 as u32)<<16)|((bg.1 as u32)<<8)|bg.2 as u32)>160{ink+=1}
                }}
                assert!(ink>6);
            }
        }
        let visible=session(list).unwrap();assert_eq!(LAST.with(|v|v.get()),Some((list,visible.revision)),"ULW did not publish the real frame");
        assert_ne!(GetWindowLongW(list,GWL_STYLE) as u32 & LBS_NOINTEGRALHEIGHT as u32,0);
        check_drag(combo,list,rect(0,0,m.w,m.h));
        assert_composited_corners(panel,combo,list);
    });
}}
// Test-only, non-activating backdrop; there is no such window in production.
// It occupies only the test dropdown rectangle. Checking two known HWNDs is
// independent of unrelated desktop windows and never reads their pixels.
unsafe extern "system" fn backdrop_proc(hwnd:HWND,msg:u32,wp:WPARAM,lp:LPARAM)->LRESULT{
    match msg {
        WM_NCHITTEST=>LRESULT(HTCLIENT as isize),
        WM_MOUSEACTIVATE=>LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND=>LRESULT(1),
        WM_PAINT=>{let mut p=PAINTSTRUCT::default();let dc=BeginPaint(hwnd,&mut p);
            let mut r=RECT::default();let _=GetClientRect(hwnd,&mut r);fill(dc,r,(46,102,150));
            let _=EndPaint(hwnd,&p);LRESULT(0)}
        _=>DefWindowProcW(hwnd,msg,wp,lp)
    }
}
unsafe fn own_backdrop(panel:HWND,list:HWND,r:RECT)->Close{
    let instance=GetModuleHandleW(None).unwrap();let name=w!("WaveBarPixelViewportTestBackdrop");
    let class=WNDCLASSEXW{cbSize:size_of::<WNDCLASSEXW>() as u32,hInstance:instance.into(),
        lpfnWndProc:Some(backdrop_proc),lpszClassName:name,..Default::default()};
    RegisterClassExW(&class);
    let b=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE|WS_EX_TOPMOST,name,w!(""),WS_POPUP,
        r.left-2,r.top-2,r.right-r.left+4,r.bottom-r.top+4,Some(panel),None,Some(instance.into()),None).unwrap();
    let guard=Close(b);
    SetWindowPos(b,Some(list),0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_NOOWNERZORDER|SWP_SHOWWINDOW).unwrap();
    SetWindowPos(list,Some(HWND_TOPMOST),0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_NOOWNERZORDER).unwrap();
    let _=RedrawWindow(Some(b),None,None,RDW_INVALIDATE|RDW_UPDATENOW);let _=DwmFlush();
    guard
}
unsafe fn assert_composited_corners(panel:HWND,combo:HWND,list:HWND){
    let s=session(list).unwrap();let m=s.m;let mut r=RECT::default();GetWindowRect(list,&mut r).unwrap();
    let backdrop=own_backdrop(panel,list,r);
    let mut edges=Vec::new();
    BACK.with(|cache|{
        let cache=cache.borrow();let f=cache.as_ref().unwrap();
        for (u,v,dx,dy) in [(0,0,1,1),(m.w-1,0,-1,1),(0,m.h-1,1,-1),(m.w-1,m.h-1,-1,-1)]{
            edges.push((u,v,0u32));
            for target in [64u32,128,192] {
                let mut best=None;
                for i in 0..px(12.){for j in 0..px(12.){
                    let x=u+i*dx;let y=v+j*dy;let c=f.pixel(x,y);let a=c>>24;
                    if a>0&&a<255&&best.is_none_or(|(d,_,_,_):(u32,i32,i32,u32)|target.abs_diff(a)<d){
                        best=Some((target.abs_diff(a),x,y,c));
                    }
                }}
                let (_,x,y,c)=best.expect("mixed-coverage arc");edges.push((x,y,c));
            }
        }
    });
    let sample=|allow_list:bool| {
        let _=DwmFlush();
        // Check ownership before obtaining each handful of individual edge pixels.
        for &(x,y,_) in &edges {
            let at=WindowFromPoint(POINT{x:r.left+x,y:r.top+y});
            assert!(at==backdrop.0||(allow_list&&at==list),
                "controlled backdrop obscured; list_open={allow_list}, local pixel ({x},{y}); no external pixels sampled");
        }
        let dc=GetDC(None);assert!(!dc.is_invalid());
        let vals=edges.iter().map(|(x,y,_)|{let v=GetPixel(dc,r.left+x,r.top+y).0;
            ((v&255)<<16)|(v&0xff00)|((v>>16)&255)}).collect::<Vec<_>>();
        ReleaseDC(None,dc);vals
    };
    let shown=sample(true);
    send(combo,CB_SHOWDROPDOWN,WPARAM(0),LPARAM(0));
    std::thread::sleep(std::time::Duration::from_millis(100));let background=sample(false);
    for (i,&(x,y,c)) in edges.iter().enumerate(){
        let a=c>>24; let bg=background[i];
        assert!(rgb_distance(bg,(46<<16)|(102<<8)|150)<=30,"test backing colour did not reach DWM");
        let channel=|shift:u32|((c>>shift)&255)+((((bg>>shift)&255)*(255-a)+127)/255);
        let expected=(channel(16).min(255)<<16)|(channel(8).min(255)<<8)|channel(0).min(255);
        assert!(rgb_distance(shown[i],expected)<=42,"actual corner ({x},{y}) alpha={a}, screen={:06x} expected={:06x}",shown[i],expected);
    }
}
fn rgb_distance(a:u32,b:u32)->i32{
    [0,8,16].iter().map(|n|(((a>>n)&255) as i32-((b>>n)&255) as i32).abs()).sum()
}
#[link(name="dwmapi")] extern "system" {fn DwmFlush()->i32;}
/// No desktop-wide capture. This copy is restricted to the verified opaque
/// interior of our topmost test list. No images are saved or transferred.
unsafe fn compare_foreground(list:HWND) {
    let s=session(list).unwrap();let m=s.m;let mut r=RECT::default();GetWindowRect(list,&mut r).unwrap();
    let (left,top,right,bottom)=(px(14.),px(14.),m.w-px(14.),m.h-px(14.));
    for y in [top,(top+bottom)/2,bottom-1]{for x in [left,(left+right)/2,right-1]{
        assert_eq!(WindowFromPoint(POINT{x:r.left+x,y:r.top+y}),list,"test requires an unobscured interactive popup");
    }}
    let expected=Surface::new(m.w,m.h).unwrap();
    send(list,WM_PRINTCLIENT,WPARAM(expected.dc.0 as usize),LPARAM(4));
    let w=right-left;let h=bottom-top;let actual=Surface::new(w,h).unwrap();
    assert!(DwmFlush()>=0);let dc=GetDC(None);assert!(!dc.is_invalid());
    let ok=BitBlt(actual.dc,0,0,w,h,Some(dc),r.left+left,r.top+top,SRCCOPY|CAPTUREBLT);
    ReleaseDC(None,dc);ok.unwrap();let _=GdiFlush();
    let bg=surface_color(ui_palette());let bg=((bg.0 as u32)<<16)|((bg.1 as u32)<<8)|bg.2 as u32;
    let mut mismatch=0;let mut text=0;let mut text_mismatch=0;
    for y in 0..h {for x in 0..w {
        let g=*expected.bits.add(((y+top)*m.w+x+left) as usize);
        let a=*actual.bits.add((y*w+x) as usize);
        let miss=rgb_distance(a,g)>45;if miss{mismatch+=1;}
        if x<w*2/3&&rgb_distance(g,bg)>160{text+=1;if miss{text_mismatch+=1}}
    }}
    assert!(text>35&&text_mismatch*100<text*3+100,"composited row glyphs differ: {text_mismatch}/{text}, offset {}",s.view.offset);
    assert!(mismatch*1000<w*h*10+1000,"stale rows or thumb: {mismatch}/{}",w*h);
}
#[test]
#[ignore="Foreground Windows hardware/DWM regression; opens and captures only this test dropdown"]
fn foreground_wheel_drag_reversal_presents_complete_unique_rows(){
    unsafe{with_font(|_,_combo,list|{
        let _=SetWindowPos(list,Some(HWND_TOPMOST),0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE);
        settle_native_popup_opening(list);
        let m=session(list).unwrap().m;let x=m.right()+m.gutter/2;let mut fractional=0;
        for (frame,delta) in [-120,-80,120,0,-110,-65,60,120,-80,0,0,0,0,0,85,120,-120,0].into_iter().enumerate(){
            if frame==9{let y=m.thumb(session(list).unwrap().view.offset).round() as i32+3;send(list,WM_LBUTTONDOWN,WPARAM(1),pack(x,y));}
            if (10..14).contains(&frame){let y=m.pad+([24,83,52,17][frame-10]);send(list,WM_MOUSEMOVE,WPARAM(1),pack(x,y));if frame==13{send(list,WM_LBUTTONUP,WPARAM(0),pack(x,y));}}
            if delta!=0 {send(list,WM_MOUSEWHEEL,WPARAM(((delta as i16 as u16) as usize)<<16),LPARAM(0));}
            std::thread::sleep(std::time::Duration::from_millis(8));
            send(list,WM_TIMER,WPARAM(TIMER),LPARAM(0));let s=session(list).unwrap();
            if s.view.offset.round() as i32%m.row!=0{fractional+=1}
            // Independently validate the on-screen row identity at every active y.
            for y in m.pad..m.h-m.pad{
                let expected=m.hit(m.pad+9,y,s.view.offset).unwrap();
                let hit=send(list,LB_ITEMFROMPOINT,WPARAM(0),pack(m.pad+9,y)).0 as i32;
                assert_eq!(hit,expected);assert!(m.y(hit,s.view.offset)<=y&&y<m.y(hit,s.view.offset)+m.row);
            }
            compare_foreground(list);
        }
        assert!(fractional>=5,"the real content never moved between native row origins");
    });}
}

#[test]
#[ignore="Verifies pointer and keyboard selection on a real open ComboBox"]
fn fractional_scroll_hits_the_visible_font_and_escape_cancels_keyboard_browsing() {
    unsafe {with_font(|_,combo,list|{
        settle_native_popup_opening(list); // scrolling, not opening, is the subject
        send(list,WM_MOUSEWHEEL,WPARAM(((-85i16) as u16 as usize)<<16),LPARAM(0));
        std::thread::sleep(std::time::Duration::from_millis(12));
        send(list,WM_TIMER,WPARAM(TIMER),LPARAM(0));
        let s=session(list).unwrap();let m=s.m;let index=(m.first(s.view.offset)+2).min(m.count-1);
        let y=m.y(index,s.view.offset)+3;let x=m.pad+14;
        assert_eq!(m.hit(x,y,s.view.offset),Some(index));
        send(list,WM_MOUSEMOVE,WPARAM(0),pack(x,y));
        send(list,WM_LBUTTONDOWN,WPARAM(1),pack(x,y));
        send(list,WM_LBUTTONUP,WPARAM(0),pack(x,y));
        assert_eq!(send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,index as isize);
        let draft=||PANEL.with(|p|{let p=p.borrow();let p=p.as_ref().unwrap();p.draft.value(Field::Font,&p.monitor)});
        let committed_draft=draft();
        send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));
        send(combo,WM_KEYDOWN,WPARAM(0x23),LPARAM(0)); // End
        let now=session(list).unwrap();assert_eq!(now.view.offset,now.m.max());
        send(combo,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0)); // Escape
        assert_eq!(send(combo,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0,0);
        assert_eq!(send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,index as isize);
        assert_eq!(draft(),committed_draft,"Escape must not stage the browsed font");
    });}
}

#[test]
fn wheel_honors_system_lines_page_and_disabled() {
    let m=metrics(1);
    for (lines,distance) in [(0,0.),(1,m.row as f64),(3,3.*m.row as f64),(u32::MAX,m.content_h() as f64)] {
        let mut v=View::new(m,0);v.wheel(m,-120.,true,lines);assert_eq!(v.offset,distance);
    }
}


#[test]
fn c_reveal_mask_is_monotone_exact_at_rest_and_mirrored_when_above() {
    let old=UI_SCALE.with(|v|v.get());
    for scale in [1.0f32,1.25,1.5,2.0] {
        UI_SCALE.with(|v|v.set(scale));
        for h in [px(138.),px(266.)] {
            let m=Metrics{w:px(320.),h,pad:content_pad(),row:px(32.),count:12,gutter:gutter_width(),rail_gutter:gutter_width(),rail_pad:content_pad()};
            for y in 0..h {
                let mut last=0;
                for i in 0..=20 {
                    let t=i as f64/20.;
                    let a=frame::reveal_alpha(m,false,t,y);
                    assert!(a>=last&&a<=255);
                    assert_eq!(a,frame::reveal_alpha(m,true,t,h-1-y));last=a;
                    if i==0{assert_eq!(a,0)}
                }
                assert_eq!(last,255);
            }
            assert_eq!(frame::reveal_alpha(m,false,opening_ease(0.999),h-1),255);assert_eq!(frame::reveal_alpha(m,true,opening_ease(0.999),0),255);assert_eq!(frame::reveal_alpha(m,false,0.2,h-1),0);
            assert!(frame::reveal_alpha(m,false,0.2,0)>0);
            assert_eq!(frame::reveal_alpha(m,true,0.2,0),0);
        }
    }
    UI_SCALE.with(|v|v.set(old));
}

#[test]
#[ignore="Synthetic native popup capture, no live-desktop screenshot"]
fn native_c_reveal_alpha_frames_and_hidden_pointer_regression() {unsafe{
    let dir=std::path::PathBuf::from(std::env::var_os("WAVEBAR_QA_POPUP_REVEAL_DIR").unwrap());
    assert!(dir.is_dir());
    let panel=create_panel(HWND::default()).unwrap();let _close=Close(panel);
    let _=ShowWindow(panel,SW_SHOWNOACTIVATE);
    let profile=GetDlgItem(Some(panel),profiles::SELECT).unwrap();
    let ordinary=PANEL.with(|p|{let mut p=p.borrow_mut();let p=p.as_mut().unwrap();
        let b=p.bindings.iter().find(|b|b.field==Field::Expression).unwrap();
        let h=b.hwnd;p.page=b.page as _;p.show_page();h});
    let old_scale=UI_SCALE.with(|v|v.get());
    for (name,combo) in [("ordinary",ordinary),("profile",profile)] {
        let original_font=send(combo,WM_GETFONT,WPARAM(0),LPARAM(0));
        for scale in [1.0f32,1.25,1.5,2.0] {
            UI_SCALE.with(|v|v.set(scale));
            let font=make_font(px(16.),400,design::family());
            send(combo,WM_SETFONT,WPARAM(font.0 as usize),LPARAM(0));
            send(combo,CB_SETITEMHEIGHT,WPARAM(0),LPARAM(px(32.) as isize));
            send(combo,CB_SETITEMHEIGHT,WPARAM(usize::MAX),LPARAM(px(40.) as isize));
            // The test panel is private, not the user's real settings window.
            let _=SetWindowPos(combo,Some(HWND_TOP),px(12.),px(10.),px(320.),px(290.),SWP_NOACTIVATE);
            let mut info=COMBOBOXINFO{cbSize:size_of::<COMBOBOXINFO>() as u32,..Default::default()};
            GetComboBoxInfo(combo,&mut info).unwrap();let list=info.hwndList;
            send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));assert!(IsWindowVisible(list).as_bool());
            let init=session(list).unwrap();let m=init.m;
            assert_eq!(init.reveal,if init.reduced{1.}else{0.});
            let mut window=RECT::default();GetWindowRect(list,&mut window).unwrap();
            let original=send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0;
            for ms in [0,40,80,120,160,200] {
                update(list,|s|{s.reveal=opening_ease(ms as f64/200.);});redraw(list);
                let live=session(list).unwrap();
                let mut at=RECT::default();GetWindowRect(list,&mut at).unwrap();
                assert_eq!((at.left,at.top,at.right,at.bottom),(window.left,window.top,window.right,window.bottom));
                assert_eq!(LAST.with(|v|v.get()),Some((list,live.revision)),"native ULW frame not submitted");
                let im=Surface::new(m.w,m.h).unwrap();
                send(list,WM_PRINTCLIENT,WPARAM(im.dc.0 as usize),LPARAM(4));let _=GdiFlush();
                let raw=std::slice::from_raw_parts(im.bits,(m.w*m.h) as usize);
                for y in 0..m.h {for x in 0..m.w {
                    let c=raw[(y*m.w+x) as usize];let a=c>>24;
                    assert_eq!(a,frame::coverage(live,x,y));
                    assert!([0,8,16].iter().all(|n|(c>>n&255)<=a),"nonpremultiplied pixel");
                    // Composite to two known contrasting backgrounds. Zero
                    // coverage must never leak black/white remnants.
                    if a==0 {
                        assert_eq!(c,0);
                        for bg in [(46u32,102u32,150u32),(192,136,35)] {
                            let compose=|v:u32,shift:u32|((c>>shift)&255)+(v*(255-a)+127)/255;
                            assert_eq!((compose(bg.0,16),compose(bg.1,8),compose(bg.2,0)),bg);
                        }
                    }
                }}
                let file=dir.join(format!("c-{name}-{}-{ms:03}.rgba",(scale*100.) as u32));
                let mut bytes=format!("{} {}\n",m.w,m.h).into_bytes();
                bytes.extend_from_slice(std::slice::from_raw_parts(im.bits.cast::<u8>(),(m.w*m.h*4) as usize));
                std::fs::write(file,bytes).unwrap();
            }
            // A down in an entirely hidden real row must not become an
            // activation when its matching up arrives after the opening.
            update(list,|s|s.reveal=0.1);redraw(list);
            let live=session(list).unwrap();
            let y=if live.up{m.pad+m.row/2}else{m.h-m.pad-m.row/2};
            let x=m.pad+px(16.);
            assert!(m.hit(x,y,live.view.offset).is_some());
            assert!(!frame::interactive(live,x,y));
            assert_ne!(send(list,LB_ITEMFROMPOINT,WPARAM(0),pack(x,y)).0&(1<<16),0);
            send(list,WM_MOUSEMOVE,WPARAM(0),pack(x,y));
            send(list,WM_LBUTTONDOWN,WPARAM(1),pack(x,y));
            assert!(session(list).unwrap().blocked_press);
            update(list,|s|s.reveal=1.);redraw(list);
            send(list,WM_LBUTTONUP,WPARAM(0),pack(x,y));
            assert!(!session(list).unwrap().blocked_press);
            assert_eq!(send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,original);
            assert_ne!(send(combo,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0,0);
            assert_eq!(send(list,LB_ITEMFROMPOINT,WPARAM(0),pack(x,y)).0,m.hit(x,y,session(list).unwrap().view.offset).unwrap() as isize);
            // Navigation remains native and makes the menu immediately legible.
            update(list,|s|s.reveal=0.1);redraw(list);
            send(combo,WM_KEYDOWN,WPARAM(0x24),LPARAM(0)); // Home
            assert_eq!(session(list).unwrap().reveal,1.);
            update(list,|s|{s.start=Instant::now();s.last=s.start;s.view.pressure=0.5;});advance(list);
            assert_eq!(session(list).unwrap().reveal,1.,"scroll clock re-hid a keyboard-settled menu");
            send(combo,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0)); // Escape cancels browse
            assert_eq!(send(combo,CB_GETDROPPEDSTATE,WPARAM(0),LPARAM(0)).0,0);
            assert_eq!(send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,original);
            assert!(session(list).is_none());
            assert_ne!(CLOCK.with(|v|v.get()),Some(list));
            // Reopen starts afresh; a local reduced-motion flag snaps the
            // actual native layer without changing any Windows preferences.
            send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));
            let reopened=session(list).unwrap();assert_eq!(reopened.reveal,if reopened.reduced{1.}else{0.});
            update(list,|s|{s.reduced=true;s.reveal=0.;});advance(list);
            assert_eq!(session(list).unwrap().reveal,1.);
            send(combo,CB_SHOWDROPDOWN,WPARAM(0),LPARAM(0));assert!(session(list).is_none());
            send(combo,WM_SETFONT,WPARAM(original_font.0 as usize),LPARAM(0));del_font(font);
        }
    }
    UI_SCALE.with(|v|v.set(old_scale));
}}

#[test]
#[ignore="Synthetic native MSAA accessibility bridge (UIA legacy provider)"]
fn native_c_reveal_keeps_native_accessible_list_and_item_count() {unsafe{
    use windows::Win32::UI::Accessibility::{AccessibleObjectFromWindow,IAccessible};
    use windows::core::Interface;
    use windows::Win32::System::Com::{CoInitializeEx,CoUninitialize,COINIT_APARTMENTTHREADED};
    CoInitializeEx(None,COINIT_APARTMENTTHREADED).ok().unwrap();
    struct Uninit;impl Drop for Uninit{fn drop(&mut self){unsafe{CoUninitialize()}}}let _co=Uninit;
    with_font(|_,combo,list|{
        for t in [0.2,1.] {
            update(list,|s|s.reveal=t);redraw(list);
            let mut raw=std::ptr::null_mut();
            // OBJID_CLIENT: the real listbox provider owns items; the
            // animation changes only painted pixels, not the accessible data.
            AccessibleObjectFromWindow(list,0xfffffffcu32,&IAccessible::IID,&mut raw).unwrap();
            assert!(!raw.is_null());let acc=IAccessible::from_raw(raw);
            let items=acc.accChildCount().unwrap();
            assert!(items>=send(combo,CB_GETCOUNT,WPARAM(0),LPARAM(0)).0 as i32);
        }
    });
}}


fn half_alpha_rows(m:Metrics,p:f64)->i32{
    (0..m.h).filter(|&y|frame::reveal_alpha(m,false,p,y)>=128).count() as i32
}
#[test]
fn c_opening_clock_starts_at_successful_visible_frame_and_recovers_from_a_stall(){
    let old=UI_SCALE.with(|v|v.get());
    for scale in [1.0f32,1.25,1.5,2.0]{
        UI_SCALE.with(|v|v.set(scale));
        for h in [px(138.),px(234.),px(266.)]{
            let m=Metrics{w:px(320.),h,pad:content_pad(),row:px(32.),count:12,gutter:gutter_width(),rail_gutter:gutter_width(),rail_pad:content_pad()};
            let open=Instant::now();
            let after_cold=open+Duration::from_millis(250);
            let mut clock=OpeningClock::default();
            assert_eq!(clock.phase(open,after_cold,0.,false,m),0.);
            clock.accepted(after_cold,0.);
            // Normal 10ms timer: the same 200ms curve now starts at the
            // anchor and finishes at full coverage without a jump.
            let mut prev=0;
            
            for n in 1..=20{
                let now=after_cold+Duration::from_millis(10*n);
                let phase=clock.phase(open,now,clock.presented,false,m);
                assert!((phase-opening_ease(n as f64/20.).min(frame::next_reveal_limit(m,clock.presented))).abs()<1e-8,"normal eased timeline with bounded geometry");
                let rows=half_alpha_rows(m,phase);
                if rows>0&&prev==0{assert!(rows<=px(4.));}
                else{assert!(rows>=prev&&((rows-prev) as f64)<=h as f64*OPEN_MAX_HEIGHT_STEP+1.);}
                clock.accepted(now,phase);prev=rows;
            }
            assert_eq!(clock.presented,1.);assert_eq!(prev,h);
            // 250ms coalesced dispatch: the actual first visible geometry,
            // not just timer progress, is limited to the top few pixels.
            let mut clock=OpeningClock::default();clock.accepted(open,0.);
            let delayed=open+Duration::from_millis(250);
            let next=clock.phase(open,delayed,0.,false,m);
            let rows=half_alpha_rows(m,next);
            assert!(rows>=1&&rows<=px(4.),"initial height {rows} at scale {scale}");
            assert_eq!(clock.phase(open,delayed+Duration::from_millis(12),next,false,m),next);
            clock.accepted(delayed,next);
            let next_at=delayed+Duration::from_millis(16);
            let continued=clock.phase(open,next_at,next,false,m);
            assert!((continued-opening_ease(opening_time(next)+0.08).min(frame::next_reveal_limit(m,next))).abs()<1e-7);
            assert!(half_alpha_rows(m,continued)-rows<=(h as f64*OPEN_MAX_HEIGHT_STEP).ceil() as i32+1);
            clock.accepted(next_at,continued);
            let later=next_at+Duration::from_millis(8);
            let epoch=clock.epoch;let accepted=clock.last_progress;
            clock.accepted(later,continued);
            assert_eq!((clock.epoch,clock.last_progress),(epoch,accepted));
            assert!(clock.phase(open,later,continued,false,m)>continued);
            assert_eq!(clock.phase(open,later,0.,true,m),1.);
            assert_eq!(clock.phase(open,later,1.,false,m),1.);
            let never=OpeningClock::default();
            assert_eq!(never.phase(open,open+Duration::from_millis(801),0.,false,m),1.);
            assert_eq!(clock.phase(open,next_at+Duration::from_millis(801),continued,false,m),1.);
        }
    }
    UI_SCALE.with(|v|v.set(old));
}

#[test]
#[ignore="Actual Win32 mouse/keyboard/show and message queue on private synthetic desktop; no physical desktop capture"]
fn native_c_opening_survives_real_delayed_message_dispatch_on_both_lists(){unsafe{
    let panel=create_panel(HWND::default()).unwrap();let _close=Close(panel);
    let _=SetWindowPos(panel,Some(HWND_TOPMOST),40,40,1504,926,SWP_NOACTIVATE);
    let _=ShowWindow(panel,SW_SHOWNOACTIVATE);
    let ordinary=PANEL.with(|p|{let mut p=p.borrow_mut();let p=p.as_mut().unwrap();
        let b=p.bindings.iter().find(|b|b.field==Field::Expression).unwrap();
        let h=b.hwnd;p.page=b.page as _;p.show_page();h});
    let profile=GetDlgItem(Some(panel),profiles::SELECT).unwrap();
    refresh();
    let pump=|duration:Duration,mut record: &mut dyn FnMut()|{
        let end=Instant::now()+duration;
        while Instant::now()<end{
            let mut msg=MSG::default();
            for _ in 0..200{
                if !PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){break}
                assert_ne!(msg.message,WM_QUIT);
                let _=TranslateMessage(&msg);DispatchMessageW(&msg);
                record();
            }
            record();std::thread::sleep(Duration::from_millis(1));
        }
    };
    let mut nothing=||{};
    pump(Duration::from_millis(100),&mut nothing);
    for combo in [ordinary,profile]{
        let mut info=COMBOBOXINFO{cbSize:size_of::<COMBOBOXINFO>() as u32,..Default::default()};
        GetComboBoxInfo(combo,&mut info).unwrap();let list=info.hwndList;
        let before=send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0;
        for mode in [0,1,2]{
            let _capture=frame::timing_probe::begin();
            let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(combo));
            pump(Duration::from_millis(30),&mut nothing);
            // Real closed ComboBox's native mouse messages and F4, or a
            // direct native request followed by a coalesced timer interval.
            match mode {
                0=>{let mut rr=RECT::default();GetClientRect(combo,&mut rr).unwrap();
                    let at=pack(rr.right-px(12.),rr.bottom/2);
                    PostMessageW(Some(combo),WM_LBUTTONDOWN,WPARAM(1),at).unwrap();
                    PostMessageW(Some(combo),WM_LBUTTONUP,WPARAM(0),at).unwrap();
                }
                1=>{PostMessageW(Some(combo),WM_KEYDOWN,WPARAM(0x73),LPARAM(0)).unwrap();}
                _=>{send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));
                    assert!(IsWindowVisible(list).as_bool());
                    // Delay only the private fixture's message dispatch. No
                    // timer/reveal assignment. Old wall-clock skipped C.
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
            let mut phases=Vec::new();let mut phase_times=Vec::new();let mut app_times=Vec::new();let mut geometry=None;
            let mut record=||{
                if let Some(s)=session(list).filter(|_|IsWindowVisible(list).as_bool()){
                    if s.opening.epoch.is_some(){
                        let phase=s.opening.presented;
                        let mut r=RECT::default();GetWindowRect(list,&mut r).unwrap();
                        let g=(r.left,r.top,r.right,r.bottom);
                        if let Some(old)=geometry{assert_eq!(old,g,"popup moved during reveal");}else{geometry=Some(g);}
                        if phases.last().is_none_or(|p:&f64|(*p-phase).abs()>1e-9){phases.push(phase);phase_times.push(Instant::now());app_times.push(s.opening.last_progress.expect("accepted app timestamp"));}
                    }
                }
            };
            // The nominal C is 200ms; allow the bounded 800ms recovery
            // budget for genuine native presentation/dispatch stalls.
            pump(Duration::from_millis(850),&mut record);
            let final_session=session(list).expect("actual menu opened");assert!(IsWindowVisible(list).as_bool());
            assert_eq!(final_session.reveal,1.);assert_eq!(final_session.opening.presented,1.);
            assert_eq!(LAST.with(|v|v.get()),Some((list,final_session.revision)));
            if final_session.reduced{
                assert!(phases.iter().all(|&p|p==1.),"system reduced motion remains immediate");
            }else{
                let partial=phases.iter().filter(|&&p|p>0.&&p<1.).count();
                assert!(partial>=3,"actual clock skipped the opening {mode}: {phases:?}");
                let mut prev=0.0;let mut height=0;
                for &p in &phases{
                    let rows=half_alpha_rows(final_session.m,p);
                    assert!(p>=prev&&rows>=height,"accepted reveal reversed {mode}: {phases:?}");
                    if height==0{assert!(rows<=px(4.),"opening jumped past the first pixels {mode}: {rows}");}
                    else{assert!((rows-height) as f64<=final_session.m.h as f64*OPEN_MAX_HEIGHT_STEP+1.,"accepted visible height jumped {mode}: {height} -> {rows}");}
                    prev=p;height=rows;
                }
                assert_eq!(height,final_session.m.h);
                if mode!=2 {
                    let samples=frame::timing_probe::frames(list,final_session.start);
                    let first=samples.iter().find(|x|x.phase==0.).expect("initial visible-window ULW");
                    let last=samples.iter().find(|x|x.phase==1.).expect("complete visible-window ULW");
                    let ink=samples.iter().find(|x|x.rows>0).expect("first drawn pixels");
                    assert!(first.rows==0 && last.rows==final_session.m.h && ink.rows>0 && samples.len()>=4);
                    let os=last.at-first.at;let visible=last.at-ink.at;
                    let raw=*phase_times.last().unwrap()-phase_times[0];
                    let raw_eligible=phases.first()==Some(&0.)&&phase_times.windows(2).all(|p|p[1]-p[0]<=Duration::from_millis(60));
                    let target=Duration::from_millis(180)..=Duration::from_millis(280);
                    let os_eligible=samples.iter().take_while(|x|x.at<=last.at).collect::<Vec<_>>().windows(2)
                        .all(|p|p[1].at-p[0].at<=Duration::from_millis(60));
                    let app=*app_times.last().unwrap()-app_times[0];
                    println!("FRAME_TIMING mode={} profile={} observer_us={} app_us={} os_us={} ink_us={} raw_eligible={} raw_ok={} os_eligible={} os_ok={} rows={} first_ink_rows={}",
                        mode,final_session.profile,raw.as_micros(),app.as_micros(),os.as_micros(),visible.as_micros(),raw_eligible,target.contains(&raw),os_eligible,target.contains(&os),last.rows,ink.rows);
                    // The dispatch observer can timestamp the zero phase late, shortening this
                    // interval. Keep its independent verdict above, but enforce the unchanged
                    // 180..280ms contract against the actual successful zero/full submissions.
                    if os_eligible {assert!(target.contains(&os),"no-stall OS-accepted C duration {os:?}");}
                    if phases.first()==Some(&0.) {
                        assert!(app.abs_diff(os)<Duration::from_millis(5),"accepted app/OS timestamps differ: {app:?}/{os:?}");
                    }
                }
            }
            send(combo,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0));
            pump(Duration::from_millis(30),&mut nothing);
            assert!(!IsWindowVisible(list).as_bool()&&session(list).is_none());
            assert_ne!(CLOCK.with(|v|v.get()),Some(list));
            assert_eq!(send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,before);
        }
        // Cancel/close while actually animating; no queued frame can reopen.
        send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));
        pump(Duration::from_millis(25),&mut nothing);
        send(combo,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0));
        pump(Duration::from_millis(80),&mut nothing);
        assert!(!IsWindowVisible(list).as_bool()&&session(list).is_none());
        assert_ne!(CLOCK.with(|v|v.get()),Some(list));
        assert_eq!(send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,before);
    }
}}

#[test]
#[ignore="Synthetic native popup palette regression, private QA desktop and registry"]
fn native_popup_palette_changes_without_reopening_or_restarting_animation(){unsafe{
    assert!(std::env::var_os("WAVEBAR_QA_HIVE_DIR").is_some());
    APPS.with(|v|{let mut v=v.borrow_mut();v.clear();let mut a=App::new();a.set.ui_theme=11;v.push(a);});
    let panel=create_panel(HWND::default()).unwrap();let _close=Close(panel);
    let _=SetWindowPos(panel,Some(HWND_TOPMOST),40,40,1504,926,SWP_NOACTIVATE);
    let _=ShowWindow(panel,SW_SHOWNOACTIVATE);
    PANEL.with(|v|{let mut v=v.borrow_mut();let p=v.as_mut().unwrap();let b=p.bindings.iter().find(|b|b.field==Field::UiTheme).unwrap();p.page=b.page as _;p.show_page();});
    refresh();
    let combo=PANEL.with(|v|v.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==Field::UiTheme).unwrap().hwnd);
    let mut info=COMBOBOXINFO{cbSize:size_of::<COMBOBOXINFO>() as u32,..Default::default()};
    GetComboBoxInfo(combo,&mut info).unwrap();let list=info.hwndList;
    let selected=appearance::theme_index(11) as usize;
    if send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0!=selected as isize{
        send(combo,CB_SETCURSEL,WPARAM(selected),LPARAM(0));
    }
    assert_eq!(values().0.ui_theme,11);
    assert_eq!(send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,selected as isize);
    send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));
    assert!(IsWindowVisible(list).as_bool());assert_eq!(DROPPED.with(|v|v.get()),Some(combo));
    settle_native_popup_opening(list);
    let original=session(list).unwrap();let mut bounds=RECT::default();GetWindowRect(list,&mut bounds).unwrap();
    // Same native HWND and settled state; no pointer movement, print-only
    // recapture, or force of the opening phase to make a theme visible.
    for theme in [9,10,11,0,1,2,3,7,8,9,10,11]{
        display_theme(theme);
        let live=session(list).unwrap();let mut actual=RECT::default();GetWindowRect(list,&mut actual).unwrap();
        assert_eq!((actual.left,actual.top,actual.right,actual.bottom),(bounds.left,bounds.top,bounds.right,bounds.bottom));
        assert_eq!(live.start,original.start);assert_eq!(live.reveal,1.);assert_eq!(live.opening.presented,1.);
        assert_eq!(live.opening.epoch,original.opening.epoch);assert_eq!(live.selected,original.selected);
        assert_eq!(send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,selected as isize);
        assert_eq!(values().0.ui_theme,11);
        let p=appearance::palette(theme);assert_eq!(LAST_PALETTE.with(|v|v.get()),Some(palette_key(p)));
        assert_eq!(LAST.with(|v|v.get()),Some((list,live.revision)));
        let bg=surface_color(p);let rgb=0xff000000|(u32::from(bg.0)<<16)|(u32::from(bg.1)<<8)|u32::from(bg.2);
        assert_eq!(BACK.with(|v|v.borrow().as_ref().unwrap().pixel(live.m.w/2,1)),rgb,"accepted palette differs from preview {theme}");
    }
    display_theme(10);send(combo,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0));
    assert!(!IsWindowVisible(list).as_bool()&&session(list).is_none());assert_eq!(LAST_PALETTE.with(|v|v.get()),None);
    assert_eq!(UI_THEME.with(|v|v.get()),11);assert_eq!(values().0.ui_theme,11);
    assert_eq!(send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,selected as isize);
    send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));settle_native_popup_opening(list);
    assert_eq!(LAST_PALETTE.with(|v|v.get()),Some(palette_key(appearance::palette(11))));
    send(combo,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0));
}}

// A real native SysShadow can cover the entire as-yet transparent dropdown.
// This diagnostic reads only our private test desktop/window metadata and
// the accepted premultiplied BGRA, not a screen DC or any user pixels.
thread_local!{static PROBE_REDUCED_SHADOW:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub(super) fn force_shadow_probe_reduced()->bool{PROBE_REDUCED_SHADOW.with(|v|v.get())}
#[link(name="user32")]
extern "system" {
    #[link_name="GetThreadDesktop"] fn shadow_probe_desktop(tid:u32)->*mut c_void;
    #[link_name="GetUserObjectInformationW"] fn shadow_probe_desktop_info(h:*mut c_void,i:i32,p:*mut c_void,n:u32,used:*mut u32)->i32;
    #[link_name="OpenInputDesktop"] fn shadow_probe_input_desktop(flags:u32,inherit:i32,access:u32)->*mut c_void;
    #[link_name="CloseDesktop"] fn shadow_probe_close_desktop(h:*mut c_void)->i32;
}
#[link(name="kernel32")]
extern "system" {#[link_name="GetCurrentThreadId"] fn shadow_probe_tid()->u32;}
unsafe fn shadow_probe_own_desktop(){
    let name=|h:*mut c_void|{
        let mut buf=[0u16;256];let mut used=0u32;
        assert!(!h.is_null()&&shadow_probe_desktop_info(h,2,buf.as_mut_ptr().cast(),std::mem::size_of_val(&buf) as u32,&mut used)!=0);
        String::from_utf16_lossy(&buf[..buf.iter().position(|&x|x==0).unwrap_or(buf.len())])
    };
    let own=name(shadow_probe_desktop(shadow_probe_tid()));
    assert!(own.starts_with("WaveBar-QA-private-"),"only a newly isolated QA desktop is allowed");
    let input=shadow_probe_input_desktop(0,0,1);
    if !input.is_null(){let actual=name(input);shadow_probe_close_desktop(input);assert_ne!(actual,own,"never sample the input desktop");}
}
unsafe fn shadow_probe_windows()->Vec<RECT>{
    unsafe extern "system" fn each(hwnd:HWND,lp:LPARAM)->windows::core::BOOL {
        let mut name=[0u16;64];let n=GetClassNameW(hwnd,&mut name).max(0) as usize;
        if String::from_utf16_lossy(&name[..n]).eq_ignore_ascii_case("SysShadow")&&IsWindowVisible(hwnd).as_bool(){
            let mut r=RECT::default();if GetWindowRect(hwnd,&mut r).is_ok(){(*(lp.0 as *mut Vec<RECT>)).push(r);}
        }
        windows::core::BOOL(1)
    }
    let mut shadows:Vec<RECT>=Vec::new();EnumWindows(Some(each),LPARAM(&mut shadows as *mut _ as isize)).unwrap();shadows
}
unsafe fn shadow_probe_pump(ms:u64,measure:&mut dyn FnMut()){
    let end=Instant::now()+Duration::from_millis(ms);
    while Instant::now()<end {
        let mut msg=MSG::default();for _ in 0..200{
            if !PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){break}
            assert_ne!(msg.message,WM_QUIT);let _=TranslateMessage(&msg);DispatchMessageW(&msg);measure();
        }
        measure();std::thread::sleep(Duration::from_millis(1));
    }
}
fn shadow_probe_overlap(a:RECT,b:RECT)->bool{a.left<b.right&&a.right>b.left&&a.top<b.bottom&&a.bottom>b.top}
#[test]
#[ignore="Native private-desktop SysShadow/accepted-alpha regression; never the physical input desktop"]
fn native_dropdown_shadow_never_precedes_accepted_reveal_or_leaks_its_class_style(){unsafe{
    shadow_probe_own_desktop();
    let out=std::path::PathBuf::from(std::env::var_os("WAVEBAR_QA_POPUP_SHADOW_DIR").expect("isolated export directory"));assert!(out.is_dir());
    let panel=create_panel(HWND::default()).unwrap();let _close=Close(panel);
    let _=SetWindowPos(panel,Some(HWND_TOPMOST),40,40,1504,1050,SWP_NOACTIVATE);
    let _=ShowWindow(panel,SW_SHOWNOACTIVATE);
    let glow=PANEL.with(|p|{let mut p=p.borrow_mut();let p=p.as_mut().unwrap();
        let b=p.bindings.iter().find(|b|b.field==Field::TextGlowIntensity).unwrap();
        let h=b.hwnd;p.page=b.page as _;p.show_page();h});
    stage(Field::TextGlow,1);stage(Field::TextGlowIntensity,0);refresh();pump_native_popup_for(100);
    let profile=GetDlgItem(Some(panel),profiles::SELECT).unwrap();
    let focus=GetDlgItem(Some(panel),CANCEL_ALL).unwrap();
    assert!(IsWindowVisible(glow).as_bool()&&windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(glow).as_bool());
    let rect=|h|{let mut r=RECT::default();GetWindowRect(h,&mut r).unwrap();r};
    let parent=rect(panel);let footer=rect(focus);let field=rect(glow);
    eprintln!("[shadow-probe] glow field {field:?} footer {footer:?} parent {parent:?}");
    let mut misses=Vec::<String>::new();let mut cases=0usize;
    for (name,combo) in [("glow-bottom",glow),("profiles",profile)]{
        let mut info=COMBOBOXINFO{cbSize:size_of::<COMBOBOXINFO>() as u32,..Default::default()};GetComboBoxInfo(combo,&mut info).unwrap();let list=info.hwndList;
        let original_class=GetClassLongW(list,GCL_STYLE);let original=send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0;
        eprintln!("[shadow-probe] {name} original_class={original_class:#x}");
        assert!(shadow_probe_windows().is_empty(),"private desktop must begin without a visible shadow");
        for mode in ["normal","dispatch-stall","escape","list-escape","focus","reduced","reopen"]{
            PROBE_REDUCED_SHADOW.with(|v|v.set(mode=="reduced"));
            let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(combo));pump_native_popup_for(20);
            let t=Instant::now();send(combo,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));assert!(IsWindowVisible(list).as_bool());
            let mut prior=None;let mut geometry=None;let mut accepted=0usize;let mut partial=0usize;let mut first_rows=None;let mut prev_rows=0;let mut hidden_checks=0usize;
            let mut shadow_frames=0usize;let mut shadow_full_hidden=0usize;let mut bad_style=0usize;let mut final_px=None;
            let mut measure=||{
                let Some(s)=session(list).filter(|s|IsWindowVisible(list).as_bool()&&s.opening.epoch.is_some()&&s.opening.presented==s.reveal&&LAST.with(|v|v.get())==Some((list,s.revision)))else{return};
                let now=s.opening.presented;if prior==Some(now){return} prior=Some(now);accepted+=1;
                let r=rect(list);if let Some(g)=geometry{assert_eq!(g,r,"actual popup geometry moved")}else{geometry=Some(r);}
                assert_eq!((r.right-r.left,r.bottom-r.top),(s.m.w,s.m.h));
                let cls=GetClassLongW(list,GCL_STYLE);
                if cls!=(original_class&!CS_DROPSHADOW.0){bad_style+=1;}
                let shadows=shadow_probe_windows().into_iter().filter(|sr|shadow_probe_overlap(*sr,r)).collect::<Vec<_>>();
                if !shadows.is_empty(){shadow_frames+=1;}
                let mut zero_rows=0;let mut rows=0;
                BACK.with(|cache|{
                    let cache=cache.borrow();let f=cache.as_ref().unwrap();assert!(f.sized(s.m));
                    for y in 0..s.m.h {
                        let center=f.pixel(s.m.w/2,y)>>24;
                        if center>=128{rows+=1}
                        if frame::reveal_alpha(s.m,s.up,now,y)==0 {
                            zero_rows+=1;
                            for x in 0..s.m.w{assert_eq!(f.pixel(x,y),0,"zero-alpha hidden row has RGB/alpha ink");}
                        }else{
                            for x in [0,px(6.),s.m.w/2,s.m.w-1-px(6.),s.m.w-1]{assert_eq!(f.pixel(x,y)>>24,frame::coverage(s,x,y));}
                        }
                    }
                    if now>=1.&&matches!(mode,"normal"|"reopen"|"reduced"){
                        let mut bytes=format!("{} {}\n",s.m.w,s.m.h).into_bytes();
                        for y in 0..s.m.h{for x in 0..s.m.w{bytes.extend_from_slice(&f.pixel(x,y).to_le_bytes());}}
                        final_px=Some(bytes);
                    }
                });
                if now>0.&&now<1.{partial+=1;}
                if rows>0&&first_rows.is_none(){first_rows=Some(rows);}
                assert!(rows>=prev_rows);if !s.reduced&&rows>0{if prev_rows==0{assert!(rows<=px(4.));}else{assert!((rows-prev_rows)as f64<=s.m.h as f64*OPEN_MAX_HEIGHT_STEP+1.);}}prev_rows=rows;
                if now<1.&&zero_rows>0{
                    if shadows.iter().any(|sr|sr.top<=r.top&&sr.bottom>=r.bottom){shadow_full_hidden+=1;}
                    let x=s.m.pad+px(16.);
                    if let Some(y)=(s.m.pad..s.m.h-s.m.pad).find(|&y|s.m.hit(x,y,s.view.offset).is_some()&&frame::reveal_alpha(s.m,s.up,now,y)==0){
                        assert!(!presented_hit(s,x,y));assert_ne!(send(list,LB_ITEMFROMPOINT,WPARAM(0),pack(x,y)).0&(1<<16),0,"hidden row has native hit");hidden_checks+=1;
                    }
                }
                eprintln!("[shadow-frame] {name}/{mode} ms={} reveal={now:.6} accepted={accepted} rows={rows} zeros={zero_rows} class={cls:#x} up={} popup={r:?} shadows={shadows:?}",t.elapsed().as_millis(),s.up);
            };
            measure();
            if mode=="dispatch-stall"{std::thread::sleep(Duration::from_millis(250));}
            if matches!(mode,"escape"|"list-escape"|"focus"){
                for _ in 0..5{shadow_probe_pump(8,&mut measure);}
                match mode{
                    "escape"=>{send(combo,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0));}
                    "list-escape"=>{send(list,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0));measure();if IsWindowVisible(list).as_bool(){send(combo,WM_KEYDOWN,WPARAM(0x1b),LPARAM(0));}}
                    _=>{let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(focus));pump_native_popup_for(25);if IsWindowVisible(list).as_bool(){send(combo,WM_KILLFOCUS,WPARAM(focus.0 as usize),LPARAM(0));}}
                }
                pump_native_popup_for(35);measure();drop(measure);
                if IsWindowVisible(list).as_bool(){misses.push(format!("{name}/{mode}: native early close did not hide list"));send(combo,CB_SHOWDROPDOWN,WPARAM(0),LPARAM(0));}
            }else{
                let deadline=Instant::now()+Duration::from_millis(850);
                while Instant::now()<deadline&&session(list).is_some_and(|s|s.opening.presented<1.){shadow_probe_pump(8,&mut measure);}
                measure();drop(measure);let s=session(list).expect("settled native session");
                assert_eq!(s.opening.presented,1.);assert_eq!(s.reveal,1.);assert_eq!(LAST.with(|v|v.get()),Some((list,s.revision)));
                if mode=="reduced"{assert!(s.reduced&&partial==0&&accepted==1);assert_ne!(CLOCK.with(|v|v.get()),Some(list));}
                else{assert!(!s.reduced&&partial>=3&&hidden_checks>0,"actual nonvacuous reveal {name}/{mode}");}
                send(combo,CB_SHOWDROPDOWN,WPARAM(0),LPARAM(0));
            }
            PROBE_REDUCED_SHADOW.with(|v|v.set(false));pump_native_popup_for(35);
            assert!(accepted>0);assert!(!IsWindowVisible(list).as_bool()&&session(list).is_none());assert_ne!(CLOCK.with(|v|v.get()),Some(list));
            let restored=GetClassLongW(list,GCL_STYLE);assert_eq!(restored,original_class,"class style not restored after hide {name}/{mode}");
            if !shadow_probe_windows().is_empty(){misses.push(format!("{name}/{mode}: native shadow remained after close"));}
            assert_eq!(send(combo,CB_GETCURSEL,WPARAM(0),LPARAM(0)).0,original);
            if let Some(px)=final_px{std::fs::write(out.join(format!("{name}-{mode}.bgra")),px).unwrap();}
            if bad_style!=0||shadow_frames!=0{misses.push(format!("{name}/{mode}: early native full-height SysShadow frames={shadow_frames}, full_hidden={shadow_full_hidden}, class_mismatch={bad_style}"));}
            eprintln!("[shadow-case] {name}/{mode} accepted={accepted} partial={partial} first={first_rows:?} hidden_checks={hidden_checks} shadow_frames={shadow_frames} full_hidden={shadow_full_hidden} bad_style={bad_style} restored={restored:#x} geometry={geometry:?}");cases+=1;
        }
    }
    // Destroy the actual settings panel while a custom dropdown is animating.
    // A native scratch combobox on the same isolated thread observes the
    // class afterwards, proving teardown doesn't leak the process-local bit.
    let scratch_parent=CreateWindowExW(WS_EX_NOACTIVATE,w!("STATIC"),w!(""),WS_POPUP,0,0,220,150,None,None,None,None).unwrap();let _scratch_parent=Close(scratch_parent);
    let scratch=CreateWindowExW(WINDOW_EX_STYLE(0),w!("COMBOBOX"),w!(""),WS_CHILD|WINDOW_STYLE(CBS_DROPDOWNLIST as u32),0,0,200,120,Some(scratch_parent),None,None,None).unwrap();
    let mut info=COMBOBOXINFO{cbSize:size_of::<COMBOBOXINFO>() as u32,..Default::default()};GetComboBoxInfo(scratch,&mut info).unwrap();let expected=GetClassLongW(info.hwndList,GCL_STYLE);
    send(glow,CB_SHOWDROPDOWN,WPARAM(1),LPARAM(0));pump_native_popup_for(25);assert!(SESSION.with(|v|v.get()).is_some());
    let active=GetClassLongW(info.hwndList,GCL_STYLE);if active!=(expected&!CS_DROPSHADOW.0){misses.push("destroy fixture native shadow bit active".to_owned());}
    DestroyWindow(panel).unwrap();std::mem::forget(_close);pump_native_popup_for(60);
    assert!(SESSION.with(|v|v.get()).is_none()&&CLOCK.with(|v|v.get()).is_none());
    assert_eq!(GetClassLongW(info.hwndList,GCL_STYLE),expected,"panel destruction leaked class style");assert!(shadow_probe_windows().is_empty());
    eprintln!("[shadow-case] destroy restored={expected:#x} active={active:#x}");cases+=1;
    eprintln!("[shadow-result] cases={cases} misses={misses:?}");assert!(misses.is_empty(),"native shadow escaped accepted reveal: {misses:?}");
}}

