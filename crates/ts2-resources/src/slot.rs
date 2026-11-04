//! SLOT: an object's slots, the places Sims route to and objects sit in. See
//! `docs/formats/small-resources.md#slot`.
//!
//! Only the layout is decoded here: each item is its type and a version-dependent run of 32-bit
//! words, whose meaning and type (int or float) the text form assigns.

use crate::bin::{Filename, Put, Reader, Result};

/// `TOLS` on disk.
pub const MAGIC: u32 = u32::from_be_bytes(*b"SLOT");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub filename: Filename,
    pub body: SlotBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotBody {
    Items(Items),
    /// Neither header layout, or items that don't fit. Not decoded.
    Opaque(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Items {
    /// The Sims 1 header order (0, version, magic) instead of TS2's (magic, version, 0).
    pub legacy: bool,
    pub version: u32,
    pub items: Vec<Item>,
    pub trailing: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub kind: u16,
    /// [`word_count`] words.
    pub words: Vec<u32>,
}

/// The number of words after an item's type in this version: the offset and five fields in
/// version 4, five more from 6, one more each from 7, 8, 9 and 10, and two more from `0x40`.
pub fn word_count(version: u32) -> usize {
    match version {
        0x40.. => 19,
        10.. => 17,
        9 => 16,
        8 => 15,
        7 => 14,
        6 => 13,
        _ => 8,
    }
}

impl Slot {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let filename = r.filename()?;
        let body = r.peek_rest();
        let opaque = |filename| Slot {
            filename,
            body: SlotBody::Opaque(body.to_vec()),
        };
        let words: Vec<u32> = body
            .as_chunks::<4>()
            .0
            .iter()
            .take(4)
            .map(|c| u32::from_le_bytes(*c))
            .collect();
        let (legacy, version, count) = match words.as_slice() {
            [MAGIC, version, 0, count] => (false, *version, *count),
            [0, version, MAGIC, count] => (true, *version, *count),
            _ => return Ok(opaque(filename)),
        };
        let size = 2 + 4 * word_count(version);
        if (count as usize).checked_mul(size).is_none_or(|n| n > body.len() - 16) {
            return Ok(opaque(filename));
        }
        r.bytes(16)?;
        let items = (0..count)
            .map(|_| {
                Ok(Item {
                    kind: r.u16()?,
                    words: (0..word_count(version)).map(|_| r.u32()).collect::<Result<_>>()?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            filename,
            body: SlotBody::Items(Items {
                legacy,
                version,
                items,
                trailing: r.rest(),
            }),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.filename.to_vec();
        match &self.body {
            SlotBody::Opaque(bytes) => out.extend_from_slice(bytes),
            SlotBody::Items(s) => {
                let header = match s.legacy {
                    false => [MAGIC, s.version, 0],
                    true => [0, s.version, MAGIC],
                };
                for w in header {
                    out.put_u32(w);
                }
                out.put_u32(s.items.len() as u32);
                for item in &s.items {
                    assert_eq!(item.words.len(), word_count(s.version), "words for the version");
                    out.put_u16(item.kind);
                    for &w in &item.words {
                        out.put_u32(w);
                    }
                }
                out.extend_from_slice(&s.trailing);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_reads_backwards_on_disk() {
        assert_eq!(&MAGIC.to_le_bytes(), b"TOLS");
    }

    #[test]
    fn round_trips_both_layouts() {
        for (legacy, version) in [(false, 0x47), (true, 6), (true, 10)] {
            let slot = Slot {
                filename: [0; 64],
                body: SlotBody::Items(Items {
                    legacy,
                    version,
                    items: vec![Item {
                        kind: 3,
                        words: vec![7; word_count(version)],
                    }],
                    trailing: vec![],
                }),
            };
            let bytes = slot.to_bytes();
            assert_eq!(bytes.len(), 64 + 16 + 2 + 4 * word_count(version));
            assert_eq!(Slot::parse(&bytes).unwrap(), slot);
        }
    }

    #[test]
    fn short_bodies_stay_opaque() {
        let mut bytes = vec![0; 64];
        bytes.extend_from_slice(&MAGIC.to_le_bytes());
        bytes.extend_from_slice(&[0x47, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0]);
        assert!(matches!(Slot::parse(&bytes).unwrap().body, SlotBody::Opaque(_)));
    }
}
