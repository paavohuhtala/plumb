//! Opening packages the daemon reads outside the indexes. One whose resources would decompress
//! past its budget ([`Package::check_budget`]) is refused before anything in it is read, since a
//! small crafted package can otherwise expand to gigabytes; the indexes' own reads check it the
//! same way.

use std::path::Path;

use anyhow::{Context as _, Result};
use plumb_core::Package;
use plumb_core::dbpf::DbpfError;

/// The package at `path`, mapped.
pub fn open(path: &Path) -> Result<Package> {
    let package = Package::open_mapped(path).with_context(|| format!("opening {}", path.display()))?;
    package
        .check_budget()
        .with_context(|| format!("reading {}", path.display()))?;
    Ok(package)
}

/// The package at `path`, read into memory, so the file stays free to replace while it's held.
pub fn read(path: &Path) -> Result<Package> {
    let package = Package::open(path).with_context(|| format!("reading {}", path.display()))?;
    package
        .check_budget()
        .with_context(|| format!("reading {}", path.display()))?;
    Ok(package)
}

/// Whether `e` refused a package over its budget.
pub fn over_budget(e: &anyhow::Error) -> bool {
    e.chain()
        .any(|c| matches!(c.downcast_ref::<DbpfError>(), Some(DbpfError::OverBudget { .. })))
}
