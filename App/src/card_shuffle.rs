//! Rounded shuffle silhouette matching the approved descending-curve example.
//! On/off keep the upper-left tail; Smart replaces it by a large four-point
//! sparkle. The chevrons meet only their long straight horizontal terminals.
use super::*;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::OnceLock;

// Keep the existing pulse scale and optical anchor.
const WIDTH: f32 = 23.5;
// Exact selected editor base scale and optical anchor (17.25,18) DIP.
const BASE_SCALE: f32 = 0.95;
const OPTICAL_X: f32 = -0.75 / BASE_SCALE;
const OPTICAL_Y: f32 = 0.;
fn icon_scale(dpi: f32, grow: i32) -> f32 {
    (BASE_SCALE * dpi + grow as f32 / WIDTH).max(0.25)
}
const STROKE: f32 = 2.30;
const LEFT: f32 = -10.40;
const TIP_X: f32 = 11.60;
const ROW: f32 = 5.55;
const BEND: f32 = ROW;
const HEAD_DY: f32 = 2.65;
const HEAD_BACK: f32 = TIP_X - HEAD_DY;
const CURVE_STEPS: usize = 32;
const SMART_CUT: usize = 16;
const INTERRUPT: usize = 11;
const STAR_X: f32 = -7.65;
const STAR_Y: f32 = -5.95;
const STAR_RADIUS: f32 = 4.70;
type Point = (f32, f32);

