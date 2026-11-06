//! Working copies of neighbourhoods ([save-editing.md](../../../docs/save-editing.md#working-copies)):
//! a snapshot of one neighbourhood folder and `NeighborhoodManager.package` in Plumb's data
//! directory, never under the user-data root, with the edits made to it.
//!
//! ```text
//! saves/N001/2026-11-06-1915/
//! ├── base/            # the snapshot, never changed: N001/…, NeighborhoodManager.package
//! ├── work/            # the files the edits changed, the rest read from base/
//! ├── edits.toml       # the edits, in order
//! └── manifest.toml    # every snapshot file's path, size, modification time and hash
//! ```
//!
//! Paths in the manifest are relative to `Neighborhoods/`. `work/` is rebuilt from `base/` and
//! the edits whenever they change, so the copy is always a complete neighbourhood.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, bail};
use plumb_core::Package;
use serde::{Deserialize, Serialize};

use crate::address::Source;
use crate::edit::{self, Edit, Edits};
use crate::layout::{HoodFolder, Origin};
use crate::read::{self, Stamp};
use crate::rebuild;

/// The manager package's name in `Neighborhoods/` and in a snapshot.
pub const MANAGER: &str = "NeighborhoodManager.package";
const EDITS: &str = "edits.toml";
const MANIFEST: &str = "manifest.toml";

/// Snapshots retried before giving up on a neighbourhood the game keeps writing.
const ATTEMPTS: usize = 3;

/// The working copies under one directory, `saves/` in Plumb's data directory.
#[derive(Debug, Clone)]
pub struct Copies {
    dir: PathBuf,
}

/// What a snapshot was taken of, and each file's state then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The neighbourhood's folder ID: `N001`.
    pub hood: String,
    /// A template's pack code; `None` for the user's neighbourhood.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// The folder the snapshot was taken from.
    pub source: PathBuf,
    /// When, in UTC: `2026-11-06T19:15:02Z`.
    pub taken: String,
    #[serde(default, rename = "file")]
    pub files: Vec<FileState>,
}

/// One snapshot file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileState {
    /// Relative to `Neighborhoods/`, with `/`: `N001/N001_Neighborhood.package`.
    pub path: String,
    pub size: u64,
    /// Nanoseconds since 1970.
    pub modified: u64,
    /// xxh3-128, hex.
    pub hash: String,
}

/// A working copy.
#[derive(Debug, Clone)]
pub struct WorkingCopy {
    /// The folder name: `2026-11-06-1915`.
    pub id: String,
    pub dir: PathBuf,
    pub manifest: Manifest,
    pub edits: Edits,
}

/// One edit asked for: set `field` of `target` to `value`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditRequest {
    pub target: String,
    pub field: String,
    pub value: i32,
}

/// What a rebase did with each edit.
#[derive(Debug, Clone, Default)]
pub struct Rebased {
    /// The edits whose old value the new save still holds, applied again.
    pub replayed: Vec<Edit>,
    /// The others, each with the value the new save holds (`None`: the target is gone) and why.
    pub conflicts: Vec<Conflict>,
}

#[derive(Debug, Clone)]
pub struct Conflict {
    pub edit: Edit,
    pub now: Option<i32>,
    pub reason: String,
}

