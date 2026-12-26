//! One moving highlight spans three or four native buttons. The native controls keep
//! their hit boxes, keyboard behavior and click notifications; all siblings
//! paint the same clock sample in the coordinate system of the whole row.
use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, TrackMouseEvent, TRACKMOUSEEVENT, TME_LEAVE, VK_SPACE,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

pub(super) const TIMER: usize = 0x5758;
const MOUSE_LEAVE: u32 = 0x02a3; // WM_MOUSELEAVE, sent by TrackMouseEvent.
const TRAVEL: f32 = 29.;
const TOUCH: f32 = 42.;

// Closed-form critically damped response. A new target inherits both position
// and velocity; missed frames never enqueue steps or restart the curve. With a
// constant rate and bounded targets its response to any input stays in bounds.
#[derive(Clone, Copy)]
struct Follow {
    from: f32,
    speed: f32,
    goal: f32,
    start: Instant,
}

impl Follow {
    fn still(value: f32, now: Instant) -> Self {
        Self { from: value, speed: 0., goal: value, start: now }
    }

    fn state(self, now: Instant, rate: f32) -> (f32, f32) {
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        let delta = self.from - self.goal;
        if (delta == 0. && self.speed == 0.) || t * rate >= 12. {
            return (self.goal, 0.);
        }
        let b = self.speed + rate * delta;
        let decay = (-rate * t).exp();
        let offset = (delta + b * t) * decay;
        let speed = (self.speed - rate * b * t) * decay;
        if offset.abs() < 0.0007 && speed.abs() < 0.025 {
            (self.goal, 0.)
        } else {
            (self.goal + offset, speed)
        }
    }

    fn aim(&mut self, goal: f32, now: Instant, rate: f32, animated: bool) {
        if !animated {
            *self = Self::still(goal, now);
        } else if goal != self.goal {
            let (from, speed) = self.state(now, rate);
            *self = Self { from, speed, goal, start: now };
        }
    }

    fn sample(self, now: Instant, rate: f32, running: &mut bool) -> f32 {
        let (value, speed) = self.state(now, rate);
        *running |= value != self.goal || speed != 0.;
        value
    }
}

#[derive(Clone, Copy)]
struct Visual {
    position: f32,
    pressure: f32,
    hover: [f32; 4],
}

impl Visual {
    fn weight(self, index: usize) -> f32 {
        (1. - (self.position - index as f32).abs()).clamp(0., 1.)
    }

