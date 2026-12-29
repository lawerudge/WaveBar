//! All positions are physical pixels. No Win32 messages, timers, style or page dependencies.
#[derive(Clone, Copy, Debug)]
pub(super) struct Metrics {
    pub w:i32, pub h:i32, pub pad:i32, pub row:i32, pub count:i32,
    // Preserve the original pointer lane and thumb thickness; compact lists
    // use a smaller visual gutter and move only the rail's track endpoints.
    pub gutter:i32, pub rail_gutter:i32, pub rail_pad:i32,
}
impl Metrics {
    pub fn content_h(self)->i32 {(self.h-2*self.pad).max(1)}
    pub fn max(self)->f64 {(self.count.saturating_mul(self.row)-self.content_h()).max(0) as f64}
    pub fn scrolling(self)->bool {self.max()>0.}
    pub fn right(self)->i32 {self.w-self.pad-if self.scrolling(){self.rail_gutter}else{0}}
    pub fn first(self,offset:f64)->i32 {(offset.round() as i32/self.row).clamp(0,self.count.saturating_sub(1).max(0))}
    pub fn y(self,i:i32,offset:f64)->i32 {self.pad+i*self.row-offset.round() as i32}
    pub fn hit(self,x:i32,y:i32,offset:f64)->Option<i32> {
        if x<self.pad||x>=self.right()||y<self.pad||y>=self.h-self.pad{return None}
        let i=(y-self.pad+offset.round() as i32)/self.row;
        (i>=0 && i<self.count).then_some(i)
    }
    pub fn thumb_len(self)->i32 {
        let v=self.content_h();let total=(self.row as f64*self.count as f64).max(1.);
        ((v as f64*v as f64/total).round() as i32).max(self.row.min(v/2)).clamp(1,v)
    }
    pub fn travel(self)->i32 {(self.h-2*self.rail_pad-self.thumb_len()).max(0)}
    pub fn thumb(self,offset:f64)->f64 {
        self.rail_pad as f64 + if self.max()>0. {self.travel() as f64*offset/self.max()} else {0.}
    }
    pub fn thumb_horizontal(self,pressure:f64)->(i32,i32){
        let w=((0.40+0.12*pressure)*self.gutter as f64).round().max(3.) as i32;
        (self.right()+(self.rail_gutter-w)/2,w)
    }
    pub fn thumb_box(self,x:i32,y:i32)->bool {
        self.scrolling()&&x>=self.right()&&x<(self.right()+self.gutter).min(self.w)&&y>=0&&y<self.h
    }
}
#[derive(Clone,Copy,Debug)]
pub(super) struct View { pub offset:f64, pub target:f64, pub grab:Option<f64>, pub pressure:f64 }
impl View {
    pub fn new(m:Metrics,first:i32)->Self {
        let x=(first as f64*m.row as f64).clamp(0.,m.max());
        Self{offset:x,target:x,grab:None,pressure:0.}
    }
    pub fn set(&mut self,m:Metrics,offset:f64) {
        self.offset=offset.clamp(0.,m.max());self.target=self.offset;
    }
    pub fn wheel(&mut self,m:Metrics,delta:f64,reduced:bool,lines:u32) {
        if self.grab.is_some()||delta==0. {return}
        if lines==0 {return}
        let amount=if lines==u32::MAX {m.content_h() as f64} else {(m.row as f64 * lines as f64).min(m.content_h() as f64)};
        let add=-delta*amount/120.;
        let pending=self.target-self.offset;
        let base=if pending*add<0. {self.offset}else{self.target};
        self.target=(base+add).clamp(0.,m.max());
        if reduced {self.offset=self.target}
    }
    /// Elapsed-time easing produces the same trajectory independently of the
    /// display frame rate. No rounding until the rows are placed in the DIB.
    pub fn advance(&mut self,dt:f64,reduced:bool) {
        let towards=|from:f64,to:f64,rate:f64,snap:f64|{
            if reduced {return to}
            let x=to+(from-to)*(-rate*dt.max(0.)).exp();
            if (to-x).abs()<snap {to}else{x}
        };
        self.offset=towards(self.offset,self.target,23.,0.035);
        self.pressure=towards(self.pressure,if self.grab.is_some(){1.}else{0.},25.,0.004);
    }
    pub fn moving(self)->bool {self.offset!=self.target || self.pressure!=if self.grab.is_some(){1.}else{0.}}
    pub fn begin(&mut self,m:Metrics,y:i32) {
        let current=m.thumb(self.offset);
        let d=y as f64-current;
        let wanted=if d>=0.&&d<m.thumb_len() as f64 {d}else{m.thumb_len() as f64/2.};
        let top=(y as f64-wanted).clamp(m.rail_pad as f64,(m.rail_pad+m.travel()) as f64);
        self.grab=Some(y as f64-top);
        self.drag(m,y);
    }
    pub fn drag(&mut self,m:Metrics,y:i32) {
        if let Some(g)=self.grab {
            let frac=(y as f64-g-m.rail_pad as f64)/(m.travel().max(1) as f64);
            self.set(m,m.max()*frac.clamp(0.,1.));
        }
    }
    pub fn ensure(&mut self,m:Metrics,index:i32) {
        if !(0..m.count).contains(&index){return}
        let y=index as f64*m.row as f64; let h=m.content_h() as f64;
        let new=if y<self.offset {y}else if y+m.row as f64>self.offset+h {y+m.row as f64-h}else{self.offset};
        self.set(m,new);
    }
}
