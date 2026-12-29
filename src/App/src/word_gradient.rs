//! Optional ramps for active lyric glyphs. No colour work in the disabled path.
use crate::{appearance::{luminance,rgb},mix,Rgb,Settings,word_effect::Word};

pub const NAMES:&[&str]=&["Выключен","По обложке","Два цвета","Аквамарин","Лавандовый закат",
    "Лазурный океан","Тёплый рассвет","Ледяное стекло","Северное сияние"];
pub const FIRST_COLOR:u32=0xACADFF;
pub const LAST_COLOR:u32=0xFAC49A;
pub fn sanitize(mode:u32)->u32 {if mode<NAMES.len() as u32 {mode}else{0}}

pub fn colors(mode:u32, custom:[u32;2], cover:Option<Rgb>)->[Rgb;2] {
    match mode {
        1=>{
            let base=cover.filter(|&(r,g,b)|r.max(g).max(b)-r.min(g).min(b)>15).unwrap_or((55,141,218));
            [mix(base,(255,255,255),0.72),base]
        }
        2=>custom.map(rgb),
        3=>[rgb(0x59E1D2),rgb(0x569CFF)],
        4=>[rgb(0xA9A1FF),rgb(0xF5A6D8)],
        5=>[rgb(0x80D3FF),rgb(0x8B8AFF)],
        6=>[rgb(0xF7D27D),rgb(0xFF917C)],
        7=>[rgb(0xE0FCFF),rgb(0x9BB9DA)],
        8=>[rgb(0x81ECAD),rgb(0xB094FF)],
        _=>[(255,255,255);2],
    }
}
pub fn lerp([a,b]:[Rgb;2],t:u32)->Rgb {
    let v=|p:u8,q:u8|((u32::from(p)*(255-t)+u32::from(q)*t+127)/255) as u8;
    (v(a.0,b.0),v(a.1,b.1),v(a.2,b.2))
}

// All 256 colours in the ramp, not only endpoints, must be readable.
fn adapt_at(pair:[Rgb;2],l:f32,dark:bool)->[Rgb;2] {
    let neutral=if dark {(0,0,0)}else{(255,255,255)};
    let target=((if dark {(l+0.05)/0.05}else{1.05/(l+0.05)}).min(4.6))-0.001;
    let safe=|p| (0..=255).all(|t|{
        let v=luminance(lerp(p,t));
        ((v.max(l)+0.05)/(v.min(l)+0.05))>=target && (v<l)==dark
    });
    if safe(pair){return pair;}
    let mut lo=0;let mut hi=255;
    while lo<hi {
        let mid=(lo+hi)/2;
        let adjusted=pair.map(|c|lerp([c,neutral],mid));
        if safe(adjusted){hi=mid}else{lo=mid+1}
    }
    pair.map(|c|lerp([c,neutral],hi))
}
#[cfg(test)]
fn adapt(pair:[Rgb;2],bg:Rgb)->[Rgb;2] {
    let l=luminance(bg);adapt_at(pair,l,l>0.179)
}

