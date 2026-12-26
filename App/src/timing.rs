//! Runtime calibration for one recording, independent of global latency and lyrics provider.
use crate::{media::Snapshot, Settings};
const PATH: &str = r"Software\NowPlayingTaskbar\SongOffsets";

impl Settings {
    pub fn total_offset(&self) -> i32 {
        self.lyrics_offset + self.song_offset
    }
}

pub fn key(s: &Snapshot) -> Option<u64> {
    if !s.has_session
        || s.artist.trim().is_empty()
        || s.title.trim().is_empty()
        || !(1000..=3600000).contains(&s.dur_ms)
    {
        return None;
    }
    // No readable title, album or artist is written to the registry.
    let mut hash = 0xcbf29ce484222325u64;
    let duration = ((s.dur_ms + 500) / 1000).to_string();
    for field in [s.artist.trim(), s.title.trim(), duration.as_str()] {
        for b in field.to_lowercase().bytes().chain([0xff]) {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
    }
    Some(hash)
}

pub fn load(id: u64) -> i32 {
    load_at(PATH, id)
}
fn load_at(path: &str, id: u64) -> i32 {
    crate::reg_dword(path, &format!("{id:016x}"))
        .map(|v| v as i32)
        .unwrap_or(0)
        .clamp(-10000, 10000)
}

pub fn save(id: u64, delta: i32) -> bool {
    save_at(PATH, id, delta)
}

fn save_at(path: &str, id: u64, delta: i32) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegDeleteKeyValueW, HKEY_CURRENT_USER};
    let name = format!("{id:016x}");
    if delta == 0 {
        unsafe {
            let _ = RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(path),
                &HSTRING::from(&*name),
            );
        }
        return crate::reg_dword(path, &name).is_none();
    }
    let delta = delta.clamp(-10000, 10000);
    crate::persist_dword(path, &name, delta as u32) && load_at(path, id) == delta
}
#[test]
fn adjustment_follows_recording_and_keeps_the_global_delay() {
    let mut s = Snapshot {
        has_session: true,
        title: " City ".into(),
        artist: "Test".into(),
        dur_ms: 171000,
        ..Default::default()
    };
    let id = key(&s).unwrap();
    s.title = "city".into();
    s.dur_ms += 123;
    assert_eq!(key(&s), Some(id));
    s.dur_ms += 7000;
    assert_ne!(key(&s), Some(id));
    s.artist.clear();
    assert_eq!(key(&s), None);
    let cfg = Settings {
        lyrics_offset: -130,
        song_offset: 250,
        ..Default::default()
    };
    assert_eq!(cfg.total_offset(), 120);
}

#[test]
#[ignore = "Uses a disposable registry key separate from the application"]
fn isolated_offset_round_trip() {
    use windows::Win32::System::Registry::{RegDeleteKeyW, HKEY_CURRENT_USER};
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = format!(r"Software\WaveBar-Offset-Test-{}-{now}", std::process::id());
    assert!(save_at(&path, 1, -250));
    assert!(save_at(&path, 2, 450));
    assert_eq!(load_at(&path, 1), -250);
    assert_eq!(load_at(&path, 2), 450);
    assert!(save_at(&path, 1, 0));
    assert_eq!(load_at(&path, 1), 0);
    assert_eq!(load_at(&path, 2), 450);
    assert!(save_at(&path, 2, 0));
    assert!(
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &windows::core::HSTRING::from(path)) }.is_ok()
    );
}
