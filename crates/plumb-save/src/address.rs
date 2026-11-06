//! Key URIs of save entities ([save-editing.md](../../../docs/save-editing.md#addresses)):
//!
//! ```text
//! plumb:hood/N001                         plumb:hood/N001_University001
//! plumb:sim/N001/0x0012                   # NID
//! plumb:family/N001/3
//! plumb:relationship/N001/0x0012/0x0015   # one direction
//! plumb:memory/N001/0x0012/57             # owner NID, inventory number or index
//! plumb:lot/N001/11
//! ```
//!
//! `?template=<pack>` reads a Maxis template and `?copy=<id>` a working copy; without either an
//! address reads the user's neighbourhood. Numbers are decimal, or hex with `0x`; NIDs print in
//! hex, the rest in decimal.

use std::fmt;
use std::str::FromStr;

use anyhow::{Context as _, Result, anyhow, bail};

/// Where a neighbourhood is read from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    User,
    /// A Maxis template; the pack code, or any pack.
    Template(Option<String>),
    /// A working copy.
    Copy(String),
}

/// A neighbourhood or sub-neighbourhood.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HoodRef {
    /// The folder ID: `N001`.
    pub id: String,
    /// The sub-neighbourhood's part of the file stem: `University001`.
    pub sub: Option<String>,
    pub source: Source,
}

impl HoodRef {
    /// `N001`, or `N001_University001` for a sub-hood.
    pub fn stem(&self) -> String {
        match &self.sub {
            None => self.id.clone(),
            Some(sub) => format!("{}_{sub}", self.id),
        }
    }

    /// The same neighbourhood's sub-hood `sub` (`None`: the main one).
    pub fn with_sub(&self, sub: Option<&str>) -> Self {
        Self {
            sub: sub.map(str::to_owned),
            ..self.clone()
        }
    }

    fn query(&self) -> String {
        match &self.source {
            Source::User => String::new(),
            Source::Template(None) => "?template".to_owned(),
            Source::Template(Some(pack)) => format!("?template={pack}"),
            Source::Copy(id) => format!("?copy={id}"),
        }
    }

    pub fn uri(&self) -> String {
        Address::Hood(self.clone()).to_string()
    }

    pub fn sim(&self, nid: u16) -> String {
        Address::Sim(self.clone(), nid).to_string()
    }

    pub fn family(&self, family: u32) -> String {
        Address::Family(self.clone(), family).to_string()
    }

    pub fn lot(&self, lot: u32) -> String {
        Address::Lot(self.clone(), lot).to_string()
    }

    pub fn relationship(&self, a: u16, b: u16) -> String {
        Address::Relationship(self.clone(), a, b).to_string()
    }

    pub fn memory(&self, owner: u16, number: u32) -> String {
        Address::Memory(self.clone(), owner, number).to_string()
    }
}

/// A save entity.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Address {
    Hood(HoodRef),
    Sim(HoodRef, u16),
    Family(HoodRef, u32),
    /// What the first sim thinks of the second.
    Relationship(HoodRef, u16, u16),
    /// The owner's NID and the memory's inventory number, or its index in the owner's list
    /// before Nightlife.
    Memory(HoodRef, u16, u32),
    Lot(HoodRef, u32),
}

/// The kinds of address, as their URIs name them.
pub const KINDS: [&str; 6] = ["hood", "sim", "family", "relationship", "memory", "lot"];

impl Address {
    pub fn hood(&self) -> &HoodRef {
        match self {
            Self::Hood(h)
            | Self::Sim(h, _)
            | Self::Family(h, _)
            | Self::Relationship(h, ..)
            | Self::Memory(h, ..)
            | Self::Lot(h, _) => h,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Hood(_) => "hood",
            Self::Sim(..) => "sim",
            Self::Family(..) => "family",
            Self::Relationship(..) => "relationship",
            Self::Memory(..) => "memory",
            Self::Lot(..) => "lot",
        }
    }

    /// `text` as an address of kind `kind`: a full URI, the path without `plumb:`, or the
    /// path without its kind (`N001/0x12` for a sim).
    pub fn parse_as(kind: &str, text: &str) -> Result<Self> {
        let text = text.trim();
        let bare = text.strip_prefix("plumb:").unwrap_or(text);
        let first = bare.split(['/', '?']).next().unwrap_or_default();
        let address: Self = if KINDS.contains(&first) {
            bare.parse()?
        } else {
            format!("{kind}/{bare}").parse()?
        };
        if address.kind() != kind {
            bail!("{text} is a {} address, not a {kind}", address.kind());
        }
        Ok(address)
    }
}

