//! A small, clipped convolution of the active glyphs' real antialiased coverage.
//! No word rectangle is ever painted. Buffers belong to the rendering thread
//! and are reused; work is proportional to the visible word, not the full line.
use crate::{Buf, Rgb, TextCover, over};
use crate::word_effect::{Accent,Word};
use std::cell::RefCell;

#[derive(Clone,Copy)]
pub(super) struct Style { pub color:Rgb, pub level:u32, pub scale:f32, pub isolated:bool }

pub(super) fn color(mode:u32,custom:u32,cover:Option<Rgb>)->Rgb {
    match mode {1=>cover.unwrap_or((255,255,255)),2=>crate::appearance::rgb(custom),_=>(255,255,255)}
}

#[derive(Default)]
struct Scratch { ink:Vec<u8>, temp:Vec<u8>, near:Vec<u8> }
thread_local! { static SCRATCH:RefCell<Scratch>=RefCell::new(Scratch::default()); }

fn box_blur(src:&[u8],tmp:&mut [u8],out:&mut [u8],w:usize,h:usize,r:usize) {
    // Zero outside the tile, including the taskbar text clip. A running sum
    // avoids a per-pixel radius loop; fixed normalization keeps edges soft.
    let d=(2*r+1) as u32;
    for y in 0..h {
        let row=&src[y*w..(y+1)*w];let dst=&mut tmp[y*w..(y+1)*w];
        let mut sum:u32=row.iter().take(r+1).map(|&v|u32::from(v)).sum();
        for x in 0..w {
            dst[x]=((sum+d/2)/d) as u8;
            if x>=r{sum-=u32::from(row[x-r]);}
            if x+r+1<w{sum+=u32::from(row[x+r+1]);}
        }
    }
    for x in 0..w {
        let mut sum:u32=(0..h.min(r+1)).map(|y|u32::from(tmp[y*w+x])).sum();
        for y in 0..h {
            out[y*w+x]=((sum+d/2)/d) as u8;
            if y>=r{sum-=u32::from(tmp[(y-r)*w+x]);}
            if y+r+1<h{sum+=u32::from(tmp[(y+r+1)*w+x]);}
        }
    }
}

fn composite(b:&mut Buf,clip:(i32,i32),core:(i32,i32),style:Style,sample:impl Fn(i32,i32)->u8) {
    let (a,z)=(clip.0.max(0),clip.1.min(b.w));
    if z<=a || b.h<1 || core.0>=z || core.1<=a {return;}
    let near=(1.35*style.scale).round().clamp(1.,5.) as usize;
    let far=(3.25*style.scale).round().clamp(2.,12.) as usize;
    let margin=(near+far) as i32;
    let l=(core.0-margin).max(a);let r=(core.1+margin).min(z);
    let w=(r-l) as usize;let h=b.h as usize;
    if w==0{return;}
    // Keep the accepted soft appearance exactly. Increasing intensity must
    // illuminate the halo, not turn letter counters and antialias edges opaque.
    // Preserve the blur footprint at every level; bound opacity independently.
    let levels=if style.isolated {[(30u32,224u32),(45,64),(65,80)]}
        else {[(110,224),(124,125),(142,145)]};
    let (gain,cap)=levels[style.level.min(2) as usize];
    SCRATCH.with(|cell| {
        let mut scratch=cell.borrow_mut();
        let Scratch{ink,temp,near:small}=&mut *scratch;
        let size=w*h;ink.resize(size,0);temp.resize(size,0);small.resize(size,0);ink.fill(0);
        let mut any=false;
        for y in 0..h {for x in core.0.max(l)..core.1.min(r) {
            let v=sample(x,y as i32);ink[y*w+(x-l) as usize]=v;any|=v!=0;
        }}
        if !any{return;}
        box_blur(ink,temp,small,w,h,near);
        box_blur(small,temp,ink,w,h,far);
        for y in 0..h {for x in 0..w {
            let i=y*w+x;
            let coverage=(u32::from(small[i])*195+u32::from(ink[i])*330+127)/255;
            let alpha=((coverage*gain+127)/255).min(cap);
            if alpha>0 {over(&mut b.px[y*b.w as usize+l as usize+x],style.color,alpha);}
        }}
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint(b:&mut Buf,tc:&TextCover,word:Word,tx:i32,vis:i32,off:f32,
                    lift:i32,fx:Option<&Accent>,style:Style,fade:impl Fn(i32)->f32) {
    let lo=tx+(word.left as f32-off).floor() as i32-1;
    let hi=tx+(word.right as f32-off).ceil() as i32;
    composite(b,(tx,tx+vis),(lo,hi),style,|x,dy| {
        let y=dy+lift; if !(0..tc.h).contains(&y){return 0;}
        let local=x-tx;let source=local as f32+off;let sx=source.floor() as i32;
        let f=source.fract();if !word.contains(sx)&&!word.contains(sx+1){return 0;}
        let alpha=if let Some(accent)=fx {accent.coverage(tc,word,sx,y,f)}else{
            let at=|xx:i32| if word.contains(xx){tc.a[(y*tc.w+xx) as usize] as f32}else{0.};
            at(sx)*(1.-f)+at(sx+1)*f
        };
        (alpha*fade(local).clamp(0.,1.)).round().clamp(0.,255.) as u8
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glow_follows_sparse_letter_shapes_localizes_its_color_and_respects_premultiplied_alpha() {
        assert_eq!(color(0,0x21aaef,Some((4,5,6))),(255,255,255));
        assert_eq!(color(1,0x21aaef,Some((4,5,6))),(4,5,6));
        assert_eq!(color(1,0x21aaef,None),(255,255,255));
        assert_eq!(color(2,0x21aaef,None),(0x21,0xaa,0xef));
        for scale in [1.,1.25,1.5,2.] {
            let mut last=0;
            for level in 0..=2 {
                let mut out=Buf::new(120,50,0);
                let style=Style{color:(220,120,31),level,scale,isolated:true};
                composite(&mut out,(6,111),(7,108),style,|x,y|
                    if ((x-15).abs()<2 || (x-98).abs()<2) && (15..36).contains(&y){255}else{0});
                // A word-box would light the center, but there are no letter strokes there.
                assert_eq!(out.px[25*120+55],0);
                assert!(out.px[25*120+18]>>24>0);
                let mut sum=0u32;
                for (i,&p) in out.px.iter().enumerate() {
                    let a=p>>24;sum+=a;
                    assert!([(p>>16)&255,(p>>8)&255,p&255].iter().all(|&chan|chan<=a));
                    if i%120<6 || i%120>=111{assert_eq!(p,0);}
                }
                assert!(sum>last);last=sum;
                let peak=out.px.iter().map(|p|p>>24).max().unwrap();
                assert!(peak<=[62,64,80][level as usize],"isolated halo overwhelms letter edges at {scale}x");
                let before=out.px.clone();
                composite(&mut out,(0,120),(0,120),style,|_,_|0);
                assert_eq!(before,out.px,"blank glyphs may not emit a halo");
            }
        }
    }
}
