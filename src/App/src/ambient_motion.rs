//! Independent, bounded per-strip animation field. Coordinates are logical pixels;
//! simulation time (60 Hz) is independent of raster cadence. Snow deposits exist
//! only on a real album surface while New Year is active.
use super::{edge, palette, speed, spot, Buf, Rgb, Settings, mix, over, TAU};
const MAX: usize = 112;
const GRAIN_MAX: usize = 65;
const DT: f32 = 1. / 60.;
const SEED: u64 = 0x7756_1826_205;
const WHITE: Rgb = (255, 255, 255);
const ORIENTATIONS: usize = 12;
const RADII: [f32; 5] = [1.65, 2.15, 2.70, 3.25, 3.80];

fn hash(mut z:u64)->u64 {
    z=z.wrapping_add(0x9e3779b97f4a7c15);
    z=(z^(z>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z=(z^(z>>27)).wrapping_mul(0x94d049bb133111eb);
    z^(z>>31)
}
fn unit(z:u64)->f32 {((hash(z)>>40) as f32)*(1./16_777_216.)}
fn blend(a:f32,b:f32,t:f32)->f32 {a+(b-a)*t}
fn smooth(t:f32)->f32 {let t=t.clamp(0.,1.);t*t*(3.-2.*t)}
fn gust(t:f32)->f32 {
    let v=(t as f64+155.)*0.78;
    let n=v.floor() as i64 as u64;
    let a=blend(-23.,25.,unit(n^SEED));
    let b=blend(-23.,25.,unit(n.wrapping_add(1)^SEED));
    blend(a,b,smooth(v.fract() as f32))
}
pub(super) fn seasonal_xy(n:u32,t:f32,w:f32,h:f32)->(f32,f32,f32) {
    // Each motif has a separate heading, depth, pace, and a decorrelated phase;
    // a slow drift keeps the decorative silhouette intact.
    let key=hash(SEED^0xa159^u64::from(n));
    let x=(unit(key)*w+t*(1.+unit(key^3)*1.6)+
        (t*(0.2+unit(key^4)*0.45)+unit(key^1)*TAU).sin()*3.5).rem_euclid(w);
    let y=(0.12+0.76*unit(key^5))*h+
        (t*(0.3+0.37*unit(key^6))+unit(key^2)*TAU).sin()*0.06*h;
    let alpha=90.+50.*(t*(0.48+unit(key^7)*0.92)+unit(key^8)*TAU).cos();
    (x,y,alpha)
}
fn count(style:u32,width:f32,density:u32)->usize {
    let factors=if style==8 {[0.5,1.,2.2,3.35]}else{[0.5,1.,1.75,2.6]};
    (width/if style==6 {65.}else{21.}*factors[density.min(3) as usize]).round().clamp(2.,MAX as f32) as usize
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Surface {pub(crate) x:f32,pub(crate) y:f32,pub(crate) side:f32,pub(crate) radius:f32}
impl Surface {
    pub(crate) fn new(x:i32,y:i32,side:i32,radius:f32,scale:f32)->Option<Self> {
        (side>0&&scale.is_finite()&&scale>0.).then(||Self{x:x as f32/scale,y:y as f32/scale,side:side as f32/scale,radius:(radius/scale).clamp(0.,side as f32/(2.*scale))})
    }
    fn top(self,x:f32)->Option<f32>{
        let u=x-self.x;
        if u<0.||u>self.side{return None;}
        let d=(self.radius-u.min(self.side-u)).max(0.);
        Some(self.y+self.radius-(self.radius*self.radius-d*d).max(0.).sqrt())
    }
    fn compatible(self,other:Self)->bool {
        (self.side-other.side).abs()<2. && (self.radius-other.radius).abs()<1.
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pointer {pub(crate) x:f32,pub(crate) y:f32,pub(crate) at:f64}
#[derive(Clone,Copy,Debug,Default)]
struct Particle {rng:u64,x:f32,y:f32,z:f32,r:f32,vx:f32,vy:f32,goal:f32,next:f32,angle:f32,spin:f32,slip:f32,tone:f32,phase:f32,freq:f32,trail:f32,wait:f32,branch:bool}
impl Particle {
    fn rand(&mut self,a:f32,b:f32)->f32{self.rng=hash(self.rng);blend(a,b,unit(self.rng))}
    fn new(index:usize,style:u32,w:f32,h:f32,seed:u64)->Self{
        let mut p=Self{rng:hash(SEED^hash(seed)^u64::from(style).wrapping_mul(0x21000001)^index as u64),..Default::default()};
        p.spawn(style,w,h,true);p
    }
    fn spawn(&mut self,style:u32,w:f32,h:f32,initial:bool){
        self.x=self.rand(-2.,w+2.);self.y=self.rand(-4.,h+3.);
        self.z=self.rand(0.02,1.);self.r=0.36+3.45*self.z.powf(1.75);
        self.vy=self.rand(4.4,8.5)+self.z*11.;self.vx=self.rand(-2.8,2.8);
        self.goal=self.rand(-5.4,5.4);self.next=self.rand(0.55,2.1);
        self.angle=self.rand(0.,TAU);self.spin=self.rand(-0.75,0.75);self.slip=self.rand(0.45,1.3);
        self.branch=self.rand(0.,1.)>0.4;self.tone=self.rand(0.77,0.98);
        self.phase=self.rand(0.,TAU);self.freq=self.rand(0.66,1.9);self.wait=0.;
        match style{
            5=>{self.vx=self.rand(2.,8.);self.vy=self.rand(-1.9,1.9);},
            6=>{self.x=self.rand(-29.,w-3.);if !initial{self.y=self.rand(-9.,0.);self.wait=self.rand(0.04,0.90);}self.vx=self.rand(35.,68.);self.vy=self.rand(9.,24.);self.trail=self.rand(9.,24.);},
            7=>{self.vx=self.rand(-3.,3.);self.vy=self.rand(-2.,2.);},
            8=>{if !initial{self.y=-self.rand(1.7,7.3);}},
            10=>{if !initial{self.y=self.rand(h,h+5.);}self.vx=self.rand(-2.,2.);self.vy=-self.rand(4.5,12.);},
            _=>{}
        }
    }
    fn advance(&mut self,style:u32,wind:f32)->(f32,f32) {
        let old=(self.x,self.y);self.next-=DT;
        if self.next<=0.{
            self.next=self.rand(0.49,2.12);self.goal=self.rand(-5.9,5.9);
            if style==7{self.spin=self.rand(-1.3,1.3);}
        }
        self.angle=(self.angle+DT*self.spin).rem_euclid(TAU);
        if self.wait>0.{self.wait-=DT;return old;}
        match style{
            5=>self.vy+=(self.goal*0.56-self.vy)*DT*0.6,
            7=>{self.vx+=(3.6*self.angle.cos()-self.vx)*DT;self.vy+=(3.3*self.angle.sin()-self.vy)*DT;},
            8=>self.vx+=(self.goal+wind*self.slip-self.vx)*(1.-(-DT*(0.87+0.34*self.z)).exp()),
            10=>self.vx+=(self.goal*0.55-self.vx)*DT*0.57,
            _=>{}
        }
        self.x+=DT*self.vx;self.y+=DT*self.vy;old
    }
}
#[derive(Clone,Copy,Debug)]
struct Grain {u:f32,r:f32,rise:f32,tone:f32}
#[derive(Clone,Copy,Debug)]
struct Toss{x:f32,y:f32,r:f32,vx:f32,vy:f32,angle:f32,spin:f32,age:f32,life:f32}

fn distance2(px:f32,py:f32,ax:f32,ay:f32,bx:f32,by:f32)->f32{
    let dx=bx-ax;let dy=by-ay;let t=((px-ax)*dx+(py-ay)*dy)/(dx*dx+dy*dy).max(0.00001);
    (px-ax-dx*t.clamp(0.,1.)).powi(2)+(py-ay-dy*t.clamp(0.,1.)).powi(2)
}
// Granules rest on the top surface rather than hiding the album under a white cap.
fn oval(b:&mut Buf,x:f32,y:f32,rx:f32,ry:f32,c:Rgb,a:f32) {
    for yy in ((y-ry-1.).floor() as i32).max(0)..((y+ry+1.).ceil() as i32).min(b.h){
        for xx in ((x-rx-1.).floor() as i32).max(0)..((x+rx+1.).ceil() as i32).min(b.w){
            let d=(((xx as f32+0.5-x)/rx.max(0.01)).powi(2)+((yy as f32+0.5-y)/ry.max(0.01)).powi(2)).sqrt();
            let cov=(0.5+(1.-d)*rx.min(ry)).clamp(0.,1.);
            over(&mut b.px[(yy*b.w+xx) as usize],c,(cov*a).clamp(0.,255.) as u32);
        }
    }
}

struct Sprite {side:usize,mask:Vec<u8>}
struct Crystals {factor:f32,sheets:Vec<Sprite>}
impl Crystals {
    fn new(factor:f32)->Self{
        let factor=factor.clamp(0.35,8.);let mut sheets=Vec::with_capacity(RADII.len()*ORIENTATIONS*2);
        for logical in RADII {
            let r=logical*factor;let half=(r+2.).ceil() as usize;let side=half*2+1;
            for k in 0..ORIENTATIONS {let theta=k as f32*TAU/(6*ORIENTATIONS) as f32;
                for double in [false,true]{
                    let mut mask=vec![0;side*side];
                    let stroke=(0.52_f32.max(logical*0.155))*factor;
                    let mut line=|ax:f32,ay:f32,bx:f32,by:f32,width:f32|{
                        let pad=1.+width*0.5;
                        let lo_x=((ax.min(bx)-pad).floor() as i32+half as i32).max(0) as usize;
                        let lo_y=((ay.min(by)-pad).floor() as i32+half as i32).max(0) as usize;
                        let hi_x=((ax.max(bx)+pad).ceil() as i32+half as i32+1).min(side as i32) as usize;
                        let hi_y=((ay.max(by)+pad).ceil() as i32+half as i32+1).min(side as i32) as usize;
                        for y in lo_y..hi_y{for x in lo_x..hi_x{
                            let u=x as f32-half as f32;let v=y as f32-half as f32;
                            let d=distance2(u,v,ax,ay,bx,by).sqrt();
                            let a=((0.50+width*0.55-d).clamp(0.,1.).sqrt()*255.) as u8;
                            let p=&mut mask[y*side+x];*p=(*p).max(a);
                        }}
                    };
                    for arm in 0..6 {let a=theta+arm as f32*TAU/6.;let (dy,dx)=a.sin_cos();line(0.,0.,r*dx,r*dy,stroke);
                        if logical>=2.6{for &(loc,frac) in if double&&logical>3.1{&[(0.60,0.31),(0.79,0.18)][..]}else{&[(0.62,0.30)][..]}{
                            for sign in [-1.,1.]{let (sy,sx)=(a+sign*0.82).sin_cos();line(r*dx*loc,r*dy*loc,r*dx*loc+r*sx*frac,r*dy*loc+r*sy*frac,stroke*0.74);}
                        }}
                    }
                    sheets.push(Sprite{side,mask});
                }
            }
        }
        Self{factor,sheets}
    }
    fn draw(&self,b:&mut Buf,scale:f32,x:f32,y:f32,r:f32,a:f32,angle:f32,double:bool){
        if r<1.6{spot(b,scale,x,y,r*0.63*self.factor,WHITE,a);return}
        let size=RADII.iter().enumerate().min_by(|(_,x),(_,y)|(*x-r).abs().total_cmp(&(*y-r).abs())).map_or(0,|(i,_)|i);
        let turn=((angle/(TAU/6.)).rem_euclid(1.)*ORIENTATIONS as f32).round() as usize%ORIENTATIONS;
        let s=&self.sheets[(size*ORIENTATIONS+turn)*2+usize::from(double)];let n=s.side as i32;
        let x=x-(n/2) as f32;let y=y-(n/2) as f32;
        let xx0=x.floor() as i32;let yy0=y.floor() as i32;
        let (fx,fy)=(x.fract().rem_euclid(1.),y.fract().rem_euclid(1.));
        let cov=|u:i32,v:i32| if u<0||v<0||u>=n||v>=n {0.}else{f32::from(s.mask[(v*n+u) as usize])};
        for yy in yy0.max(0)..(yy0+n+1).min(b.h){
            for xx in xx0.max(0)..(xx0+n+1).min(b.w){
                let u=xx-xx0;let v=yy-yy0;
                let coverage=blend(blend(cov(u,v),cov(u-1,v),fx),blend(cov(u,v-1),cov(u-1,v-1),fx),fy);
                if coverage>0.{let k=edge(b,xx,yy,scale);over(&mut b.px[(yy*b.w+xx) as usize],WHITE,(a*coverage/255.*k).clamp(0.,255.) as u32);}
            }
        }
    }
}
#[derive(Default)]
pub(crate) struct Scene {
    particles:Vec<Particle>,bank:Vec<Grain>,toss:Vec<Toss>,cloud:Option<Crystals>,
    style:u32,w:f32,h:f32,surface:Option<Surface>,stamp:Option<f64>,phase:f64,
    tick:u64,fraction:f64,pointer:Option<Pointer>,salt:u64,seed:u64,
}
impl Scene {
    pub(crate) fn seeded(seed:u64)->Self{Self{seed,..Default::default()}}
    pub(crate) fn clear_pointer(&mut self){self.pointer=None;}
    pub(crate) fn pointer(&mut self,point:Option<Pointer>){
        let Some(now)=point else{self.pointer=None;return;};
        let old=self.pointer.replace(now);
        let (Some(old),Some(surface))=(old,self.surface)else{return;};
        let dt=(now.at-old.at) as f32;
        let dx=now.x-old.x;
        if dt<=0.||dt>0.2||dx.abs()/dt<=11.||dx.abs()>surface.side*3. {return;}
        let mut i=0;
        while i<self.bank.len() {
            let g=self.bank[i];let x=surface.x+g.u*surface.side;
            let y=surface.top(x).unwrap_or(surface.y)+0.14-g.rise;
            if distance2(x,y*1.3,old.x,old.y*1.3,now.x,now.y*1.3)<=25. {
                if self.toss.len()<GRAIN_MAX {
                    self.salt=hash(self.salt);let z=self.salt;
                    self.toss.push(Toss{x,y,r:g.r,vx:(dx/dt).clamp(-140.,140.)*0.32+blend(-7.,8.,unit(z)),vy:-blend(11.,28.,unit(z^1)),angle:unit(z^6)*TAU,spin:blend(-4.,5.,unit(z^2)),age:0.,life:blend(0.58,1.1,unit(z^3))});
                }
                self.bank.swap_remove(i);
            }else{i+=1;}
        }
    }
    fn deposit(bank:&mut Vec<Grain>,surface:Surface,p:&mut Particle){
        if bank.len()>=GRAIN_MAX{return;}
        let x=(p.x+p.rand(-0.7,0.7)).clamp(surface.x+0.25,surface.x+surface.side-0.25);
        let u=(x-surface.x)/surface.side;
        let nearby=bank.iter().filter(|g|(g.u-u).abs()*surface.side<1.9).count();
        let rise=(0.36*nearby as f32).min(2.2);
        bank.push(Grain{u,r:0.38+p.z*0.76,rise,tone:p.rand(0.82,1.)});
    }
    fn step(&mut self){
        self.tick+=1;let wind=gust(self.tick as f32*DT);let surface=self.surface;
        for p in &mut self.particles {
            let (old_x,old_y)=p.advance(self.style,wind);
            let mut land=false;
            if self.style==8 {
                if let Some(sf)=surface {
                    if let Some(top)=sf.top(p.x){
                        let before=old_y<=sf.top(old_x).unwrap_or(top)+0.10;
                        if before && p.y>=top-0.05 && old_y<=p.y {
                            Self::deposit(&mut self.bank,sf,p);land=true;
                        }
                    }
                }
            }
            if matches!(self.style,5|7) {
                if p.x< -5.{p.x=self.w+5.;} if p.x>self.w+5.{p.x=-5.;}
                if p.y< -4.{p.y=self.h+4.;} if p.y>self.h+4.{p.y=-4.;}
            } else if (self.style==6&&(p.x>self.w+30.||p.y>self.h+10.))||
                (self.style==8&&(land||p.y>self.h+3.7||p.x< -5.2||p.x>self.w+5.2))||
                (self.style==10&&p.y< -4.) {
                p.spawn(self.style,self.w,self.h,false);
            }
        }
        for g in &mut self.toss{g.x+=g.vx*DT;g.y+=g.vy*DT;g.vy+=48.*DT;g.vx*=(-0.95*DT).exp();g.angle+=g.spin*DT;g.age+=DT;}
        self.toss.retain(|p|p.age<p.life&&p.y<self.h+4.);
    }
    fn update(&mut self,style:u32,w:f32,h:f32,time:f64,speed:f32,density:u32,surface:Option<Surface>){
        let before=self.surface;self.surface=if style==8{surface}else{None};
        if !matches!((before,self.surface),(Some(a),Some(b)) if a.compatible(b)) {
            self.bank.clear();self.toss.clear();self.pointer=None;
        }else if before!=self.surface {
            let (a,b)=(before.unwrap(),self.surface.unwrap());
            for g in &mut self.toss{g.x+=b.x-a.x;g.y+=b.y-a.y;}
            self.pointer=None;
        }
        let t=time.max(0.);
        let rewind=self.stamp.is_some_and(|last|t+1e-5<last);
        let reset=self.style!=style||rewind||self.w<=0.||self.h<=0.;
        if reset {
            self.particles.clear();self.bank.clear();self.toss.clear();self.pointer=None;
            self.style=style;self.tick=0;self.fraction=0.;self.phase=0.;self.stamp=Some(t);self.salt=SEED^hash(self.seed);
        }else{
            if (self.w-w).abs()>0.01 {for p in &mut self.particles{p.x*=w/self.w;}}
            if (self.h-h).abs()>0.01 {for p in &mut self.particles{p.y*=h/self.h;}}
        }
        self.w=w;self.h=h;
        let n=if matches!(style,5|6|7|8|10){count(style,w,density)}else{0};
        if self.particles.capacity()<n{self.particles.reserve_exact(MAX-self.particles.len());}
        while self.particles.len()<n {self.particles.push(Particle::new(self.particles.len(),style,w,h,self.seed));}
        self.particles.truncate(n);
        if self.surface.is_some() {
            if self.bank.capacity()<GRAIN_MAX {self.bank.reserve_exact(GRAIN_MAX-self.bank.len());}
            if self.toss.capacity()<GRAIN_MAX {self.toss.reserve_exact(GRAIN_MAX-self.toss.len());}
        }
        if n==0{self.stamp=Some(t);self.fraction=0.;self.cloud=None;return;}
        if reset {
            // Starting a preview part-way into its cycle is deterministic;
            // limit catch-up after seeks or leaving a hidden screen for hours.
            self.fraction=t.min(5.)*f64::from(speed);
        } else {
            self.fraction+= (t-self.stamp.unwrap_or(t)).clamp(0.,0.20)*f64::from(speed);
            self.stamp=Some(t);
        }
        let steps=((self.fraction*60.+1e-7).floor() as usize).min(675);
        for _ in 0..steps{self.step();}
        self.fraction=(self.fraction-steps as f64/60.).max(0.).min(1./60.);
        self.phase=self.tick as f64/60.+self.fraction;
    }
    pub(crate) fn background(&mut self,b:&mut Buf,settings:&Settings,time:f32,accent:Rgb,light:bool,scale:f32,surface:Option<Surface>){
        let style=crate::effects::sanitize_ambient(settings.ambient);
        let s=scale.max(0.01);let (w,h)=(b.w as f32/s,b.h as f32/s);
        let speed=speed(settings.bg_speed);
        self.update(style,w,h,time as f64,speed,settings.bg_density,surface);
        if style==0{return;}
        let t=self.phase as f32;
        let size=[0.72,1.,1.45,2.][settings.bg_size.min(3) as usize];
        let alpha=[0.44,0.8,1.25,1.8][settings.bg_brightness.min(3) as usize];
        let (a,z)=palette(settings.bg_color,accent,light);
        if style==9 {
            // Continuous, layered ribbons, not dots. Each band has several
            // non-matching wavelengths and the same palette/settings as 1.1.
            let bands=2+settings.bg_density.min(3);
            let dh=b.h as f32;
            for j in 0..bands{
                let k=j as f32;let col=mix(a,z,k/(bands-1) as f32);
                let width=(7.*size*s).min(dh*0.55);
                for x in 0..b.w{
                    let u=x as f32/s;
                    let y=dh*(0.36+0.075*k+0.145*(u*(0.027+k*0.003)+time*speed*(0.33+k*0.08)+k*1.7).sin()+0.09*(u*(0.017-k*0.002)-time*speed*(0.23+k*0.06)+k*4.74).sin()+0.055*(u*0.043+time*speed*0.28+k).sin());
                    for yy in ((y-width*1.7) as i32).max(0)..((y+width).ceil() as i32).min(b.h){
                        let d=(yy as f32-y)/width;
                        let k=edge(b,x,yy,s);
                        let fade=(1.-if d<0.{-d/1.7}else{d}).max(0.);
                        over(&mut b.px[(yy*b.w+x) as usize],col,(fade*fade*alpha*51.*k).clamp(0.,255.) as u32);
                    }
                }
            }
            return;
        }
        if style==8 {
            if self.cloud.as_ref().is_none_or(|x|(x.factor-(s*size).clamp(0.35,8.)).abs()>0.01){self.cloud=Some(Crystals::new(s*size));}
        }else{self.cloud=None;}
        let f=self.fraction as f32;
        for p in &self.particles{
            if p.wait>0.{continue;}
            let x=(p.x+p.vx*f)*s;let y=(p.y+p.vy*f)*s;
            let color=mix(a,z,p.z);let r=size*s*(0.7+0.75*p.z);
            let pulse=0.55+0.45*(t*p.freq+p.phase).sin();
            match style{
                5=>{spot(b,s,x,y,r*0.95,color,(78.+70.*pulse)*alpha);if p.z>0.72{spot(b,s,x,y,r*1.8,color,16.*alpha*pulse);}},
                6=>{
                    let len=p.vx.hypot(p.vy).max(0.01);
                    for j in (0..10).rev(){let u=j as f32/10.;
                        spot(b,s,x-p.vx/len*p.trail*size*s*u,y-p.vy/len*p.trail*size*s*u,
                            r*(1.-u*0.65),color,alpha*95.*(1.-u).powi(2));
                    }
                },
                7=>{let pulse=pulse.powf(1.55);spot(b,s,x,y,r*3.3,color,alpha*15.*pulse);spot(b,s,x,y,r*2.,color,alpha*39.*pulse);spot(b,s,x,y,r*0.8,color,alpha*170.*pulse);},
                8=>{
                    // Identical depth, speed, brightness and crystal range as
                    // approved B. Fade over outer edges, but never hide text.
                    let op=((78.+140.*p.z)*p.tone*(alpha/0.8)).clamp(0.,255.);
                    if let Some(c)=&self.cloud{c.draw(b,s,x,y,p.r,op,p.angle+p.spin*f,p.branch);}
                },
                10=>{
                    let d=(r*1.7).round().max(1.) as i32;
                    let (x,y)=(x.round() as i32,y.round() as i32);
                    for yy in y.max(0)..(y+d).min(b.h){for xx in x.max(0)..(x+d).min(b.w){
                        let k=edge(b,xx,yy,s);over(&mut b.px[(yy*b.w+xx) as usize],color,(136.*alpha*k*(0.68+0.32*pulse)).clamp(0.,255.) as u32);
                    }}
                },
                _=>{}
            }
        }
    }
    pub(crate) fn snow_on_cover(&self,b:&mut Buf,s:f32){
        let Some(surface)=self.surface else{return;};let f=self.fraction as f32;
        for g in &self.bank{
            let x=surface.x+g.u*surface.side;let y=surface.top(x).unwrap_or(surface.y)+0.14-g.rise;
            oval(b,x*s,y*s,g.r*s*1.12,g.r*s*0.52,(159,190,205),227.*g.tone);
            oval(b,x*s,(y-0.30)*s,g.r*s*0.97,g.r*s*0.55,(245,250,251),249.*g.tone);
        }
        for g in &self.toss {
            let opacity=218.*(1.-g.age/g.life).clamp(0.,1.);
            spot(b,0.,(g.x+g.vx*f)*s,(g.y+g.vy*f)*s,g.r*s,WHITE,opacity);
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn advance(s:&mut Scene,time:f64,style:u32,density:u32,sf:Option<Surface>) {
        s.update(style,315.,40.,time,1.,density,sf);
    }
    fn surface(shape:u32)->Surface {Surface{x:12.,y:6.,side:28.,radius:[5.,1.5,14.][shape as usize]}}
    #[test] fn approved_density_and_stable_counts(){
        assert_eq!([0,1,2,3].map(|d|count(8,315.,d)),[8,15,33,50]);
        for id in [5,6,7,10]{assert_eq!(count(id,315.,1),if id==6{5}else{15});}
        assert_eq!(count(8,8000.,3),112);
    }
    #[test] fn complete_width_and_no_identical_falls(){
        let mut s=Scene::default();let mut sectors=[0;8];let mut prev=Vec::new();let mut duplicate=0;
        for i in 0..=600 {
            advance(&mut s,i as f64/30.,8,2,None);
            for (slot,p) in s.particles.iter().enumerate(){
                if p.x>=0.&&p.x<315.&&p.y>=0.&&p.y<40.{
                    sectors[(p.x/315.*8.) as usize]+=1;
                    if let Some((x,v))=prev.get(slot) {if p.x==*x&&p.vy==*v {duplicate+=1;}}
                }
            }
            prev=s.particles.iter().map(|p|(p.x,p.vy)).collect();
        }
        assert!(sectors.iter().all(|n|*n>30),"{sectors:?}");
        assert_eq!(duplicate,0,"frozen repeated positions");
    }
    #[test] fn frame_rates_agree_on_fixed_tick_positions(){
        let final_state=|hz:u32|{
            let mut s=Scene::default();
            for frame in 0..=hz*8 {advance(&mut s,frame as f64/hz as f64,8,2,Some(surface(0)));}
            (s.tick,s.particles.iter().map(|p|(p.x.to_bits(),p.y.to_bits(),p.rng)).collect::<Vec<_>>(),s.bank.len())
        };
        let expected=final_state(60);
        for hz in [30,144,240,360]{assert_eq!(final_state(hz),expected,"{hz}");}
    }
    #[test] fn deposition_follows_shape_and_local_sweep(){
        for shape in 0..=2{
            let sf=surface(shape);let mut s=Scene::default();advance(&mut s,0.,8,3,Some(sf));
            for i in 1..=2400{advance(&mut s,i as f64/60.,8,3,Some(sf));}
            assert!(s.bank.len()>4,"shape {shape} has no snow");
            let top=|u:f32|sf.top(sf.x+u*sf.side).unwrap();
            assert_eq!(top(0.5),6.);assert_eq!(top(0.),6.+sf.radius);
            let initial=s.bank.len();s.pointer(Some(Pointer{x:sf.x-6.,y:5.,at:40.}));
            s.pointer(Some(Pointer{x:sf.x-8.,y:5.,at:40.05}));
            assert_eq!(initial,s.bank.len(),"outside movement leaves snow intact");
            let before=s.bank.len();let mut at=40.1;
            s.pointer(None);
            for i in 0..=35 {let x=sf.x-3.+i as f32;let y=sf.top(x.clamp(sf.x+0.1,sf.x+sf.side-0.1)).unwrap()-0.5;s.pointer(Some(Pointer{x,y,at}));at+=1./60.;}
            assert!(s.bank.len()<before&&s.toss.len()>0,"shape {shape} must shake");
            advance(&mut s,40.5,5,3,None);assert!(s.bank.is_empty()&&s.toss.is_empty());
            advance(&mut s,41.,8,3,None);assert!(s.bank.is_empty(),"ordinary snow cannot accumulate");
        }
    }
    #[test] fn bounded_pool_and_crystal_cache_dpi(){
        let mut s=Scene::default();let sf=surface(2);
        for i in 0..20000 {s.update(8,1200.,52.,i as f64/60.,1.,3,Some(sf));}
        assert!(s.particles.len()<=112&&s.bank.len()<=65&&s.toss.len()<=65);
        assert!(s.particles.capacity()<=112&&s.bank.capacity()<=65&&s.toss.capacity()<=65);
        let mut settings=Settings{ambient:8,bg_density:3,bg_size:3,..Default::default()};
        for scale in [1.,1.25,1.5,2.,3.]{
            let mut b=Buf::new((315.*scale) as i32,(40.*scale) as i32,0);
            s.background(&mut b,&settings,1.2,(32,160,240),false,scale,None);
            let c=s.cloud.as_ref().unwrap();
            assert_eq!(c.sheets.len(),120);assert!(c.sheets.iter().map(|x|x.mask.len()).sum::<usize>()<600_000);
            assert!(b.px.iter().any(|&p|p!=0));
            assert!(b.px.iter().all(|p|p&255==(p>>8)&255&&p&255==(p>>16)&255));
        }
        settings.ambient=0;let mut b=Buf::new(315,40,0);s.background(&mut b,&settings,3.,(32,160,240),false,1.,None);
        assert!(s.cloud.is_none());assert!(b.px.iter().all(|&p|p==0));
    }

    #[test] fn holiday_shapes_and_other_styles_are_distinct(){
        let mut scene=Scene::default();
        for theme in 2..=5{
            let style=[0,0,8,5,7,5][theme as usize];
            let settings=Settings{ambient:style,bg_density:1,..Default::default()};
            for scale in [1.,2.]{
                let mut a=Buf::new((315.*scale) as i32,(40.*scale) as i32,0);
                let mut b=a.clone();scene.background(&mut a,&settings,0.2,(151,218,255),false,scale,None);
                super::super::festive(&mut a,theme,0.2,scale);
                scene.background(&mut b,&settings,1.3,(151,218,255),false,scale,None);
                super::super::festive(&mut b,theme,1.3,scale);
                assert_ne!(a.px,b.px,"theme {theme}");
                assert!(scene.bank.is_empty());
            }
        }
        let mut images=Vec::new();
        for style in [5,6,7,8,9,10] {
            let settings=Settings{ambient:style,bg_density:1,..Default::default()};
            let mut trace=vec![0u32;315*40];
            // Meteors may legitimately leave the strip between independent births.
            for f in 0..=120 {
                let mut b=Buf::new(315,40,0);
                scene.background(&mut b,&settings,f as f32/30.,(151,218,255),false,1.,None);
                for (p,x) in trace.iter_mut().zip(b.px){*p=(*p).max(x);}
            }
            assert!(trace.iter().any(|&p|p!=0),"style {style} stays invisible");
            assert!(!images.contains(&trace));images.push(trace);
        }
    }

    /// The release test harness normally skips this. Export only when the
    /// coordinating QA explicitly supplies an isolated existing output path.
    #[test]
    #[ignore="Writes native particle animation frames only to explicit QA directory"]
    fn export_native_particle_demo(){
        use std::{fs::File,io::{BufWriter,Write},path::PathBuf};
        let path=PathBuf::from(std::env::var("WAVEBAR_QA_PARTICLE_EXPORT").expect("explicit output path"));
        let mut out=BufWriter::new(File::create(path).unwrap());
        // Sparse little-endian ARGB (premultiplied) layers: width, height,
        // frame count; then every frame's 3 background+snow pairs.
        let (w,h)=(630,80);
        for value in [w,h,270]{out.write_all(&(value as u32).to_le_bytes()).unwrap();}
        let mut scenes:[Scene;3]=std::array::from_fn(|i|Scene::seeded(i as u64));
        let mut stage=|frame:i32,write_frames:bool|{
            let time=(frame+780) as f32/30.;
            for (i,s) in scenes.iter_mut().enumerate(){
                let sf=surface(i as u32);
                // i=0 rounded, 1 square, 2 circle, as in the approved B clip.
                if !write_frames {s.update(8,315.,40.,time as f64,1.,(i+1) as u32,Some(sf));continue;}
                let mut bg=Buf::new(w,h,0);
                let settings=Settings{ambient:8,bg_density:(i+1) as u32,bg_brightness:1,bg_size:1,bg_speed:2,..Default::default()};
                if write_frames {
                    let t=frame as f32/30.;let raw=(t-(3.+i as f32*1.12))/0.94;
                    let p=if (0.0..=1.0).contains(&raw){
                        let x=sf.x-6.+(sf.side+14.)*smooth(raw);

                        Some(Pointer{x,y:sf.top(x.clamp(sf.x+0.7,sf.x+sf.side-0.7)).unwrap()-0.5,at:time as f64})
                    }else{None};
                    s.pointer(p);
                }
                s.background(&mut bg,&settings,time,(151,218,255),false,2.,Some(sf));
                if write_frames {
                    super::super::festive(&mut bg,2,time,2.);
                    let mut snow=Buf::new(w,h,0);s.snow_on_cover(&mut snow,2.);
                    for layer in [&bg,&snow] {
                        let count=layer.px.iter().filter(|&&p|p!=0).count() as u32;
                        out.write_all(&count.to_le_bytes()).unwrap();
                        let mut record=Vec::with_capacity(count as usize*8);
                        for (p,&px) in layer.px.iter().enumerate(){if px!=0 {record.extend_from_slice(&(p as u32).to_le_bytes());record.extend_from_slice(&px.to_le_bytes());}}
                        out.write_all(&record).unwrap();
                    }
                }
            }
        };
        for frame in -780..0 {stage(frame,false);}
        for frame in 0..270{stage(frame,true);}
        out.flush().unwrap();
    }
}
