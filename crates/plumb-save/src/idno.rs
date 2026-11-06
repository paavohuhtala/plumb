//! `IDNO`, the neighbourhood's identity: its folder name, a UID unique across every neighbourhood
//! the game loads, its type and, for a sub-neighbourhood, its name (**SimPE** `IdnoWrapper.cs`).

use plumb_resources::bin::{Put, Reader, Result};

use crate::text;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Idno {
    /// `3` base game, `5` University (type and sub-hood name), up to `0xA` Seasons.
    pub version: u32,
    pub name: Vec<u8>,
    pub uid: u32,
    /// From version 5 ([`hood_type_name`]).
    pub hood_type: Option<u32>,
    /// For a sub-neighbourhood type.
    pub subname: Option<Vec<u8>>,
    pub tail: Vec<u8>,
}

const UNIVERSITY: u32 = 5;
/// Types from this one on are sub-neighbourhoods.
const FIRST_SUB: u32 = 2;

/// A neighbourhood type's name (**SimPE** `NeighborhoodType`).
pub fn hood_type_name(hood_type: u32) -> Option<&'static str> {
    Some(match hood_type {
        1 => "main",
        2 => "university",
        3 => "downtown",
        4 => "suburb",
        5 => "vacation",
        6 => "lakes",
        7 => "island",
        _ => return None,
    })
}

fn string(r: &mut Reader) -> Result<Vec<u8>> {
    let n = r.count_i32()?;
    Ok(r.bytes(n)?.to_vec())
}

impl Idno {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let version = r.u32()?;
        let name = string(&mut r)?;
        let uid = r.u32()?;
        let (hood_type, subname) = if version >= UNIVERSITY {
            let t = r.u32()?;
            let sub = if t >= FIRST_SUB { Some(string(&mut r)?) } else { None };
            (Some(t), sub)
        } else {
            (None, None)
        };
        Ok(Self {
            version,
            name,
            uid,
            hood_type,
            subname,
            tail: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.put_u32(self.version);
        out.put_i32(self.name.len() as i32);
        out.extend_from_slice(&self.name);
        out.put_u32(self.uid);
        if let Some(t) = self.hood_type {
            out.put_u32(t);
        }
        if let Some(s) = &self.subname {
            out.put_i32(s.len() as i32);
            out.extend_from_slice(s);
        }
        out.extend_from_slice(&self.tail);
        out
    }

    pub fn name_text(&self) -> String {
        text::decode(&self.name)
    }

    pub fn subname_text(&self) -> Option<String> {
        self.subname.as_deref().map(text::decode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let sub = Idno {
            version: 0x0A,
            name: b"N001".to_vec(),
            uid: 0x1234,
            hood_type: Some(2),
            subname: Some(b"University001".to_vec()),
            tail: vec![0, 0, 0, 0],
        };
        assert_eq!(Idno::parse(&sub.to_bytes()).unwrap(), sub);
        let base = Idno {
            version: 3,
            hood_type: None,
            subname: None,
            tail: vec![],
            ..sub
        };
        assert_eq!(Idno::parse(&base.to_bytes()).unwrap(), base);
        assert_eq!(base.name_text(), "N001");
    }
}
