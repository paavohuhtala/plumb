//! OBJD: object definition. See `docs/formats/objd.md`.

use crate::bin::{Filename, Put, Reader, Result};

pub const FIELD_COUNT: usize = 0x6C;

/// Indices of the fields that matter for code. 32-bit values span two fields, low word first.
pub mod field {
    pub const VERSION: usize = 0x00;
    pub const INITIAL_STACK_SIZE: usize = 0x02;
    pub const INTERACTION_TABLE_ID: usize = 0x07;
    pub const INTERACTION_GROUP: usize = 0x08;
    pub const TYPE: usize = 0x09;
    pub const MULTI_TILE_MASTER_ID: usize = 0x0A;
    pub const MULTI_TILE_SUB_INDEX: usize = 0x0B;
    pub const GUID: usize = 0x0E;
    pub const PRICE: usize = 0x12;
    pub const BODY_STRINGS_ID: usize = 0x13;
    pub const SLOTS_ID: usize = 0x14;
    pub const PROXY_GUID: usize = 0x1D;
    pub const CATALOG_STRINGS_ID: usize = 0x29;
    pub const OBJECT_VERSION: usize = 0x31;
    pub const NUM_ATTRIBUTES: usize = 0x3A;
    pub const NUM_OBJECT_ARRAYS: usize = 0x3B;
    pub const VALID_EP_FLAGS_1: usize = 0x40;
    pub const VALID_EP_FLAGS_2: usize = 0x41;
    pub const ORIGINAL_GUID: usize = 0x46;
    pub const NUM_TYPE_ATTRIBUTES: usize = 0x5A;
}

/// The GUID in an OBJD's fields, if they reach it.
pub fn guid_of(words: &[u16]) -> Option<u32> {
    let [low, high] = *words.get(field::GUID..field::GUID + 2)?.first_chunk()?;
    Some(u32::from(low) | u32::from(high) << 16)
}

/// Whether an OBJD's fields make it a tile of a multi-tile object other than its lead: it has a
/// master ID and a sub index other than `0xFFFF`. Missing fields read as zero.
pub fn is_secondary_tile(words: &[u16]) -> bool {
    let word = |f: usize| words.get(f).copied().unwrap_or(0);
    word(field::MULTI_TILE_MASTER_ID) != 0 && word(field::MULTI_TILE_SUB_INDEX) != 0xFFFF
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Objd {
    pub filename: Filename,
    pub fields: [u16; FIELD_COUNT],
    /// The name stored after the fields with a u32 length; normally equal to the filename.
    /// `None` when the length doesn't fit the resource, in which case those bytes are in
    /// `trailing`.
    pub name: Option<Vec<u8>>,
    pub trailing: Vec<u8>,
}

impl Objd {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let filename = r.filename()?;
        let mut fields = [0; FIELD_COUNT];
        for f in &mut fields {
            *f = r.u16()?;
        }
        let tail = r.peek_rest();
        let name = tail
            .split_first_chunk::<4>()
            .map(|(len, rest)| (u32::from_le_bytes(*len) as usize, rest))
            .filter(|&(len, rest)| len <= rest.len())
            .map(|(len, rest)| rest[..len].to_vec());
        if let Some(name) = &name {
            r.bytes(4 + name.len())?;
        }
        Ok(Self {
            filename,
            fields,
            name,
            trailing: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.filename.to_vec();
        for &f in &self.fields {
            out.put_u16(f);
        }
        if let Some(name) = &self.name {
            out.put_u32(name.len() as u32);
            out.extend_from_slice(name);
        }
        out.extend_from_slice(&self.trailing);
        out
    }

    pub fn field_u32(&self, index: usize) -> u32 {
        self.fields[index] as u32 | (self.fields[index + 1] as u32) << 16
    }

    pub fn guid(&self) -> u32 {
        self.field_u32(field::GUID)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_reads_guid() {
        let mut objd = Objd {
            filename: [0; 64],
            fields: [0; FIELD_COUNT],
            name: Some(b"Chair".to_vec()),
            trailing: vec![],
        };
        objd.fields[field::GUID] = 0x5678;
        objd.fields[field::GUID + 1] = 0x1234;
        let bytes = objd.to_bytes();
        assert_eq!(bytes.len(), 0x11C + 5);
        assert_eq!(&bytes[0x5C..0x60], &0x1234_5678u32.to_le_bytes());
        let parsed = Objd::parse(&bytes).unwrap();
        assert_eq!(parsed.guid(), 0x1234_5678);
        assert_eq!(parsed, objd);
    }

    #[test]
    fn reads_guids_from_words() {
        let mut fields = [0u16; FIELD_COUNT];
        fields[field::GUID] = 0x5678;
        fields[field::GUID + 1] = 0x1234;
        assert_eq!(guid_of(&fields), Some(0x1234_5678));
        assert_eq!(guid_of(&fields[..field::GUID + 2]), Some(0x1234_5678));
        assert_eq!(guid_of(&fields[..field::GUID + 1]), None);
        assert_eq!(guid_of(&[]), None);
    }

    #[test]
    fn finds_secondary_tiles() {
        let mut fields = [0u16; FIELD_COUNT];
        assert!(!is_secondary_tile(&fields));
        fields[field::MULTI_TILE_MASTER_ID] = 0x2A;
        fields[field::MULTI_TILE_SUB_INDEX] = 0xFFFF;
        assert!(!is_secondary_tile(&fields), "the lead tile");
        fields[field::MULTI_TILE_SUB_INDEX] = 0x0001;
        assert!(is_secondary_tile(&fields));
        fields[field::MULTI_TILE_SUB_INDEX] = 0;
        assert!(is_secondary_tile(&fields));
        assert!(is_secondary_tile(&fields[..field::MULTI_TILE_SUB_INDEX]));
        assert!(!is_secondary_tile(&fields[..field::MULTI_TILE_MASTER_ID]));
    }

    #[test]
    fn keeps_unmatched_tail() {
        let mut bytes = Objd {
            filename: [0; 64],
            fields: [0; FIELD_COUNT],
            name: None,
            trailing: vec![],
        }
        .to_bytes();
        bytes.extend_from_slice(&[9, 0, 0, 0, b'x']);
        let parsed = Objd::parse(&bytes).unwrap();
        assert_eq!(parsed.name, None);
        assert_eq!(parsed.to_bytes(), bytes);
    }
}
