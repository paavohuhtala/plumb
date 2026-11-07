//! Opening packages for a request. One whose resources would decompress past its budget
//! ([`Package::check_budget`]) is refused before anything in it is read, since a small crafted
//! package can otherwise expand to gigabytes.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use plumb_core::Package;
use plumb_db::{Index, Winner};

/// A package refused for what its resources would decompress to.
#[derive(Debug)]
pub struct OverBudget(pub String);

impl std::fmt::Display for OverBudget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for OverBudget {}

/// Fails with [`OverBudget`] if reading every resource of `package`, at `path`, would give more
/// than its budget.
pub fn check(path: &Path, package: &Package) -> Result<()> {
    package
        .check_budget()
        .map_err(|e| OverBudget(format!("{} isn't read: {e}", path.display())).into())
}

/// The package at `path`, mapped.
pub fn open(path: &Path) -> Result<Package> {
    let package = Package::open_mapped(path).with_context(|| format!("opening {}", path.display()))?;
    check(path, &package)?;
    Ok(package)
}

/// The package at `path`, read into memory, so the file stays free to replace while it's held.
pub fn read(path: &Path) -> Result<Package> {
    let package = Package::open(path).with_context(|| format!("reading {}", path.display()))?;
    check(path, &package)?;
    Ok(package)
}

/// The indexed package at `path`, from the packages `index` holds open for this request.
pub fn indexed(index: &Index, path: &str) -> Result<Arc<Package>> {
    let package = index.package(path)?;
    check(Path::new(path), &package)?;
    Ok(package)
}

/// The decompressed contents of a winning copy.
pub fn contents(index: &Index, winner: &Winner) -> Result<Vec<u8>> {
    indexed(index, &winner.path)?;
    index.contents(winner)
}
