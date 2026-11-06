//! The library's declarations (`docs/annotated-decompile.md`): bodiless `.sima` files under the
//! `library/` folders, read again when one changes and resolved against the index's semi-global
//! names.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;
use sima::library::{Declarations, Library, Problem};

use crate::cache::lock;

/// The library folders, in precedence order, and what was last read from them.
pub struct Store {
    folders: Vec<PathBuf>,
    state: Mutex<Option<State>>,
}

struct State {
    /// The files' paths, sizes and modification times, hashed.
    stamp: u64,
    checked: Instant,
    library: Arc<Library>,
    /// The declarations at an index generation.
    resolved: Option<(u64, Snapshot)>,
}

/// The declarations as of one read of the folders.
#[derive(Clone)]
pub struct Snapshot {
    pub declarations: Arc<Declarations>,
    /// Changes whenever a library file does; part of a source's version.
    pub stamp: u64,
    /// The files' parse problems, and declarations left out when resolving.
    pub problems: Arc<Vec<Problem>>,
}

/// The folders are looked at again after this long, so edits show up without a restart.
const RESCAN: Duration = Duration::from_secs(2);

impl Store {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self {
            folders,
            state: Mutex::new(None),
        }
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// Forgets what was read, so the next snapshot reads the folders again.
    pub fn invalidate(&self) {
        *lock(&self.state) = None;
    }

    /// The declarations, resolved over `index` at `generation`: an `impl` type names the
    /// semi-global library whose GLOB gives that name.
    pub fn snapshot(&self, index: &plumb_db::Index, generation: u64) -> Result<Snapshot> {
        let mut state = lock(&self.state);
        let fresh = state.as_ref().is_some_and(|s| s.checked.elapsed() < RESCAN);
        if !fresh {
            let stamp = stamp(&self.folders);
            match state.as_mut() {
                Some(s) if s.stamp == stamp => s.checked = Instant::now(),
                _ => {
                    *state = Some(State {
                        stamp,
                        checked: Instant::now(),
                        library: Arc::new(Library::load(&self.folders)),
                        resolved: None,
                    });
                }
            }
        }
        let s = state.as_mut().expect("read above");
        if let Some((g, snapshot)) = &s.resolved
            && *g == generation
        {
            return Ok(snapshot.clone());
        }
        let names = group_names(index)?;
        let declarations = s.library.resolve(&|name| names.get(name).copied());
        let problems: Vec<Problem> = s.library.problems().chain(&declarations.problems).cloned().collect();
        let snapshot = Snapshot {
            declarations: Arc::new(declarations),
            stamp: s.stamp,
            problems: Arc::new(problems),
        };
        s.resolved = Some((generation, snapshot.clone()));
        Ok(snapshot)
    }
}

/// Semi-global groups by the names an `impl` block can use: the GLOB's name, and the same
/// with everything but letters and digits left out (`TV Globals` as `TVGlobals`). A name two
/// groups share names neither.
fn group_names(index: &plumb_db::Index) -> Result<HashMap<String, u32>> {
    let mut found: HashMap<String, Option<u32>> = HashMap::new();
    for (group, name) in index.semiglobal_names()? {
        let Ok(group) = u32::try_from(group) else { continue };
        let squeezed: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
        let mut names = vec![name];
        if !squeezed.is_empty() && squeezed != names[0] {
            names.push(squeezed);
        }
        for n in names {
            found
                .entry(n)
                .and_modify(|g| {
                    if *g != Some(group) {
                        *g = None;
                    }
                })
                .or_insert(Some(group));
        }
    }
    Ok(found.into_iter().filter_map(|(n, g)| Some((n, g?))).collect())
}

/// A hash of every `.sima` file's path, size and modification time under `folders`.
fn stamp(folders: &[PathBuf]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for folder in folders {
        folder.hash(&mut h);
        let mut files: Vec<(PathBuf, u64, Option<SystemTime>)> = walkdir::WalkDir::new(folder)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "sima"))
            .map(|e| {
                let meta = e.metadata().ok();
                (
                    e.path().to_path_buf(),
                    meta.as_ref().map_or(0, |m| m.len()),
                    meta.and_then(|m| m.modified().ok()),
                )
            })
            .collect();
        files.sort();
        files.hash(&mut h);
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_follows_edits() {
        let dir = std::env::temp_dir().join(format!("plumb-library-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let folders = vec![dir.clone(), dir.join("missing")];
        let empty = stamp(&folders);
        std::fs::write(dir.join("a.sima"), "#[bhav(0x0123)]\nextern fn a();\n").unwrap();
        let one = stamp(&folders);
        assert_ne!(empty, one);
        std::fs::write(dir.join("notes.txt"), "not a library file").unwrap();
        assert_eq!(stamp(&folders), one);
        std::fs::write(dir.join("a.sima"), "#[bhav(0x0123)]\nextern fn longer_name();\n").unwrap();
        assert_ne!(stamp(&folders), one);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
