//! Neighbourhoods: where their folders are, reading them consistently while the game may be
//! saving, and the save resources that sims, families, relationships, memories and lots are
//! browsed from. Design: `docs/save-editing.md`; formats: `docs/formats/neighbourhood.md`.
//!
//! Every parser keeps the bytes it doesn't decode, so `parse` followed by `to_bytes` gives back
//! its input. Saves are opened read-only: the only files written are working copies
//! ([`copy`]), in Plumb's data directory.

pub mod address;
pub mod character;
pub mod copy;
pub mod edit;
pub mod fami;
pub mod famt;
pub mod fields;
#[cfg(any(test, feature = "fixture"))]
pub mod fixture;
pub mod hood;
pub mod idno;
pub mod layout;
pub mod ltxt;
pub mod ngbh;
pub mod pops;
pub mod read;
pub mod rebuild;
pub mod scid;
pub mod sdsc;
pub mod srel;
mod text;

pub use address::{Address, HoodRef, Source};
pub use character::{Character, Characters};
pub use copy::{Copies, EditRequest, WorkingCopy};
pub use edit::{Edit, Edits};
pub use fami::Fami;
pub use famt::Famt;
pub use hood::Hood;
pub use idno::Idno;
pub use layout::{HoodFolder, HoodPackage, Origin};
pub use ltxt::Ltxt;
pub use ngbh::Ngbh;
pub use pops::Pops;
pub use scid::Scid;
pub use sdsc::Sdsc;
pub use srel::Srel;

use plumb_core::TypeId;
pub use plumb_resources::bin::{Error, Result};

/// The save resource types this crate decodes, and the others a neighbourhood holds.
pub mod types {
    use super::TypeId;

    /// Sim description, one per NID.
    pub const SDSC: TypeId = TypeId(0xAACE_2EFB);
    /// One direction of a relationship, instance `(NID a << 16) | NID b`.
    pub const SREL: TypeId = TypeId(0xCC36_4C2A);
    pub const FAMI: TypeId = TypeId::fourcc(b"FAMI");
    /// Family ties, one per neighbourhood.
    pub const FAMT: TypeId = TypeId(0x8C87_0743);
    /// Memories and tokens, one per neighbourhood.
    pub const NGBH: TypeId = TypeId::fourcc(b"NGBH");
    /// Lot description, one per lot.
    pub const LTXT: TypeId = TypeId(0x0BF9_99E7);
    /// Neighbourhood ID.
    pub const IDNO: TypeId = TypeId(0xAC8A_7A2E);
    /// Genetics table: the NIDs whose `SDNA` the game reads.
    pub const POPS: TypeId = TypeId(0x2C31_0F46);
    pub const SDNA: TypeId = TypeId(0xEBFE_E33F);
    /// Next-NID hint.
    pub const SCID: TypeId = TypeId(0xCC2A_6A34);
    /// Wants and fears.
    pub const SWAF: TypeId = TypeId(0xCD95_548E);
    /// Business.
    pub const BNFO: TypeId = TypeId(0x104F_6A6E);
}

/// The group of every save resource in a neighbourhood package.
pub const HOOD_GROUP: u32 = 0xFFFF_FFFF;

/// The types with a parser here, by name.
pub const DECODED: [(&str, TypeId); 9] = [
    ("SDSC", types::SDSC),
    ("SREL", types::SREL),
    ("FAMI", types::FAMI),
    ("FAMT", types::FAMT),
    ("NGBH", types::NGBH),
    ("LTXT", types::LTXT),
    ("IDNO", types::IDNO),
    ("POPS", types::POPS),
    ("SCID", types::SCID),
];

/// The name of a decoded type.
pub fn type_name(type_id: TypeId) -> Option<&'static str> {
    DECODED.iter().find(|(_, t)| *t == type_id).map(|(n, _)| *n)
}

/// What parsing one resource gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoundTrip {
    /// It parsed and serialised back to the same bytes; the version it carries.
    Same {
        version: u32,
    },
    /// It parsed but serialised to other bytes.
    Differs {
        version: u32,
    },
    Failed(String),
}

/// How `data`, a resource of type `type_id`, parses and serialises back. `None` for a type
/// without a parser here.
pub fn round_trip(type_id: TypeId, data: &[u8]) -> Option<RoundTrip> {
    fn check<T>(
        parsed: Result<T>,
        data: &[u8],
        to_bytes: impl Fn(&T) -> Vec<u8>,
        version: impl Fn(&T) -> u32,
    ) -> RoundTrip {
        match parsed {
            Ok(v) if to_bytes(&v) == data => RoundTrip::Same { version: version(&v) },
            Ok(v) => RoundTrip::Differs { version: version(&v) },
            Err(e) => RoundTrip::Failed(e.to_string()),
        }
    }
    Some(match type_id {
        types::SDSC => check(Sdsc::parse(data), data, Sdsc::to_bytes, |s| s.data_version),
        types::SREL => check(Srel::parse(data), data, Srel::to_bytes, |s| s.version),
        types::FAMI => check(Fami::parse(data), data, Fami::to_bytes, |f| f.version),
        types::FAMT => check(Famt::parse(data), data, Famt::to_bytes, |f| f.version),
        types::NGBH => check(Ngbh::parse(data), data, Ngbh::to_bytes, |n| n.version),
        types::LTXT => check(Ltxt::parse(data), data, Ltxt::to_bytes, |l| u32::from(l.version)),
        types::IDNO => check(Idno::parse(data), data, Idno::to_bytes, |i| i.version),
        types::POPS => check(Pops::parse(data), data, Pops::to_bytes, |p| p.version),
        types::SCID => check(Scid::parse(data), data, Scid::to_bytes, |s| s.version),
        _ => return None,
    })
}
