//! UI-independent layout and navigation rules.
use std::time::{Duration, Instant};

pub struct WidthTween {
    from: f32,
    pub target: f32,
    start: Instant,
}
impl WidthTween {
    pub fn new(from: f32, target: f32) -> Self { Self { from, target, start: Instant::now() } }
    pub fn value(&self) -> (f32, bool) {
        let t = (self.start.elapsed().as_secs_f32() / 0.30).clamp(0.0, 1.0);
        (self.from + (self.target - self.from) * (1.0 - (1.0 - t).powi(3)), t >= 1.0)
    }
}

pub fn text_space(measured: i32, manual: i32, automatic: bool, available: i32) -> i32 {
    if automatic { measured.min(available.max(1)) } else { manual.min(available.max(1)) }.max(1)
}

#[derive(Default)]
pub struct Navigation {
    history: Vec<String>,
    cursor: usize,
    pending: Option<(i32, Instant)>,
}
impl Navigation {
    pub fn hint(&mut self, direction: i32) { self.pending = Some((direction.signum(), Instant::now())); }
    pub fn visit(&mut self, key: String) -> i32 {
        if self.history.get(self.cursor) == Some(&key) { return 1; }
        let hint = self.pending.take().filter(|(_, at)| at.elapsed() < Duration::from_secs(5)).map(|(d, _)| d);
        let known = self.history.iter().position(|s| s == &key);
        let direction = hint.unwrap_or_else(|| known.map(|i| if i < self.cursor { -1 } else { 1 }).unwrap_or(1));
        if let Some(i) = known { self.cursor = i; }
        else {
            self.history.truncate((self.cursor + 1).min(self.history.len()));
            self.history.push(key);
            if self.history.len() > 64 { self.history.remove(0); }
            self.cursor = self.history.len() - 1;
        }
        direction
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_lyrics_width_ignores_old_manual_minimum() {
        assert_eq!(text_space(420, 150, true, 1200), 420);
        assert_eq!(text_space(68, 150, true, 1200), 68);
        assert_eq!(text_space(5000, 150, true, 1200), 1200);
        assert_eq!(text_space(420, 150, false, 1200), 150);
    }
    #[test]
    fn navigation_tracks_back_forward_and_explicit_skip_overrides_history() {
        let mut n = Navigation::default();
        assert_eq!(n.visit("A".into()), 1);
        assert_eq!(n.visit("B".into()), 1);
        assert_eq!(n.visit("A".into()), -1);
        assert_eq!(n.visit("B".into()), 1);
        n.hint(-1);
        assert_eq!(n.visit("C".into()), -1);
    }
}
