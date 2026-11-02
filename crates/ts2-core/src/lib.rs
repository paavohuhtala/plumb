//! Shared infrastructure for the TS2 modding toolchain: resource keys, DBPF packages,
//! RefPack compression and install discovery.

pub mod dbpf;
pub mod install;
pub mod key;
pub mod refpack;

pub use dbpf::Package;
pub use key::{ResourceKey, TypeId};
