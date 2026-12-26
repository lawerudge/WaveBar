//! Round Play/Pause only. Blend coverage, not two translucent ink layers.
//! Only the interior ink is enlarged; the circle, hit target and time curves do not change.
use super::*;

const BLEND: f32=0.135;
#[derive(Clone,Copy)]
pub(super) struct Motion{from:f32,to:bool,at:Instant}
impl Motion{
    pub fn idle(on:bool,now:Instant)->Self {Self{from:u8::from(on) as f32,to:on,at:now}}
    pub fn value(self,now:Instant)->f32{
        let t=(now.saturating_duration_since(self.at).as_secs_f32()/BLEND).clamp(0.,1.);
        self.from+(u8::from(self.to) as f32-self.from)*(t*t*(3.-2.*t))
    }
    pub fn aim(&mut self,on:bool,now:Instant){
        if on!=self.to {*self=Self{from:self.value(now),to:on,at:now};}
    }
    pub fn frame(&mut self,now:Instant)->f32{
        if now.saturating_duration_since(self.at).as_secs_f32()>=BLEND {self.from=u8::from(self.to) as f32;}
        self.value(now)
    }
    pub fn needs(self,on:bool)->bool{
        on!=self.to || self.from!=u8::from(self.to) as f32
    }
}
pub(super) fn press(from:f32,released:bool,secs:f32)->f32 {
    let end=if released{0.}else{0.09};let t=(secs/if released{0.14}else{0.078}).clamp(0.,1.);
    from+(end-from)*(1.-(1.-t).powi(3))
}
// The general rectangular tile expands X and Y independently. Its straight-strip
// fast path is deliberately not used for this circle: even an axial edge pixel
// gets the same fractional disk coverage as one at any other angle.
pub(super) fn disc(b:&mut Buf,rect:Area,ink:Rgb,k:f32){
    let (x,y,w,h)=rect;
    if w<1 || h<1{return}
    let cx=x as f32+w as f32*0.5;let cy=y as f32+h as f32*0.5;
    // Preserve the mean X/Y growth of the prior press, now with one radius.
    let radius=w.min(h) as f32*0.5*(1.+0.75*k);
    let extent=radius+0.5;
    for yy in ((cy-extent).floor() as i32).max(0)..((cy+extent).ceil() as i32).min(b.h){
        let dy=yy as f32+0.5-cy;
        for xx in ((cx-extent).floor() as i32).max(0)..((cx+extent).ceil() as i32).min(b.w){
            let dx=xx as f32+0.5-cx;
            let a=(0.5+radius-(dx*dx+dy*dy).sqrt()).clamp(0.,1.);
            over(&mut b.px[(yy*b.w+xx) as usize],ink,(255.*a) as u32);
        }
    }
}

const INK_SCALE:f32=1.15;
pub(super) fn glyph(b:&mut Buf,cx:i32,cy:i32,w:i32,h:i32,stroke:i32,gap:i32,odd_circle:bool,grow:f32,k:f32,color:Rgb){
    // Keep fractional dimensions at 100–200% DPI: rounding a 2-DIP stroke
    // up to 3 would enlarge it by 50%, not the requested subtle change.
    let half=if odd_circle{0.5}else{0.};
    let (anchor_x,anchor_y)=(cx as f32+half,cy as f32+half);
    let sx=INK_SCALE+grow/w.max(2) as f32;
    let width=w.max(2) as f32*INK_SCALE+grow;
    let half_h=(h.max(2) as f32*INK_SCALE+grow)*0.5;
    let r=stroke as f32*sx*0.5;let bar_x=(gap+stroke) as f32*sx*0.5;
    // The centroid of triangle ink, not the midpoint of its bounding box,
    // shares the same optical anchor as the two symmetric vertical bars.
    let left=-width/3.;let tip=2.*width/3.;
    let normal=1./width.hypot(half_h);
    let extent=tip.max(bar_x+r).max(-left)+1.;
    let (xmin,xmax)=(cx-extent.ceil() as i32,cx+extent.ceil() as i32);
    let (ymin,ymax)=(cy-(half_h+1.).ceil() as i32,cy+(half_h+1.).ceil() as i32);
    for y in ymin.max(0)..ymax.min(b.h) {
        let dy=(y as f32+0.5-anchor_y).abs();
        for x in xmin.max(0)..xmax.min(b.w) {
            let dx=x as f32+0.5-anchor_x;
            let tri=(0.5+(dx-left).min(((tip-dx)*half_h-dy*width)*normal)).clamp(0.,1.);
            let pause=(0.5+r-(dx.abs()-bar_x).hypot((dy-(half_h-r).max(0.)).max(0.))).clamp(0.,1.);
            let coverage=if k==1.{pause}else{tri+(pause-tri)*k};
            over(&mut b.px[(y*b.w+x) as usize],color,(coverage.clamp(0.,1.)*255.) as u32);
        }
    }
}

