//! One complete premultiplied BGRA image per frame; no scroll blits or partial
//! row damage. A bounded cache holds immutable row images, never viewport pixels.
use super::*;

// A no-op expansion in shipped builds. In the opt-in native timing test only,
// independently timestamp successful native submissions before the pump resumes.
#[cfg(not(test))]
macro_rules! probe_submit {($frame:expr,$session:expr,$call:expr) => {$call};}
#[cfg(test)]
macro_rules! probe_submit {($frame:expr,$session:expr,$call:expr) => {{
    let accepted=$call;
    if accepted { timing_probe::accepted($frame,$session); }
    accepted
}};}
#[cfg(test)]
pub(crate) mod timing_probe {
    use super::*;
    #[derive(Clone,Copy)]
    pub(crate) struct Accepted {pub list:HWND,pub start:Instant,pub phase:f64,pub at:Instant,pub rows:i32}
    thread_local!{static CAPTURE:RefCell<Option<Vec<Accepted>>>=const{RefCell::new(None)};}
    pub(crate) struct Capture;
    impl Drop for Capture{fn drop(&mut self){CAPTURE.with(|c|*c.borrow_mut()=None);}}
    pub(crate) fn begin()->Capture{CAPTURE.with(|c|{assert!(c.borrow().is_none());*c.borrow_mut()=Some(Vec::new());});Capture}
    pub(crate) fn frames(list:HWND,start:Instant)->Vec<Accepted>{
        CAPTURE.with(|c|c.borrow().as_ref().expect("native timing capture").iter().filter(|x|x.list==list&&x.start==start).copied().collect())
    }
    pub(super) unsafe fn accepted(frame:&Frames,s:Session){
        let at=Instant::now();
        CAPTURE.with(|buf|{
            let mut slot=buf.borrow_mut();let Some(v)=slot.as_mut() else{return};
            if !IsWindowVisible(s.list).as_bool(){return}
            let w=frame.target.w;let mut rows=0;
            for y in 0..frame.target.h {if (*frame.target.bits.add((y*w+w/2)as usize)>>24)>0{rows+=1;}}
            v.push(Accepted{list:s.list,start:s.start,phase:s.reveal,at,rows});
        });
    }
}

