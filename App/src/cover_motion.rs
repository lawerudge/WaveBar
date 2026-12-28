//! One 160ms artwork transition shared by the taskbar, game overlay and player card.
//! Artwork is already decoded and generation-checked by the media worker.
use super::*;

pub(super) const DURATION:Duration=Duration::from_millis(160);

fn alpha_at(start:Instant,now:Instant)->u8 {
    let t=(now.saturating_duration_since(start).as_secs_f32()/DURATION.as_secs_f32()).clamp(0.,1.);
    (255.*(t*t*(3.-2.*t))).round() as u8
}
fn interpolate(a:u8,b:u8,k:u8)->u8 {((u32::from(a)*u32::from(255-k)+u32::from(b)*u32::from(k)+127)/255) as u8}
fn rgb(a:Rgb,b:Rgb,k:u8)->Rgb{(interpolate(a.0,b.0,k),interpolate(a.1,b.1,k),interpolate(a.2,b.2,k))}
pub(super) fn pixel(a:u32,b:u32,k:u8)->u32 {
    let mut out=0; for shift in [0,8,16,24] {out|=u32::from(interpolate((a>>shift) as u8,(b>>shift) as u8,k))<<shift;}out
}
fn identical(a:Option<&Arc<media::Art>>,b:Option<&Arc<media::Art>>)->bool{
    match (a,b){(None,None)=>true,(Some(a),Some(b))=>Arc::ptr_eq(a,b)||a.side==b.side&&a.px==b.px,_=>false}
}
#[derive(Clone)]
struct Visual {art:Option<Arc<media::Art>>,weight:u8}
impl Visual {
    fn new(art:Option<Arc<media::Art>>)->Self{Self{weight:if art.is_some(){255}else{0},art}}
    fn pure(&self,art:Option<&Arc<media::Art>>)->bool{
        (self.weight==0&&art.is_none()||self.weight==255&&art.is_some()) && identical(self.art.as_ref(),art)
    }
    fn tone(&self,neutral:Rgb,get:impl Fn(&media::Art)->Rgb)->Rgb{
        self.art.as_deref().map_or(neutral,|a|rgb(neutral,get(a),self.weight))
    }
    // A rapid skip freezes only the currently drawn blend. Flatten once (never on
    // animation frames); carry at most one mixed texture and one incoming texture.
    fn between(a:&Self,b:&Self,k:u8)->Self{
        if k==0{return a.clone();} if k==255{return b.clone();}
        let wa=u32::from(a.weight)*u32::from(255-k);
        let wb=u32::from(b.weight)*u32::from(k);
        let total=wa+wb;
        if total==0{return Self::new(None);}
        let weight=((total+127)/255) as u8;
        let art=match (&a.art,&b.art){
            (Some(a),Some(b)) if wa>0&&wb>0&&!Arc::ptr_eq(a,b)=>{
                let side=a.side.max(b.side);
                let mut px=Vec::with_capacity((side*side) as usize);
                let portion=((wb*255+total/2)/total) as u8;
                let sample=|a:&media::Art,x:i32,y:i32|a.px[((y*a.side/side)*a.side+x*a.side/side) as usize];
                for y in 0..side {for x in 0..side {px.push(pixel(sample(a,x,y),sample(b,x,y),portion));}}
                Some(Arc::new(media::Art{side,px,avg:rgb(a.avg,b.avg,portion),
                    palette:[rgb(a.palette[0],b.palette[0],portion),rgb(a.palette[1],b.palette[1],portion)]}))
            },
            (a,b)=>if wa>0{a.clone()}else{b.clone()},
        };
        Self{art,weight}
    }
}
#[derive(Clone)]
pub(super) struct Frame {rev:u64,from:Visual,to:Visual,pub k:u8}
impl Frame {
    pub fn tones(&self,fallback:Rgb,get:impl Fn(&media::Art)->Rgb+Copy)->(Rgb,Rgb,Rgb) {
        let a=self.from.tone(fallback,get);let b=self.to.tone(fallback,get);(a,b,rgb(a,b,self.k))
    }
    pub fn has_art(&self)->bool{self.from.weight>0||self.to.weight>0}
}
#[derive(Default)]
pub(super) struct Motion {
    frame:Option<Frame>, started:Option<Instant>, raw:Option<Arc<media::Art>>, rev:u64, waiting:bool,
    last_drawn:u8,
    #[cfg(test)] sample_at:Option<Instant>,
}
impl Motion {
    fn still(&mut self,visible:Visual){
        self.rev=self.rev.wrapping_add(1);self.started=None;self.last_drawn=255;
        self.frame=Some(Frame{rev:self.rev,from:visible.clone(),to:visible,k:255});
    }
    pub fn update(&mut self,previous:&media::Snapshot,next:&media::Snapshot,now:Instant)->bool{
        if !previous.has_session||!next.has_session {
            self.frame=None;self.raw=None;self.started=None;self.waiting=false;return false;
        }
        let same_identity=previous.shuffle_session==next.shuffle_session && previous.title==next.title &&
            previous.artist==next.artist && previous.album==next.album && previous.source==next.source;
        let same_art=identical(previous.art.as_ref(),next.art.as_ref());
        // Retiring one target must never leave it visible after a rapid skip. Keep
        // only the actually drawn mixture until the current generation has a result.
        if next.cover_pending {
            if !self.waiting || !same_identity {
                if let Some(frame)=self.frame.as_ref(){
                    let visible=Visual::between(&frame.from,&frame.to,self.last_drawn);
                    self.still(visible);
                }
                self.waiting=true;self.raw=next.art.clone();
                return self.frame.is_some();
            }
            return false;
        }
        let target_unchanged=self.frame.as_ref().is_some_and(|f| f.to.pure(next.art.as_ref())) && !self.waiting;
        if (same_art && self.frame.is_none()) || target_unchanged {
            self.waiting=false;return false;
        }
        let from=self.frame.as_ref().map_or_else(||Visual::new(previous.art.clone()),
            |f|Visual::between(&f.from,&f.to,self.last_drawn));
        self.waiting=false;self.raw=next.art.clone();
        if from.pure(next.art.as_ref()) { self.frame=None;self.started=None;return false; }
        self.rev=self.rev.wrapping_add(1);self.last_drawn=0;
        self.frame=Some(Frame{rev:self.rev,from,to:Visual::new(next.art.clone()),k:0});
        self.started=Some(now);true
    }
    pub fn moving(&self)->bool{self.started.is_some()}
    pub fn paint_progress(&self)->u8{self.last_drawn}
    pub fn restore_progress(&mut self,progress:u8){self.last_drawn=progress;}
    #[cfg(test)] fn set_sample(&mut self,now:Instant){self.sample_at=Some(now);}
    fn sampled(&self,now:Instant)->Instant{
        #[cfg(test)] {return self.sample_at.unwrap_or(now);}
        #[cfg(not(test))] now
    }
    pub fn drawn(&mut self,art:Option<&Arc<media::Art>>,now:Instant)->Option<Frame>{
        // Standalone previews/tests may assign their own synthetic art without
        // receiving snapshots. Never reuse a previous scene in that case.
        if !identical(self.raw.as_ref(),art){return None;}
        let mut f=self.frame.clone()?;
        f.k=self.started.map_or(255,|start|alpha_at(start,self.sampled(now)));
        self.last_drawn=self.last_drawn.max(f.k);Some(f)
    }
    pub fn finish(&mut self,now:Instant)->bool{
        if !self.started.is_some_and(|start|now.saturating_duration_since(start)>=DURATION){return false;}
        self.started=None;self.frame=None;self.raw=None;self.last_drawn=255;true
    }
    pub fn palette(&self,art:Option<&Arc<media::Art>>,fallback:Rgb,now:Instant,get:impl Fn(&media::Art)->Rgb+Copy)->Rgb{
        if let Some(f)=self.frame.as_ref().filter(|_|identical(self.raw.as_ref(),art)){
            rgb(f.from.tone(fallback,get),f.to.tone(fallback,get),self.started.map_or(255,|s|alpha_at(s,self.sampled(now))))
        }else{art.map_or(fallback,|a|get(a))}
    }
}

