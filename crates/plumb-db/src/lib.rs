//! The analysis database: every package of an install, what it is to the game, its entries and
//! a hash of every entry's decompressed contents. Design: `docs/ide-design.md#index-and-queries`.

mod diff;
mod index;
mod paths;
mod query;
pub mod scan;

pub use diff::Diffed;
pub use index::{Index, Updated};
pub use paths::IndexPaths;
pub use query::{Copy, EntryRow, GroupQuery, KeyQuery, Layer, OverrideSummary, PackageRow, Totals, Version, history};
pub use scan::{Found, Role, scan_install, scan_user};