impl Copies {
    /// The copies under `dir`, which must not be inside `user_dir`, the user-data root.
    pub fn new(dir: &Path, user_dir: Option<&Path>) -> Result<Self> {
        let dir = std::path::absolute(dir)?;
        if let Some(user) = user_dir
            && inside(&dir, &std::path::absolute(user)?)
        {
            bail!(
                "working copies can't live under the user-data root ({}); set saves_dir in plumb.local.toml",
                dir.display()
            );
        }
        Ok(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Every working copy, by neighbourhood and ID. Folders that aren't readable copies are
    /// left out.
    pub fn list(&self) -> Vec<WorkingCopy> {
        let mut out = Vec::new();
        for hood in subdirs(&self.dir) {
            for dir in subdirs(&hood) {
                if let Ok(copy) = WorkingCopy::open(&dir) {
                    out.push(copy);
                }
            }
        }
        out.sort_by(|a, b| (&a.manifest.hood, &a.id).cmp(&(&b.manifest.hood, &b.id)));
        out
    }

    /// The copy with ID `id`.
    pub fn open(&self, id: &str) -> Result<WorkingCopy> {
        if id.is_empty() || id.contains(['/', '\\']) || id.starts_with('.') {
            bail!("{id} is not a working copy's ID");
        }
        for hood in subdirs(&self.dir) {
            let dir = hood.join(id);
            if dir.join(MANIFEST).is_file() {
                return WorkingCopy::open(&dir);
            }
        }
        bail!("no working copy {id}")
    }

    /// A new working copy of `source`, with `manager`, the user-data root's
    /// `NeighborhoodManager.package`, if there is one. Only reads `source`.
    pub fn create(&self, source: &HoodFolder, manager: Option<&Path>) -> Result<WorkingCopy> {
        let template = match &source.origin {
            Origin::User => None,
            Origin::Template { pack } => Some((*pack).to_owned()),
            Origin::Copy(_) => bail!("a working copy is copied from a neighbourhood, not another copy"),
        };
        let id = self.new_id();
        let dir = self.dir.join(&source.id).join(&id);
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let made = (|| {
            let files = snapshot(source, manager, &dir.join("base"))?;
            let manifest = Manifest {
                hood: source.id.clone(),
                template,
                source: source.path.clone(),
                taken: utc_now(),
                files,
            };
            write_atomic(&dir.join(MANIFEST), toml::to_string(&manifest)?.as_bytes())?;
            WorkingCopy::open(&dir)
        })();
        if made.is_err() {
            let _ = std::fs::remove_dir_all(&dir);
        }
        made
    }

    /// An ID no copy has: the time in UTC to the minute, with `-2`, `-3`, … when taken.
    fn new_id(&self) -> String {
        let stem = utc_now()[..16].replace(['T', ':'], "-");
        let stem = format!("{}{}", &stem[..13], &stem[14..]);
        let taken: BTreeSet<String> = subdirs(&self.dir)
            .iter()
            .flat_map(|h| subdirs(h))
            .filter_map(|d| Some(d.file_name()?.to_str()?.to_owned()))
            .collect();
        (1..)
            .map(|n| if n == 1 { stem.clone() } else { format!("{stem}-{n}") })
            .find(|id| !taken.contains(id))
            .expect("an unused ID")
    }
}

impl WorkingCopy {
    pub fn open(dir: &Path) -> Result<Self> {
        let path = dir.join(MANIFEST);
        let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let manifest: Manifest = toml::from_str(&text).with_context(|| format!("reading {}", path.display()))?;
        let id = dir
            .file_name()
            .and_then(|n| n.to_str())
            .context("a working copy's folder has a name")?
            .to_owned();
        Ok(Self {
            id,
            dir: dir.to_owned(),
            edits: Edits::read(&dir.join(EDITS))?,
            manifest,
        })
    }

    pub fn base(&self) -> PathBuf {
        self.dir.join("base")
    }

    pub fn work(&self) -> PathBuf {
        self.dir.join("work")
    }

    /// The copy as a neighbourhood folder: the snapshot with `work/` over it.
    pub fn folder(&self) -> HoodFolder {
        HoodFolder {
            id: self.manifest.hood.clone(),
            path: self.base().join(&self.manifest.hood),
            origin: Origin::Copy(self.id.clone()),
            overlay: Some(self.work().join(&self.manifest.hood)),
        }
    }

    /// The snapshot alone.
    fn base_folder(&self) -> HoodFolder {
        HoodFolder {
            overlay: None,
            ..self.folder()
        }
    }

    /// The files `work/` holds, relative to `Neighborhoods/`.
    pub fn changed_files(&self) -> Vec<String> {
        let mut out: Vec<String> = files_under(&self.work())
            .into_iter()
            .filter(|(rel, _)| !rel.ends_with(".tmp"))
            .map(|(rel, _)| rel)
            .collect();
        out.sort();
        out
    }

    /// Applies `requests` as one transaction: each sets a field of an entity in this copy,
    /// recorded against the snapshot's value. Setting a field back to that value removes its
    /// edit. Nothing is written unless every request applies.
    pub fn edit(&mut self, requests: &[EditRequest]) -> Result<Vec<Edit>> {
        let mut edits = self.edits.clone();
        let mut made = Vec::new();
        for r in requests {
            let address = self.own_address(&r.target)?;
            let field = crate::fields::find(address.kind(), &r.field)?;
            field.check(r.value)?;
            let package = self.base_package(&address)?;
            let old = edit::read(&package, &address, &field)?;
            let target = address.to_string();
            let edit = match edits
                .edits
                .iter()
                .position(|e| e.target == target && e.field == r.field)
            {
                Some(i) => {
                    let old = edits.edits[i].old;
                    if r.value == old {
                        edits.edits.remove(i);
                    } else {
                        edits.edits[i].new = r.value;
                    }
                    Edit {
                        target,
                        field: r.field.clone(),
                        old,
                        new: r.value,
                    }
                }
                None => {
                    let e = Edit {
                        target,
                        field: r.field.clone(),
                        old,
                        new: r.value,
                    };
                    if r.value != old {
                        edits.edits.push(e.clone());
                    }
                    e
                }
            };
            made.push(edit);
        }
        self.commit(edits)?;
        Ok(made)
    }

    /// `target` as an address in this copy, without its `?copy=`.
    fn own_address(&self, target: &str) -> Result<crate::Address> {
        let mut address: crate::Address = target.parse()?;
        let mut h = address.hood().clone();
        match &h.source {
            Source::User => {}
            Source::Copy(id) if *id == self.id => {}
            _ => bail!("{target} isn't in working copy {}", self.id),
        }
        if h.id != self.manifest.hood {
            bail!("{target} isn't in working copy {}, of {}", self.id, self.manifest.hood);
        }
        h.source = Source::User;
        set_hood(&mut address, h);
        Ok(address)
    }

    fn base_package(&self, address: &crate::Address) -> Result<Package> {
        let stem = address.hood().stem();
        let Some(p) = self.base_folder().package(&stem) else {
            bail!("working copy {} has no package {stem}", self.id);
        };
        Ok(Package::parse(
            std::fs::read(&p.path).with_context(|| format!("reading {}", p.path.display()))?,
        )?)
    }

    /// Writes `edits` and rebuilds `work/` from the snapshot and them. The packages are built
    /// and checked in memory before anything is written.
    fn commit(&mut self, edits: Edits) -> Result<()> {
        let built = self.build(&edits)?;
        let work = self.work();
        for (rel, bytes) in &built {
            let path = work.join(rel);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            write_atomic(&path, bytes)?;
        }
        for rel in self.changed_files() {
            if !built.contains_key(&rel) {
                let path = work.join(&rel);
                std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
            }
        }
        write_atomic(&self.dir.join(EDITS), edits.to_toml().as_bytes())?;
        self.edits = edits;
        Ok(())
    }

    /// The changed packages `edits` make of the snapshot, by path relative to `Neighborhoods/`.
    fn build(&self, edits: &Edits) -> Result<BTreeMap<String, Vec<u8>>> {
        let mut by_stem: BTreeMap<String, Vec<&Edit>> = BTreeMap::new();
        for e in &edits.edits {
            by_stem.entry(e.address()?.hood().stem()).or_default().push(e);
        }
        let mut out = BTreeMap::new();
        for (stem, edits) in by_stem {
            let address = edits[0].address()?;
            let package = self.base_package(&address)?;
            let changes = edit::changes(&package, edits.iter().copied())?;
            let bytes = rebuild::rebuild(&package, &changes)?;
            rebuild::check_same_except(&package, &Package::parse(bytes.clone())?, &changes)
                .with_context(|| format!("rebuilding {stem}"))?;
            let folder = self.base_folder();
            let path = folder.package(&stem).expect("the package was read").path;
            out.insert(self.relative(&path)?, bytes);
        }
        Ok(out)
    }

    /// `path`, a file of the snapshot, relative to `Neighborhoods/`.
    fn relative(&self, path: &Path) -> Result<String> {
        let rel = path.strip_prefix(self.base())?;
        Ok(rel.to_string_lossy().replace('\\', "/"))
    }

    /// The paths, relative to `Neighborhoods/`, whose files in `source` and `manager` differ
    /// from the snapshot, were added or were removed. Empty when the copy is fresh.
    pub fn changed_since(&self, source: &HoodFolder, manager: Option<&Path>) -> Result<Vec<String>> {
        let now: HashMap<String, PathBuf> = listing(source, manager).into_iter().collect();
        let mut out = Vec::new();
        for f in &self.manifest.files {
            let Some(path) = now.get(&f.path) else {
                out.push(f.path.clone());
                continue;
            };
            let stamp = Stamp::of(path)?;
            if stamp.len == f.size && nanos(stamp.modified) == f.modified {
                continue;
            }
            let (_, bytes) = read::read(path)?;
            if hash(&bytes) != f.hash {
                out.push(f.path.clone());
            }
        }
        let known: BTreeSet<&str> = self.manifest.files.iter().map(|f| f.path.as_str()).collect();
        out.extend(now.keys().filter(|p| !known.contains(p.as_str())).cloned());
        out.sort();
        Ok(out)
    }

    /// Takes a new snapshot of `source` and applies every edit whose old value the new save
    /// still holds; the rest are listed as conflicts and dropped.
    pub fn rebase(&mut self, source: &HoodFolder, manager: Option<&Path>) -> Result<Rebased> {
        let fresh = self.dir.join("base.new");
        let _ = std::fs::remove_dir_all(&fresh);
        let files = snapshot(source, manager, &fresh)?;
        let mut result = Rebased::default();
        let fresh_folder = HoodFolder {
            path: fresh.join(&self.manifest.hood),
            ..self.base_folder()
        };
        for e in &self.edits.edits {
            let now = (|| -> Result<i32> {
                let (address, field) = e.resolve()?;
                let stem = address.hood().stem();
                let Some(p) = fresh_folder.package(&stem) else {
                    bail!("the neighbourhood has no package {stem}");
                };
                let package = Package::parse(std::fs::read(&p.path)?)?;
                edit::read(&package, &address, &field)
            })();
            match now {
                Ok(now) if now == e.old => result.replayed.push(e.clone()),
                Ok(now) => result.conflicts.push(Conflict {
                    edit: e.clone(),
                    now: Some(now),
                    reason: if now == e.new {
                        "the save already holds the new value".to_owned()
                    } else {
                        format!("the save now holds {now}")
                    },
                }),
                Err(err) => result.conflicts.push(Conflict {
                    edit: e.clone(),
                    now: None,
                    reason: format!("{err:#}"),
                }),
            }
        }
        let old = self.dir.join("base.old");
        let _ = std::fs::remove_dir_all(&old);
        std::fs::rename(self.base(), &old).context("setting the old snapshot aside")?;
        if let Err(e) = std::fs::rename(&fresh, self.base()) {
            std::fs::rename(&old, self.base())?;
            return Err(e).context("putting the new snapshot in place");
        }
        let _ = std::fs::remove_dir_all(&old);
        self.manifest.files = files;
        self.manifest.source = source.path.clone();
        self.manifest.taken = utc_now();
        write_atomic(&self.dir.join(MANIFEST), toml::to_string(&self.manifest)?.as_bytes())?;
        self.commit(Edits {
            edits: result.replayed.clone(),
        })?;
        Ok(result)
    }

    /// Deletes the copy.
    pub fn discard(self) -> Result<()> {
        std::fs::remove_dir_all(&self.dir).with_context(|| format!("removing {}", self.dir.display()))?;
        if let Some(hood) = self.dir.parent()
            && subdirs(hood).is_empty()
        {
            let _ = std::fs::remove_dir(hood);
        }
        Ok(())
    }

    /// The `Neighborhoods/` relative paths whose files in `work/` don't match what the snapshot
    /// and the edits build: nothing outside the edited packages changed, each edited package
    /// keeps every resource key, and each holds exactly the edits.
    pub fn verify(&self) -> Result<()> {
        let built = self.build(&self.edits)?;
        let changed = self.changed_files();
        let expected: Vec<&String> = built.keys().collect();
        if changed.iter().collect::<Vec<_>>() != expected {
            bail!(
                "work/ holds {} but the edits change {}",
                changed.join(", "),
                built.keys().cloned().collect::<Vec<_>>().join(", ")
            );
        }
        for (rel, bytes) in &built {
            let path = self.work().join(rel);
            let on_disk = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            if on_disk != *bytes {
                bail!("{rel} in work/ isn't what the edits build");
            }
        }
        Ok(())
    }
}

/// The same address in neighbourhood `h`.
fn set_hood(address: &mut crate::Address, h: crate::HoodRef) {
    use crate::Address as A;
    match address {
        A::Hood(x) | A::Sim(x, _) | A::Family(x, _) | A::Relationship(x, ..) | A::Memory(x, ..) | A::Lot(x, _) => {
            *x = h
        }
    }
}

/// Every file of `source` and `manager`, by path relative to `Neighborhoods/`.
fn listing(source: &HoodFolder, manager: Option<&Path>) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = files_under(&source.path)
        .into_iter()
        .map(|(rel, path)| (format!("{}/{rel}", source.id), path))
        .collect();
    if let Some(m) = manager.filter(|m| m.is_file()) {
        out.push((MANAGER.to_owned(), m.to_owned()));
    }
    out
}

/// Copies every file of `source` and `manager` into `dest`, as of one moment: if any file
/// changed while the others were copied, it starts again.
fn snapshot(source: &HoodFolder, manager: Option<&Path>, dest: &Path) -> Result<Vec<FileState>> {
    for _ in 0..ATTEMPTS {
        let _ = std::fs::remove_dir_all(dest);
        let files = listing(source, manager);
        let mut states = Vec::with_capacity(files.len());
        for (rel, path) in &files {
            let (stamp, bytes) = read::read(path)?;
            let to = dest.join(rel);
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&to, &bytes).with_context(|| format!("writing {}", to.display()))?;
            states.push((
                path.clone(),
                stamp,
                FileState {
                    path: rel.clone(),
                    size: stamp.len,
                    modified: nanos(stamp.modified),
                    hash: hash(&bytes),
                },
            ));
        }
        let same_files = listing(source, manager).len() == files.len();
        let unchanged = states.iter().all(|(p, stamp, _)| Stamp::of(p).ok() == Some(*stamp));
        if same_files && unchanged {
            return Ok(states.into_iter().map(|(_, _, s)| s).collect());
        }
    }
    let _ = std::fs::remove_dir_all(dest);
    bail!(
        "{} kept changing while it was copied; is the game saving?",
        source.path.display()
    )
}

/// Every file under `dir`, recursively, by path relative to it with `/`.
fn files_under(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(rel) = path.strip_prefix(dir) {
                out.push((rel.to_string_lossy().replace('\\', "/"), path));
            }
        }
    }
    out.sort();
    out
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    out.sort();
    out
}

/// Whether `path` is `root` or under it, comparing case-insensitively as Windows does.
fn inside(path: &Path, root: &Path) -> bool {
    let norm = |p: &Path| {
        p.components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect::<Vec<_>>()
    };
    norm(path).starts_with(&norm(root))
}

/// Writes `bytes` to `path` through a temporary file beside it, so a reader never sees half a
/// file.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

/// A file's hash in the manifest: xxh3-128 in hex.
pub fn hash(bytes: &[u8]) -> String {
    format!("{:032x}", xxhash_rust::xxh3::xxh3_128(bytes))
}

fn nanos(time: Option<SystemTime>) -> u64 {
    time.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64)
}

/// The time now in UTC: `2026-11-06T19:15:02Z`.
pub fn utc_now() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Days since 1970 to a civil date (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests;