#[derive(Clone, Copy)]
struct Segment {
    a: Point,
    b: Point,
    v: Point,
    inv_len2: f32,
}
impl Segment {
    fn new(a: Point, b: Point) -> Self {
        let v = (b.0 - a.0, b.1 - a.1);
        Self { a, b, v, inv_len2: 1. / (v.0 * v.0 + v.1 * v.1).max(0.0001) }
    }
    fn distance2(self, x: f32, y: f32) -> f32 {
        let (x, y) = (x - self.a.0, y - self.a.1);
        let t = ((x * self.v.0 + y * self.v.1) * self.inv_len2).clamp(0., 1.);
        (x - t * self.v.0).powi(2) + (y - t * self.v.1).powi(2)
    }
}
fn cubic(path: &mut Vec<Segment>, points: [Point; 4], steps: usize) {
    let [a, b, c, d] = points;
    let mut last = a;
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let u = 1. - t;
        let next = (
            a.0*u*u*u + 3.*b.0*u*u*t + 3.*c.0*u*t*t + d.0*t*t*t,
            a.1*u*u*u + 3.*b.1*u*u*t + 3.*c.1*u*t*t + d.1*t*t*t,
        );
        path.push(Segment::new(last, next));
        last = next;
    }
}
struct Paths {
    down_bends: Vec<Segment>,
    side_bends: Vec<Segment>,
    left_bottom: Vec<Segment>,
    terminals: Vec<Segment>,
    heads: Vec<Segment>,
    upper_tail: Vec<Segment>,
    star: Vec<Segment>,
}
fn paths() -> &'static Paths {
    static PATH: OnceLock<Paths> = OnceLock::new();
    PATH.get_or_init(|| {
        // Two tangent quarter-turns, rather than a diagonal S. The first
        // changes horizontal-to-vertical; the second vertical-to-horizontal.
        // Generate the short opposite branches from exact reflected arcs.
        let mut upper = Vec::new();
        let mut lower = Vec::new();
        let point = |i:usize, first:bool| {
            let t=i as f32/CURVE_STEPS as f32*std::f32::consts::FRAC_PI_2;
            if first {
                (-BEND+BEND*t.sin(), -BEND*t.cos())
            } else {
                (BEND-BEND*t.cos(), BEND*t.sin())
            }
        };
        for i in 0..CURVE_STEPS {
            upper.push(Segment::new(point(i,true),point(i+1,true)));
            lower.push(Segment::new(point(i,false),point(i+1,false)));
        }
        let reflect = |s:&Segment| Segment::new((s.a.0,-s.a.1),(s.b.0,-s.b.1));
        let mut down_bends:Vec<Segment> = upper[SMART_CUT..].to_vec();
        down_bends.extend_from_slice(&lower);
        let mut side_bends:Vec<Segment> = upper[..INTERRUPT].iter().map(reflect).collect();
        side_bends.extend(lower[CURVE_STEPS-INTERRUPT..].iter().map(reflect));
        let left_bottom = vec![Segment::new((LEFT,ROW),(-BEND,ROW))];
        let mut upper_tail = vec![Segment::new((LEFT,-ROW),(-BEND,-ROW))];
        upper_tail.extend_from_slice(&upper[..SMART_CUT]);
        // Both right terminal centerlines are identical and horizontal.
        // The curve ends more than three DIP before the chevron's arm.
        let mut terminals = Vec::new();
        let mut heads = Vec::new();
        for y in [-ROW,ROW] {
            terminals.push(Segment::new((BEND,y),(TIP_X,y)));
            heads.push(Segment::new((HEAD_BACK,y-HEAD_DY),(TIP_X,y)));
            heads.push(Segment::new((TIP_X,y),(HEAD_BACK,y+HEAD_DY)));
        }

        // A rounded four-point silhouette. Two tangent-continuous Beziers per
        // quadrant give more body than a narrow astroid and smooth rounded tips.
        let mut star = Vec::new();
        for quadrant in 0..4 {
            let rotate = |(x, y): Point| {
                let (x, y) = match quadrant { 0 => (x,y), 1 => (-y,x), 2 => (-x,-y), _ => (y,-x) };
                (STAR_X + x * STAR_RADIUS, STAR_Y + y * STAR_RADIUS)
            };
            for piece in [
                [(0., -1.), (0.12, -1.), (0.07, -0.57), (0.30, -0.30)],
                [(0.30, -0.30), (0.57, -0.07), (1., -0.12), (1., 0.)],
            ] {
                cubic(&mut star, piece.map(rotate), 12);
            }
        }
        Paths { down_bends, side_bends, left_bottom, terminals, heads, upper_tail, star }
    })
}
fn stroke_distance(segments: &[Segment], x: f32, y: f32) -> f32 {
    STROKE / 2. - segments.iter().map(|s| s.distance2(x, y)).fold(f32::INFINITY, f32::min).sqrt()
}
fn bend_distance(p: &Paths, x:f32, y:f32) -> f32 {
    stroke_distance(&p.down_bends,x,y)
        .max(stroke_distance(&p.side_bends,x,y))
        .max(stroke_distance(&p.left_bottom,x,y))
}
fn terminal_distance(p:&Paths,x:f32,y:f32)->f32{
    stroke_distance(&p.terminals,x,y)
}
fn head_distance(p:&Paths,x:f32,y:f32)->f32{
    stroke_distance(&p.heads,x,y)
}
fn shared_distance(p:&Paths,x:f32,y:f32)->f32 {
    bend_distance(p,x,y).max(terminal_distance(p,x,y)).max(head_distance(p,x,y))
}
fn tail_distance(p:&Paths,x:f32,y:f32)->f32 {
    stroke_distance(&p.upper_tail,x,y)
}
fn star_distance(p: &Paths, x: f32, y: f32) -> f32 {
    let outside = (x - STAR_X).abs().max((y - STAR_Y).abs()) - STAR_RADIUS;
    if outside > 0. { return -outside; }
    let mut inside = false;
    let mut nearest = f32::INFINITY;
    for s in &p.star {
        let (ax, ay) = s.a;
        let (bx, by) = s.b;
        if (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax {
            inside = !inside;
        }
        nearest = nearest.min(s.distance2(x, y));
    }
    let nearest = nearest.sqrt();
    if inside { nearest } else { -nearest }
}
// Integrate area only at the edge; full interior/exterior pixels are exact.
// This removes the jagged nearest-pixel outline and prevents dark seams.
fn coverage(x: f32, y: f32, scale: f32, signed: impl Fn(f32, f32) -> f32) -> u8 {
    let d = signed(x, y) * scale;
    if d >= std::f32::consts::FRAC_1_SQRT_2 { return 255; }
    if d <= -std::f32::consts::FRAC_1_SQRT_2 { return 0; }
    let mut count = 0u32;
    for j in 0..4 {
        for i in 0..4 {
            let sx = x + (i as f32 * 0.25 - 0.375) / scale;
            let sy = y + (j as f32 * 0.25 - 0.375) / scale;
            count += u32::from(signed(sx, sy) >= 0.);
        }
    }
    ((count * 255 + 8) / 16) as u8
}
fn pixel(x: f32, y: f32, scale: f32) -> (u8, u8) {
    let margin = 0.707107 / scale;
    if x < -12.5 - margin || x > 12.9 + margin || y.abs() > 11.0 + margin {
        return (0, 0);
    }
    let p = paths();
    let shared = coverage(x, y, scale, |x, y| shared_distance(p, x, y));
    // Only the upper-left disconnected branch changes. Because the branch,
    // sparkle and shared arrows have separate coverage, the shared pixels
    // are not redrawn/recentered when Smart Shuffle turns on.
    if x >= margin || y >= margin {
        return (shared, shared);
    }
    let tail = coverage(x, y, scale, |x, y| tail_distance(p, x, y));
    let star = coverage(x, y, scale, |x, y| star_distance(p, x, y));
    (shared.max(tail), shared.max(star))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct MaskKey { w: i32, h: i32, dpi_bits: u32, grow: i32 }
struct Masks { key: MaskKey, normal: Vec<u8>, smart: Vec<u8> }
impl Masks {
    fn new(key: MaskKey, scale: f32) -> Self {
        let mut normal = Vec::with_capacity((key.w * key.h) as usize);
        let mut smart = Vec::with_capacity(normal.capacity());
        let cx = key.w as f32 / 2. + OPTICAL_X * scale;
        let cy = key.h as f32 / 2. + OPTICAL_Y * scale;
        for y in 0..key.h {
            for x in 0..key.w {
                let (a, b) = pixel((x as f32 + 0.5 - cx)/scale, (y as f32 + 0.5 - cy)/scale, scale);
                normal.push(a);
                smart.push(b);
            }
        }
        Self { key, normal, smart }
    }
}
thread_local! {
    // Cache colorless masks for hover/pulse frames on the UI thread, bounded
    // to 12 normal-sized button frames (at most 384 KiB). Never cache buffers,
    // user state, track details or theme colors.
    static MASKS: RefCell<VecDeque<Masks>> = const { RefCell::new(VecDeque::new()) };
}
pub(super) fn smart_visible(snap: &media::Snapshot) -> bool {
    snap.has_session && snap.shuffle_session != 0 && snap.shuffle == Some(true)
        && snap.shuffle_smart && crate::dynamics::player_key(&snap.source) == "spotify"
}
pub(super) fn draw(b: &mut Buf, rect: Area, dpi: f32, grow: i32, smart: bool, color: Rgb) {
    let (x, y, w, h) = rect;
    if w < 1 || h < 1 || !dpi.is_finite() || dpi <= 0. { return; }
    let scale = icon_scale(dpi, grow);
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = x.saturating_add(w).min(b.w);
    let y1 = y.saturating_add(h).min(b.h);
    if x0 >= x1 || y0 >= y1 { return; }

    if w > 128 || h > 128 {
        // Unusual large renders: do not grow the interactive cache. Retain the
        // same fixed geometry and cover only the visible clipped destination.
        let cx = x as f32 + w as f32/2. + OPTICAL_X * scale;
        let cy = y as f32 + h as f32/2. + OPTICAL_Y * scale;
        for yy in y0..y1 {
            for xx in x0..x1 {
                let (a, s) = pixel((xx as f32+0.5-cx)/scale, (yy as f32+0.5-cy)/scale, scale);
                let a = if smart { s } else { a };
                if a != 0 { over(&mut b.px[(yy*b.w+xx) as usize], color, a as u32); }
            }
        }
        return;
    }
    let key = MaskKey { w, h, dpi_bits: dpi.to_bits(), grow };
    MASKS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(i) = cache.iter().position(|m| m.key == key) {
            if i != 0 {
                let item = cache.remove(i).expect("mask index");
                cache.push_front(item);
            }
        } else {
            if cache.len() == 12 { cache.pop_back(); }
            cache.push_front(Masks::new(key, scale));
        }
        let masks = &cache[0];
        let mask = if smart { &masks.smart } else { &masks.normal };
        for yy in y0..y1 {
            for xx in x0..x1 {
                let offset = ((yy-y)*w+xx-x) as usize;
                let a = mask[offset];
                if a != 0 { over(&mut b.px[(yy*b.w+xx) as usize], color, a as u32); }
            }
        }
    });
}


