//! The analysis database: every package of an install, what it is to the game, its entries and
//! a hash of every entry's decompressed contents. Design: `docs/ide-design.md#index-and-queries`.
//!
//! Lua scripts (OLUA, GLUA) are indexed by name and by what their functions touch, and the
//! references between trees, string tables and scripts resolve in both directions: see
//! `docs/formats/objlua.md#in-the-index`.

mod catalog;
mod derive;
mod diff;
mod digest;
mod facets;
mod guids;
mod index;
mod live;
mod lua;
mod mods;
mod packs;
mod paths;
mod provenance;
mod query;
pub mod scan;
mod search;
#[cfg(test)]
mod testing;
mod view;
mod xref;

pub use catalog::ObjectRow;
pub use derive::{Derivation, Derived, Ref, derive};
pub use diff::Diffed;
pub use digest::PackageDigest;
pub use facets::{FacetColumn, FacetKind, FacetRow, FacetValue, Facets, facet_columns};
pub use index::{Index, IndexNeedsRebuild, Updated, is_local};
pub use mods::{LiveCopy, UserEntry, read_per_package};
pub use packs::{PackChange, PackChangeKind, PackChanges};
pub use paths::IndexPaths;
pub use provenance::{Confidence, KNOWN_MODS, KnownMod, Provenance, is_neighbourhood, known_mod_of};
pub use query::{Copy, EntryRow, GroupQuery, KeyQuery, Layer, OverrideSummary, PackageRow, Totals, Version, history};
pub use scan::{Found, Role, scan_install, scan_user};
pub use search::Hit;
pub use view::GroupView;
pub use xref::{GLOBAL_GROUP, Groups, Incoming, Outgoing, Winner};
