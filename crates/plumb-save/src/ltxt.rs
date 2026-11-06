//! `LTXT`, a lot's description in the neighbourhood: type, size, roads, position, name, owner and
//! apartment sub-lots (**SimPE** `LtxtWrapper.cs`). The game shows the name and description of
//! the hood `STR#` `0x8000 | lot` when they are set
//! ([r6](../../../docs/research/r6-saves.md#live-checks)).

use plumb_resources::bin::{Error, Put, Reader, Result};

use crate::text;

#[derive(Debug, Clone, PartialEq)]
pub struct Ltxt {
    /// `0x0D`, `0x0E` Business (owner), `0x12` Apartment Life.
    pub version: u16,
    /// `6`, `7` Bon Voyage, `8` FreeTime, `0xB` Apartment Life.
    pub subversion: u16,
    pub width: i32,
    pub depth: i32,
    pub lot_type: u8,
    /// Road sides: bits for left, top, right, bottom.
    pub roads: u8,
    pub rotation: u8,
    pub unknown0: u32,
    pub name: Vec<u8>,
    pub description: Vec<u8>,
    pub unknown1: Vec<f32>,
    /// From sub-version 7.
    pub unknown3: Option<f32>,
    /// From sub-version 8.
    pub unknown4: Option<u32>,
    /// 14 bytes in Apartment Life versions.
    pub unknown5: Vec<u8>,
    pub y: i32,
    pub x: i32,
    pub elevation: f32,
    pub instance: u32,
    pub orientation: u8,
    pub texture: Vec<u8>,
    pub unknown2: u8,
    /// The owner's NID, from version `0x0E`.
    pub owner: Option<u32>,
    pub apartments: Option<Apartments>,
    pub tail: Vec<u8>,
}

/// The apartment block of Apartment Life versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Apartments {
    pub base: u32,
    pub unknown6: [u8; 9],
    pub sublots: Vec<[u32; 4]>,
    pub unknown7: Vec<u32>,
}

const BUSINESS: u16 = 0x0E;
const APARTMENT: u16 = 0x12;
const SUB_VOYAGE: u16 = 7;
const SUB_FREETIME: u16 = 8;
const SUB_APARTMENT: u16 = 0x0B;

/// A lot type's name (**SimPE** `LotType`).
pub fn lot_type_name(lot_type: u8) -> Option<&'static str> {
    Some(match lot_type {
        0 => "residential",
        1 => "community",
        2 => "dorm",
        3 => "greek house",
        4 => "secret society",
        5 => "hotel",
        6 => "secret vacation",
        7 => "hobby",
        8 => "apartment",
        9 => "apartment sub-lot",
        0x0A => "witches",
        _ => return None,
    })
}

fn string(r: &mut Reader) -> Result<Vec<u8>> {
    let n = r.u32()? as usize;
    Ok(r.bytes(n)?.to_vec())
}

fn put_string(out: &mut Vec<u8>, s: &[u8]) {
    out.put_u32(s.len() as u32);
    out.extend_from_slice(s);
}

