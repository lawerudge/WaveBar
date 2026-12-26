//! The song and source share a single buffered footer HWND. Its right edge is
//! anchored before the changes/action buttons; neither is allowed to cover the
//! other. Source/route/offset get first claim on width, never an ellipsis.
use super::*;

struct Flow { song_w:i32, song_top:i32, song_bottom:i32, detail_x:i32, detail_y:i32 }

fn flow(w:i32,h:i32,gap:i32,song:i32,detail:i32,lines:i32,line_h:i32) -> Flow {
    let side=w-detail-gap;
    if detail==0 || side>=song.min(10*gap).max(gap) {
        let song_w=if detail==0 {w} else {song.min(side).max(0)};
        return Flow{song_w,song_top:h/6,song_bottom:h-h/6,detail_x:(song_w+gap).min(w),detail_y:0};
    }
    let dh=(lines*line_h).min(h/2);
    Flow{song_w:w,song_top:0,song_bottom:h-dh,detail_x:0,detail_y:h-dh}
}

fn wrap<'a>(s:&'a str, width:i32, measure:impl Fn(&str)->i32) -> Vec<&'a str> {
    let mut rows=Vec::new();
    let mut from=0;
    for (i,c) in s.char_indices() {
        if !c.is_whitespace() {continue}
        let mut next=i+c.len_utf8();
        while let Some(c)=s[next..].chars().next().filter(|c|c.is_whitespace()) {next+=c.len_utf8();}
        if next>=s.len() || from>i { continue }
        let end=next+s[next..].find(char::is_whitespace).unwrap_or(s.len()-next);
        if measure(s[from..end].trim())>width {
            rows.push(s[from..i].trim()); from=next;
        }
    }
    if from<s.len() {rows.push(s[from..].trim());}
    rows
}

