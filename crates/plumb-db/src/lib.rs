//! The analysis database: every package of an install, what it is to the game, its entries and
//! a hash of every entry's decompressed contents. Design: `docs/ide-design.md#index-and-queries`.

mod diff;
mod index;
mod query;
pub mod scan;

pub use diff::Diffed;
pub use index::{Index, Updated};
pub use query::{Copy, GroupQuery, KeyQuery, Layer, OverrideSummary, Totals, Version, history};
pub use scan::{Found, Role, scan_install, scan_user};