// Smart only: preserve the 5.3 GDI glyph everywhere outside a small backing
// cut around the original 5.5 sparkle. Do not shift, resize or resample GDI ink.
pub(super) fn legacy_smart_mask(w:i32,h:i32,dpi:f32,grow:i32,size:i32,glyph:&str)->std::rc::Rc<[u8]> {
    type Key = (i32,i32,u32,i32,i32);
    thread_local! { static HYBRIDS: RefCell<VecDeque<(Key,std::rc::Rc<[u8]>)>>=const{RefCell::new(VecDeque::new())}; }
    let key=(w,h,dpi.to_bits(),grow,size);
    if let Some(a)=HYBRIDS.with(|v|v.borrow().iter().find(|r|r.0==key).map(|r|r.1.clone())) {return a;}
    let font=make_font(size,400,icon_face());
    let mut ink=caption_mask(font,glyph,w,h,DT_CENTER|DT_SINGLELINE|DT_VCENTER).to_vec();
    del_font(font);
    let s=icon_scale(dpi,grow); let cx=w as f32/2.+OPTICAL_X*s; let cy=h as f32/2.+OPTICAL_Y*s;
    let p=paths();
    for y in 0..h { for x in 0..w {
        let u=(x as f32+0.5-cx)/s; let v=(y as f32+0.5-cy)/s;
        let clearance=STAR_RADIUS+1.2;
        if (u-STAR_X).abs().max((v-STAR_Y).abs())>clearance+0.71/s {continue;}
        let keep=coverage(u,v,s,|i,j|(i-STAR_X).hypot(j-STAR_Y)-clearance);
        let star=coverage(u,v,s,|i,j|star_distance(p,i,j));
        let at=(y*w+x) as usize;
        ink[at]=(((ink[at] as u32*keep as u32+127)/255) as u8).max(star);
    }}
    let ink:std::rc::Rc<[u8]>=ink.into();
    if w<=128 && h<=128 { HYBRIDS.with(|v|{let mut q=v.borrow_mut(); if q.len()>=12{q.pop_front();} q.push_back((key,ink.clone()));}); }
    ink
}
pub(super) fn draw_legacy_smart(b:&mut Buf,rect:Area,dpi:f32,grow:i32,size:i32,glyph:&str,color:Rgb) {
    let(x,y,w,h)=rect;
    if w>0 && h>0 { b.text(&legacy_smart_mask(w,h,dpi,grow,size,glyph),w,h,x,y,color,255); }
}

