//! Official player-identification artwork. The mark is chosen against the
//! pixels already painted in the card, not the name of the selected theme.
use super::{Area, Buf, Rgb, over};

const N: usize = 256;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Brand { Spotify, Yandex }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mark { SpotifyGreen, SpotifyWhite, SpotifyBlack, YandexDark, YandexLight }
impl Mark {
    fn pixels(self) -> &'static [u8; N*N*4] {
        match self {
            Self::SpotifyGreen => include_bytes!("../res/player-icons/spotify.bgra"),
            Self::SpotifyWhite => include_bytes!("../res/player-icons/spotify-white.bgra"),
            Self::SpotifyBlack => include_bytes!("../res/player-icons/spotify-black.bgra"),
            Self::YandexDark => include_bytes!("../res/player-icons/yandex-music.bgra"),
            Self::YandexLight => include_bytes!("../res/player-icons/yandex-music-light.bgra"),
        }
    }
}

fn luminance(rgb: Rgb) -> f32 {
    static TABLE: std::sync::OnceLock<[f32;256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| std::array::from_fn(|i| {
        let v = i as f32 / 255.;
        if v <= 0.04045 {v/12.92} else {((v+0.055)/1.055).powf(2.4)}
    }));
    0.2126*t[rgb.0 as usize]+0.7152*t[rgb.1 as usize]+0.0722*t[rgb.2 as usize]
}

struct Background { low: f32, high: f32, exact_black: bool, exact_white: bool }
fn background(buf: &Buf, (x,y,w,h): Area) -> Option<Background> {
    if x < 0 || y < 0 || w <= 0 || h <= 0 || x+w > buf.w || y+h > buf.h {return None;}
    let mut bg = Background{low:1.,high:0.,exact_black:true,exact_white:true};
    for yy in y..y+h {
        for xx in x..x+w {
            let p = buf.px[(yy*buf.w+xx) as usize];
            // Buf stores premultiplied BGRA. We cannot know the desktop behind
            // this translucent layered window, so bracket its final colour
            // with black and white underlays rather than guessing by theme.
            let a=(p>>24) as u8;
            let rgb=((p>>16) as u8,(p>>8) as u8,p as u8);
            let white=(rgb.0.saturating_add(255-a),rgb.1.saturating_add(255-a),rgb.2.saturating_add(255-a));
            bg.low=bg.low.min(luminance(rgb));
            bg.high=bg.high.max(luminance(white));
            bg.exact_black &= p == 0xff000000;
            bg.exact_white &= p == 0xffffffff;
        }
    }
    Some(bg)
}
fn choose(brand: Brand, bg:&Background)->Option<Mark> {
    // At least 4.5:1 for black/white; an ambiguous mixed/transparent surface
    // spanning both regions uses a neutral named source instead of a logo.
    let dark = bg.high <= 0.179;
    let light = bg.low >= 0.179;
    match brand {
        Brand::Spotify if bg.exact_black || bg.exact_white => Some(Mark::SpotifyGreen),
        Brand::Spotify if dark => Some(Mark::SpotifyWhite),
        Brand::Spotify if light => Some(Mark::SpotifyBlack),
        Brand::Yandex if dark => Some(Mark::YandexDark),
        Brand::Yandex if light => Some(Mark::YandexLight),
        _ => None,
    }
}

/// Reserve ceil(side/2) clear pixels on each side inside the supplied free
/// rectangle, with no neighbour-control pixels. Keep physical minimum size.
fn placement(brand:Brand, (x,y,w,h):Area, requested:i32)->Option<(i32,i32,i32)> {
    if w <= 0 || h <= 0 {return None;}
    let min = if brand==Brand::Spotify {22} else {16};
    let mut side = requested.max(min).min(w.min(h)/2);
    while side >= min {
        let needed = side + 2*((side+1)/2);
        if w>=needed && h>=needed {
            return Some((x+(w-side)/2,y+(h-side)/2,side));
        }
        side-=1;
    }
    None
}

