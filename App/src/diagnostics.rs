//! Do not unwind across Win32 callbacks. Record source locations only.
use windows::Win32::Foundation::LRESULT;

pub fn install() {
    std::panic::set_hook(Box::new(|info| {
        use std::{fs, io::Write};
        let dir = crate::storage::root();
        if fs::create_dir_all(&dir).is_err() {
            return;
        }
        let path = dir.join("crash.log");
        let truncate = fs::metadata(&path).is_ok_and(|m| m.len() > 64 * 1024);
        let Ok(mut log) = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(truncate)
            .append(!truncate)
            .open(path)
        else {
            return;
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if let Some(loc) = info.location() {
            let file = loc.file().rsplit(['/', '\\']).next().unwrap_or("?");
            let _ = writeln!(
                log,
                "{now} {} {file}:{}:{}",
                crate::RELEASE_NAME,
                loc.line(),
                loc.column()
            );
        }
    }));
}

pub fn dispatch(f: impl FnOnce() -> LRESULT) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(LRESULT(0))
}
