//! The fields a working copy can edit, the safe edits of
//! [save-editing.md](../../../docs/save-editing.md#2-safe-edits): each changes one value inside a
//! resource that already exists. A field is named by its address's kind and a path
//! (`skills.cooking` on a sim, `daily` on a relationship, `funds` on a family), and reads and
//! writes the resource's bytes through its parser, so every other byte stays as it was.

use anyhow::{Result, bail};
use plumb_core::TypeId;

use crate::sdsc::field as pd;
use crate::{Address, Fami, Sdsc, Srel, types};

/// An editable field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// The kind of address it is on: `sim`, `relationship`, `family`.
    pub kind: &'static str,
    /// `skills.cooking`, `daily`, `funds`.
    pub path: String,
    pub min: i32,
    pub max: i32,
    /// Whether an in-game check has shown the game reads the field and keeps it through a save.
    pub verified: bool,
    at: At,
}

/// Where a field's value is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum At {
    PersonData(usize),
    /// An `SREL` value.
    Value(usize),
    Funds,
}

/// The personality total CAS gives an adult, in person-data units (25 points of 100).
pub const PERSONALITY_TOTAL: i32 = 2500;

/// Every editable field.
pub fn all() -> Vec<Field> {
    let sim = |group: &str, name: &str, index: usize| Field {
        kind: "sim",
        path: format!("{group}.{name}"),
        min: 0,
        max: 1000,
        verified: false,
        at: At::PersonData(index),
    };
    let mut out: Vec<Field> = pd::SKILLS.iter().map(|&(n, i)| sim("skills", n, i)).collect();
    out.extend(pd::PERSONALITY.iter().map(|&(n, i, _)| sim("personality", n, i)));
    out.extend(pd::INTERESTS.iter().map(|&(n, i)| sim("interests", n, i)));
    for (name, index) in [("daily", 0), ("lifetime", 2)] {
        out.push(Field {
            kind: "relationship",
            path: name.to_owned(),
            min: -100,
            max: 100,
            verified: false,
            at: At::Value(index),
        });
    }
    out.push(Field {
        kind: "family",
        path: "funds".to_owned(),
        min: 0,
        max: 999_999_999,
        verified: false,
        at: At::Funds,
    });
    out
}

/// The field `path` on an address of kind `kind`.
pub fn find(kind: &str, path: &str) -> Result<Field> {
    let fields = all();
    if let Some(f) = fields.iter().find(|f| f.kind == kind && f.path == path) {
        return Ok(f.clone());
    }
    let names: Vec<&str> = fields
        .iter()
        .filter(|f| f.kind == kind)
        .map(|f| f.path.as_str())
        .collect();
    if names.is_empty() {
        bail!("a {kind} has no editable fields");
    }
    bail!("a {kind} has no editable field {path}; it has {}", names.join(", "))
}

/// The resource an address's fields live in, as its type and instance in its package.
pub fn resource_of(address: &Address) -> Result<(TypeId, u32)> {
    Ok(match address {
        Address::Sim(_, nid) => (types::SDSC, u32::from(*nid)),
        Address::Relationship(_, a, b) => (types::SREL, u32::from(*a) << 16 | u32::from(*b)),
        Address::Family(_, family) => (types::FAMI, *family),
        other => bail!("a {} has no editable fields", other.kind()),
    })
}

impl Field {
    /// Whether `value` is in the field's range.
    pub fn check(&self, value: i32) -> Result<()> {
        if value < self.min || value > self.max {
            bail!("{} takes {} to {}, not {value}", self.path, self.min, self.max);
        }
        Ok(())
    }

    /// The value in `data`, a resource of the field's type.
    pub fn read(&self, data: &[u8]) -> Result<i32> {
        Ok(match self.at {
            At::PersonData(i) => {
                let sdsc = Sdsc::parse(data)?;
                match sdsc.person_data.get(i) {
                    Some(&w) => i32::from(w as i16),
                    None => bail!("this SDSC stores no person data word {i:#04X}"),
                }
            }
            At::Value(i) => match Srel::parse(data)?.values.get(i) {
                Some(&v) => v,
                None => bail!("this SREL stores no value {i}"),
            },
            At::Funds => Fami::parse(data)?.funds,
        })
    }

    /// `data` with the field set to `value`. Everything else serialises as it parsed, which
    /// the check after writing confirms: the result parses, reads `value` back, and with the old
    /// value put back is the input.
    pub fn write(&self, data: &[u8], value: i32) -> Result<Vec<u8>> {
        self.check(value)?;
        let old = self.read(data)?;
        let out = self.set(data, value)?;
        if self.read(&out)? != value || self.set(&out, old)? != data {
            bail!("writing {} changed more than the field", self.path);
        }
        Ok(out)
    }

    fn set(&self, data: &[u8], value: i32) -> Result<Vec<u8>> {
        Ok(match self.at {
            At::PersonData(i) => {
                let mut sdsc = Sdsc::parse(data)?;
                let Some(word) = sdsc.person_data.get_mut(i) else {
                    bail!("this SDSC stores no person data word {i:#04X}");
                };
                *word = value as i16 as u16;
                sdsc.to_bytes()
            }
            At::Value(i) => {
                let mut srel = Srel::parse(data)?;
                let Some(v) = srel.values.get_mut(i) else {
                    bail!("this SREL stores no value {i}");
                };
                *v = value;
                srel.to_bytes()
            }
            At::Funds => {
                let mut fami = Fami::parse(data)?;
                fami.funds = value;
                fami.to_bytes()
            }
        })
    }

    /// The person-data word the field is, for a sim's field.
    pub fn person_data(&self) -> Option<usize> {
        match self.at {
            At::PersonData(i) => Some(i),
            _ => None,
        }
    }
}

/// The current personality total of `sdsc`, which CAS caps at [`PERSONALITY_TOTAL`] for adults.
pub fn personality_total(sdsc: &Sdsc) -> i32 {
    pd::PERSONALITY.iter().map(|&(_, i, _)| i32::from(sdsc.signed(i))).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sdsc::tests::sample;

    #[test]
    fn writes_only_the_field() {
        let data = sample(1, 2, &[(pd::COOKING, 400)], &[]).to_bytes();
        let cooking = find("sim", "skills.cooking").unwrap();
        assert_eq!(cooking.read(&data).unwrap(), 400);
        let out = cooking.write(&data, 1000).unwrap();
        assert_eq!(out.len(), data.len());
        let differing = data.iter().zip(&out).filter(|(a, b)| a != b).count();
        assert!((1..=2).contains(&differing));
        assert_eq!(cooking.read(&out).unwrap(), 1000);
        assert!(cooking.write(&data, 1001).is_err());

        let funds = find("family", "funds").unwrap();
        assert!(funds.check(-1).is_err());
        assert!(find("sim", "funds").is_err());
        assert!(find("lot", "name").is_err());
    }
}
