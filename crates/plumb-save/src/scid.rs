//! `SCID`, the next-NID hint where NID allocation starts
//! ([r6](../../../docs/research/r6-saves.md#scid-and-nid-allocation)).

use plumb_resources::bin::{Put, Reader, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scid {
    /// The resource's type ID, `0xCC2A6A34`.
    pub type_id: u32,
    /// `0xCB` in the final game's writes; older saves carry their pack's neighbourhood version.
    pub version: u32,
    pub zero: u32,
    pub hint: u16,
    pub tail: Vec<u8>,
}

impl Scid {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        Ok(Self {
            type_id: r.u32()?,
            version: r.u32()?,
            zero: r.u32()?,
            hint: r.u16()?,
            tail: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(14 + self.tail.len());
        out.put_u32(self.type_id);
        out.put_u32(self.version);
        out.put_u32(self.zero);
        out.put_u16(self.hint);
        out.extend_from_slice(&self.tail);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let scid = Scid {
            type_id: 0xCC2A_6A34,
            version: 0xCB,
            zero: 0,
            hint: 0x134,
            tail: vec![],
        };
        let bytes = scid.to_bytes();
        assert_eq!(bytes.len(), 14);
        assert_eq!(Scid::parse(&bytes).unwrap(), scid);
    }
}