// The opaque strip is painted left-to-right. For an active word use its
// visible screen span, not the global representative background color.
#[derive(Clone,Copy)]
pub struct Surface {colors:[Rgb;2], width:i32}
impl Surface {
    pub fn from_settings(s:&Settings, fallback:Rgb,width:i32,hover:bool,light:bool,editing:bool)->Self {
        let colors=if s.plate {
            let (a,b,gradient)=crate::appearance::strip_colors(s);
            [a,if gradient{b}else{a}]
        }else{[fallback;2]};
        let colors=colors.map(|mut c|{
            if hover{c=mix(c,if light{(0,0,0)}else{(255,255,255)},if light{14.0/255.}else{20.0/255.});}
            if editing{c=mix(c,(55,155,255),80.0/255.);}
            c
        });
        Self{colors,width:width.max(1)}
    }
    fn position(self,x:f32)->f32{(x/(self.width-1).max(1) as f32).clamp(0.,1.)*255.}
    // Round outward to eight of the 255 plate steps. Scrolling and fractional
    // animation positions therefore do not create a new key every frame.
    fn band(self,left:f32,right:f32)->(u8,u8) {
        if self.colors[0]==self.colors[1]{return (0,0)}
        let lo=(self.position(left.min(right)).floor() as u32/8)*8;
        let hi=((self.position(right.max(left)).ceil() as u32).div_ceil(8)*8).min(255);
        (lo as u8,hi as u8)
    }
}
#[derive(Clone,Copy,PartialEq,Eq)]
struct Key {mode:u32, custom:[u32;2], cover:Option<Rgb>, bg:[Rgb;2], band:(u8,u8)}
#[derive(Clone,Copy)]
struct Adaptive {primary:[Rgb;2], secondary:Option<[Rgb;2]>, switches:[u64;4]}
fn adapt_band(pair:[Rgb;2],background:[Rgb;2],band:(u8,u8))->Adaptive{
    let mut low=1f32;let mut high=0f32;
    for t in band.0..=band.1 {
        let l=luminance(lerp(background,t as u32));low=low.min(l);high=high.max(l);
    }
    // A little margin covers channel rounding between the 256 plate samples.
    if background[0]!=background[1]{low=(low-0.002).max(0.);high=(high+0.002).min(1.);}
    let white=1.05/(high+0.05);let black=(low+0.05)/0.05;
    if white>=4.5 || black>=4.5 {
        let dark=black>white;
        return Adaptive{primary:adapt_at(pair,if dark{low}else{high},dark),secondary:None,switches:[0;4]};
    }
    // A white→black background can span both polarities inside one word.
    // No single ramp can meet 4.5:1 there. Keep glyph geometry, and prefer
    // a high-contrast light/dark variant according to the actual column.
    let mut switches=[0u64;4];
    for t in 0..=255 {
        if luminance(lerp(background,t))>0.179 {switches[(t/64) as usize]|=1u64<<(t%64);}
    }
    Adaptive{primary:adapt_at(pair,0.179,false),secondary:Some(adapt_at(pair,0.179,true)),switches}
}
#[derive(Default)]
pub struct PaletteCache(Option<(Key,Adaptive)>);
#[derive(Clone,Copy)]
pub struct Ramp {
    colors:Adaptive, mode:u32, left:f32, inv_w:f32, top:f32, inv_h:f32, surface:Surface,
}
pub struct Context<'a> {
    pub cache:&'a mut PaletteCache,pub settings:&'a Settings,pub cover:Option<Rgb>,pub surface:Surface,
}
impl Context<'_>{
    pub fn ramp(self,word:Word,ink_y:(i32,i32),x0:i32,vis:i32,off:f32)->Option<Ramp>{
        if vis<=0{return None}
        let left=x0 as f32+(word.left as f32-off).clamp(0.,vis.saturating_sub(1) as f32);
        let right=x0 as f32+(word.right as f32-off).clamp(0.,vis.saturating_sub(1) as f32);
        self.cache.ramp_at(self.settings,self.cover,self.surface,word,ink_y,left,right)
    }
}
impl PaletteCache {
    #[cfg(test)]
    pub fn ramp(&mut self,s:&Settings,cover:Option<Rgb>,bg:Rgb,word:Word,ink_y:(i32,i32))->Option<Ramp>{
        self.ramp_at(s,cover,Surface{colors:[bg;2],width:1},word,ink_y,0.,0.)
    }
    fn ramp_at(&mut self,s:&Settings,cover:Option<Rgb>,surface:Surface,word:Word,(top,bottom):(i32,i32),left:f32,right:f32)->Option<Ramp>{
        if sanitize(s.text_gradient)==0 || word.left>=word.right{return None}
        let key=Key {mode:s.text_gradient,custom:if s.text_gradient==2{[s.gradient_first,s.gradient_last]}else{[FIRST_COLOR,LAST_COLOR]},cover:if s.text_gradient==1{cover}else{None},bg:surface.colors,band:surface.band(left,right)};
        let pair=if let Some((_,pair))=self.0.filter(|(old,_)|*old==key){pair}
            else {let pair=adapt_band(colors(key.mode,key.custom,key.cover),key.bg,key.band);self.0=Some((key,pair));pair};
        Some(Ramp {colors:pair,mode:key.mode,left:word.left as f32,inv_w:1./(word.right-word.left-1).max(1) as f32,
            top:top as f32,inv_h:1./(bottom-top).max(1) as f32,surface})
    }
}
impl Ramp {
    pub fn sample(&self,x:f32,y:i32,screen_x:i32)->Rgb{
        let x=||((x-self.left)*self.inv_w).clamp(0.,1.);
        let y=||((y as f32-self.top)*self.inv_h).clamp(0.,1.);
        let t=match self.mode {1=>y(),2=>0.8*x()+0.2*y(),_=>x()};
        self.color_at(t,screen_x)
    }
    /// The stroke follows the word's lower edge, not its advancing progress
    /// width. Thus the same x keeps its colour as the underline grows.
    #[inline]
    pub fn underline_sample(&self,x:f32,screen_x:i32)->Rgb {
        let x=||((x-self.left)*self.inv_w).clamp(0.,1.);
        let t=match self.mode {1=>1.,2=>0.8*x()+0.2,_=>x()};
        self.color_at(t,screen_x)
    }
    #[inline]
    fn color_at(&self,t:f32,screen_x:i32)->Rgb {
        let pair=if let Some(secondary)=self.colors.secondary {
            let p=self.surface.position(screen_x as f32).round() as u32;
            if self.colors.switches[(p/64) as usize] & (1u64<<(p%64))!=0 {secondary}else{self.colors.primary}
        }else{self.colors.primary};
        lerp(pair,(t*255.).round() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_gradient_colors_keep_contrast_on_dark_light_and_accent_surfaces(){
        for mode in 1..NAMES.len() as u32 {
            for cover in [None,Some((5,10,20)),Some((20,140,200)),Some((247,206,25)),Some((250,15,93)),Some((210,210,210))] {
                for bg in [(17,18,24),(24,24,24),(220,230,240),(124,114,145),(45,47,83),(255,255,255)]{
                    for custom in [[FIRST_COLOR,LAST_COLOR],[0x0000FF,0xF00000],[0,0xFFFFFF]] {
                        let p=adapt(colors(mode,custom,cover),bg);
                        let l=luminance(bg);
                        assert!((0..=255).all(|t|{let v=luminance(lerp(p,t));(v.max(l)+0.05)/(v.min(l)+0.05)>=4.5}),"mode {mode} bg {bg:?}");
                    }
                }
            }
        }
        assert_eq!(sanitize(999),0);
    }
    #[test]
    fn actual_word_columns_remain_readable_over_mixed_black_white_plate(){
        let mut s=Settings::default();s.text_gradient=3;
        let mut cache=PaletteCache::default();
        for bg in [[(0,0,0),(255,255,255)],[(0,30,70),(249,233,193)],[(240,232,218),(18,24,44)]] {
            let surf=Surface{colors:bg,width:700};
            for (lo,hi) in [(60,139),(330,565),(20,680)] {
                let w=Word{left:0,right:hi-lo+1};
                let r=cache.ramp_at(&s,None,surf,w,(10,30),lo as f32,hi as f32).unwrap();
                for x in lo..=hi {
                    let c=r.sample((x-lo) as f32,20,x);
                    let b=mix(bg[0],bg[1],x as f32/699.);
                    let (u,v)=(luminance(c),luminance(b));
                    assert!((u.max(v)+0.05)/(u.min(v)+0.05)>=4.5,"actual plate contrast at {x} {lo}..{hi}: {c:?} on {b:?}");
                }
            }
        }
    }
    #[test]
    fn axes_and_colors_match_the_approved_examples(){
        let mut s=Settings::default();let mut cache=PaletteCache::default();
        let bounds=Word{left:10,right:110}; let bg=(17,18,24);
        assert!(cache.ramp(&s,None,bg,bounds,(6,26)).is_none());
        s.text_gradient=3;let p=cache.ramp(&s,None,bg,bounds,(6,26)).unwrap();
        assert_eq!(p.sample(10.,6,10. as i32),rgb(0x59E1D2));assert_eq!(p.sample(109.,26,109. as i32),rgb(0x569CFF));
        assert_eq!(p.sample(30.,6,30. as i32),p.sample(30.,26,30. as i32));
        s.text_gradient=1;let p=cache.ramp(&s,Some((55,141,218)),bg,bounds,(6,26)).unwrap();
        assert_eq!(p.sample(10.,6,10. as i32),p.sample(109.,6,109. as i32));assert_ne!(p.sample(10.,6,10. as i32),p.sample(10.,26,10. as i32));
        s.text_gradient=2;let p=cache.ramp(&s,None,bg,bounds,(6,26)).unwrap();
        assert_eq!(p.sample(10.,6,10. as i32),rgb(FIRST_COLOR));assert_eq!(p.sample(109.,26,109. as i32),rgb(LAST_COLOR));
        assert_ne!(p.sample(10.,6,10. as i32),p.sample(10.,26,10. as i32));
        // Horizontal and diagonal follow the entire word, independent of
        // the length of the portion already underlined; vertical takes the bottom.
        for mode in 1..NAMES.len() as u32 {
            s.text_gradient=mode;
            let p=cache.ramp(&s,Some((55,141,218)),bg,bounds,(6,26)).unwrap();
            for x in [10,23,58,87,109]{
                assert_eq!(p.underline_sample(x as f32,x),p.sample(x as f32,26,x));
            }
        }
    }
}
