// Synthetic labels only. Exercise the same frame and cue path as the real strip.
#[test]
fn karaoke_v12_completed_stroke_and_baseline_survive_tail_in_three_scripts() {
    text_fonts::initialize();
    for (row, next) in [("Ровный свет","Я"), ("Amber lamp","Ax"), ("静かな窓","木")] {
        for (height, size, light) in [(96,10,false), (72,10,true), (48,9,false)] {
            let mut a=app();
            a.scale=height as f32/48.;
            a.strip_h=height;
            a.set=Settings::default();
            a.set.lyric_style=3; a.set.sync_mode=0; a.set.line_motion=3;
            a.set.text_size=size; a.set.upcoming=0; a.set.entrance_hint=false;
            a.set.ambient=0; a.set.holiday=1; a.set.eq=false; a.set.cover=false;
            a.set.plate=true; a.set.strip_theme=if light {4}else{1}; a.set.gradient=false;
            a.set.pause_slide=false; a.set.text_glow=false;
            // Flat light/dark plates give a measurable background on every Windows theme.
            a.set.text_color=3; a.set.text_rgb=if light {0x151515}else{0xeeeeee};
            a.snap.playing=true; a.snap.dur_ms=6000; a.demo_level=Some(0.);
            let l=lyrics::parse_lrc(&format!("[00:00]<00:00>{row}<00:01.00>\n[00:02.00]<00:02.00>{next}<00:03.00>\n[00:04.00]"));
            a.lookup=Some(lyrics::Lookup::Synced(Arc::new(l)));
            let frame=|a:&mut App,p| {a.preview_position_ms=Some(p); a.snap.pos_ms=p; a.snap_at=Instant::now(); a.render_strip()};
            let before=frame(&mut a,960);
            let held=frame(&mut a,1250);
            let stroke_y=word_effect::stroke_y(height,3,0.) as usize;
            let visible=|p:u32| {let sum=((p>>16)&255)+((p>>8)&255)+(p&255); p>>24>=160 && if light {sum<450} else {sum>285}};
            let longest=|b:&Buf| b.px.chunks_exact(b.w as usize).nth(stroke_y).unwrap().split(|p| !visible(*p)).map(|p|p.len()).max().unwrap_or(0);
            let bounds=|b:&Buf| {
                let mut ys=b.px.chunks_exact(b.w as usize).take(stroke_y).enumerate()
                    .filter(|(_,r)|r.iter().any(|p|visible(*p))).map(|(y,_)|y);
                let top=ys.next().expect("visible glyphs"); (top,ys.last().unwrap_or(top))
            };
            let changed=frame(&mut a,2010);
            if let Some(dir)=std::env::var_os("WAVEBAR_QA_KARAOKE_TAIL_DIR") {
                let script=if row.starts_with('Р'){"cyrillic"}else if row.starts_with('A'){"latin"}else{"cjk"};
                for (name,b) in [("0960-active",&before),("1250-held",&held),("2010-new",&changed)] {
                    save(std::path::PathBuf::from(&dir).join(format!("{script}-{height}-{name}.bmp")),b);
                }
            }
            eprintln!("karaoke {row} {height}px: baseline {:?}->{:?}, stroke {}->{}->{}",bounds(&before),bounds(&held),longest(&before),longest(&held),longest(&changed));
            assert!(longest(&before)>4,"fixture has no active underline for {row} ({height})");
            assert!(longest(&held)>=longest(&before),"karaoke underline vanished before the line changed for {row} ({height})");
            assert_eq!(bounds(&before),bounds(&held),"karaoke glyph baseline moved for {row} ({height})");
            assert_eq!(a.text,next);
            assert!(longest(&changed)<longest(&held)/2,"previous underline survived the new line");
            let back=frame(&mut a,1250);
            assert_eq!(longest(&back),longest(&held),"seeking directly into the rest must be deterministic");
            a.snap.playing=false;
            let paused=frame(&mut a,1250);
            assert!(!a.live_word(),"a held decoration must not tick as active vocals");
            assert_eq!(longest(&paused),longest(&held),"pausing on a completed visible line lost its stroke");
            assert_eq!(bounds(&paused),bounds(&held),"pausing the final stroke moved glyphs");
        }
    }
}