fn sample(pixels:&[u8;N*N*4], side:usize)->Vec<[u8;4]> {
    let mut dest = vec![[0u8;4];side*side];
    // Integrate the whole covered part of each texel, including source alpha.
    for yy in 0..side {
        let (y0,y1)=(yy*N,(yy+1)*N);
        for xx in 0..side {
            let (x0,x1)=(xx*N,(xx+1)*N);
            let mut sum=[0u32;4];
            for j in y0/side..y1.div_ceil(side) {
                let dy=y1.min((j+1)*side)-y0.max(j*side);
                for i in x0/side..x1.div_ceil(side) {
                    let dx=x1.min((i+1)*side)-x0.max(i*side);
                    let offset=(j*N+i)*4;
                    let a=pixels[offset+3] as u32*(dx*dy) as u32;
                    if a==0 {continue;}
                    for k in 0..3 {sum[k]+=pixels[offset+k] as u32*a;}
                    sum[3]+=a;
                }
            }
            if sum[3]==0 {continue;}
            dest[yy*side+xx]=[(sum[0]/sum[3]) as u8,(sum[1]/sum[3]) as u8,
                (sum[2]/sum[3]) as u8,((sum[3]+(N*N/2) as u32)/(N*N) as u32) as u8];
        }
    }
    dest
}

fn visible_size(pixels:&[[u8;4]],side:usize)->(i32,i32) {
    let (mut l,mut r,mut t,mut b)=(side,-1,side,-1);
    for (i,p) in pixels.iter().enumerate() {
        if p[3]<128 {continue;}
        let (x,y)=(i%side,i/side);
        l=l.min(x); t=t.min(y);r=r.max(x as i32);b=b.max(y as i32);
    }
    ((r+1-l as i32).max(0),(b+1-t as i32).max(0))
}

pub(super) fn draw(buf:&mut Buf, brand:Brand, clear:Area, requested:i32)->bool {
    let Some((x,y,side))=placement(brand,clear,requested) else {return false;};
    let Some(bg)=background(buf,(x,y,side,side)) else {return false;};
    let Some(mark)=choose(brand,&bg) else {return false;};
    let pixels=sample(mark.pixels(),side as usize);
    let (w,h)=visible_size(&pixels,side as usize);
    if brand == Brand::Spotify && w.min(h)<21 {return false;}
    if w==0 || h==0 {return false;}
    for (i,p) in pixels.iter().enumerate() {
        let (xx,yy)=(x+i as i32%side,y+i as i32/side);
        over(&mut buf.px[(yy*buf.w+xx) as usize],(p[2],p[1],p[0]),p[3] as u32);
    }
    true
}

