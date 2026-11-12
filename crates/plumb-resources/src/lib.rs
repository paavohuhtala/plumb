//! Typed, byte-exact parsing and serialization of the coding-relevant Sims 2 resources, and
//! read-only views of the scenegraph resources previews need. Each module names the document
//! that describes its format.
//!
//! Every coding-resource parser keeps all stored bytes, so `parse` followed by `to_bytes`
//! reproduces its input. Structures a parser recognises but doesn't decode are kept as opaque
//! bytes; input that contradicts its own header is an error.
//!
//! Of the scenegraph resources, textures are read-only views: [`txtr::Txtr`] and [`txtr::Lifo`]
//! decode only what previews show and have no `to_bytes`. A material is read both ways:
//! [`txmt::Material`] keeps every byte for its text form, and [`txmt::Txmt`] is the view of it
//! previews read. [`rcol`] holds the helpers their readers share.

pub mod bcon;
pub mod bhav;
pub mod bin;
pub mod cpf;
pub mod glob;
pub mod objd;
pub mod objf;
pub mod olua;
pub mod rcol;
pub mod scenegraph;
pub mod slot;
pub mod str;
pub mod thumbnail;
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
pub use olua::Olua;
pub use slot::Slot;
pub use str::StrTable;
pub use tprp::Tprp;
pub use trcn::Trcn;
pub use ttab::Ttab;