#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) struct Layout {pub box_size:i32,pub inset:i32,pub radius:u32,pub note_size:i32,pub note:Rgb,pub tile:bool,pub filtered:bool}
#[derive(Default)]
pub(super) struct Raster {pair:Option<(u64,Layout,Buf,Buf)>}
fn endpoint(v:&Visual,layout:Layout,note:&Buf)->Buf {
    if v.weight==0{return note.clone();}
    let side=layout.box_size-2*layout.inset;
    let mut b=Buf::new(layout.box_size,layout.box_size,0);
    if let Some(a)=v.art.as_ref(){
        let scaled;
        let a=if layout.filtered {scaled=downscale(a,side.max(4));&scaled}else{a.as_ref()};
        b.art(a,layout.inset,layout.inset,side,f32::from_bits(layout.radius));
    }
    if v.weight!=255{for (d,n) in b.px.iter_mut().zip(&note.px){*d=pixel(*n,*d,v.weight);}}b
}
fn compose(dst:&mut u32,src:u32){
    let sa=src>>24;if sa==0{return;}if sa==255{*dst=src;return;}
    let inv=255-sa;
    let mut p=src;
    for s in [0,8,16,24]{p+=(((*dst>>s)&255)*inv/255)<<s;}
    *dst=p;
}
impl Raster {
    pub fn clear(&mut self){self.pair=None;}
    pub fn paint(&mut self,frame:&Frame,layout:Layout,dst:&mut Buf,x:i32,y:i32,note:impl FnOnce(&mut Buf)){
        if self.pair.as_ref().is_none_or(|(rev,l,_,_)|*rev!=frame.rev||*l!=layout){
            let mut glyph=Buf::new(layout.box_size,layout.box_size,0);
            if frame.from.weight!=255||frame.to.weight!=255{note(&mut glyph);}
            let a=endpoint(&frame.from,layout,&glyph);let b=endpoint(&frame.to,layout,&glyph);
            self.pair=Some((frame.rev,layout,a,b));
        }
        let (_,_,a,b)=self.pair.as_ref().unwrap();
        for sy in 0..a.h { let dy=y+sy;if !(0..dst.h).contains(&dy){continue;}
            for sx in 0..a.w{let dx=x+sx;if !(0..dst.w).contains(&dx){continue;}
                let i=(sy*a.w+sx) as usize;
                compose(&mut dst.px[(dy*dst.w+dx) as usize],pixel(a.px[i],b.px[i],frame.k));
            }
        }
    }
}

