//! `NGBH`, the neighbourhood's item lists: two neighbourhood-wide lists, then one slot per lot,
//! family and sim, each with two item lists. A sim's slot holds its memories, gossip, inventory
//! and tokens (**SimPE** `NgbhWrapper.cs`, `NgbhSlot.cs`, `NgbhItem.cs`).

use plumb_resources::bin::{Error, Put, Reader, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ngbh {
    /// `NGBH` as stored.
    pub id: [u8; 4],
    /// `0x70` University, `0xBE` Nightlife, `0xC2` Business, `0xCB` Seasons.
    pub version: u32,
    pub header: [u8; 12],
    /// The climate zone, e.g. `temperate`.
    pub zone: Vec<u8>,
    /// `0x14` bytes from Nightlife, `0x18` before.
    pub reserved: Vec<u8>,
    pub lists: [Lists; 2],
    pub lots: Vec<Slot>,
    pub families: Vec<Slot>,
    pub sims: Vec<Slot>,
    pub tail: Vec<u8>,
}

/// A slot: a lot, a family or a sim (by NID) and its two lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub id: u32,
    pub lists: Lists,
}

/// Two item lists. In a sim's slot the second holds memories, gossip and tokens; the first
/// holds tokens kept out of the memory UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lists {
    /// From Nightlife.
    pub version: Option<u32>,
    pub internal: Vec<Item>,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The memory or token object's GUID.
    pub guid: u32,
    pub flags: u16,
    /// From Business.
    pub flags2: Option<u16>,
    /// From Nightlife; 0 for an item that isn't in the inventory.
    pub inventory: Option<u32>,
    /// From Seasons.
    pub extra: Option<u16>,
    pub data: Vec<u16>,
}

const NIGHTLIFE: u32 = 0xBE;
const BUSINESS: u32 = 0xC2;
const SEASONS: u32 = 0xCB;
/// The Stories games' version, with a longer header.
const CASTAWAY: u32 = 0xCE;

/// What an item in a sim's slot is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    /// A memory of the slot's sim.
    Memory,
    /// A memory of another sim, owned by that sim and known by this one.
    Gossip,
    /// An object in the sim's inventory.
    Inventory,
    /// A token: a badge, token skill, state or counter.
    Token,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Memory => "memory",
            Self::Gossip => "gossip",
            Self::Inventory => "inventory",
            Self::Token => "token",
        }
    }
}

impl Item {
    fn parse(r: &mut Reader, version: u32) -> Result<Self> {
        let guid = r.u32()?;
        let flags = r.u16()?;
        let flags2 = (version >= BUSINESS).then(|| r.u16()).transpose()?;
        let inventory = (version >= NIGHTLIFE).then(|| r.u32()).transpose()?;
        let extra = (version >= SEASONS).then(|| r.u16()).transpose()?;
        let n = r.count_i32()?;
        if n > r.remaining() / 2 {
            return Err(Error::Invalid("NGBH item length past the end"));
        }
        let data = (0..n).map(|_| r.u16()).collect::<Result<Vec<_>>>()?;
        Ok(Self {
            guid,
            flags,
            flags2,
            inventory,
            extra,
            data,
        })
    }

    fn write(&self, out: &mut Vec<u8>) {
        out.put_u32(self.guid);
        out.put_u16(self.flags);
        if let Some(v) = self.flags2 {
            out.put_u16(v);
        }
        if let Some(v) = self.inventory {
            out.put_u32(v);
        }
        if let Some(v) = self.extra {
            out.put_u16(v);
        }
        out.put_i32(self.data.len() as i32);
        for &w in &self.data {
            out.put_u16(w);
        }
    }

    fn word(&self, i: usize) -> u16 {
        self.data.get(i).copied().unwrap_or(0)
    }

    /// Visible in the memory UI (flag bit 0).
    pub fn visible(&self) -> bool {
        self.flags & 1 != 0
    }

    /// The NID of the sim whose memory this is (word 4), 0 if none.
    pub fn owner(&self) -> u16 {
        self.word(4)
    }

    /// The sim ID of the memory's subject (words 5 and 6), 0 if none.
    pub fn subject(&self) -> u32 {
        u32::from(self.word(5)) | u32::from(self.word(6)) << 16
    }

    /// The NID of the memory's subject (word 12), 0 if none.
    pub fn subject_nid(&self) -> u16 {
        self.word(0x0C)
    }

    /// The item's inventory number, 0 when it isn't in the inventory or has none.
    pub fn inventory_number(&self) -> u32 {
        self.inventory.unwrap_or(0)
    }

    /// What the item is in the slot of sim `slot`. Inventory items have an inventory number;
    /// tokens have flag bit 1 clear; a memory owned by another sim is gossip (**SimPE**).
    pub fn kind(&self, slot: u32) -> ItemKind {
        if self.inventory_number() != 0 {
            ItemKind::Inventory
        } else if self.flags & 2 == 0 {
            ItemKind::Token
        } else if self.owner() != 0 && u32::from(self.owner()) != slot {
            ItemKind::Gossip
        } else {
            ItemKind::Memory
        }
    }
}

