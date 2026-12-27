//! One geometry and renderer for the approved X on personal presets and imported fonts.
use super::*;
pub(super) const FOCUS:u8=32;
#[derive(Clone,Copy)]
pub(super) struct Action{pub bounds:RECT,radius:i32,side:i32}
pub(super) fn geometry(row:RECT)->Action{
    let right=row.right-px(3.);
    let left=x_left(row.right).max(row.left);
    // Rows use 32 DIP for profiles, 33 for fonts. Use a fixed common height (centred
    // to the nearest pixel), so the small action does not grow with the larger row.
    let available=(row.bottom-row.top).min(px(ROW_DIP as f32))-2*px(2.);
    let height=px(28.).min(available).max(1);
    let top=row.top+(row.bottom-row.top-height)/2;
    let bounds=RECT{left,top,right,bottom:top+height};
    Action{bounds,radius:px(8.),side:px(13.).min(height).min((right-left).max(1))}
}
fn glyph_ink(p:appearance::Palette,state:u8)->Rgb{
    // Red is a hint for removal, not a row-wide warning. Keyboard-only focus
    // stays neutral; light and dark palettes get equally legible tints.
    if state&4!=0{
        let red=if p.light{(182,38,61)}else{(255,100,112)};
        mix(p.text,red,if state&8!=0{0.48}else{0.32})
    }else if state&FOCUS!=0{p.text}else{p.muted}
}
impl Action{
    pub(super) fn contains(self,x:i32,y:i32)->bool{
        let b=self.bounds;
        frame::edge_alpha(x,y,b.left,b.top,b.right,b.bottom,self.radius as f32)>=128
    }
    pub(super) unsafe fn paint(self,dc:HDC,tint:Rgb,p:appearance::Palette,state:u8){
        let b=self.bounds;
        if b.right<=b.left || b.bottom<=b.top{return}
        let focus=state&FOCUS!=0;
        let active=focus || state&4!=0;
        if active{
            let fill=mix(tint,p.text,if state&8!=0{0.14}else{0.09});
            design::box_bg(dc,b,fill,if focus{p.accent}else{fill},self.radius);
        }
        design::icon(dc,Icon::InlineRemove,b.left+(b.right-b.left-self.side)/2,
            b.top+(b.bottom-b.top-self.side)/2,self.side,glyph_ink(p,state));
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn inline_remove_reddens_only_the_hovered_glyph_with_good_contrast(){
        fn lum(c:Rgb)->f32{
            let l=|v:u8|{let v=f32::from(v)/255.;if v<=0.04045{v/12.92}else{((v+0.055)/1.055).powf(2.4)}};
            0.2126*l(c.0)+0.7152*l(c.1)+0.0722*l(c.2)
        }
        let redness=|c:Rgb|i32::from(c.0)-i32::from(c.1);
        for id in [1,2,3,5,7,8,9,10,11]{
            let p=appearance::palette(id);
            let bg=surface_color(p);
            for row in [1u8,2]{
                assert_eq!(glyph_ink(p,row),p.muted);
                assert_eq!(glyph_ink(p,row|FOCUS),p.text);
                let tint=if row==2{mix(bg,p.accent,0.115)}else{mix(bg,p.text,0.055)};
                let mut previous=redness(p.text);
                for (state,k) in [(row|4,0.09),(row|4|8,0.14)]{
                    let ink=glyph_ink(p,state);
                    assert!(redness(ink)>previous);
                    previous=redness(ink);
                    let fill=mix(tint,p.text,k);
                    let (a,b)=(lum(ink),lum(fill));
                    assert!((a.max(b)+0.05)/(a.min(b)+0.05)>=3.0,"palette {id}, state {state}");
                }
            }
        }
    }

    #[test]
    fn font_and_preset_have_identical_inset_hit_and_outline_at_fractional_scales(){
        let old=UI_SCALE.with(|v|v.get());
        for scale in [0.85,1.,1.25,1.5,1.75,2.]{
            UI_SCALE.with(|v|v.set(scale));
            let right=px(300.);let row=|h|RECT{left:0,top:0,right,bottom:px(h)};
            let a=geometry(row(32.));let b=geometry(row(33.));
            assert_eq!(a.radius,b.radius);assert_eq!(a.side,b.side);
            assert_eq!(a.bounds.left,b.bounds.left);assert_eq!(a.bounds.right,b.bounds.right);
            let ht=a.bounds.bottom-a.bounds.top;
            assert_eq!(ht,b.bounds.bottom-b.bounds.top);
            assert!(a.bounds.right<right && a.bounds.left<a.bounds.right);
            for (g,h) in [(a,32.),(b,33.)] {
                assert!(((g.bounds.top+g.bounds.bottom)-px(h)).abs()<=1);
                let pill=design::profile_pill(row(h));
                assert!(g.bounds.top>=pill.top && g.bounds.bottom<=pill.bottom);
                assert!(g.contains((g.bounds.left+g.bounds.right)/2,(g.bounds.top+g.bounds.bottom)/2));
                assert!(!g.contains(g.bounds.left,g.bounds.top));
                assert!(!g.contains(g.bounds.right,(g.bounds.top+g.bounds.bottom)/2));
                assert!(!g.contains(g.bounds.left+1,g.bounds.bottom));
            }
        }
        UI_SCALE.with(|v|v.set(old));
    }
}
