//! `FAMI`, a family: its lots, funds, flags and members (**SimPE** `FamiWrapper.cs`). The family's
//! name and description are entries 0 and 1 of the hood `STR#` with the family's instance.

use plumb_resources::bin::{Error, Put, Reader, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fami {
    /// `FAMI` as a little-endian u32.
    pub id: u32,
    /// `0x4E` base game, `0x4F` University, `0x51` Business, `0x55` Bon Voyage.
    pub version: u32,
    pub unknown: u32,
    /// The home lot, 0 for none.
    pub lot: u32,
    /// From `0x51`.
    pub business_lot: Option<u32>,
    /// From `0x55`.
    pub vacation_lot: Option<u32>,
    /// SimPE's family-name `STR#` instance; it doesn't always match the `STR#` that has the
    /// family's name, which has the family's instance.
    pub name_instance: u32,
    pub funds: i32,
    pub friends: u32,
    pub flags: u32,
    /// The members' sim IDs.
    pub members: Vec<u32>,
    pub album: u32,
    /// From `0x4F`.
    pub subhood: Option<u32>,
    /// From `0x51`.
    pub business_funds: Option<i32>,
    pub tail: Vec<u8>,
}

const UNIVERSITY: u32 = 0x4F;
const BUSINESS: u32 = 0x51;
const VOYAGE: u32 = 0x55;
/// The Stories games' version, which adds fields this parser doesn't place.
const CASTAWAY: u32 = 0x56;

/// Family flag bits (**SimPE** `FamiFlags`).
pub const FLAGS: [(u8, &str); 4] = [(0, "phone"), (1, "baby"), (2, "new lot"), (3, "computer")];

impl Fami {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let id = r.u32()?;
        let version = r.u32()?;
        if version >= CASTAWAY {
            return Err(Error::Invalid("FAMI version from the Stories games"));
        }
        let unknown = r.u32()?;
        let lot = r.u32()?;
        let business_lot = (version >= BUSINESS).then(|| r.u32()).transpose()?;
        let vacation_lot = (version >= VOYAGE).then(|| r.u32()).transpose()?;
        let name_instance = r.u32()?;
        let funds = r.i32()?;
        let friends = r.u32()?;
        let flags = r.u32()?;
        let count = r.u32()? as usize;
        if count > r.remaining() / 4 {
            return Err(Error::Invalid("FAMI member count past the end"));
        }
        let members = (0..count).map(|_| r.u32()).collect::<Result<Vec<_>>>()?;
        let album = r.u32()?;
        let subhood = (version >= UNIVERSITY).then(|| r.u32()).transpose()?;
        let business_funds = (version >= BUSINESS).then(|| r.i32()).transpose()?;
        Ok(Self {
            id,
            version,
            unknown,
            lot,
            business_lot,
            vacation_lot,
            name_instance,
            funds,
            friends,
            flags,
            members,
            album,
            subhood,
            business_funds,
            tail: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 + 4 * self.members.len() + self.tail.len());
        out.put_u32(self.id);
        out.put_u32(self.version);
        out.put_u32(self.unknown);
        out.put_u32(self.lot);
        if let Some(v) = self.business_lot {
            out.put_u32(v);
        }
        if let Some(v) = self.vacation_lot {
            out.put_u32(v);
        }
        out.put_u32(self.name_instance);
        out.put_i32(self.funds);
        out.put_u32(self.friends);
        out.put_u32(self.flags);
        out.put_u32(self.members.len() as u32);
        for &m in &self.members {
            out.put_u32(m);
        }
        out.put_u32(self.album);
        if let Some(v) = self.subhood {
            out.put_u32(v);
        }
        if let Some(v) = self.business_funds {
            out.put_i32(v);
        }
        out.extend_from_slice(&self.tail);
        out
    }

    /// The names of the set flags.
    pub fn flag_names(&self) -> Vec<&'static str> {
        FLAGS
            .iter()
            .filter(|(bit, _)| self.flags & (1 << bit) != 0)
            .map(|(_, n)| *n)
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn sample(lot: u32, funds: i32, members: &[u32]) -> Fami {
        Fami {
            id: u32::from_le_bytes(*b"IMAF"),
            version: VOYAGE,
            unknown: 0,
            lot,
            business_lot: Some(0),
            vacation_lot: Some(0),
            name_instance: 1,
            funds,
            friends: 2,
            flags: 0b1001,
            members: members.to_vec(),
            album: 0x1234,
            subhood: Some(0),
            business_funds: Some(0),
            tail: vec![],
        }
    }

    #[test]
    fn round_trips_every_version() {
        for version in [0x4E, UNIVERSITY, BUSINESS, VOYAGE] {
            let mut fami = sample(11, 20_000, &[1, 2, 3]);
            fami.version = version;
            if version < UNIVERSITY {
                fami.subhood = None;
            }
            if version < BUSINESS {
                fami.business_lot = None;
                fami.business_funds = None;
            }
            if version < VOYAGE {
                fami.vacation_lot = None;
            }
            let bytes = fami.to_bytes();
            assert_eq!(Fami::parse(&bytes).unwrap(), fami, "version {version:#X}");
        }
        assert_eq!(sample(0, 0, &[]).flag_names(), ["phone", "computer"]);
    }
}