impl Lists {
    fn parse(r: &mut Reader, version: u32) -> Result<Self> {
        let list_version = (version >= NIGHTLIFE).then(|| r.u32()).transpose()?;
        let mut list = || -> Result<Vec<Item>> {
            let n = r.u32()? as usize;
            if n > r.remaining() / 10 {
                return Err(Error::Invalid("NGBH item count past the end"));
            }
            (0..n).map(|_| Item::parse(r, version)).collect()
        };
        let internal = list()?;
        let items = list()?;
        Ok(Self {
            version: list_version,
            internal,
            items,
        })
    }

    fn write(&self, out: &mut Vec<u8>) {
        if let Some(v) = self.version {
            out.put_u32(v);
        }
        for list in [&self.internal, &self.items] {
            out.put_u32(list.len() as u32);
            for item in list {
                item.write(out);
            }
        }
    }
}

impl Ngbh {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let id = r.array()?;
        let version = r.u32()?;
        if version >= CASTAWAY {
            return Err(Error::Invalid("NGBH version from the Stories games"));
        }
        let header = r.array()?;
        let n = r.count_i32()?;
        let zone = r.bytes(n)?.to_vec();
        let reserved = r.bytes(if version >= NIGHTLIFE { 0x14 } else { 0x18 })?.to_vec();
        let lists = [Lists::parse(&mut r, version)?, Lists::parse(&mut r, version)?];
        let mut slots = || -> Result<Vec<Slot>> {
            let n = r.count_i32()?;
            if n > r.remaining() / 12 {
                return Err(Error::Invalid("NGBH slot count past the end"));
            }
            (0..n)
                .map(|_| {
                    Ok(Slot {
                        id: r.u32()?,
                        lists: Lists::parse(&mut r, version)?,
                    })
                })
                .collect()
        };
        let lots = slots()?;
        let families = slots()?;
        let sims = slots()?;
        Ok(Self {
            id,
            version,
            header,
            zone,
            reserved,
            lists,
            lots,
            families,
            sims,
            tail: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&self.id);
        out.put_u32(self.version);
        out.extend_from_slice(&self.header);
        out.put_i32(self.zone.len() as i32);
        out.extend_from_slice(&self.zone);
        out.extend_from_slice(&self.reserved);
        for lists in &self.lists {
            lists.write(&mut out);
        }
        for slots in [&self.lots, &self.families, &self.sims] {
            out.put_i32(slots.len() as i32);
            for slot in slots {
                out.put_u32(slot.id);
                slot.lists.write(&mut out);
            }
        }
        out.extend_from_slice(&self.tail);
        out
    }

    /// The slot of the sim `nid`.
    pub fn sim(&self, nid: u16) -> Option<&Slot> {
        self.sims.iter().find(|s| s.id == u32::from(nid))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn memory(guid: u32, owner: u16, subject: u32, inventory: u32) -> Item {
        let mut data = vec![0; 13];
        data[4] = owner;
        data[5] = subject as u16;
        data[6] = (subject >> 16) as u16;
        Item {
            guid,
            flags: 0b11,
            flags2: Some(0),
            inventory: Some(inventory),
            extra: Some(0),
            data,
        }
    }

    pub fn sample(sims: Vec<Slot>) -> Ngbh {
        let empty = Lists {
            version: Some(0xCB),
            internal: vec![],
            items: vec![],
        };
        Ngbh {
            id: *b"HBGN",
            version: SEASONS,
            header: [0, 0, 0, 0, 0x80, 0, 0, 0, 0x80, 0, 0, 0],
            zone: b"temperate".to_vec(),
            reserved: vec![0; 0x14],
            lists: [empty.clone(), empty],
            lots: vec![],
            families: vec![],
            sims,
            tail: vec![0, 1, 0, 0, 0],
        }
    }

    #[test]
    fn round_trips_and_classifies_items() {
        let token = Item {
            flags: 0,
            ..memory(0x55, 0, 0, 0)
        };
        let lists = Lists {
            version: Some(0xCB),
            internal: vec![token.clone()],
            items: vec![
                memory(0x11, 1, 0xAAAA_BBBB, 0),
                memory(0x22, 2, 0, 0),
                token,
                memory(0x33, 0, 0, 5),
            ],
        };
        let ngbh = sample(vec![Slot { id: 1, lists }]);
        let bytes = ngbh.to_bytes();
        let parsed = Ngbh::parse(&bytes).unwrap();
        assert_eq!(parsed, ngbh);
        let kinds: Vec<_> = parsed.sim(1).unwrap().lists.items.iter().map(|i| i.kind(1)).collect();
        assert_eq!(
            kinds,
            [ItemKind::Memory, ItemKind::Gossip, ItemKind::Token, ItemKind::Inventory]
        );
        assert_eq!(parsed.sim(1).unwrap().lists.items[0].subject(), 0xAAAA_BBBB);
    }

    #[test]
    fn round_trips_university_layout() {
        let mut item = memory(1, 1, 0, 0);
        item.flags2 = None;
        item.inventory = None;
        item.extra = None;
        let mut ngbh = sample(vec![Slot {
            id: 1,
            lists: Lists {
                version: None,
                internal: vec![],
                items: vec![item],
            },
        }]);
        ngbh.version = 0x70;
        ngbh.reserved = vec![0; 0x18];
        for lists in &mut ngbh.lists {
            lists.version = None;
        }
        assert_eq!(Ngbh::parse(&ngbh.to_bytes()).unwrap(), ngbh);
    }
}
