use crate::{Rgb, Settings};
use std::sync::atomic::{AtomicU32, Ordering};
static TODAY: AtomicU32 = AtomicU32::new(0);

fn calendar(month: u16, day: u16) -> u32 {
    match (month, day) {
        (12, 24..=31) | (1, 1..=8) => 2,
        (2, 14) => 3,
        (3, 8) => 4,
        (10, 25..=31) => 5,
        _ => 0,
    }
}
pub fn refresh() -> bool {
    extern "system" {
        fn GetLocalTime(t: *mut windows::Win32::Foundation::SYSTEMTIME);
    }
    let mut t = windows::Win32::Foundation::SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    let theme = calendar(t.wMonth, t.wDay);
    TODAY.swap(theme, Ordering::Relaxed) != theme
}
pub fn active(mode: u32) -> u32 {
    match mode {
        0 => TODAY.load(Ordering::Relaxed),
        2..=5 => mode,
        _ => 0,
    }
}
pub fn accent(theme: u32) -> Option<Rgb> {
    match theme {
        2 => Some((151, 218, 255)),
        3 => Some((255, 81, 132)),
        4 => Some((255, 174, 197)),
        5 => Some((255, 154, 53)),
        _ => None,
    }
}
pub fn style(theme: u32, mut base: Settings) -> Settings {
    if theme != 0 {
        base.ambient = match theme {
            2 => 8,
            3 => 5,
            4 => 7,
            _ => 5,
        };
        base.bg_color = 0;
    }
    base
}
#[test]
fn seasonal_boundaries_and_original_settings() {
    assert_eq!(
        [
            calendar(12, 23),
            calendar(12, 24),
            calendar(1, 8),
            calendar(1, 9)
        ],
        [0, 2, 2, 0]
    );
    assert_eq!(
        [
            calendar(2, 14),
            calendar(3, 8),
            calendar(10, 25),
            calendar(11, 1)
        ],
        [3, 4, 5, 0]
    );
    let original = Settings {
        ambient: 9,
        ..Default::default()
    };
    assert_eq!(style(2, original).ambient, 8);
    assert_eq!(style(active(1), original), original);
}