#[cfg(test)]
#[test]
fn legacy_hybrid_keeps_original_53_arrows_and_exact_55_sparkle() {
    let mut frames=0;
    for dpi in [1_f32,1.25,1.5,1.75,2.] { for pulse in [0_f32,0.2,0.4,0.6,0.8,1.] {
        let w=(36.*dpi).round() as i32;
        let grow=(2.*dpi*pulse).round() as i32;
        let size=(18.*dpi).round() as i32+grow;
        let f=make_font(size,400,icon_face());
        let arrows=caption_mask(f,"\u{E8B1}",w,w,DT_CENTER|DT_SINGLELINE|DT_VCENTER);
        del_font(f);
        let hybrid=legacy_smart_mask(w,w,dpi,grow,size,"\u{E8B1}");
        let s=icon_scale(dpi,grow);let cx=w as f32/2.+OPTICAL_X*s;let cy=w as f32/2.+OPTICAL_Y*s;
        let mut star_pixels=0;let mut same_arrow_pixels=0;
        for y in 0..w {for x in 0..w {
            let at=(y*w+x) as usize;
            let u=(x as f32+0.5-cx)/s;let v=(y as f32+0.5-cy)/s;
            let star=coverage(u,v,s,|i,j|star_distance(paths(),i,j));
            let dist=(u-STAR_X).hypot(v-STAR_Y);
            if star>0 {assert_eq!(hybrid[at],star);assert_eq!(pixel(u,v,s).1,star);star_pixels+=1;}
            if dist>STAR_RADIUS+1.2+0.72/s {assert_eq!(arrows[at],hybrid[at]);if arrows[at]>0{same_arrow_pixels+=1;}}
            if x==0||x+1==w||y==0||y+1==w {assert_eq!(hybrid[at],0);}
        }}
        assert!(star_pixels>=14 && same_arrow_pixels>=27);
        frames+=1;
    }}
    assert_eq!(frames,30);
}

