//! `SREL`, one direction of a relationship: instance `(NID a << 16) | NID b` holds what *a*
//! thinks of *b* (**SimPE** `SRelWrapper.cs`).

use plumb_resources::bin::{Error, Put, Reader, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Srel {
    pub version: u32,
    /// Daily value, flags, lifetime value, family relation; more in later packs (word 9 holds a
    /// second flag word).
    pub values: Vec<i32>,
    pub tail: Vec<u8>,
}

/// Relationship flag bits in value 1 (**SimPE** `RelationshipStateBits`). SimPE calls bit 14
/// *family*, but it is set on 370 of the base-game template's 373 relationships (**Seen**).
pub const FLAGS: [(u8, &str); 10] = [
    (0x00, "crush"),
    (0x01, "love"),
    (0x02, "engaged"),
    (0x03, "married"),
    (0x04, "friend"),
    (0x05, "best friend"),
    (0x06, "going steady"),
    (0x07, "enemy"),
    (0x0E, "flag 14"),
    (0x0F, "known"),
];

/// Flag bits in value 9.
pub const FLAGS2: [(u8, &str); 1] = [(0x00, "best friends forever")];

impl Srel {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let version = r.u32()?;
        let count = r.u32()? as usize;
        if count > r.remaining() / 4 {
            return Err(Error::Invalid("SREL value count past the end"));
        }
        let values = (0..count).map(|_| r.i32()).collect::<Result<Vec<_>>>()?;
        Ok(Self {
            version,
            values,
            tail: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + 4 * self.values.len() + self.tail.len());
        out.put_u32(self.version);
        out.put_u32(self.values.len() as u32);
        for &v in &self.values {
            out.put_i32(v);
        }
        out.extend_from_slice(&self.tail);
        out
    }

    fn value(&self, i: usize) -> i32 {
        self.values.get(i).copied().unwrap_or(0)
    }

    pub fn daily(&self) -> i32 {
        self.value(0)
    }

    pub fn lifetime(&self) -> i32 {
        self.value(2)
    }

    /// The family relation (**SimPE** `RelationshipTypes`), 0 when unset: what the first sim is
    /// to the second (**Seen**: a child's `SREL` towards its parent holds *child*).
    pub fn family_relation(&self) -> u32 {
        self.value(3) as u32
    }

    /// The names of the set flags in values 1 and 9.
    pub fn flags(&self) -> Vec<&'static str> {
        let set = |word: i32, bits: &[(u8, &'static str)]| {
            bits.iter()
                .filter(move |(bit, _)| word & (1 << bit) != 0)
                .map(|(_, name)| *name)
                .collect::<Vec<_>>()
        };
        let mut out = set(self.value(1), &FLAGS);
        if self.values.len() > 9 {
            out.extend(set(self.value(9), &FLAGS2));
        }
        out
    }
}

/// The name of a family relation (**SimPE** `RelationshipTypes`).
pub fn family_relation_name(relation: u32) -> Option<&'static str> {
    Some(match relation {
        1 => "parent",
        2 => "child",
        3 => "sibling",
        4 => "grandparent",
        5 => "grandchild",
        6 => "aunt or uncle",
        7 => "niece or nephew",
        8 => "cousin",
        9 => "spouse",
        _ => return None,
    })
}

/// The two NIDs of an `SREL` instance: whose relationship it is, and with whom.
pub fn nids(instance: u32) -> (u16, u16) {
    ((instance >> 16) as u16, instance as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_reads_values() {
        let srel = Srel {
            version: 2,
            values: vec![45, (1 << 4) | (1 << 15), 30, 9, 0, 0, 0, 0, 0, 1],
            tail: vec![],
        };
        let bytes = srel.to_bytes();
        let parsed = Srel::parse(&bytes).unwrap();
        assert_eq!(parsed, srel);
        assert_eq!(parsed.daily(), 45);
        assert_eq!(parsed.lifetime(), 30);
        assert_eq!(parsed.flags(), ["friend", "known", "best friends forever"]);
        assert_eq!(family_relation_name(parsed.family_relation()), Some("spouse"));
        assert_eq!(nids(0x0012_0015), (0x12, 0x15));
    }
}
