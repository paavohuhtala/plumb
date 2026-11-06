//! Typed, byte-exact parsing and serialization of the coding-relevant Sims 2 resources.
//! Each format is documented under `docs/formats/`.
//!
//! Every parser keeps all stored bytes, so `parse` followed by `to_bytes` reproduces its input.
//! Structures a parser recognises but doesn't decode are kept as opaque bytes; input that
//! contradicts its own header is an error.

pub mod bcon;
pub mod bhav;
pub mod bin;
pub mod cpf;
pub mod glob;
pub mod objd;
pub mod objf;
pub mod rcol;
pub mod slot;
pub mod str;
pub mod tprp;
pub mod trcn;
pub mod ttab;
pub mod txmt;
pub mod txtr;

pub use bcon::Bcon;
pub use bhav::Bhav;
pub use cpf::Cpf;
pub use glob::Glob;
pub use objd::Objd;
pub use objf::Objf;
pub use slot::Slot;
pub use str::StrTable;
pub use tprp::Tprp;
pub use trcn::Trcn;
pub use ttab::Ttab;
