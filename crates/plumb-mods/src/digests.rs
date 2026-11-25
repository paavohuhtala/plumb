//! Package digests cached by path, size and modification time, so a repeated inventory reads
//! only the files that changed.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use anyhow::{Context as _, Result};
use plumb_core::Package;
use plumb_db::PackageDigest;
use rayon::prelude::*;

/// What reading a package gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Digested {
    Package {
        digest: PackageDigest,
        entries: u32,
    },
    /// The file couldn't be read as a package; the game skips it or fails on it.
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: u128,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
        Some(Self {
            size: meta.len(),
            modified,
        })
    }
}

/// Digests by path, kept in a file between runs.
#[derive(Debug, Default)]
pub struct DigestCache {
    file: Option<PathBuf>,
    entries: HashMap<PathBuf, (Stamp, Digested)>,
    dirty: bool,
}

impl DigestCache {
    /// The cache in the user cache directory, shared by every install and profile.
    pub fn open_default() -> Result<Self> {
        let dir = dirs::cache_dir().context("no user cache directory")?;
        Ok(Self::open(&dir.join("plumb").join("launcher").join("digests.tsv")))
    }

    /// The cache kept in `file`; empty when the file is missing or unreadable.
    pub fn open(file: &Path) -> Self {
        let mut entries = HashMap::new();
        if let Ok(text) = std::fs::read_to_string(file) {
            entries.extend(text.lines().filter_map(parse_line));
        }
        Self {
            file: Some(file.to_owned()),
            entries,
            dirty: false,
        }
    }

    /// A cache that is never saved.
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Each path's digest, reading the packages whose file changed since it was cached, in
    /// parallel. A path that can't be read at all is an error entry.
    pub fn digest_all(&mut self, paths: &[PathBuf]) -> Vec<Digested> {
        let stamps: Vec<Option<Stamp>> = paths.par_iter().map(|p| Stamp::of(p)).collect();
        let stale: Vec<usize> = (0..paths.len())
            .filter(|&i| match (&stamps[i], self.entries.get(&paths[i])) {
                (Some(stamp), Some((cached, _))) => stamp != cached,
                _ => true,
            })
            .collect();
        let read: Vec<(usize, Digested)> = stale.par_iter().map(|&i| (i, digest_file(&paths[i]))).collect();
        for (i, digested) in read {
            if let Some(stamp) = stamps[i].clone() {
                self.entries.insert(paths[i].clone(), (stamp, digested));
                self.dirty = true;
            } else {
                self.entries.remove(&paths[i]);
            }
        }
        paths
            .iter()
            .map(|p| match self.entries.get(p) {
                Some((_, d)) => d.clone(),
                None => Digested::Error("can't read the file".into()),
            })
            .collect()
    }

    /// Writes the cache back to its file when it changed.
    pub fn save(&mut self) -> Result<()> {
        let Some(file) = &self.file else { return Ok(()) };
        if !self.dirty {
            return Ok(());
        }
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut text = String::new();
        for (path, (stamp, digested)) in &self.entries {
            let (digest, entries, error) = match digested {
                Digested::Package { digest, entries } => (digest.to_hex(), *entries, String::new()),
                Digested::Error(e) => ("-".into(), 0, e.replace(['\t', '\n', '\r'], " ")),
            };
            text.push_str(&format!(
                "{}\t{}\t{}\t{digest}\t{entries}\t{error}\n",
                path.display(),
                stamp.size,
                stamp.modified
            ));
        }
        let temp = file.with_extension("tsv.tmp");
        std::fs::write(&temp, text)?;
        std::fs::rename(&temp, file)?;
        self.dirty = false;
        Ok(())
    }
}

fn parse_line(line: &str) -> Option<(PathBuf, (Stamp, Digested))> {
    let mut f = line.split('\t');
    let path = PathBuf::from(f.next()?);
    let size = f.next()?.parse().ok()?;
    let modified = f.next()?.parse().ok()?;
    let digest = f.next()?;
    let entries = f.next()?.parse().ok()?;
    let error = f.next()?;
    let digested = match PackageDigest::from_hex(digest) {
        Some(digest) => Digested::Package { digest, entries },
        None => Digested::Error(error.into()),
    };
    Some((path, (Stamp { size, modified }, digested)))
}

fn digest_file(path: &Path) -> Digested {
    let package = match Package::open_mapped(path) {
        Ok(p) => p,
        Err(e) => return Digested::Error(e.to_string()),
    };
    match PackageDigest::of(&package) {
        Ok(digest) => Digested::Package {
            digest,
            entries: package.entries.len() as u32,
        },
        Err(e) => Digested::Error(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TempDir, write_package};

    #[test]
    fn a_saved_cache_is_reused_until_the_file_changes() {
        let dir = TempDir::new("digests");
        let a = dir.path().join("a.package");
        write_package(&a, &[(1, b"one")]);
        let bad = dir.path().join("bad.package");
        std::fs::write(&bad, b"not a package").unwrap();
        let cache_file = dir.path().join("cache.tsv");

        let mut cache = DigestCache::open(&cache_file);
        let first = cache.digest_all(&[a.clone(), bad.clone()]);
        assert!(matches!(first[0], Digested::Package { entries: 1, .. }));
        assert!(matches!(first[1], Digested::Error(_)));
        cache.save().unwrap();

        let mut reopened = DigestCache::open(&cache_file);
        assert_eq!(reopened.entries.len(), 2);
        assert_eq!(reopened.digest_all(&[a.clone(), bad.clone()]), first);
        assert!(!reopened.dirty, "nothing was read again");

        write_package(&a, &[(1, b"one, longer")]);
        let changed = reopened.digest_all(std::slice::from_ref(&a));
        assert_ne!(changed[0], first[0]);
    }
}
