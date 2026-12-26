//! Migrate the per-user files once, after acquiring the single-instance lock.
//! Read-only helpers and unit tests must never move a real user's directory.
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

static ROOT: OnceLock<PathBuf> = OnceLock::new();

fn parent() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

fn migrate(base: &Path) -> PathBuf {
    let dst = base.join("WaveBar");
    let old = base.join("NowPlayingTaskbar");
    // Never merge or replace existing trees, including reparse points.
    if !matches!(dst.try_exists(), Ok(false)) || !old.is_dir() {
        return dst;
    }
    use std::os::windows::fs::MetadataExt;
    if std::fs::symlink_metadata(&old).is_ok_and(|m| m.file_attributes() & 0x400 == 0)
        && std::fs::rename(&old, &dst).is_ok()
    {
        return dst;
    }
    // A locked directory can be retried on the next launch.
    if old.is_dir() {
        old
    } else {
        dst
    }
}

pub fn initialize() {
    ROOT.get_or_init(|| {
        if let Some(base) = std::env::var_os("LOCALAPPDATA") {
            migrate(Path::new(&base))
        } else {
            parent().join("WaveBar")
        }
    });
}

pub fn root() -> PathBuf {
    ROOT.get()
        .cloned()
        .unwrap_or_else(|| parent().join("WaveBar"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn move_once_keep_all_files_never_replace_existing_data() {
        let base = std::env::temp_dir().join(format!(
            "wavebar-migration-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let old = base.join("NowPlayingTaskbar");
        let new = base.join("WaveBar");
        assert_eq!(migrate(&base), new);
        for f in [
            "Lyrics/試験.lrc",
            "Covers/track",
            "Fonts/Мой шрифт.ttf",
            "lyrics.log",
        ] {
            std::fs::create_dir_all(old.join(f).parent().unwrap()).unwrap();
            std::fs::write(old.join(f), f).unwrap();
        }
        assert_eq!(migrate(&base), new);
        assert!(!old.exists());
        assert_eq!(migrate(&base), new);
        for f in [
            "Lyrics/試験.lrc",
            "Covers/track",
            "Fonts/Мой шрифт.ttf",
            "lyrics.log",
        ] {
            assert_eq!(std::fs::read_to_string(new.join(f)).unwrap(), f);
        }
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("lyrics.log"), "other").unwrap();
        assert_eq!(migrate(&base), new);
        assert_eq!(
            std::fs::read_to_string(old.join("lyrics.log")).unwrap(),
            "other"
        );
        assert_eq!(
            std::fs::read_to_string(new.join("lyrics.log")).unwrap(),
            "lyrics.log"
        );
        std::fs::remove_dir_all(base).unwrap();
    }
}