use std::collections::VecDeque;
const HIDE_PROFILE_RULE:u8=16;
struct Tile { index:i32, state:u8, surface:Surface }
pub(super) struct Frames {target:Surface, tiles:VecDeque<Tile>,key:Option<(i32,i32,i32,PaletteKey)>}
pub(super) fn edge_alpha(x:i32,y:i32,l:i32,t:i32,r:i32,b:i32,radius:f32)->u32 {
    if x<l||x>=r||y<t||y>=b{return 0}
    let radius=radius.min((r-l).min(b-t) as f32/2.);
    let dx=(radius-(x-l).min(r-1-x) as f32-0.5).max(0.);
    let dy=(radius-(y-t).min(b-1-y) as f32-0.5).max(0.);
    if dx==0.||dy==0. {return 255}
    ((radius+0.5-(dx*dx+dy*dy).sqrt()).clamp(0.,1.)*255.).round() as u32
}
fn premul(c:u32,a:u32)->u32 {
    if a==255{return c|0xff000000} if a==0{return 0}
    (a<<24)|((((c>>16&255)*a+127)/255)<<16)|((((c>>8&255)*a+127)/255)<<8)|(((c&255)*a+127)/255)
}
// C: anchor-edge reveal, no scaling or moving rows. The opening clock
// supplies eased spatial progress, and the 6-DIP feather is the only
// opacity ramp: rows already exposed stay at their final opacity.
// Mirror if the menu opens above.
fn reveal_span(m:Metrics)->f64 {m.h as f64+px(6.) as f64-1.}
pub(super) fn next_reveal_limit(m:Metrics,presented:f64)->f64 {
    let feather=px(6.) as f64;
    let height=presented*reveal_span(m);
    // Before the first half-alpha row, make the first meaningful frame
    // reveal no more than 4 DIP from the anchor. Account for rounding of
    // the feather: alpha >=128 begins at height-distance >= feather/2.
    let limit=if height<feather*0.5{feather*0.5+px(4.) as f64-0.5}
        else{height+m.h as f64*OPEN_MAX_HEIGHT_STEP};
    (limit/reveal_span(m)).clamp(presented,1.)
}
pub(super) fn reveal_alpha(m:Metrics,up:bool,t:f64,y:i32)->u32 {
    if y<0||y>=m.h||t<=0.{return 0}
    if t>=1.{return 255}
    let distance=(if up{m.h-1-y}else{y}) as f64;
    let feather_px=px(6.) as f64;
    let height=reveal_span(m)*t;
    let feather=((height-distance)/feather_px).clamp(0.,1.);
    (255.*feather).round() as u32
}
pub(super) fn coverage(s:Session,x:i32,y:i32)->u32 {
    let a=reveal_alpha(s.m,s.up,s.reveal,y);
    (a*edge_alpha(x,y,0,0,s.m.w,s.m.h,px(12.) as f32)+127)/255
}
pub(super) fn interactive(s:Session,x:i32,y:i32)->bool {coverage(s,x,y)>=128}
impl Frames {
    pub unsafe fn new(m:Metrics)->Option<Self> {
        Some(Self {target:Surface::new(m.w,m.h)?,tiles:VecDeque::new(),key:None})
    }
    unsafe fn tile(&mut self,s:Session,index:i32,state:u8,p:appearance::Palette)->Option<&Surface> {
        if let Some(pos)=self.tiles.iter().position(|t|t.index==index&&t.state==state){
            self.tiles.swap(0,pos);return self.tiles.front().map(|t|&t.surface)
        }
        let m=s.m;let w=(row_end(s)-m.pad).max(1);
        let row=Surface::new(w,m.row)?;let rc=RECT{left:0,top:0,right:w,bottom:m.row};
        let bg=surface_color(p);fill(row.dc,rc,bg);
        let selected=state&3==2;
        let active=state&3!=0;
        let tint=if selected{mix(bg,p.accent,0.115)}else if active{mix(bg,p.text,0.055)}else{bg};
        let pill=if s.profile||s.font{design::profile_pill(rc)}else{RECT{top:1,bottom:m.row-1,..rc}};
        if s.profile && state&HIDE_PROFILE_RULE==0{design::profile_separator(s.combo,row.dc,index as usize,rc,p);}
        if active{design::box_bg(row.dc,pill,tint,tint,px(8.));}
        let mut label=RECT{left:px(9.),right:w-px(9.),..rc};
        if inline_slot(s,index).is_some(){
            let action=inline_action::geometry(rc);
            action.paint(row.dc,tint,p,state);
            label.right=action.bounds.left-px(4.);
        }
        if selected {
            let n=px(15.);design::icon(row.dc,Icon::Check,label.right-n,(m.row-n)/2,n,p.accent);label.right-=n+px(5.);
        }
        let f=send(s.combo,WM_GETFONT,WPARAM(0),LPARAM(0));
        let old=SelectObject(row.dc,HGDIOBJ(f.0 as *mut c_void));
        SetBkMode(row.dc,TRANSPARENT);
        design::combo_row_label(s.combo,row.dc,index as usize,&combo_text(s.combo,index as usize),label,if selected{p.accent}else{p.text},p);
        SelectObject(row.dc,old);
        if self.tiles.len()>=64 {self.tiles.pop_back();}
        self.tiles.push_front(Tile{index,state,surface:row});
        self.tiles.front().map(|t|&t.surface)
    }
    pub unsafe fn compose(&mut self,s:Session,p:appearance::Palette) {
        let m=s.m;let bg=surface_color(p);
        let key=Some((row_end(s)-m.pad,m.row,m.pad,palette_key(p)));
        if key!=self.key {self.key=key;self.tiles.clear();}
        let dst=self.target.dc;
        fill(dst,RECT{left:0,top:0,right:m.w,bottom:m.h},bg);
        // Rows appear exactly once, never at the native listbox's old position.
        let inline_hot=s.cursor.and_then(|(x,y)|inline_hit(s,x,y));
        for i in m.first(s.view.offset)..m.count {
            let y=m.y(i,s.view.offset); if y>=m.h-m.pad{break}
            let start=y.max(m.pad);let end=(y+m.row).min(m.h-m.pad);
            if end<=start{continue}
            let mut state=if i==s.selected {2}else if Some(i)==s.hot{1}else{0};
            // Cache the shared edge by both rows, including hover leaving the previous row.
            if s.profile && profile_boundary_touches(i,s.selected,s.hot){state|=HIDE_PROFILE_RULE;}
            if let Some(slot)=inline_slot(s,i){
                if Some(slot)==inline_hot{state|=4;if Some(slot)==s.inline_down{state|=8;}}
                if s.cursor.is_none() && s.hot==Some(i){state|=inline_action::FOCUS;}
            }
            if let Some(tile)=self.tile(s,i,state,p) {
                let _=BitBlt(dst,m.pad,start,tile.w,end-start,Some(tile.dc),0,start-y,SRCCOPY);
            }
        }
        if m.scrolling() {
            let (x,w)=m.thumb_horizontal(s.view.pressure);
            let y=m.thumb(s.view.offset).round() as i32;
            let ink=mix(bg,p.accent,(0.6+0.4*s.view.pressure) as f32);
            design::box_bg(dst,RECT{left:x,top:y,right:x+w,bottom:y+m.thumb_len()},ink,ink,w/2);
        }
        let _=GdiFlush();
        let radius=px(12.) as f32;
        let out=std::slice::from_raw_parts_mut(self.target.bits,(m.w*m.h) as usize);
        // Keep the full native silhouette and text at their final coordinates.
        // Premultiply the reveal into the DIB itself; zero-alpha rows are
        // genuinely transparent and cannot become a rectangular hit surface.
        for y in 0..m.h {
            let a=reveal_alpha(m,s.up,s.reveal,y);
            let row=&mut out[(y*m.w) as usize..((y+1)*m.w) as usize];
            if a==0 {row.fill(0);continue}
            let curved=y<radius.ceil() as i32||m.h-1-y<radius.ceil() as i32;
            for (col,c) in row.iter_mut().enumerate() {
                let col=col as i32;
                let coverage=if curved && (col<radius.ceil() as i32||m.w-1-col<radius.ceil() as i32){
                    (a*edge_alpha(col,y,0,0,m.w,m.h,radius)+127)/255
                }else{a};
                *c=premul(*c,coverage);
            }
        }
    }
    #[cfg(test)]
    pub unsafe fn pixel(&self,x:i32,y:i32)->u32 {
        assert!(x>=0&&y>=0&&x<self.target.w&&y<self.target.h);
        *self.target.bits.add((y*self.target.w+x) as usize)
    }
    pub fn sized(&self,m:Metrics)->bool {self.target.w==m.w&&self.target.h==m.h}
    pub unsafe fn print(&self,dc:HDC) {
        let _=BitBlt(dc,0,0,self.target.w,self.target.h,Some(self.target.dc),0,0,SRCCOPY);
    }
    pub unsafe fn submit(&self,s:Session)->bool {
        let size=SIZE{cx:self.target.w,cy:self.target.h};let origin=POINT::default();
        let blend=BLENDFUNCTION{BlendOp:AC_SRC_OVER as u8,BlendFlags:0,
            SourceConstantAlpha:255,AlphaFormat:AC_SRC_ALPHA as u8};
        probe_submit!(self,s,UpdateLayeredWindow(s.list,None,None,Some(&size),Some(self.target.dc),Some(&origin),COLORREF(0),Some(&blend),ULW_ALPHA).is_ok())
    }
}