impl Ltxt {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let version = r.u16()?;
        let subversion = r.u16()?;
        let apartment = version >= APARTMENT || subversion >= SUB_APARTMENT;
        let width = r.i32()?;
        let depth = r.i32()?;
        let lot_type = r.u8()?;
        let roads = r.u8()?;
        let rotation = r.u8()?;
        let unknown0 = r.u32()?;
        let name = string(&mut r)?;
        let description = string(&mut r)?;
        let n = r.count_i32()?;
        if n > r.remaining() / 4 {
            return Err(Error::Invalid("LTXT float count past the end"));
        }
        let unknown1 = (0..n).map(|_| r.f32()).collect::<Result<Vec<_>>>()?;
        let unknown3 = (subversion >= SUB_VOYAGE).then(|| r.f32()).transpose()?;
        let unknown4 = (subversion >= SUB_FREETIME).then(|| r.u32()).transpose()?;
        let unknown5 = if apartment { r.bytes(14)?.to_vec() } else { Vec::new() };
        let y = r.i32()?;
        let x = r.i32()?;
        let elevation = r.f32()?;
        let instance = r.u32()?;
        let orientation = r.u8()?;
        let texture = string(&mut r)?;
        let unknown2 = r.u8()?;
        let owner = (version >= BUSINESS).then(|| r.u32()).transpose()?;
        let apartments = if apartment {
            let base = r.u32()?;
            let unknown6 = r.array()?;
            let n = r.count_i32()?;
            if n > r.remaining() / 16 {
                return Err(Error::Invalid("LTXT sub-lot count past the end"));
            }
            let mut sublots = Vec::with_capacity(n);
            for _ in 0..n {
                sublots.push([r.u32()?, r.u32()?, r.u32()?, r.u32()?]);
            }
            let n = r.count_i32()?;
            if n > r.remaining() / 4 {
                return Err(Error::Invalid("LTXT list past the end"));
            }
            let unknown7 = (0..n).map(|_| r.u32()).collect::<Result<Vec<_>>>()?;
            Some(Apartments {
                base,
                unknown6,
                sublots,
                unknown7,
            })
        } else {
            None
        };
        Ok(Self {
            version,
            subversion,
            width,
            depth,
            lot_type,
            roads,
            rotation,
            unknown0,
            name,
            description,
            unknown1,
            unknown3,
            unknown4,
            unknown5,
            y,
            x,
            elevation,
            instance,
            orientation,
            texture,
            unknown2,
            owner,
            apartments,
            tail: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.put_u16(self.version);
        out.put_u16(self.subversion);
        out.put_i32(self.width);
        out.put_i32(self.depth);
        out.put_u8(self.lot_type);
        out.put_u8(self.roads);
        out.put_u8(self.rotation);
        out.put_u32(self.unknown0);
        put_string(&mut out, &self.name);
        put_string(&mut out, &self.description);
        out.put_i32(self.unknown1.len() as i32);
        for &f in &self.unknown1 {
            out.put_f32(f);
        }
        if let Some(v) = self.unknown3 {
            out.put_f32(v);
        }
        if let Some(v) = self.unknown4 {
            out.put_u32(v);
        }
        out.extend_from_slice(&self.unknown5);
        out.put_i32(self.y);
        out.put_i32(self.x);
        out.put_f32(self.elevation);
        out.put_u32(self.instance);
        out.put_u8(self.orientation);
        put_string(&mut out, &self.texture);
        out.put_u8(self.unknown2);
        if let Some(v) = self.owner {
            out.put_u32(v);
        }
        if let Some(a) = &self.apartments {
            out.put_u32(a.base);
            out.extend_from_slice(&a.unknown6);
            out.put_i32(a.sublots.len() as i32);
            for s in &a.sublots {
                for &w in s {
                    out.put_u32(w);
                }
            }
            out.put_i32(a.unknown7.len() as i32);
            for &w in &a.unknown7 {
                out.put_u32(w);
            }
        }
        out.extend_from_slice(&self.tail);
        out
    }

    pub fn name_text(&self) -> String {
        text::decode(&self.name)
    }

    pub fn description_text(&self) -> String {
        text::decode(&self.description)
    }

    /// The road sides, by name.
    pub fn road_names(&self) -> Vec<&'static str> {
        [(0, "left"), (1, "top"), (2, "right"), (3, "bottom")]
            .into_iter()
            .filter(|(bit, _)| self.roads & (1 << bit) != 0)
            .map(|(_, n)| n)
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn sample(instance: u32, name: &str, owner: u32) -> Ltxt {
        Ltxt {
            version: APARTMENT,
            subversion: SUB_APARTMENT,
            width: 3,
            depth: 2,
            lot_type: 0,
            roads: 0b0100,
            rotation: 0,
            unknown0: 0,
            name: name.as_bytes().to_vec(),
            description: b"A house".to_vec(),
            unknown1: vec![1.0, 2.5],
            unknown3: Some(0.0),
            unknown4: Some(0),
            unknown5: vec![0; 14],
            y: 10,
            x: 20,
            elevation: 312.5,
            instance,
            orientation: 1,
            texture: b"lot_grass".to_vec(),
            unknown2: 0,
            owner: Some(owner),
            apartments: Some(Apartments {
                base: 0,
                unknown6: [0; 9],
                sublots: vec![[1, 2, 3, 4]],
                unknown7: vec![7],
            }),
            tail: vec![],
        }
    }

    #[test]
    fn round_trips_every_version() {
        let ltxt = sample(11, "Goth Manor", 3);
        assert_eq!(Ltxt::parse(&ltxt.to_bytes()).unwrap(), ltxt);
        assert_eq!(ltxt.road_names(), ["right"]);
        let base = Ltxt {
            version: 0x0D,
            subversion: 6,
            unknown3: None,
            unknown4: None,
            unknown5: vec![],
            owner: None,
            apartments: None,
            tail: vec![9, 9],
            ..ltxt
        };
        assert_eq!(Ltxt::parse(&base.to_bytes()).unwrap(), base);
    }
}