pub(super) unsafe fn paint(dc:HDC, rc:RECT, label:&str, scale:f32) {
    let p=ui_palette();
    let mut rows=label.split('\n');
    let (song,artist,detail)=(rows.next().unwrap_or(""),rows.next().unwrap_or(""),rows.next().unwrap_or(""));
    let px=|n:i32| (n as f32*scale).round().max(1.) as i32;
    let (w,h)=(rc.right-rc.left,rc.bottom-rc.top);
    if w<=0 || h<=0 {return}
    let song_f=design::font(px(16),600);
    let artist_f=design::font(px(14),400);
    let detail_f=design::font(px(13),400);
    let width=|s:&str| mask_text_width(detail_f,s)+2;
    let detail_w=if detail.is_empty(){0}else{width(detail)};
    let song_w=mask_text_width(song_f,song).max(mask_text_width(artist_f,artist))+2;
    let lines=if detail_w>w {wrap(detail,w,width)} else if detail_w!=0 {vec![detail]}else{Vec::new()};
    let f=flow(w,h,px(14),song_w,detail_w,lines.len() as i32,px(19));
    let rect=|x,y,w,h|RECT{left:rc.left+x,top:rc.top+y,right:rc.left+x+w,bottom:rc.top+y+h};
    let old=SelectObject(dc,HGDIOBJ(song_f.0));
    let mid=(f.song_bottom+f.song_top)/2;
    let text=DT_SINGLELINE|DT_VCENTER;
    design::text(dc,song,rect(0,f.song_top,f.song_w,mid-f.song_top),p.text,text|DT_END_ELLIPSIS);
    SelectObject(dc,HGDIOBJ(artist_f.0));
    design::text(dc,artist,rect(0,mid,f.song_w,f.song_bottom-mid),p.muted,text|DT_END_ELLIPSIS);
    SelectObject(dc,HGDIOBJ(detail_f.0));
    let n=lines.len() as i32;
    for (i,line) in lines.into_iter().enumerate() {
        let top=f.detail_y+(h-f.detail_y)*i as i32/n;
        let bottom=f.detail_y+(h-f.detail_y)*(i as i32+1)/n;
        label_dc(dc,line,rect(f.detail_x,top,w-f.detail_x,bottom-top),p.muted,text);
    }
    SelectObject(dc,old);
    for f in [song_f,artist_f,detail_f] {del_font(f);}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn route_never_shares_pixels_with_track_or_actions() {
        for w in [427,663,829,1326] {
            for detail in [100,320,480,705,1300] {
                for song in [0,70,2000] {
                    let f=flow(w,72,14,song,detail,(detail+w-1)/w,18);
                    if f.detail_y==0 {
                        assert!(f.song_w<=f.detail_x && w-f.detail_x>=detail);
                    } else {assert!(f.song_bottom<=f.detail_y && f.detail_x==0);}
                }
            }
        }
        let s="Расчёт по словам · OPUS-MT 2021 · JA → RU · сдвиг +10000 мс";
        let rows=wrap(s,26,|s|s.chars().count() as i32);
        assert!(rows.len()>1 && rows.iter().all(|s|s.chars().count()<=26));
        assert_eq!(rows.join(" "),s);
    }
    #[test] fn native_measured_source_and_offset_fit_from_minimum_to_double_scale() {
        unsafe {
            for scale in [0.65f32,1.,1.25,1.5,2.] {
                let px=|n:i32|(n as f32*scale).round() as i32;
                let w=px(663);let h=px(72);
                let font=design::font(px(13),400);
                let measure=|s:&str| mask_text_width(font,s)+2;
                for status in [
                    "Расчёт по словам · OPUS-MT 2021 · JA → RU · сдвиг +10000 мс",
                    "Расчёт по словам · Оригинал · LRCLIB #12345678 · сдвиг +0 мс",
                    "Estimated words · MyMemory · Japanese → English → French · offset −10000 ms",
                    "逐词估算 · OPUS-MT 2021 · JA → RU · 偏移 +10000 毫秒",
                    "Geschätztes Wort-Timing · Original · LRCLIB · OPUS-MT 2021 · JA → EN → DE · MyMemory · Verschiebung +10000 ms",
                ] {
                    let rows=wrap(status,w,measure);
                    let status_w=measure(status);
                    for song in [0,px(66),px(600)] {
                        let f=flow(w,h,px(14),song,status_w,rows.len() as i32,px(19));
                        assert!(rows.iter().all(|l| measure(l)<=w-f.detail_x),
                            "clipped text at scale {scale}: {status}");
                        assert!((h-f.detail_y)/(rows.len() as i32)>=px(14),"crowded text at scale {scale}");
                    }
                }
                del_font(font);
            }
        }
    }

    #[test]
    #[ignore = "native in-memory render; run alone with --ignored --test-threads=1"]
    fn footer_metadata_keeps_dictionary_keys_verbatim() {
        let saved=LANG.load(Ordering::Relaxed);
        struct Restore(u32);
        impl Drop for Restore { fn drop(&mut self){LANG.store(self.0,Ordering::Relaxed);} }
        let _restore=Restore(saved);
        let (song,artist)=("Оригинал","До");
        let (w,h)=(440,72);
        let rc=RECT{left:0,top:0,right:w,bottom:h};
        let pixels=|surface:&Surface|unsafe {
            let _=GdiFlush();
            std::slice::from_raw_parts(surface.bits,(w*h) as usize).iter().map(|p|p&0x00ffffff).collect::<Vec<_>>()
        };
        for lang in [1,6,8] {
            LANG.store(lang,Ordering::Relaxed);
            // Both strings exactly match UI dictionary entries. This is synthetic
            // metadata, not content fetched from a player or translated lyrics.
            assert_ne!(loc::tr(song),song);
            assert_ne!(loc::tr(artist),artist);
            let ink=ui_palette();
            unsafe {
                let actual=Surface::new(w,h).unwrap();
                fill(actual.dc,rc,ink.bg);
                paint(actual.dc,rc,&format!("{song}\n{artist}"),1.0);
                let reference=|translated:bool|{
                    let frame=Surface::new(w,h).unwrap();
                    fill(frame.dc,rc,ink.bg);
                    let top=h/6;let bottom=h-h/6;let mid=(top+bottom)/2;
                    let first=RECT{left:0,top,right:w,bottom:mid};
                    let second=RECT{left:0,top:mid,right:w,bottom};
                    let flags=DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS;
                    let song_f=design::font(16,600);let artist_f=design::font(14,400);
                    let old=SelectObject(frame.dc,HGDIOBJ(song_f.0));
                    design::text(frame.dc,if translated{loc::tr(song)}else{song},first,ink.text,flags);
                    SelectObject(frame.dc,HGDIOBJ(artist_f.0));
                    design::text(frame.dc,if translated{loc::tr(artist)}else{artist},second,ink.muted,flags);
                    SelectObject(frame.dc,old);del_font(song_f);del_font(artist_f);
                    pixels(&frame)
                };
                let expected=reference(false);
                assert!(expected.iter().any(|pixel|*pixel!=expected[0]),"blank reference for language {lang}");
                assert_ne!(expected,reference(true),"test must discriminate translated metadata for language {lang}");
                assert_eq!(pixels(&actual),expected,"footer metadata changed for language {lang}");
            }
        }
    }
}
