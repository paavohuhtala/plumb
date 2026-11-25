//! Plumb Launcher's core: installs, profiles, the packages a profile loads and how they group
//! into mods. The launcher app, the `plumb mods` commands and the daemon all call this crate;
//! none needs another running. Design: [mod-manager-design.md](../../../docs/mod-manager-design.md),
//! with PlumbEd's first needs in [launcher-mvp.md](../../../docs/launcher-mvp.md).

pub mod digests;
pub mod grouping;
pub mod install;
pub mod inventory;
pub mod launch;
pub mod mods;
pub mod profile;
pub mod state;
#[cfg(test)]
mod testing;

pub use digests::DigestCache;
pub use grouping::{Reason, Suggestion, suggest_groups};
pub use install::Install;
pub use inventory::{InstalledPackage, Inventory, inventory};
pub use launch::{game_running, launch};
pub use mods::{Mod, ModList, mod_list};
pub use plumb_db::PackageDigest;
pub use profile::{Profile, ProfileId};
pub use state::{ModRecord, ProfileState};