// The existing track transition still animates its selected text lane. Do not
// slide or replay the previous artwork through that lane during a cover change.
pub(super) fn text_only(to:&mut Buf,change:&motion::Transition,from_lane:(i32,i32),to_lane:(i32,i32),blur:u32)->bool{
    fn crop(b:&Buf,lane:(i32,i32))->Option<Buf>{
        let x=lane.0.clamp(0,b.w);let w=lane.1.clamp(x,b.w)-x;
        if w==0{return None;}
        let mut out=Buf::new(w,b.h,0);
        for y in 0..b.h{let from=(y*b.w+x) as usize;let at=(y*w) as usize;out.px[at..at+w as usize].copy_from_slice(&b.px[from..from+w as usize]);}
        Some(out)
    }
    let Some(from)=crop(&change.from,from_lane) else{return true;};
    let Some(next)=crop(to,to_lane) else{return true;};
    let left=to_lane.0.clamp(0,to.w);
    let change=motion::Transition {from,start:change.start,duration:change.duration,style:change.style,direction:change.direction};
    let (b,done)=motion::transition_with_blur(next,&change,blur);
    for y in 0..to.h.min(b.h){let x=(y*to.w+left) as usize;let from=(y*b.w) as usize;to.px[x..x+b.w as usize].copy_from_slice(&b.px[from..from+b.w as usize]);}
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    fn art(color:Rgb)->Arc<media::Art>{
        Arc::new(media::Art{side:1,px:vec![0xff000000|((color.0 as u32)<<16)|((color.1 as u32)<<8)|color.2 as u32],avg:color,palette:[color;2]})
    }
    fn snap(name:&str,art:Option<Arc<media::Art>>,pending:bool)->media::Snapshot{
        media::Snapshot{title:name.into(),artist:"QA fixture".into(),source:"Synthetic".into(),has_session:true,shuffle_session:1,
            art,cover_pending:pending,..Default::default()}
    }
    #[test] fn exact_160ms_easing_paused_noop_and_rapid_skip() {
        let t=Instant::now();let a=snap("A",Some(art((200,0,0))),false);let b=snap("B",Some(art((0,200,0))),false);
        let c=snap("C",Some(art((0,0,200))),false);let waiting=snap("C",b.art.clone(),true);
        let mut f=Motion::default();assert!(!f.update(&a,&snap("same pixels",Some(art((200,0,0))),false),t));
        assert!(f.update(&a,&b,t));assert_eq!(f.drawn(b.art.as_ref(),t).unwrap().k,0);
        // B was not drawn when C became current, so the retained image must be A.
        assert!(f.update(&b,&waiting,t+Duration::from_millis(50)));
        let held=f.drawn(waiting.art.as_ref(),t+Duration::from_millis(800)).unwrap();
        assert_eq!(held.tones((0,0,0),|a|a.avg).2,(200,0,0));assert!(!f.moving());
        let next=t+Duration::from_secs(1);assert!(f.update(&waiting,&c,next));assert!(f.moving());
        for (ms,alpha) in [(0,0),(40,40),(80,128),(120,215),(160,255)]{
            assert_eq!(f.drawn(c.art.as_ref(),next+Duration::from_millis(ms)).unwrap().k,alpha);
        }
        assert!(f.finish(next+DURATION));assert!(!f.moving());assert!(f.drawn(c.art.as_ref(),next+DURATION).is_none());
    }
    #[test] fn interrupted_blend_freezes_existing_mix_then_fades_to_confirmed_note() {
        let t=Instant::now();let a=snap("A",Some(art((200,0,0))),false);let b=snap("B",Some(art((0,200,0))),false);
        let pending=snap("C",b.art.clone(),true);let absent=snap("C",None,false);
        let mut motion=Motion::default();assert!(motion.update(&a,&b,t));
        let mid=motion.drawn(b.art.as_ref(),t+Duration::from_millis(80)).unwrap().tones((0,0,0),|a|a.avg).2;
        motion.update(&b,&pending,t+Duration::from_millis(81));assert_eq!(motion.drawn(pending.art.as_ref(),t+Duration::from_secs(1)).unwrap().tones((0,0,0),|a|a.avg).2,mid);
        let next=t+Duration::from_secs(2);motion.update(&pending,&absent,next);
        let start=motion.drawn(None,next).unwrap();assert_eq!(start.tones((164,112,156),|a|a.avg).2,mid);
        let end=motion.drawn(None,next+DURATION).unwrap();assert_eq!(end.tones((164,112,156),|a|a.avg).2,(164,112,156));
    }
    #[test] fn native_paused_card_and_strip_render_held_then_latest_then_note(){
        let t=Instant::now();let a=snap("A",Some(art((192,60,30))),false);
        let b=snap("B",a.art.clone(),true);let c=snap("C",a.art.clone(),true);
        let ready=snap("C",Some(art((35,100,210))),false);
        let absent=snap("D",None,false);
        let dir=std::env::var_os("WAVEBAR_QA_COVER_FADE_DIR").map(std::path::PathBuf::from);
        if let Some(dir)=&dir{assert!(dir.is_dir());}
        for scale in [1.,1.25,1.5,2.] {for shape in 0..=2{
            let mut app=App::new();app.set=Settings::default();app.scale=scale;app.strip_h=(48.*scale).round() as i32;
            app.set.cover=true;app.set.cover_shape=shape;app.set.show_text=false;app.set.eq=false;app.set.ambient=0;
            app.set.cover_fx=0;app.set.ring=false;app.set.holiday=1;app.set.plate=false;
            app.snap=a.clone();app.update_text();
            let export=scale==1. && shape==0;
            let capture=|app:&mut App,label:&str,at:Instant| -> (u32,u32) {
                app.artwork.set_sample(at);
                app.render_card();
                let card=app.card_buf.as_ref().unwrap();
                // Centre of the P6 album rectangle. Its size/position is not
                // modified by the fade; card controls and hit boxes remain intact.
                let cx=app.px(17.)+app.px(108.)/2;
                let cy=app.px(17.)+app.px(9.)-app.px(14.)+app.px(108.)/2;
                let p=card.px[(cy*card.w+cx) as usize];
                if let Some(dir)=dir.as_ref().filter(|_| export){crate::app_tests::save(dir.join(format!("card-{label}.bmp")),card);}
                let strip=app.render_strip_with_limit_for(app.px(512.),false);
                let sx=strip.w/2;let sy=strip.h/2;
                let q=strip.px[(sy*strip.w+sx) as usize];
                if let Some(dir)=dir.as_ref().filter(|_| export){crate::app_tests::save(dir.join(format!("strip-{label}.bmp")),&strip);}
                (p,q)
            };
            let old=capture(&mut app,"00-initial",t);
            assert_eq!(old,(0xffc03c1e,0xffc03c1e));
            for (i,s) in [b.clone(),c.clone()].into_iter().enumerate(){
                app.artwork.update(&app.snap,&s,t+Duration::from_millis(100*(i+1) as u64));app.snap=s;
                assert_eq!(capture(&mut app,if i==0{"01-pending-b"}else{"02-pending-c"},t+Duration::from_millis(250)),old);
            }
            let start=t+Duration::from_secs(1);app.artwork.update(&app.snap,&ready,start);app.snap=ready.clone();
            let p0=capture(&mut app,"03-ready-0ms",start);let p50=capture(&mut app,"04-ready-80ms",start+Duration::from_millis(80));
            let p100=capture(&mut app,"05-ready-160ms",start+DURATION);
            assert_eq!(p0,old);assert_eq!(p100,(0xff2364d2,0xff2364d2));
            assert_eq!(p50,(pixel(old.0,p100.0,128),pixel(old.1,p100.1,128)));
            assert!(app.artwork.finish(start+DURATION));
            let next=t+Duration::from_secs(3);app.artwork.update(&app.snap,&absent,next);app.snap=absent.clone();
            assert_eq!(capture(&mut app,"06-note-0ms",next),p100);
            let note_mid=capture(&mut app,"07-note-80ms",next+Duration::from_millis(80));
            let note=capture(&mut app,"08-note-160ms",next+DURATION);
            assert_ne!(note,p100);assert_ne!(note_mid,p100);assert_ne!(note_mid,note);
            assert!(app.artwork.finish(next+DURATION));
            let steady=capture(&mut app,"09-note-stable",next+Duration::from_secs(1));
            // Combining the note's two premultiplied layers can differ by one
            // integer step from the legacy direct compositing; no visual flash.
            for (p,q) in [(steady.0,note.0),(steady.1,note.1)]{for s in [0,8,16,24]{assert!(((p>>s)&255).abs_diff((q>>s)&255)<=2);}}
            assert!(app.strip_art.is_none(),"missing art may not survive in the strip cache");
        }}
    }
    #[test] fn text_transition_never_replays_past_album_into_new_lane(){
        let mut to=Buf::new(72,20,0xff123456);let old=Buf::new(96,20,0xffdf0201);
        let before=to.px.clone();let now=Instant::now();
        let change=motion::Transition{from:old,start:now,duration:1.,style:4,direction:1};
        assert!(!text_only(&mut to,&change,(30,95),(20,71),0));
        for y in 0..to.h{for x in 0..20{assert_eq!(to.px[(y*to.w+x) as usize],before[(y*to.w+x) as usize]);}}
    }
    #[test] fn premultiplied_endpoints_shape_and_note_no_double_mask(){
        let t=Instant::now();let a=snap("A",Some(art((200,0,0))),false);let b=snap("B",Some(art((0,0,200))),false);
        let mut f=Motion::default();f.update(&a,&b,t);
        for d in [1.,1.25,1.5,2.] {for r in [1.5f32*d,5.*d,12.*d] {
            let size=(24.*d) as i32;
            let l=Layout{box_size:size,inset:0,radius:r.to_bits(),note_size:9,note:(230,210,220),tile:false,filtered:true};
            let mut raster=Raster::default();
            let frames=[0,80,160].map(|ms|{let mut buf=Buf::new(size,size,0);
                raster.paint(&f.drawn(b.art.as_ref(),t+Duration::from_millis(ms)).unwrap(),l,&mut buf,0,0,|_|panic!("note not used"));
                buf});
            for i in 0..frames[0].px.len(){assert_eq!(frames[1].px[i],pixel(frames[0].px[i],frames[2].px[i],128));
                assert_eq!(frames[0].px[i]>>24,frames[2].px[i]>>24);}
        }}
    }
}
