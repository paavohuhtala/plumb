//! Consistent reads of save files the game may be writing. A read notes the file's size and
//! modification time before and after, and reads again if they changed meanwhile, so a game
//! saving at that moment gives a retry, not a torn view. Files are opened for reading only and
//! closed before parsing, so nothing here holds a save open.

use std::path::Path;
use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result, bail};
use plumb_core::Package;

/// A file's size and modification time: what a cached parse of it is keyed by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Stamp {
    pub len: u64,
    pub modified: Option<SystemTime>,
}

impl Stamp {
    pub fn of(path: &Path) -> std::io::Result<Self> {
        let meta = std::fs::metadata(path)?;
        Ok(Self {
            len: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}

/// Reads before giving up on a file that keeps changing.
const ATTEMPTS: usize = 5;
const PAUSE: Duration = Duration::from_millis(200);

/// The bytes of `path` as of one moment, with that moment's stamp.
pub fn read(path: &Path) -> Result<(Stamp, Vec<u8>)> {
    for attempt in 0..ATTEMPTS {
        let before = Stamp::of(path).with_context(|| format!("reading {}", path.display()))?;
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let after = Stamp::of(path).with_context(|| format!("reading {}", path.display()))?;
        if before == after && bytes.len() as u64 == after.len {
            return Ok((after, bytes));
        }
        if attempt + 1 < ATTEMPTS {
            std::thread::sleep(PAUSE);
        }
    }
    bail!("{} kept changing while it was read", path.display())
}

/// The package at `path`, read consistently. One whose resources would decompress past its
/// budget ([`Package::check_budget`]) is an error, since callers read most of a save.
pub fn package(path: &Path) -> Result<(Stamp, Package)> {
    let (stamp, bytes) = read(path)?;
    let package = Package::parse(bytes).with_context(|| format!("reading {}", path.display()))?;
    package
        .check_budget()
        .with_context(|| format!("{} isn't read", path.display()))?;
    Ok((stamp, package))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_file_with_its_stamp() {
        let dir = std::env::temp_dir().join(format!("plumb-save-read-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.bin");
        std::fs::write(&path, b"abc").unwrap();
        let (stamp, bytes) = read(&path).unwrap();
        assert_eq!(bytes, b"abc");
        assert_eq!(stamp.len, 3);
        assert_eq!(stamp, Stamp::of(&path).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
