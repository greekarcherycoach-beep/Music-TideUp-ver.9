//! Persistent scan cache: a file whose size and modification time are unchanged is not re-read.
use crate::model::Track;
use crate::util;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn path() -> PathBuf {
    util::app_dir().join("scan-cache.json")
}

#[derive(Default)]
pub struct ScanCache {
    map: HashMap<PathBuf, Track>,
}

impl ScanCache {
    pub fn load() -> Self {
        let map = std::fs::read_to_string(path())
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<Track>>(&s).ok())
            .map(|v| v.into_iter().map(|t| (t.path.clone(), t)).collect())
            .unwrap_or_default();
        ScanCache { map }
    }

    /// The cached track when the file still has the same size and mtime.
    pub fn get(&self, p: &Path, size: u64, mtime: i64) -> Option<Track> {
        self.map.get(p).filter(|t| t.size == size && t.mtime == mtime && t.error.is_none()).cloned()
    }

    /// Stores the freshly scanned tracks (entries outside the scanned roots are kept).
    pub fn save(mut self, tracks: &[Track], roots: &[PathBuf]) {
        self.map.retain(|p, _| !roots.iter().any(|r| p.starts_with(r)));
        for t in tracks {
            self.map.insert(t.path.clone(), t.clone());
        }
        self.map.retain(|p, _| p.exists());
        let v: Vec<&Track> = self.map.values().collect();
        if let Ok(s) = serde_json::to_string(&v) {
            let tmp = path().with_extension("tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, path());
            }
        }
    }

    pub fn clear() {
        let _ = std::fs::remove_file(path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_only_if_unchanged() {
        let mut c = ScanCache::default();
        let t = Track { path: PathBuf::from("/x/a.mp3"), size: 10, mtime: 5, ..Default::default() };
        c.map.insert(t.path.clone(), t);
        assert!(c.get(Path::new("/x/a.mp3"), 10, 5).is_some());
        assert!(c.get(Path::new("/x/a.mp3"), 11, 5).is_none());
        assert!(c.get(Path::new("/x/a.mp3"), 10, 6).is_none());
    }
}
