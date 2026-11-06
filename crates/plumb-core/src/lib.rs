//! Shared infrastructure for the TS2 modding toolchain: resource keys, DBPF packages,
//! RefPack compression, name hashes and install discovery.

pub mod dbpf;
pub mod hash;
pub mod install;
pub mod key;
pub mod refpack;

pub use dbpf::Package;
pub use key::{GLOBAL_GROUP, ResourceKey, SCENEGRAPH_GROUP, TypeId};
