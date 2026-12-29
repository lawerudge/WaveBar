//! Coordinates are owner-client physical pixels. No cached screen coordinates or cursor fallback.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Box { pub x:i32,pub y:i32,pub w:i32,pub h:i32 }
impl Box {
    pub fn new(x:i32,y:i32,w:i32,h:i32)->Self{Self{x,y,w,h}}
    pub fn valid(self)->bool{self.w>0 && self.h>0}
}
#[derive(Clone, Copy, PartialEq, Eq,Debug)]
pub(super) enum Phase { Preparing, Confirm, Download, Verify, Handoff, Error, History }
impl Phase { pub fn full(self)->bool{matches!(self,Self::Confirm|Self::Error|Self::History)} }
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub(super) struct Geometry{pub frame:Box,pub notes:Box,pub cancel:Box,pub accept:Box,pub stacked:bool}
pub(super) fn geometry(v:Box,scale:f32,full:bool,action_width:i32)->Option<Geometry>{
    if !v.valid() || !(0.5..=4.0).contains(&scale){return None}
    let px=|n:i32|(n as f32*scale).round() as i32;
    let (width,height)=(v.w.saturating_sub(px(32)).min(px(if full{500}else{880})),v.h.saturating_sub(px(32)).min(px(if full{554}else{110})));
    if width<px(if full{270}else{280})||height<px(if full{350}else{96}){return None}
    let pad=px(if full{20}else{14}); let gap=px(8);
    let cancel_w=px(110);
    let stacked=full && width<2*pad+cancel_w+gap+action_width;
    let h=px(40);
    let ax=if stacked{pad}else{pad+cancel_w+gap};
    let accept=Box::new(ax,height-pad-h,width-ax-pad,h);
    let cancel=if !full{Box::new(width-pad-px(96),(height-h)/2,px(96),h)}
        else if stacked{Box::new(pad,accept.y-gap-h,width-2*pad,h)}else{Box::new(pad,accept.y,cancel_w,h)};
    let note_y=px(143);
    let notes=Box::new(pad,note_y,width-2*pad,cancel.y-px(70)-note_y);
    if full && notes.h<px(28){return None}
    let fx=v.x+(v.w-width).div_euclid(2);
    let fy=if full{v.y+(v.h-height).div_euclid(2)}else{
        // Footer is 82 DIP in the nominal settings layout; keep its actions reachable.
        (v.y+v.h-px(105)-height).max(v.y+px(16))
    };
    Some(Geometry{frame:Box::new(fx,fy,width,height),notes,cancel,accept,stacked})
}
// Do not present markup, terminal escapes, direction overrides, or arbitrarily long text as UI.
pub(super) fn safe_notes(input:&str)->String{
    let mut out=String::new();
    for ch in input.chars().take(8192) {
        if out.len()>=4096{break}
        if ch=='\n' {if !out.ends_with("\n\n"){out.push(ch)}}
        else if ch=='\t'{out.push(' ')}
        else if !ch.is_control() && !matches!(ch,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}') {out.push(ch)}
    }
    out.trim().replace("\n","\r\n")
}
pub(super) fn count(done:u64,total:u64)->Option<u8>{if total==0||done>total{None}else{Some((u128::from(done)*100/u128::from(total)) as u8)}}
#[cfg(test)] mod tests{use super::*;
 #[test] fn no_drift(){for s in [0.85,1.,1.25,1.5,2.]{let k=|n:i32|(n as f32*s).round() as i32;
 for &(w,h) in &[(1504,926),(700,540),(380,600),(520,410),(280,190)]{for x in [-3600,0,1580]{for y in [-1200,0,60]{let v=Box::new(x,y,k(w),k(h));
 let mut last=None;for phase in [Phase::Preparing,Phase::Download,Phase::Verify,Phase::Handoff] {
 let g=geometry(v,s,phase.full(),k(188));if let Some(g)=g{let r=g.frame;assert!(r.x>=v.x&&r.y>=v.y&&r.x+r.w<=v.x+v.w&&r.y+r.h<=v.y+v.h);if let Some(a)=last{assert_eq!(a,g)}last=Some(g);}
 } if let Some(g)=geometry(v,s,true,k(211)){assert!(g.notes.valid());assert!(g.notes.y+g.notes.h<=g.cancel.y); assert!(g.stacked||g.cancel.x+g.cancel.w<g.accept.x); assert!(g.cancel.y<=g.accept.y);}
 }}}}}
 #[test] fn spoof_and_overflow(){assert_eq!(safe_notes("a\u{202e}\0\r\nт"),"a\r\nт");assert!(safe_notes(&"x".repeat(9000)).len()<=4096);assert_eq!(count(u64::MAX,u64::MAX),Some(100));assert_eq!(count(1,0),None);assert_eq!(count(4,3),None);}
}