// Exact released 5.5 rendering: all path/raster definitions unchanged;
// only the original scale and optical offset are restored for comparison.
#[cfg(test)]
pub(super) fn draw_released_for_test(b: &mut Buf, rect: Area, dpi: f32, grow: i32, smart: bool, color: Rgb) {
    let (x,y,w,h)=rect;
    let scale=(dpi+grow as f32/WIDTH).max(0.25);
    let cx=w as f32/2.-0.75*scale;
    let cy=h as f32/2.;
    for yy in 0..h { for xx in 0..w {
        let (a,s)=pixel((xx as f32+0.5-cx)/scale,(yy as f32+0.5-cy)/scale,scale);
        let a=if smart{s}else{a};
        if a!=0 {over(&mut b.px[((y+yy)*b.w+x+xx) as usize],color,a as u32);}
    }}
}

#[cfg(test)]
mod tests {
    use super::*;
    // Independent coordinate oracle: rounded numbers exported by the owner's
    // JSON in 36 DIP tile coordinates, never derived from Paths or constants.
    #[test]
    fn selected_editor_geometry_matches_exported_absolute_paths_and_pulse_masks() {
        let p=paths();
        const NORMAL:[Point;67]=[(7.37,12.7275),(11.9775,12.7275),(12.236209,12.733851),(12.494295,12.752889),(12.751136,12.784567),(13.006114,12.82881),(13.258613,12.88551),(13.508026,12.954532),(13.753752,13.035709),(13.995198,13.128845),(14.231784,13.233716),(14.462939,13.35007),(14.688107,13.477626),(14.906744,13.616076),(15.118325,13.765088),(15.322339,13.924302),(15.518295,14.093335),(15.705721,14.271779),(15.884165,14.459205),(16.053198,14.655161),(16.212412,14.859175),(16.361424,15.070756),(16.499874,15.289393),(16.62743,15.514561),(16.743784,15.745716),(16.848655,15.982302),(16.941791,16.223748),(17.022968,16.469474),(17.09199,16.718887),(17.14869,16.971386),(17.192933,17.226364),(17.224611,17.483205),(17.243649,17.741291),(17.25,18.),(17.256351,18.258709),(17.275389,18.516795),(17.307067,18.773636),(17.35131,19.028614),(17.40801,19.281113),(17.477032,19.530526),(17.558209,19.776252),(17.651345,20.017698),(17.756216,20.254284),(17.87257,20.485439),(18.000126,20.710607),(18.138576,20.929244),(18.287588,21.140825),(18.446802,21.344839),(18.615835,21.540795),(18.794279,21.728221),(18.981705,21.906665),(19.177661,22.075698),(19.381675,22.234912),(19.593256,22.383924),(19.811893,22.522374),(20.037061,22.64993),(20.268216,22.766284),(20.504802,22.871155),(20.746248,22.964291),(20.991974,23.045468),(21.241387,23.11449),(21.493886,23.17119),(21.748864,23.215433),(22.005705,23.247111),(22.263791,23.266149),(22.5225,23.2725),(28.27,23.2725)];
        const SMART:[Point;50]=[(15.705721,14.271779),(15.884165,14.459205),(16.053198,14.655161),(16.212412,14.859175),(16.361424,15.070756),(16.499874,15.289393),(16.62743,15.514561),(16.743784,15.745716),(16.848655,15.982302),(16.941791,16.223748),(17.022968,16.469474),(17.09199,16.718887),(17.14869,16.971386),(17.192933,17.226364),(17.224611,17.483205),(17.243649,17.741291),(17.25,18.),(17.256351,18.258709),(17.275389,18.516795),(17.307067,18.773636),(17.35131,19.028614),(17.40801,19.281113),(17.477032,19.530526),(17.558209,19.776252),(17.651345,20.017698),(17.756216,20.254284),(17.87257,20.485439),(18.000126,20.710607),(18.138576,20.929244),(18.287588,21.140825),(18.446802,21.344839),(18.615835,21.540795),(18.794279,21.728221),(18.981705,21.906665),(19.177661,22.075698),(19.381675,22.234912),(19.593256,22.383924),(19.811893,22.522374),(20.037061,22.64993),(20.268216,22.766284),(20.504802,22.871155),(20.746248,22.964291),(20.991974,23.045468),(21.241387,23.11449),(21.493886,23.17119),(21.748864,23.215433),(22.005705,23.247111),(22.263791,23.266149),(22.5225,23.2725),(28.27,23.2725)];
        const LOWER_LEFT:[Point;13]=[(7.37,23.2725),(11.9775,23.2725),(12.236209,23.266149),(12.494295,23.247111),(12.751136,23.215433),(13.006114,23.17119),(13.258613,23.11449),(13.508026,23.045468),(13.753752,22.964291),(13.995198,22.871155),(14.231784,22.766284),(14.462939,22.64993),(14.688107,22.522374)];
        const UPPER_RIGHT:[Point;13]=[(19.811893,13.477626),(20.037061,13.35007),(20.268216,13.233716),(20.504802,13.128845),(20.746248,13.035709),(20.991974,12.954532),(21.241387,12.88551),(21.493886,12.82881),(21.748864,12.784567),(22.005705,12.752889),(22.263791,12.733851),(22.5225,12.7275),(28.27,12.7275)];
        const HEADS:[[Point;3];2]=[[(25.7525,10.21),(28.27,12.7275),(25.7525,15.245)],[(25.7525,20.755),(28.27,23.2725),(25.7525,25.79)]];
        const CUBICS:[[Point;4];8]=[[(9.9825,7.8825),(10.5183,7.8825),(10.29505,9.80245),(11.322,11.008)],[(11.322,11.008),(12.52755,12.03495),(14.4475,11.8117),(14.4475,12.3475)],[(14.4475,12.3475),(14.4475,12.8833),(12.52755,12.66005),(11.322,13.687)],[(11.322,13.687),(10.29505,14.89255),(10.5183,16.8125),(9.9825,16.8125)],[(9.9825,16.8125),(9.4467,16.8125),(9.66995,14.89255),(8.643,13.687)],[(8.643,13.687),(7.43745,12.66005),(5.5175,12.8833),(5.5175,12.3475)],[(5.5175,12.3475),(5.5175,11.8117),(7.43745,12.03495),(8.643,11.008)],[(8.643,11.008),(9.66995,9.80245),(9.4467,7.8825),(9.9825,7.8825)]];
        let abs=|(x,y):Point| (18.+OPTICAL_X*BASE_SCALE+x*BASE_SCALE,18.+OPTICAL_Y*BASE_SCALE+y*BASE_SCALE);
        let near=|actual:Point,expected:Point| {
            let actual=abs(actual);
            assert!((actual.0-expected.0).abs()<0.00002 && (actual.1-expected.1).abs()<0.00002,
                "{actual:?} != exported {expected:?}");
        };
        let verify=|segments:Vec<Segment>, points:&[Point]| {
            assert_eq!(segments.len()+1,points.len());
            for (i,s) in segments.iter().enumerate(){near(s.a,points[i]);near(s.b,points[i+1]);}
        };
        let normal=p.upper_tail.iter().chain(&p.down_bends).chain(&p.terminals[1..]).copied().collect();
        let smart=p.down_bends.iter().chain(&p.terminals[1..]).copied().collect();
        verify(normal,&NORMAL);
        verify(smart,&SMART);
        verify(p.left_bottom.iter().chain(&p.side_bends[..INTERRUPT]).copied().collect(),&LOWER_LEFT);
        verify(p.side_bends[INTERRUPT..].iter().chain(&p.terminals[..1]).copied().collect(),&UPPER_RIGHT);
        for (i,head) in HEADS.iter().enumerate() {verify(p.heads[i*2..i*2+2].to_vec(),head);}
        assert_eq!(p.star.len(),96);
        // Compare every vertex with the cubic directly exported to absolute DIP.
        for (i,s) in p.star.iter().enumerate() {
            let c=CUBICS[i/12]; let t=(i%12+1) as f32/12.; let u=1.-t;
            let eval=|axis:usize| {
                let [a,b,c,d]=c.map(|p|if axis==0{p.0}else{p.1});
                a*u*u*u+3.*b*u*u*t+3.*c*u*t*t+d*t*t*t
            };
            near(s.b,(eval(0),eval(1)));
        }
        assert!((STROKE*BASE_SCALE-2.185).abs()<0.000001);
        assert!((18.+OPTICAL_X*BASE_SCALE-17.25).abs()<0.00001);
        assert!((18.+OPTICAL_Y*BASE_SCALE-18.).abs()<0.00001);
        // Export actual alpha from the native path for independent SVG/WPF golden.
        for side in [36,45,54,63,72] {
            let dpi=side as f32/36.;
            for grow in -1..=4 {
                let key=MaskKey{w:side,h:side,dpi_bits:dpi.to_bits(),grow};
                let masks=Masks::new(key,icon_scale(dpi,grow));
                if let Some(dir)=std::env::var_os("WAVEBAR_QA_COPY_GOLDEN") {
                    let dir=std::path::PathBuf::from(dir);
                    let dpi=(dpi*100.) as u32;
                    std::fs::write(dir.join(format!("candidate-shuffle-{dpi}-{grow}-normal.raw")),&masks.normal).unwrap();
                    std::fs::write(dir.join(format!("candidate-shuffle-{dpi}-{grow}-smart.raw")),&masks.smart).unwrap();
                }
            }
        }
    }


