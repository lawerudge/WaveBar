use super::*;

fn bar_app(hz: u32) -> App {
    let mut a=App::new();
    a.taskbar=Some(placement::Taskbar{hwnd:HWND::default(),id:"qa-clock".into(),primary:true,
        rect:RECT{left:0,top:1032,right:1920,bottom:1080},client:RECT{left:0,top:0,right:1920,bottom:48},
        monitor:RECT{left:0,top:0,right:1920,bottom:1080},occupied:None,start_left:None,tray_left:Some(1700),
        dpi:96,refresh_hz:hz,visible:true});
    a
}

#[test]
fn persisted_rate_and_monitor_matrix() {
    assert_eq!(Settings::default().frame_limit,0);
    for monitor in [60,75,120,144,240,360] {
        let mut a=bar_app(monitor);
        for old in [0,30,90,120,999] {
            a.set.frame_limit=frame_clock::saved_rate(old);
            assert_eq!(a.set.frame_limit,0);
            assert_eq!(a.frame_hz(),monitor);
        }
        for selected in [60,144,240,360] {
            a.set.frame_limit=frame_clock::saved_rate(selected);
            for playing in [true,false] {a.snap.playing=playing;assert_eq!(a.frame_hz(),selected);}
        }
    }
}

#[test]
fn hidden_card_budget_never_slows_strip() {
    let mut a=bar_app(60);
    a.set.frame_limit=360;
    let start=Instant::now();
    a.last_popup_use=Some(start);
    a.card_buf=Some(Buf::new(4,4,0));
    let before=Duration::from_secs(599);
    a.trim_closed_card(start+before,false);
    assert!(a.card_buf.is_some());
    a.trim_closed_card(start+Duration::from_secs(600),true);
    assert!(a.card_buf.is_some());
    a.card_want=true;
    a.trim_closed_card(start+Duration::from_secs(1200),false);
    assert!(a.card_buf.is_some());
    a.card_want=false;
    a.trim_closed_card(start+Duration::from_secs(1799),false);
    assert!(a.card_buf.is_some());
    a.trim_closed_card(start+Duration::from_secs(1800),false);
    assert!(a.card_buf.is_none());
    assert_eq!(a.frame_hz(),360);
    a.set_card_want(true); assert!(a.card_dirty && a.last_popup_use.is_some());
}

#[test]
fn card_progress_repaints_visible_changes_not_timer_ticks() {
    for hz in [60,144,240,360] {
        let mut a=bar_app(60);
        a.snap.has_session=true;a.snap.playing=true;a.snap.rate=1.;a.snap.position_unknown=false;
        a.snap.title="Clock fixture".into();
        a.set.frame_limit=hz;a.set.card_progress=true;
        a.set.card_buttons=true;a.snap.dur_ms=180_000;a.preview_position_ms=Some(0);
        a.render_card();
        a.preview_position_ms=Some(1);assert!(!a.card_progress_changed());
        a.preview_position_ms=Some(999);a.render_card();
        a.preview_position_ms=Some(1000);assert!(a.card_progress_changed(),"digit boundary");
        a.render_card();assert!(!a.card_progress_needs_fast_clock());
        let next=media::Snapshot{title:"New fixture".into(),has_session:true,playing:true,
            dur_ms:8_000,rate:1.,..Default::default()};
        a.card_visible=true;a.card_want=true;a.on_snapshot(next);assert!(a.card_dirty,"metadata event");
        a.preview_position_ms=Some(0);a.render_card();assert!(a.card_progress_needs_fast_clock());
        a.preview_position_ms=Some(170);assert!(a.card_progress_changed(),"short-track motion");
        a.snap.dur_ms=180_000;a.preview_position_ms=Some(1000);
        a.card_hover=Some(Hit::Seek);a.render_card();
        a.preview_position_ms=Some(1001);assert!(a.card_progress_changed(),"hovered fractional knob");
        assert!(a.card_progress_needs_fast_clock());
        a.set.card_progress=false;assert!(!a.card_progress_changed() && !a.card_progress_needs_fast_clock());
    }
}

#[test]
fn popup_idle_budget_starts_on_actual_close_not_the_fade_request() {
    // No real HWND in this fixture. A fade-complete and a forced close share
    // the same post-hide timestamp. Repeating dismiss on a hidden card must
    // not keep its cache alive forever, even in continuous fullscreen mode.
    for forced in [true,false] {
        let mut a=bar_app(60);
        a.set.frame_limit=360;a.set.cover=true;a.set.cover_fx=1;
        a.set.layout.enabled=true;a.snap.has_session=true;a.snap.playing=true;
        let old=Instant::now()-Duration::from_secs(599);
        a.last_popup_use=Some(old);a.card_visible=true;
        a.card_buf=Some(Buf::new(4,4,0));
        a.strip_art=Some((1,2,media::Art{side:2,px:vec![0xff445566;4],avg:(68,85,102),palette:[(68,85,102);2]}));
        let before=Instant::now();
        if forced {a.dismiss_card();}else{a.anim_tick();}
        let closed=a.last_popup_use.unwrap();
        assert!(closed>=before && closed>old && !a.card_visible,"actual closure starts ten-minute interval");
        a.dismiss_card();assert_eq!(a.last_popup_use,Some(closed));
        a.trim_closed_card(closed+Duration::from_millis(599_999),false);
        assert!(a.card_buf.is_some(),"599.999s is too early");
        a.trim_closed_card(closed+Duration::from_secs(600),false);
        assert!(a.card_buf.is_none());
        assert_eq!(a.strip_art.as_ref().unwrap().2.px,vec![0xff445566;4],"strip cover cache is retained");
        assert_eq!(a.frame_hz(),360);
        a.update_anim_timer();
        assert!(a.anim_on,"active cover animation is still scheduled");
    }
}
