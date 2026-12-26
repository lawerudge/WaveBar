//! One shape and damping model for the text size, volume and timeline controls.
use crate::{over, Buf, Rgb};

#[derive(Clone, Copy)]
pub(crate) struct DropMotion {
    pub(crate) target: f32,
    pub(crate) head: f32,
    pub(crate) tail: f32,
    pub(crate) pressure: f32,
    pub(crate) held: bool,
}

impl DropMotion {
    pub(crate) fn new(pos: f32) -> Self {
        Self {
            target: pos,
            head: pos,
            tail: pos,
            pressure: 0.,
            held: false,
        }
    }
    pub(crate) fn aim(&mut self, pos: f32, held: bool) {
        self.held = held;
        self.target = pos.clamp(0., 1.);
    }

    pub(crate) fn advance(&mut self, dt: f32) -> bool {
        self.advance_with_limit(dt, 0.085)
    }

    pub(crate) fn advance_with_limit(&mut self, dt: f32, limit: f32) -> bool {
        // Frame-rate independent damping. The pointer places the head first;
        // the trailing edge catches up more slowly, even when reversing direction.
        // Integrate the two coupled dampers over the whole frame. The
        // tail follows the moving head even between two slow display ticks.
        // Match the approved size slider: input updates immediately, only the knob trails.
        const HEAD: f32 = 0.057;
        const TAIL: f32 = 0.086;
        let head_decay = (-dt / HEAD).exp();
        let tail_decay = (-dt / TAIL).exp();
        let offset = self.head - self.target;
        self.head = self.target + offset * head_decay;
        self.tail = self.target
            + (self.tail - self.target) * tail_decay
            + offset * HEAD / (TAIL - HEAD) * (tail_decay - head_decay);
        // Keep a jump across the whole scale from leaving a detached tail.
        self.tail = self.tail.clamp(self.head - limit, self.head + limit);
        let pressure = if self.held { 1. } else { 0. };
        self.pressure += (pressure - self.pressure) * (1. - (-dt / 0.065).exp());
        if (self.head - self.target).abs() < 0.00015
            && (self.tail - self.target).abs() < 0.0002
            && (self.pressure - pressure).abs() < 0.003
        {
            self.head = self.target;
            self.tail = self.target;
            self.pressure = pressure;
            return false;
        }
        true
    }

    pub(crate) fn paint(
        self,
        b: &mut Buf,
        x: f32,
        cy: f32,
        len: f32,
        r: f32,
        scale: f32,
        accent: Rgb,
        focused: bool,
    ) {
        // Match the visible stretch of a gesture on the short volume control
        // to the same fractional movement along the timeline.
        let lag = (self.head - self.tail) * len.max(250. * scale);
        // The short volume track sits between the speaker and a percentage.
        // Keep its tail inside the endpoints, especially on quick reversals.
        let room = if lag > 0. { self.head } else { 1. - self.head };
        // Ease into the maximum length so a sudden reversal never leaves
        // a rigid, long spike behind the thumb.
        let limit = 1.85 * r;
        let stretch = lag.signum() * (limit * (lag.abs() / limit).tanh()).min((room * len).max(0.));
        let direction = stretch.signum();
        let extra = stretch.abs();
        let halo = r + scale * 3.4;
        let highlight = if focused { 0.15 } else { 0.0 } + 0.09 * self.pressure;
        // Stretch just the back half of the circle. Width changes continuously,
        // tapering into the filled track. The front stays round at both limits.
        let extent = (halo + extra + 1.).ceil() as i32;
        for ix in (x as i32 - extent).max(0)..(x as i32 + extent + 1).min(b.w) {
            let dx = ix as f32 + 0.5 - x;
            let behind = -dx * direction;
            let back = if behind > 0. { extra } else { 0. };
            let u = (dx.abs() / (r + back)).min(1.);
            let circle = (1. - u * u).sqrt();
            let pointed = (1. - u) * (1. - u) * (1. + 2. * u);
            let dy_edge = r * (circle + (pointed - circle) * (back / limit));
            for iy in
                ((cy - halo - 1.).floor() as i32).max(0)..((cy + halo + 1.).ceil() as i32).min(b.h)
            {
                let dy = (iy as f32 + 0.5 - cy).abs();
                let distance = dx.hypot(dy);
                let dst = &mut b.px[(iy * b.w + ix) as usize];
                if highlight > 0. {
                    over(
                        dst,
                        accent,
                        ((halo + 0.5 - distance).clamp(0., 1.) * 255. * highlight) as u32,
                    );
                }
                let coverage = if back > 0. {
                    (dy_edge + 0.5 - dy).min(r + back + 0.5 - dx.abs())
                } else {
                    r + 0.5 - distance
                };
                over(dst, accent, (coverage.clamp(0., 1.) * 255.) as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_the_pointer_with_weight_then_settles_without_overshoot() {
        for hz in [60, 120, 144, 240, 360] {
            for limit in [0.085, 0.22] {
                let mut m = DropMotion::new(0.);
                let dt = 1. / hz as f32;
                for i in 1..=hz {
                    m.aim(i as f32 / hz as f32, true);
                    m.advance_with_limit(dt, limit);
                    assert!(m.tail <= m.head && m.head <= m.target);
                }
                assert!((0.048..0.057).contains(&(1. - m.head)));
                m.aim(1., false);
                for _ in 0..hz {
                    m.advance_with_limit(dt, limit);
                }
                assert_eq!((m.head, m.tail, m.pressure), (1., 1., 0.));
            }
        }
    }

    #[test]
    fn drag_decay_is_consistent_across_display_rates() {
        let run = |hz: u32| {
            let mut drop = DropMotion::new(0.35);
            drop.aim(0.45, true);
            for _ in 0..hz / 10 {
                drop.advance(1.0 / hz as f32);
            }
            drop
        };
        let target = run(60);
        assert!(target.tail < target.head && target.head < target.target);
        for hz in [30, 120, 240, 360] {
            let drop = run(hz);
            assert!((drop.head - target.head).abs() < 0.00001);
            assert!((drop.tail - target.tail).abs() < 0.00001);
            assert!((drop.pressure - target.pressure).abs() < 0.00001);
        }
    }
}