pub(super) fn neutral_ink(buf:&Buf, area:Area, fallback:Rgb)->Rgb {
    let Some(bg)=background(buf,area) else {return fallback;};
    if (1.05/(bg.high+0.05)) >= ((bg.low+0.05)/0.05) { (255,255,255) } else {(0,0,0)}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_neutrals_and_coloured_surfaces_select_official_assets() {
        for (pixel,spotify,yandex) in [
            (0xff000000,Mark::SpotifyGreen,Mark::YandexDark),
            (0xffffffff,Mark::SpotifyGreen,Mark::YandexLight),
            (0xff472958,Mark::SpotifyWhite,Mark::YandexDark),
            (0xffe6d6ef,Mark::SpotifyBlack,Mark::YandexLight),
            (0xff172c44,Mark::SpotifyWhite,Mark::YandexDark),
            (0xffd5e8e4,Mark::SpotifyBlack,Mark::YandexLight),
            // Near-black is not exactly black; pale grey is not exact white.
            (0xff030303,Mark::SpotifyWhite,Mark::YandexDark),
            (0xfff9f9f9,Mark::SpotifyBlack,Mark::YandexLight),
            (0xf7000000,Mark::SpotifyWhite,Mark::YandexDark),
            (0xfafafafa,Mark::SpotifyBlack,Mark::YandexLight),
        ] {
            let buf=Buf::new(4,4,pixel);
            let bg=background(&buf,(0,0,4,4)).unwrap();
            assert_eq!(choose(Brand::Spotify,&bg),Some(spotify),"{pixel:08x}");
            assert_eq!(choose(Brand::Yandex,&bg),Some(yandex),"{pixel:08x}");
        }
        let mut buf=Buf::new(10,10,0xff121212);
        for i in (0..100).step_by(2){buf.px[i]=0xfff0f0f0;}
        let bg=background(&buf,(0,0,10,10)).unwrap();
        assert_eq!(choose(Brand::Spotify,&bg),None);
        assert_eq!(choose(Brand::Yandex,&bg),None);
        let buf=Buf::new(4,4,0x00000000);
        assert!(choose(Brand::Spotify,&background(&buf,(0,0,4,4)).unwrap()).is_none());
    }
    #[test]
    fn reserved_clear_space_at_fractional_dpi_and_real_minimum() {
        let mut checked=0;
        for scale in [0.75f32,1.0,1.25,1.5,2.0] {
            let w=((46.0*scale).round() as i32).max(44);
            let h=(56.0*scale).round() as i32-2;
            let requested=(23.0*scale).round() as i32;
            for brand in [Brand::Spotify,Brand::Yandex] {
                for pixel in [0xff000000,0xffffffff,0xff472958,0xffeee0f1] {
                    let mut b=Buf::new(w+10,h+10,pixel);
                    let clear=(5,5,w,h);
                    let before=b.px.clone();
                    let drew=draw(&mut b,brand,clear,requested);
                    if !drew {
                        assert!(brand==Brand::Spotify && scale==0.75);
                        assert_eq!(b.px,before);
                        continue;
                    }
                    let (x,y,s)=placement(brand,clear,requested).unwrap();
                    let a=(s+1)/2;
                    assert!(x-5>=a && w+5-x-s>=a && y-5>=a && h+5-y-s>=a);
                    for i in 0..b.px.len() {
                        let xx=i as i32%b.w;
                        let yy=i as i32/b.w;
                        if xx<x || xx>=x+s || yy<y || yy>=y+s {assert_eq!(b.px[i],before[i]);}
                    }
                    assert!(b.px!=before);
                    checked+=1;
                }
            }
        }
        assert_eq!(checked,36);
    }
    #[test]
    fn official_spotify_marks_keep_three_distinct_curves() {
        for (mark,fg) in [(Mark::SpotifyGreen,[0x60,0xd7,0x1e]),(Mark::SpotifyWhite,[255,255,255]),(Mark::SpotifyBlack,[0,0,0])] {
            for side in [22,23,29,35,46] {
                let p=sample(mark.pixels(),side);
                let mut bands=0;
                let mut previous=false;
                for y in 0..side {
                    let here=p[y*side+side/2][3]>112;
                    if here&&!previous {bands+=1;}
                    previous=here;
                }
                assert_eq!(bands,4,"{mark:?} {side}");
                assert!(visible_size(&p,side).0.min(visible_size(&p,side).1)>=21);
                assert!(p.iter().any(|v|v[3]==255&&v[..3]==fg));
            }
        }
    }

    #[test]
    fn actual_footer_themes_cover_tones_and_scale_keep_free_geometry() {
        let tones=[(0,0,0),(255,255,255),(145,92,190),(6,185,194),(226,125,31),(104,110,142)];
        let mut observed=0;
        // Automatic theme can resolve either way; use both without reading OS.
        for &(theme,_) in crate::appearance::UI_THEMES {
            let states:&[bool]=if theme==0 {&[false,true]} else if theme==10 {&[true]} else {&[false]};
            for &light in states {
                for scale in [0.75f32,1.,1.25,1.5,2.] {
                    let px=|v:f32|(v*scale).round() as i32;
                    let w=px(388.);
                    let footer=px(182.);
                    let h=footer+px(56.);
                    let pad=px(17.);
                    let half=(w-2*pad-px(46.).max(44))/2;
                    let source_x=pad+half;
                    let source_w=w-pad-half-source_x;
                    let clear=(source_x,footer+1,source_w,h-footer-2);
                    for &tone in &tones {
                        let base=super::super::background(w,h,px(18.) as f32,tone,footer,light);
                        for brand in [Brand::Spotify,Brand::Yandex]{
                            let mut b=base.clone();
                            let drew=draw(&mut b,brand,clear,px(23.));
                            if brand==Brand::Spotify && scale==0.75 {assert!(!drew);}
                            else {
                                assert!(drew,"theme {theme}, {tone:?}, {scale}, {brand:?}");
                                let (x,y,side)=placement(brand,clear,px(23.)).unwrap();
                                let bg=background(&base,(x,y,side,side)).unwrap();
                                assert_eq!(choose(brand,&bg), Some(if brand==Brand::Spotify {Mark::SpotifyWhite}else{Mark::YandexDark}));
                            }
                            observed+=1;
                        }
                    }
                }
            }
        }
        assert_eq!(observed,600);
    }}