    fn dirty(self, next: Self, i: usize) -> bool {
        self.hover[i] != next.hover[i] || ((self.position != next.position
            || self.pressure != next.pressure) && (self.weight(i) > 0. || next.weight(i) > 0.))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Segment {
    slide: Follow,
    pressure: Follow,
    warmth: [Follow; 4],
    held: Option<usize>,
    hovered: Option<usize>,
    view: Visual,
}

impl Segment {
    fn new(index: usize, now: Instant) -> Self {
        let still = Follow::still(0., now);
        Self {
            slide: Follow::still(index as f32, now), pressure: still, warmth: [still; 4],
            held: None, hovered: None,
            view: Visual { position: index as f32, pressure: 0., hover: [0.; 4] },
        }
    }

    fn select(&mut self, index: usize, held: Option<usize>, now: Instant, animated: bool) {
        self.held = held;
        self.slide.aim(held.unwrap_or(index) as f32, now, TRAVEL, animated);
        self.pressure.aim(u8::from(held.is_some()) as f32, now, TOUCH, animated);
    }

    fn hover(&mut self, index: Option<usize>, now: Instant, animated: bool) {
        self.hovered = index;
        for (i, fade) in self.warmth.iter_mut().enumerate() {
            fade.aim(u8::from(index == Some(i)) as f32, now, TOUCH, animated);
        }
    }

    // Only the frame callback publishes a sample, never the individual paint
    // callbacks. This also keeps the previous state available for invalidation.
    fn sample(&mut self, now: Instant) -> bool {
        let mut running = false;
        self.view = Visual {
            position: self.slide.sample(now, TRAVEL, &mut running),
            pressure: self.pressure.sample(now, TOUCH, &mut running),
            hover: self.warmth.map(|fade| fade.sample(now, TOUCH, &mut running)),
        };
        running
    }
}

pub(super) fn widget_page(page:u32)->bool{page==0||page==CARD}

// Read the OS preference at an interaction boundary, not on each paint.
fn motion_enabled() -> bool {
    unsafe {
        let mut enabled = windows::core::BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0,
            Some((&mut enabled as *mut windows::core::BOOL).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        enabled.as_bool()
    }
}

impl Binding {
    fn selected_index(&self) -> Option<usize> {
        self.choices.iter().position(|&(_, value)| value == self.value)
    }

    pub(super) fn sync_segment(&mut self) {
        if !matches!(self.field, Field::Shape | Field::LaneFraction) || !(3..=4).contains(&self.choices.len()) {
            return;
        }
        let Some(index) = self.selected_index() else { return };
        let now = Instant::now();
        if let Some(s) = self.segment.as_mut() {
            if s.slide.goal != s.held.unwrap_or(index) as f32 {
                s.select(index, s.held, now, motion_enabled());
                animate(self.hwnd, TIMER);
            }
        } else {
            self.segment = Some(Segment::new(index, now));
            for &(hwnd, _) in &self.choices {
                unsafe { let _ = SetWindowSubclass(hwnd, Some(pointer_proc), TIMER, 0); }
            }
        }
    }
}

// Visual state only. The native BUTTON still decides whether to activate.
unsafe fn change(hwnd: HWND, f: impl FnOnce(&mut Segment, usize, usize) -> bool) -> bool {
    let id=GetDlgCtrlID(hwnd);
    let id=id-CHOICE_START;
    if !(0..4000).contains(&id) { return false; }
    PANEL.with(|state| {
        let mut panel = state.try_borrow_mut().ok()?;
        let binding = panel.as_mut()?.bindings.get_mut(id as usize / 8)?;
        let selected = binding.selected_index()?;
        let hit = binding.choices.iter().position(|&(h, _)| h == hwnd)?;
        if f(binding.segment.as_mut()?, selected, hit) {
            animate(binding.hwnd, TIMER);
            Some(true)
        } else { None }
    }).unwrap_or(false)
}

pub(super) unsafe fn press(hwnd: HWND, down: bool) {
    change(hwnd, |s, selected, hit| {
        if (s.held == Some(hit)) == down { return false; }
        s.select(selected, down.then_some(hit), Instant::now(), motion_enabled());
        true
    });
}

unsafe fn point(hwnd: HWND, inside: bool) -> bool {
    change(hwnd, |s, _, hit| {
        if (s.hovered == Some(hit)) == inside { return false; }
        s.hover(inside.then_some(hit), Instant::now(), motion_enabled());
        true
    })
}

unsafe extern "system" fn pointer_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM,
    id: usize, _: usize) -> LRESULT {
    if msg == WM_MOUSEMOVE {
        let x = lp.0 as i16 as i32;
        let y = (lp.0 >> 16) as i16 as i32;
        let mut rc = RECT::default();
        let inside = GetClientRect(hwnd, &mut rc).is_ok()
            && x >= 0 && x < rc.right && y >= 0 && y < rc.bottom;
        if point(hwnd, inside) && inside {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE,
                hwndTrack: hwnd, ..Default::default()
            };
            let _ = TrackMouseEvent(&mut track);
        }
        if wp.0 & 1 != 0 && GetCapture() == hwnd { press(hwnd, inside); }
    } else if msg == MOUSE_LEAVE {
        point(hwnd, false);
    } else if msg == WM_KEYDOWN && wp.0 == usize::from(VK_SPACE.0) {
        press(hwnd, true);
    } else if msg == WM_NCDESTROY {
        let _ = RemoveWindowSubclass(hwnd, Some(pointer_proc), id);
    }
    let result = DefSubclassProc(hwnd, msg, wp, lp);
    if (msg == WM_KEYUP && wp.0 == usize::from(VK_SPACE.0)) || msg == WM_KILLFOCUS {
        press(hwnd, false);
    }
    result
}

pub(super) unsafe fn frame(first: HWND) {
    let update = PANEL.with(|state| {
        // A reentrant native paint during layout can temporarily borrow the
        // panel. Retry next frame rather than silently losing its last update.
        let Ok(mut panel) = state.try_borrow_mut() else { return Some((true, [None;4])) };
        let binding = panel.as_mut()?.bindings.iter_mut().find(|b| b.hwnd == first)?;
        let s = binding.segment.as_mut()?;
        let old = s.view;
        let running = s.sample(Instant::now());
        let dirty: [Option<HWND>; 4] = std::array::from_fn(|i|
            binding.choices.get(i).filter(|_|old.dirty(s.view,i)).map(|c|c.0));
        Some((running, dirty))
    });
    let Some((running, dirty)) = update else { stop_motion(first, TIMER); return };
    if !running { stop_motion(first, TIMER); }
    // Associate the entire update with one sample before presenting either
    // side of the seam. Untouched cells and static labels do not get repainted.
    for hwnd in dirty.into_iter().flatten() {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    for hwnd in dirty.into_iter().flatten() { let _ = RedrawWindow(Some(hwnd), None, None, RDW_UPDATENOW | RDW_NOERASE); }
}

#[derive(Clone, Copy)]
pub(super) struct Slice {
    pub index: usize,
    buttons: [HWND; 4],
    count: usize,
    view: Visual,
}

impl Slice {
    pub(super) fn at(binding: &Binding, index: usize) -> Option<Self> {
        let view = binding.segment?.view;
        Some(Self { index, count:binding.choices.len(), buttons: std::array::from_fn(|i| binding.choices.get(i).map(|c|c.0).unwrap_or_default()), view })
    }

    pub(super) fn last(self) -> bool { self.index + 1 == self.count }

    pub(super) fn ink(self, muted: Rgb, accent: Rgb) -> Rgb {
        let k = self.view.weight(self.index);
        let selected = k * k * (3. - 2. * k);
        mix(muted, accent, selected + (1.-selected)*self.view.hover[self.index]*0.22)
    }

    pub(super) unsafe fn paint(self, _hwnd: HWND, dc: HDC, rc: RECT, scale: f32, accent: Rgb) {
        let weight = self.view.weight(self.index);
        let hover = (self.view.hover[self.index] * (1.-weight) * 18.).round() as u32;
        if weight == 0. && hover == 0 { return; }
        // Use the real individual child bounds, including any fractional-DPI
        // rounding, rather than assuming each child is exactly the same width.
        let mut rects = [RECT::default(); 4];
        for (r, hwnd) in rects.iter_mut().zip(self.buttons).take(self.count) {
            if GetWindowRect(hwnd, r).is_err() { return; }
        }
        let origin = rects[self.index].left;
        let pad = (3. * scale).round().max(1.);
        let h = (rc.bottom-rc.top) as f32;
        let pos = self.view.position.clamp(0., (self.count-1) as f32);
        let i = (pos.floor() as usize).min(self.count-2);
        let t = pos - i as f32;
        let edge = |a:i32,b:i32| (a-origin) as f32 + (b-a) as f32*t;
        let (left,right) = (edge(rects[i].left,rects[i+1].left),edge(rects[i].right,rects[i+1].right));
        let press = 0.09 * self.view.pressure;
        let (w, height) = ((right-left-2.*pad).max(0.),(h-2.*pad).max(0.));
        let grow = press.min(2.*(pad-1.)/w.max(1.));
        let (dx,dy) = (w*grow/2., height*grow/4.);
        design::surface(dc, rc, |buf| {
            if hover != 0 {
                tile(buf, [pad,pad,(rc.right-rc.left) as f32-pad,h-pad], 10.*scale, accent, hover);
            }
            if weight > 0. {
                tile(buf, [left+pad-dx,pad-dy,right-pad+dx,h-pad+dy], 10.*scale,
                    accent, (59.+press*250.).round() as u32);
            }
        });
    }
}

// Subpixel edges on straight sides as well as rounded corners. The row-local
// rectangle is identical in each neighbor; only the clip changes.
fn tile(buf: &mut Buf, rect: [f32;4], radius: f32, color: Rgb, alpha: u32) {
    let [l,t,r,b] = rect;
    if l >= r || t >= b || alpha == 0 { return; }
    let (hw,hh) = ((r-l)*0.5,(b-t)*0.5);
    let radius = radius.min(hw).min(hh);
    let (cx,cy) = (l+hw,t+hh);
    for y in (t.floor() as i32).max(0)..(b.ceil() as i32).min(buf.h) {
        let qy = (y as f32+0.5-cy).abs() - (hh-radius);
        for x in (l.floor() as i32).max(0)..(r.ceil() as i32).min(buf.w) {
            let qx = (x as f32+0.5-cx).abs() - (hw-radius);
            let d = if qx > 0. && qy > 0. { qx.hypot(qy) } else { qx.max(qy) };
            let coverage = (0.5+radius-d).clamp(0.,1.);
            over(&mut buf.px[(y*buf.w+x) as usize], color, (alpha as f32*coverage).round() as u32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slide_has_intermediate_frames_and_keeps_velocity_through_retarget() {
        let start = Instant::now();
        let ms = |n| start + Duration::from_millis(n);
        let mut slide = Follow::still(0., start);
        slide.aim(2., start, TRAVEL, true);
        let mut prev = 0.;
        for frame in 1..=12 {
            let (now, _) = slide.state(ms(frame * 16), TRAVEL);
            assert!(now > prev && now - prev < 0.36, "frame {frame}: {prev} -> {now}");
            prev = now;
        }
        let (before, velocity) = slide.state(ms(58), TRAVEL);
        assert!(before > 0.5 && before < 1.5 && velocity > 0.);
        slide.aim(0., ms(58), TRAVEL, true);
        let (after, speed) = slide.state(ms(58), TRAVEL);
        assert!((before - after).abs() < 1e-5 && (velocity - speed).abs() < 1e-4);
        // Rapid reversals, including a return to the same target, never snap
        // through a button or change the trajectory just because a frame ran.
        for (t, dest) in [(72,1.),(76,2.),(85,1.),(94,1.),(125,2.)] {
            let (pos, v) = slide.state(ms(t), TRAVEL);
            slide.aim(dest, ms(t), TRAVEL, true);
            let (resumed, new_v) = slide.state(ms(t), TRAVEL);
            assert!((resumed-pos).abs() < 1e-5 && (v-new_v).abs() < 1e-4);
        }
        for t in 125..=600 {
            assert!((0.0..=2.0).contains(&slide.state(ms(t), TRAVEL).0));
        }
        assert_eq!(slide.state(ms(600), TRAVEL), (2.,0.));
    }

    #[test]
    fn hover_hold_release_and_reduced_motion_have_distinct_stable_states() {
        let start = Instant::now();
        let ms = |n| start + Duration::from_millis(n);
        let mut s = Segment::new(1,start);
        let idle = s.view;
        s.hover(Some(2), start, true);
        assert!(s.sample(ms(35)));
        assert_eq!((s.view.position,s.held), (1.,None));
        assert!(s.view.hover[2] > 0. && idle.dirty(s.view,2) && !idle.dirty(s.view,1));
        s.select(1,Some(2),ms(40),true);
        s.sample(ms(82));
        let pressed = s.view.pressure;
        assert!(pressed > 0. && pressed < 1.);
        s.select(1,None,ms(82),true);
        s.sample(ms(82));
        assert!((s.view.pressure-pressed).abs() < 1e-6);
        s.sample(ms(107));
        let released = s.view.pressure;
        s.select(1,Some(2),ms(107),true);
        s.sample(ms(107));
        assert!((s.view.pressure-released).abs() < 1e-6);
        s.select(0,None,ms(109),false);
        s.hover(None,ms(109),false);
        assert!(!s.sample(ms(109)));
        assert_eq!((s.view.position,s.view.pressure,s.view.hover), (0.,0.,[0.;4]));
        assert!(!s.view.dirty(s.view,0));
    }

    #[test]
    fn fractional_pixels_are_seamless_across_neighboring_child_dcs() {
        for scale in [1_f32,1.25,1.5,2.] {
            let cell = (79.*scale).round() as i32;
            let h = (41.*scale).round() as i32;
            let seam = cell;
            let y = h / 2;
            let mut last_coverage = 255;
            for step in 0..8 {
                let left = (cell/2) as f32 + step as f32/8.;
                let right = left + cell as f32 - 6.*scale;
                let top = 3.*scale;
                let rect = [left,top,right,h as f32-top];
                let mut whole = Buf::new(2*cell+1,h,0);
                tile(&mut whole,rect,10.*scale,(60,224,210),255);
                let a = whole.px[(y*whole.w + left.floor() as i32) as usize] >> 24;
                assert!(a <= last_coverage && (step == 0 || last_coverage-a >= 30));
                last_coverage = a;
                for (offset, width) in [(0,seam),(seam,whole.w-seam)] {
                    let mut clipped = Buf::new(width,h,0);
                    tile(&mut clipped,[left-offset as f32,top,right-offset as f32,h as f32-top],
                        10.*scale,(60,224,210),255);
                    for row in 0..h {
                        let src = (row*whole.w+offset) as usize;
                        let dst = (row*width) as usize;
                        assert_eq!(&whole.px[src..src+width as usize],&clipped.px[dst..dst+width as usize]);
                    }
                }
            }
        }
    }

    unsafe fn control_surface(button: HWND) -> Surface {
        let mut rect = RECT::default();
        GetClientRect(button, &mut rect).unwrap();
        let surface = Surface::new(rect.right, rect.bottom).unwrap();
        let item = DrawItem { control_type: 4, control_id: GetDlgCtrlID(button) as u32,
            item_id: 0, action: 1, state: 0, hwnd: button, dc: surface.dc, rect, data: 0 };
        draw_control(LPARAM(&item as *const DrawItem as isize));
        let _ = GdiFlush();
        surface
    }

    fn set_view(field: Field, motion: Segment) {
        PANEL.with(|state| state.borrow_mut().as_mut().unwrap().bindings.iter_mut()
            .find(|b| b.field == field).unwrap().segment = Some(motion));
    }

    // Optional real owner-drawn contact sheet. No wall-clock sleeps, live
    // sessions, or changes to the installed application's settings.
    unsafe fn export_shapes(choices: &[(HWND,usize)], start: Instant) {
        let Some(dir) = std::env::var_os("WAVEBAR_QA_DIR") else { return };
        let times = [0,20,40,60,80,100,140,200,420];
        let mut rects = vec![RECT::default();choices.len()];
        for (r, &(hwnd,_)) in rects.iter_mut().zip(choices) { GetWindowRect(hwnd,r).unwrap(); }
        let h = rects[0].bottom-rects[0].top;
        let mut sheet = Buf::new(rects.last().unwrap().right-rects[0].left,h*times.len() as i32,0xff12151b);
        let mut s = Segment::new(0,start);
        s.select(0,Some(choices.len()-1),start,true);
        for (row, t) in times.into_iter().enumerate() {
            let at = start + Duration::from_millis(t);
            if t == 80 { s.select(choices.len()-1,None,at,true); }
            s.sample(at);
            set_view(Field::Shape,s);
            for (r, &(hwnd,_)) in rects.iter().zip(choices) {
                let area = control_surface(hwnd);
                for y in 0..area.h {
                    let x = r.left-rects[0].left;
                    let dest = ((row as i32*h+y)*sheet.w+x) as usize;
                    for col in 0..area.w as usize {
                        sheet.px[dest+col] = 0xff000000 | *area.bits.add((area.w*y) as usize+col);
                    }
                }
            }
        }
        crate::app_tests::save(std::path::PathBuf::from(dir).join("shape-switch-frames.bmp"), &sheet);
    }

    #[test]
    fn both_selectors_slide_across_the_middle_and_reverse_without_jumping() {
        let hwnd = create_panel(HWND::default()).unwrap();
        refresh();
        for field in [Field::LaneFraction, Field::Shape] {
            let page=PANEL.with(|p|p.borrow().as_ref().unwrap().bindings.iter().find(|b|b.field==field).unwrap().page);
            transition::switch(page as u32);
            let choices = PANEL.with(|state| {
                state
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .bindings
                    .iter()
                    .find(|b| b.field == field)
                    .unwrap()
                    .choices
                    .clone()
            });
            assert_eq!(choices.len(), if field==Field::Shape {4}else{3});
            stage(field, choices[0].1 as i32);
            refresh();
            // Sample the middle control at multiple instants.
            // A slide across the whole row must be visible inside its middle cell.
            let render = |motion: Segment| unsafe {
                set_view(field,motion);
                let frame = control_surface(choices[1].0);
                *frame.bits.add((frame.w*(frame.h/4)+frame.w/2) as usize)
            };
            let start = Instant::now();
            if field == Field::Shape { unsafe { export_shapes(&choices,start); } }
            let mut segment = Segment::new(0, start);
            let background = render(segment);
            segment.select(0, Some(2), start, true);
            let midway = start + Duration::from_millis(62);
            segment.sample(midway);
            assert_ne!(render(segment), background);
            let pos = segment.view.position;
            assert!(pos > 0.5 && pos < 1.5, "middle highlight {pos}");
            segment.select(0, Some(0), midway, true);
            assert_eq!(pos, segment.view.position);
            segment.sample(midway + Duration::from_millis(420));
            assert_eq!(segment.view.position, 0.);
            assert_eq!(render(Segment::new(0, start)), background);

            unsafe {
                let button = choices[2].0;
                send(button, WM_LBUTTONDOWN, WPARAM(1), LPARAM(0x00100010));
                let get = || {
                    PANEL.with(|state| {
                        state
                            .borrow()
                            .as_ref()
                            .unwrap()
                            .bindings
                            .iter()
                            .find(|b| b.field == field)
                            .unwrap()
                            .segment
                            .unwrap()
                    })
                };
                assert_eq!(get().held, Some(2));
                send(button, WM_LBUTTONUP, WPARAM(0), LPARAM(0x00100010));
                assert_eq!(get().held, None);
                assert_eq!(field.value(&draft_values().0, false), choices[2].1 as i32);
                let mut end = get();
                end.sample(Instant::now() + Duration::from_millis(500));
                assert_eq!((end.view.position, end.view.pressure), (2., 0.));
                let other = choices[1].0;
                send(other, WM_MOUSEMOVE, WPARAM(0), LPARAM(0x00100010));
                assert_eq!(get().hovered, Some(1));
                assert_eq!(field.value(&draft_values().0, false), choices[2].1 as i32);
                send(other, MOUSE_LEAVE, WPARAM(0), LPARAM(0));
                assert_eq!(get().hovered, None);
                send(other, WM_KEYDOWN, WPARAM(usize::from(VK_SPACE.0)), LPARAM(1));
                assert_eq!(get().held, Some(1));
                send(other, WM_KEYUP, WPARAM(usize::from(VK_SPACE.0)), LPARAM(1));
                assert_eq!(get().held, None);
                assert_eq!(field.value(&draft_values().0, false), choices[1].1 as i32);
                if field==Field::Shape {
                    let last=choices[3].0;
                    send(last, BM_CLICK, WPARAM(0), LPARAM(0));
                    let mut settled=get();
                    settled.sample(Instant::now()+Duration::from_millis(500));
                    assert_eq!(settled.view.position,3.);
                    assert!(draft_values().0.cover);
                    send(choices[0].0, BM_CLICK, WPARAM(0), LPARAM(0));
                    assert!(!draft_values().0.cover);
                    assert!(draft_values().0.show_text);
                    send(last, BM_CLICK, WPARAM(0), LPARAM(0));
                    assert!(draft_values().0.cover);
                }
                frame(choices[0].0);
            }
        }
        unsafe {
            DestroyWindow(hwnd).unwrap();
        }
    }
}