    #[test]
    fn smart_visible_requires_an_active_guarded_spotify_snapshot() {
        let mut s=media::Snapshot {has_session:true,shuffle_session:1,source:"Spotify.exe".into(),shuffle:Some(true),..Default::default()};
        assert!(!smart_visible(&s)); // native bool is not evidence
        s.shuffle_smart=true; assert!(smart_visible(&s));
        s.has_session=false; assert!(!smart_visible(&s));
        s.has_session=true; s.shuffle_session=0; assert!(!smart_visible(&s));
        s.shuffle_session=1; s.shuffle=Some(false); assert!(!smart_visible(&s));
        s.shuffle=None; assert!(!smart_visible(&s));
        s.shuffle=Some(true);
        for source in ["AppleMusic.exe","YandexMusic.exe","chrome.exe","FakeSpotify.exe"] {
            s.source=source.into(); assert!(!smart_visible(&s));
        }
    }
    #[test]
    fn ref_silhouette_replaces_only_the_upper_left_sector_at_five_dpis_and_pulses() {
        for side in [36,45,54,63,72] {
            let dpi=side as f32/36.;
            let n=side+16;
            for grow in [-1,0,1,2,3,4] {
                let mut normal=Buf::new(n,n,0);
                let mut smart=normal.clone();
                draw(&mut normal,(8,8,side,side),dpi,grow,false,(100,240,190));
                draw(&mut smart,(8,8,side,side),dpi,grow,true,(100,240,190));
                let mut gained=0;let mut removed=0;let mut edges=0;let mut solid=0;
                for yy in 0..n { for xx in 0..n {
                    let i=(yy*n+xx) as usize;
                    let a=normal.px[i]>>24; let b=smart.px[i]>>24;
                    if yy<8 || xx<8 || yy>=8+side || xx>=8+side { assert_eq!(a|b,0,"clip"); }
                    if a!=b {
                        assert!(xx<8+side/2 && yy<8+side/2+1,"changed outside upper-left: {side}/{grow} {xx},{yy}");
                        gained+=usize::from(b>a); removed+=usize::from(a>b);
                    }
                    edges+=usize::from(b>0&&b<255); solid+=usize::from(b==255);
                }}
                assert!(gained>10 && removed>3 && solid>20 && edges>20, "recognition/AA {side}/{grow}: {gained}/{removed}/{solid}/{edges}");
            }
        }
    }
    #[test]
    fn sparkle_has_clear_gap_and_raster_stays_within_rounded_tile() {
        let p=paths();
        for side in [36,45,54,63,72] { for grow in [-1,0,1,2,3,4] {
            let scale=icon_scale(side as f32/36.,grow);
            let cx=side as f32/2.+OPTICAL_X*scale;
            let cy=side as f32/2.;
            let mut star_area=0u32;
            for y in 0..side { for x in 0..side {
                let px=(x as f32+0.5-cx)/scale;
                let py=(y as f32+0.5-cy)/scale;
                let (a,b)=pixel(px,py,scale);
                let star=coverage(px,py,scale,|x,y|star_distance(p,x,y));
                let common=coverage(px,py,scale,|x,y|shared_distance(p,x,y));
                assert!(star==0 || common==0, "star/arrow contact {side}/{grow} {x},{y}");
                star_area+=star as u32;
                if a|b != 0 {
                    let r=10.*side as f32/36.;
                    let dx=(r-(x as f32+0.5)).max((x as f32+0.5)-(side as f32-r)).max(0.);
                    let dy=(r-(y as f32+0.5)).max((y as f32+0.5)-(side as f32-r)).max(0.);
                    assert!(dx.hypot(dy)<=r-0.35,"clipped by rounded tile {side}/{grow} {x},{y}");
                }
            }}
            assert!(star_area>15*255, "star must be visibly larger than A2 {side}/{grow}");
        }}
    }
    #[test]
    fn mirrored_right_arrow_bends_and_tips_are_pixel_identical() {
        for side in [36,45,54,63,72] { for grow in [-1,0,1,2,3,4] {
            let scale=icon_scale(side as f32/36.,grow);
            let cx=side as f32/2.+OPTICAL_X*scale;
            let cy=side as f32/2.;
            for y in 0..side { for x in 0..side {
                let px=(x as f32+0.5-cx)/scale;
                if px < 4.5 { continue; }
                let py=(y as f32+0.5-cy)/scale;
                let (a,b)=pixel(px,py,scale);
                let (c,d)=pixel(px,-py,scale);
                assert_eq!((a,b),(c,d),"right mirror {side}/{grow} {px},{py}");
            }}
        }}
    }
    #[test]
    fn heads_connect_to_straight_terminal_not_curved_bends() {
        let p=paths();
        assert_eq!(p.terminals.len(),2);
        for t in &p.terminals {
            assert_eq!(t.a.1,t.b.1);
            assert!(t.b.0-t.a.0>=6.);
        }
        for side in [36,45,54,63,72] { for grow in [-1,0,1,2,3,4] {
            let scale=icon_scale(side as f32/36.,grow);
            let cx=side as f32/2.+OPTICAL_X*scale;
            let cy=side as f32/2.;
            let mut merged=[0,0];
            for y in 0..side { for x in 0..side {
                let px=(x as f32+0.5-cx)/scale; let py=(y as f32+0.5-cy)/scale;
                let bend=coverage(px,py,scale,|x,y|bend_distance(p,x,y));
                let head=coverage(px,py,scale,|x,y|head_distance(p,x,y));
                let terminal=coverage(px,py,scale,|x,y|terminal_distance(p,x,y));
                assert!(bend==0 || head==0,"head touches a curve at {side}/{grow} {x},{y}: {bend}/{head}");
                if head>0 && terminal>0 {merged[usize::from(py>=0.)]+=1;}
                let main=coverage(px,py,scale,|x,y|stroke_distance(&p.down_bends,x,y));
                let other=coverage(px,py,scale,|x,y|stroke_distance(&p.side_bends,x,y));
                let prefix=coverage(px,py,scale,|x,y|tail_distance(p,x,y));
                assert!(other==0 || (main==0&&prefix==0),"crossing gap vanished {side}/{grow} {x},{y}");
            }}
            assert!(merged[0]>2 && merged[1]>2,"head must meet straight terminal {side}/{grow}: {merged:?}");
        }}
    }
    #[test]
    fn cached_masks_keep_colors_state_and_crop_independent() {
        let mut full=Buf::new(72,72,0); let mut second=full.clone();
        let mut smart=full.clone(); let mut crop=Buf::new(40,40,0);
        draw(&mut full,(0,0,72,72),2.,0,false,(240,220,200));
        draw(&mut smart,(0,0,72,72),2.,0,true,(32,217,162));
        draw(&mut second,(0,0,72,72),2.,0,false,(32,217,162));
        draw(&mut crop,(-16,-16,72,72),2.,0,true,(32,217,162));
        assert_ne!(full.px,second.px);
        assert!(full.px.iter().zip(&second.px).all(|(a,b)|a>>24==b>>24));
        for y in 0..40 { for x in 0..40 {
            assert_eq!(crop.px[(y*40+x) as usize],smart.px[((y+16)*72+x+16) as usize]);
        }}
        MASKS.with(|m| assert!(m.borrow().len()<=12));
    }
}