/// A number in decimal, or hex with `0x`.
fn number(text: &str) -> Result<u32> {
    let parsed = match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => text.parse(),
    };
    parsed.with_context(|| format!("{text} is not a number"))
}

fn nid(text: &str) -> Result<u16> {
    u16::try_from(number(text)?).map_err(|_| anyhow!("{text} is not a NID"))
}

impl FromStr for Address {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let bare = text.strip_prefix("plumb:").unwrap_or(text);
        let (path, query) = bare.split_once('?').unwrap_or((bare, ""));
        let mut source = Source::User;
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            source = match key {
                "template" if value.is_empty() || value == "any" => Source::Template(None),
                "template" => Source::Template(Some(value.to_owned())),
                "copy" if !value.is_empty() => Source::Copy(value.to_owned()),
                _ => bail!("{text}: unknown parameter {pair}"),
            };
        }
        let parts: Vec<&str> = path.split('/').collect();
        let Some((&kind, rest)) = parts.split_first() else {
            bail!("{text} is not a save address");
        };
        let Some((&hood, rest)) = rest.split_first().filter(|(h, _)| !h.is_empty()) else {
            bail!("{text} names no neighbourhood");
        };
        let (id, sub) = match hood.split_once('_') {
            Some((id, sub)) => (id.to_owned(), Some(sub.to_owned())),
            None => (hood.to_owned(), None),
        };
        let h = HoodRef { id, sub, source };
        let wrong = || anyhow!("{text}: a {kind} address is plumb:{}", shape(kind));
        Ok(match (kind, rest) {
            ("hood", []) => Self::Hood(h),
            ("sim", [n]) => Self::Sim(h, nid(n)?),
            ("family", [f]) => Self::Family(h, number(f)?),
            ("relationship", [a, b]) => Self::Relationship(h, nid(a)?, nid(b)?),
            ("memory", [owner, n]) => Self::Memory(h, nid(owner)?, number(n)?),
            ("lot", [l]) => Self::Lot(h, number(l)?),
            _ if KINDS.contains(&kind) => return Err(wrong()),
            _ => bail!("{text}: unknown save address kind {kind}"),
        })
    }
}

fn shape(kind: &str) -> &'static str {
    match kind {
        "hood" => "hood/<hood>",
        "sim" => "sim/<hood>/<NID>",
        "family" => "family/<hood>/<family>",
        "relationship" => "relationship/<hood>/<NID>/<NID>",
        "memory" => "memory/<hood>/<owner NID>/<number>",
        _ => "lot/<hood>/<lot>",
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let h = self.hood();
        let stem = h.stem();
        write!(f, "plumb:{}/{stem}", self.kind())?;
        match self {
            Self::Hood(_) => {}
            Self::Sim(_, n) => write!(f, "/{n:#06X}")?,
            Self::Family(_, n) | Self::Lot(_, n) => write!(f, "/{n}")?,
            Self::Relationship(_, a, b) => write!(f, "/{a:#06X}/{b:#06X}")?,
            Self::Memory(_, owner, n) => write!(f, "/{owner:#06X}/{n}")?,
        }
        f.write_str(&h.query())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prints_every_kind() {
        for uri in [
            "plumb:hood/N001",
            "plumb:hood/N001_University001",
            "plumb:sim/N001/0x0012",
            "plumb:family/N001/3",
            "plumb:relationship/N001/0x0012/0x0015",
            "plumb:memory/N001/0x0012/57",
            "plumb:lot/N001/11?template=Base",
            "plumb:sim/N001/0x0001?copy=2026-11-06-1915",
        ] {
            let address: Address = uri.parse().unwrap();
            // Hex digits print upper case after a lower-case 0x.
            assert_eq!(address.to_string().to_lowercase(), uri.to_lowercase());
        }
    }

    #[test]
    fn reads_short_forms() {
        let sim = Address::parse_as("sim", "N001/18").unwrap();
        assert_eq!(sim, Address::parse_as("sim", "plumb:sim/N001/0x12").unwrap());
        assert_eq!(sim.to_string(), "plumb:sim/N001/0x0012");
        let hood = Address::parse_as("hood", "N001_University001?template=EP1").unwrap();
        assert_eq!(hood.hood().stem(), "N001_University001");
        assert_eq!(hood.hood().source, Source::Template(Some("EP1".into())));
        assert!(Address::parse_as("hood", "plumb:sim/N001/1").is_err());
        assert!("plumb:sim/N001".parse::<Address>().is_err());
        assert!("plumb:sim/N001/0x10000".parse::<Address>().is_err());
    }
}
