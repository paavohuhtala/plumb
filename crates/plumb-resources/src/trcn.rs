//! TRCN: names and ranges for the values of the BCON with the same group and instance. See
//! `docs/formats/small-resources.md`.

use crate::bin::{Filename, Put, Reader, Result};

/// `NCRT` on disk.
pub const MAGIC: u32 = u32::from_be_bytes(*b"TRCN");

/// Items gain a description and the default value shrinks to a byte above this version.
const LAST_SHORT_ITEM_VERSION: u32 = 0x53;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trcn {
    pub filename: Filename,
    pub body: TrcnBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrcnBody {
    Labels(Labels),
    /// The legacy layout (header words 0, version, magic) or any other body without the magic
    /// up front. Not decoded.
    Opaque(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Labels {
    /// Version of the editor that saved the resource; selects the item layout.
    pub version: u32,
    /// Always zero.
    pub zero: u32,
    /// Item *i* labels BCON value *i*.
    pub items: Vec<Label>,
    pub trailing: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub used: u32,
    /// Usually the item's position, not always.
    pub const_id: u32,
    pub name: Vec<u8>,
    /// Stored only above version 0x53; empty otherwise.
    pub description: Vec<u8>,
    /// A byte above version 0x53, a u16 otherwise.
    pub default: u16,
    pub min: u16,
    pub max: u16,
}

impl Labels {
    fn wide_items(&self) -> bool {
        self.version > LAST_SHORT_ITEM_VERSION
    }
}

impl Trcn {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let filename = r.filename()?;
        if r.peek_rest().first_chunk() != Some(&MAGIC.to_le_bytes()) {
            return Ok(Self {
                filename,
                body: TrcnBody::Opaque(r.rest()),
            });
        }
        r.u32()?;
        let version = r.u32()?;
        let zero = r.u32()?;
        let count = r.u32()?;
        let wide = version > LAST_SHORT_ITEM_VERSION;
        let items = (0..count)
            .map(|_| {
                Ok(Label {
                    used: r.u32()?,
                    const_id: r.u32()?,
                    name: r.pstring()?,
                    description: if wide { r.pstring()? } else { vec![] },
                    default: if wide { r.u8()? as u16 } else { r.u16()? },
                    min: r.u16()?,
                    max: r.u16()?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            filename,
            body: TrcnBody::Labels(Labels {
                version,
                zero,
                items,
                trailing: r.rest(),
            }),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.filename.to_vec();
        match &self.body {
            TrcnBody::Opaque(bytes) => out.extend_from_slice(bytes),
            TrcnBody::Labels(l) => {
                out.put_u32(MAGIC);
                out.put_u32(l.version);
                out.put_u32(l.zero);
                out.put_u32(l.items.len() as u32);
                for item in &l.items {
                    out.put_u32(item.used);
                    out.put_u32(item.const_id);
                    out.put_pstring(&item.name);
                    if l.wide_items() {
                        out.put_pstring(&item.description);
                        out.put_u8(u8::try_from(item.default).expect("default must fit a byte in this version"));
                    } else {
                        out.put_u16(item.default);
                    }
                    out.put_u16(item.min);
                    out.put_u16(item.max);
                }
                out.extend_from_slice(&l.trailing);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_both_item_layouts() {
        for version in [0x4E, 0x54] {
            let trcn = Trcn {
                filename: [0; 64],
                body: TrcnBody::Labels(Labels {
                    version,
                    zero: 0,
                    items: vec![Label {
                        used: 1,
                        const_id: 0,
                        name: b"Max Uses".to_vec(),
                        description: if version > 0x53 { b"per day".to_vec() } else { vec![] },
                        default: 3,
                        min: 0,
                        max: 10,
                    }],
                    trailing: vec![],
                }),
            };
            let bytes = trcn.to_bytes();
            assert_eq!(&bytes[64..68], b"NCRT");
            assert_eq!(Trcn::parse(&bytes).unwrap(), trcn, "version {version:#X}");
        }
    }
}