#[cfg(test)]mod tests{
    use super::*;
    #[test]fn round_disc_has_no_axial_caps_through_press_or_release(){
        let ink=(242,190,238);
        for d in [27,36,45,54,63,72,108] {
            let n=d+20;let area=(10,10,d,d);let center=n as f32*0.5;
            let mut resting=Buf::new(n,n,0);tile(&mut resting,area,d as f32,ink,255,0.);
            let mut frame=Buf::new(n,n,0);
            let held=press(0.,false,0.080);
            for ms in (0..=224).step_by(4) {
                let k=if ms<=80{press(0.,false,ms as f32/1000.)}else{press(held,true,(ms-80) as f32/1000.)};
                frame.px.fill(0);disc(&mut frame,area,ink,k);
                let r=d as f32*0.5*(1.+0.75*k);
                for y in 0..n {for x in 0..n {
                    let ix=(y*n+x) as usize;let a=(frame.px[ix]>>24) as i32;
                    assert_eq!(frame.px[ix],frame.px[(x*n+(n-1-y)) as usize],"90-degree symmetry {d}/{ms}");
                    assert_eq!(frame.px[ix],frame.px[(y*n+(n-1-x)) as usize],"mirror {d}/{ms}");
                    if k==0. {assert!((a-(resting.px[ix]>>24) as i32).abs()<=1,"rest shape changed")}
                    let dist=(x as f32+0.5-center).hypot(y as f32+0.5-center);
                    if dist>=r+0.5{assert_eq!(a,0);}else if dist<=r-0.5{assert_eq!(a,255);}
                    else if (x as f32+0.5-center).abs()<2. || (y as f32+0.5-center).abs()<2. {
                        // Independent 12x12 area integration at all four poles.
                        let mut inside=0;
                        for j in 0..12{for i in 0..12{
                            let dx=x as f32+(i as f32+0.5)/12.-center;let dy=y as f32+(j as f32+0.5)/12.-center;
                            inside+=i32::from(dx*dx+dy*dy<=r*r);
                        }}
                        assert!((a-inside*255/144).abs()<=16,"axis alpha {d}/{ms}: {x},{y} {a} vs {inside}/144");
                    }
                }}
            }
        }
        // Verify that this probe actually discriminates the reported old defect:
        // the raised old middle pixel was fully opaque despite a centre outside
        // the old vertical edge. This exact pole is also present in the user's GIF.
        let mut old=Buf::new(128,128,0);tile(&mut old,(10,10,108,108),108.,ink,255,0.09);
        assert_eq!(old.px[(7*128+63) as usize]>>24,255);
        assert!(64.-7.5>54.*(1.+0.09*0.5));
    }
    #[test]fn sampled_glyph_has_smooth_reversals_and_centered_larger_endpoints(){
        let t=Instant::now();let mut m=Motion::idle(false,t);m.aim(true,t);
        let at=|ms|t+Duration::from_millis(ms);
        let mut frames=std::collections::BTreeSet::new();
        for ms in (0..=140).step_by(8) {
            let mut b=Buf::new(44,40,0);glyph(&mut b,22,20,10,14,2,3,false,0.,m.value(at(ms)),(33,22,44));frames.insert(b.px);
        }
        assert!(frames.len()>=15);
        let before=m.value(at(42));m.aim(false,at(42));assert_eq!(m.value(at(42)),before);assert!(m.value(at(68))<before);
        for (w,h,stroke,gap,bias,circle) in [(10,14,2,3,1,36),(13,18,3,4,1,45),(15,21,3,5,2,54),(20,28,4,6,2,72)]{
            for on in [false,true]{
                let mut reference=Buf::new(60,60,0);let mut out=reference.clone();let (cx,cy)=(30,30);let ink=(33,22,44);
                if on {for x in [cx-stroke-gap/2,cx+(gap+1)/2] {reference.fill_rr(x,cy-h/2,stroke,h,stroke as f32/2.,ink,255);}}
                else {triangle(&mut reference,cx-w/2+bias,cy-h/2,w,h,false,ink);}
                let odd=circle%2==1;let offset=if odd{0.5}else{0.};
                glyph(&mut out,cx,cy,w,h,stroke,gap,odd,0.,u8::from(on) as f32,ink);
                let mass=|b:&Buf|b.px.iter().map(|p|(p>>24) as f64/255.).sum::<f64>();
                let total=mass(&out);let ratio=total/mass(&reference);
                assert!((1.22..1.43).contains(&ratio),"not a modest linear enlargement: {w}/{on}/{ratio}");
                let (mut mx,mut my)=(0.,0.);
                for (i,p) in out.px.iter().enumerate(){let a=(p>>24) as f64/255.;
                    mx+=((i%60) as f64+0.5)*a;my+=((i/60) as f64+0.5)*a;
                }
                assert!((mx/total-cx as f64-offset).abs()<0.20 && (my/total-cy as f64-offset).abs()<0.20,
                    "ink not centred at {w}/{on}: {}/{}",mx/total,my/total);
            }
        }
    }
}
