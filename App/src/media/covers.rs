//! Bounded offline artwork store. Keys are hashes of player, title, artist and album.
//! File names never contain player-provided strings. Only fixed-size opaque pixels are accepted.
use super::*;
use std::{
    collections::VecDeque,
    fs,
    hash::{Hash, Hasher},
    io::Read,
    path::{Path, PathBuf},
};

const MEMORY: usize = 16;
const DISK: usize = 128;
const BYTES: usize = (ART_SIDE * ART_SIDE * 4) as usize;

pub(super) fn retry(attempt: u32) -> Duration {
    Duration::from_millis(match attempt {
        0..=3 => 650,
        4..=6 => 2000,
        7..=10 => 5000,
        _ => 12000,
    })
}

pub(super) struct Store {
    items: VecDeque<(u64, Arc<Art>)>,
    dir: Option<PathBuf>,
}
fn id(key: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    h.finish()
}
fn read(path: &Path) -> Option<Arc<Art>> {
    let mut file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() != BYTES as u64 {
        return None;
    }
    let mut data = vec![0; BYTES];
    file.read_exact(&mut data).ok()?;
    assemble_art(
        data.as_chunks::<4>().0.iter()
            .map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]]))
            .collect(),
    )
    .map(Arc::new)
}
fn trim(dir: &Path) {
    let Ok(files) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = files
        .flatten()
        .filter_map(|f| {
            let name = f.file_name();
            let k = name.to_str()?.strip_suffix(".bgra")?;
            if k.len() != 16
                || !k.bytes().all(|c| c.is_ascii_hexdigit())
                || !f.file_type().ok()?.is_file()
            {
                return None;
            }
            Some((f.metadata().ok()?.modified().ok()?, f.path()))
        })
        .collect();
    entries.sort_unstable();
    for (_, file) in entries.into_iter().rev().skip(DISK) {
        let _ = fs::remove_file(file);
    }
}
impl Store {
    pub fn new() -> Self {
        Self {
            items: VecDeque::new(),
            dir: std::env::var_os("LOCALAPPDATA")
                .map(|_| crate::storage::root().join("Covers")),
        }
    }
    fn insert(&mut self, k: u64, a: Arc<Art>) {
        self.items.retain(|(n, _)| *n != k);
        self.items.push_front((k, a));
        self.items.truncate(MEMORY);
    }
    pub fn lookup(&mut self, key: &str) -> Option<Arc<Art>> {
        let k = id(key);
        let hit = self
            .items
            .iter()
            .find(|(n, _)| *n == k)
            .map(|(_, a)| a.clone())
            .or_else(|| read(&self.dir.as_ref()?.join(format!("{k:016x}.bgra"))))?;
        self.insert(k, hit.clone());
        Some(hit)
    }
    pub fn remember(&mut self, key: &str, cover: &Arc<Art>) {
        let k = id(key);
        if self.items.iter().any(|(n, a)| *n == k && a.px == cover.px) {
            return;
        }
        self.insert(k, cover.clone());
        let Some(dir) = self.dir.as_ref() else { return };
        if fs::create_dir_all(dir).is_err() {
            return;
        }
        use std::{io::Write, sync::atomic::{AtomicU64, Ordering}};
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!("{k:016x}-{}-{seq}.tmp", std::process::id()));
        let Ok(mut file) = fs::File::create_new(&tmp) else { return };
        let data: Vec<_> = cover.px.iter().flat_map(|p| p.to_le_bytes()).collect();
        let written = file.write_all(&data).is_ok();
        drop(file);
        if written && fs::rename(&tmp, dir.join(format!("{k:016x}.bgra"))).is_ok() {
            trim(dir);
        } else {
            let _ = fs::remove_file(tmp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_survives_restart_and_rejects_damaged_art() {
        let dir = std::env::temp_dir().join(format!("wb-cover-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let make = || Store {
            items: VecDeque::new(),
            dir: Some(dir.clone()),
        };
        let art = Arc::new(assemble_art(vec![0xff887766; BYTES / 4]).unwrap());
        make().remember("artist/song", &art);
        assert!(make().lookup("other").is_none());
        assert_eq!(make().lookup("artist/song").unwrap().px, art.px);
        let p = dir.join(format!("{:016x}.bgra", id("artist/song")));
        fs::write(&p, [0; 4]).unwrap();
        assert!(make().lookup("artist/song").is_none());
        fs::remove_file(&p).unwrap();
        let _ = fs::remove_dir(&dir);
        assert!(retry(150) <= Duration::from_secs(12));
    }
}
