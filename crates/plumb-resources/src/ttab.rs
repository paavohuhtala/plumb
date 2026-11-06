//! TTAB: an object's interactions (pie-menu entries). See `docs/formats/ttab.md`.

use crate::bin::{Filename, Put, Reader, Result};

pub const MAGIC: u32 = 0xFFFF_FFFF;

#[derive(Debug, Clone, PartialEq)]
pub struct Ttab {
    pub filename: Filename,
    pub body: TtabBody,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TtabBody {
    Table(Table),
    /// A body that is neither layout.
    Opaque(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Stored in the game's older layout without [`MAGIC`]: an i16 item count, an i16 format,
    /// and `unknown` only from format 9.
    pub legacy: bool,
    /// Version of the editor that saved the table; selects the item layout.
    pub format: u32,
    /// Always zero in Maxis data.
    pub unknown: u32,
    pub interactions: Vec<Interaction>,
    pub name: Option<TableName>,
    /// Bytes after the items that don't form a table name.
    pub trailing: Vec<u8>,
}

/// The name of the whole table, stored after the last item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableName {
    /// u8 length prefix.
    Short(Vec<u8>),
    /// u32 length prefix.
    Long(Vec<u8>),
}

impl TableName {
    pub fn text(&self) -> &[u8] {
        match self {
            Self::Short(s) | Self::Long(s) => s,
        }
    }
}

/// Fields absent from a table's format are zero and are not written.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Interaction {
    /// BHAV instance of the action tree.
    pub action: u16,
    /// BHAV instance of the guard tree; 0 = none.
    pub guard: u16,
    pub flags: u16,
    pub flags2: u16,
    /// Index of the menu text in the TTAs with the same group and instance.
    pub string_index: u32,
    pub attenuation_code: u32,
    pub attenuation_value: f32,
    pub autonomy: u32,
    /// `0xFFFFFFFF` = none.
    pub join_index: u32,
    /// Format 0x45 and later.
    pub ui_display_type: u16,
    /// Format 0x46 and later; the game takes 3 without it.
    pub facial_anim_type: u32,
    /// Format 0x4A and later; the game takes 0.5 without it.
    pub mem_iterative_mult: f32,
    /// The pie menu icon's GUID, format 0x4C and later.
    pub icon_guid: u32,
    /// Format 0x4C and later; the game takes 1 without it.
    pub icon_table_index: u32,
    pub motives: Motives,
}

/// Motive advertisements. The position of an entry within its group is the motive index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Motives {
    /// Below format 0x54: a fixed number of groups ([`fixed_group_count`]).
    Groups(Vec<Vec<MotiveEntry>>),
    /// Format 0x54 and later.
    Tables {
        human: Vec<Vec<MotiveEntry>>,
        /// Groups of slots of entries; the meaning of the extra level is unknown.
        animal: Vec<Vec<Vec<MotiveEntry>>>,
    },
}

impl Default for Motives {
    fn default() -> Self {
        Self::Tables {
            human: vec![],
            animal: vec![],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MotiveEntry {
    pub min: i16,
    pub delta: i16,
    pub kind: i16,
}

/// Number of motive groups in each item of formats below 0x54.
pub fn fixed_group_count(format: u32) -> usize {
    match format {
        ..0x44 => 1,
        0x53 => 11,
        _ => 7,
    }
}

fn has_tables(format: u32) -> bool {
    format >= 0x54
}

impl Ttab {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let filename = r.filename()?;
        let legacy = r.peek_rest().first_chunk() != Some(&MAGIC.to_le_bytes());
        if legacy {
            let body = r.peek_rest().to_vec();
            return Ok(Self {
                filename,
                body: match Self::legacy(&mut r) {
                    Ok(table) => TtabBody::Table(table),
                    Err(_) => TtabBody::Opaque(body),
                },
            });
        }
        r.u32()?;
        let format = r.u32()?;
        let unknown = r.u32()?;
        let count = r.u16()?;
        let interactions = (0..count)
            .map(|_| Interaction::parse(&mut r, format))
            .collect::<Result<_>>()?;
        let (name, trailing) = parse_name(r.peek_rest());
        Ok(Self {
            filename,
            body: TtabBody::Table(Table {
                legacy: false,
                format,
                unknown,
                interactions,
                name,
                trailing,
            }),
        })
    }

    /// A table in the legacy layout, which the game still reads: formats below 8 it refuses.
    fn legacy(r: &mut Reader) -> Result<Table> {
        let count = r.u16()?;
        let format = u32::from(r.u16()?);
        if count > i16::MAX as u16 || !(8..0x8000).contains(&format) {
            return Err(crate::bin::Error::Invalid("not a legacy TTAB header"));
        }
        let unknown = if format >= 9 { r.u32()? } else { 0 };
        let interactions = (0..count)
            .map(|_| Interaction::parse(r, format))
            .collect::<Result<_>>()?;
        let (name, trailing) = parse_name(r.peek_rest());
        Ok(Table {
            legacy: true,
            format,
            unknown,
            interactions,
            name,
            trailing,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.filename.to_vec();
        match &self.body {
            TtabBody::Opaque(bytes) => out.extend_from_slice(bytes),
            TtabBody::Table(t) if t.legacy => {
                out.put_u16(u16::try_from(t.interactions.len()).expect("a legacy TTAB holds at most 32767 items"));
                out.put_u16(t.format as u16);
                if t.format >= 9 {
                    out.put_u32(t.unknown);
                }
                t.write_items(&mut out);
            }
            TtabBody::Table(t) => {
                out.put_u32(MAGIC);
                out.put_u32(t.format);
                out.put_u32(t.unknown);
                out.put_u16(u16::try_from(t.interactions.len()).expect("TTAB holds at most 65535 items"));
                t.write_items(&mut out);
            }
        }
        out
    }
}

impl Table {
    /// The items, the table name and the trailing bytes.
    fn write_items(&self, out: &mut Vec<u8>) {
        for item in &self.interactions {
            item.write(out, self.format);
        }
        match &self.name {
            Some(TableName::Short(s)) => out.put_pstring(s),
            Some(TableName::Long(s)) => {
                out.put_u32(s.len() as u32);
                out.extend_from_slice(s);
            }
            None => {}
        }
        out.extend_from_slice(&self.trailing);
    }
}

/// The name's length prefix width isn't fully determined by the format, so it is recognised by
/// which width accounts for exactly the remaining bytes.
fn parse_name(rest: &[u8]) -> (Option<TableName>, Vec<u8>) {
    if let Some((len, name)) = rest.split_first_chunk::<4>()
        && u32::from_le_bytes(*len) as usize == name.len()
    {
        return (Some(TableName::Long(name.to_vec())), vec![]);
    }
    if let Some((&len, name)) = rest.split_first()
        && len as usize == name.len()
    {
        return (Some(TableName::Short(name.to_vec())), vec![]);
    }
    (None, rest.to_vec())
}

impl Interaction {
    fn parse(r: &mut Reader, format: u32) -> Result<Self> {
        let action = r.u16()?;
        let guard = r.u16()?;
        let counts = if has_tables(format) {
            vec![]
        } else {
            (0..fixed_group_count(format))
                .map(|_| r.count_i32())
                .collect::<Result<_>>()?
        };
        let mut item = Self {
            action,
            guard,
            flags: r.u16()?,
            flags2: r.u16()?,
            string_index: r.u32()?,
            attenuation_code: r.u32()?,
            attenuation_value: r.f32()?,
            autonomy: r.u32()?,
            join_index: r.u32()?,
            ..Self::default()
        };
        if format >= 0x45 {
            item.ui_display_type = r.u16()?;
        }
        if format >= 0x46 {
            item.facial_anim_type = r.u32()?;
        }
        if format >= 0x4A {
            item.mem_iterative_mult = r.f32()?;
        }
        if format >= 0x4C {
            item.icon_guid = r.u32()?;
            item.icon_table_index = r.u32()?;
        }
        item.motives = if has_tables(format) {
            let human = list(r, |r| list(r, MotiveEntry::parse))?;
            let animal = list(r, |r| list(r, |r| list(r, MotiveEntry::parse)))?;
            Motives::Tables { human, animal }
        } else {
            Motives::Groups(
                counts
                    .into_iter()
                    .map(|n| (0..n).map(|_| MotiveEntry::parse(r)).collect())
                    .collect::<Result<_>>()?,
            )
        };
        Ok(item)
    }

    fn write(&self, out: &mut Vec<u8>, format: u32) {
        out.put_u16(self.action);
        out.put_u16(self.guard);
        match (&self.motives, has_tables(format)) {
            (Motives::Groups(groups), false) => {
                assert_eq!(
                    groups.len(),
                    fixed_group_count(format),
                    "motive group count for format {format:#X}"
                );
                for g in groups {
                    out.put_i32(g.len() as i32);
                }
            }
            (Motives::Tables { .. }, true) => {}
            _ => panic!("motive layout doesn't match TTAB format {format:#X}"),
        }
        out.put_u16(self.flags);
        out.put_u16(self.flags2);
        out.put_u32(self.string_index);
        out.put_u32(self.attenuation_code);
        out.put_f32(self.attenuation_value);
        out.put_u32(self.autonomy);
        out.put_u32(self.join_index);
        if format >= 0x45 {
            out.put_u16(self.ui_display_type);
        }
        if format >= 0x46 {
            out.put_u32(self.facial_anim_type);
        }
        if format >= 0x4A {
            out.put_f32(self.mem_iterative_mult);
        }
        if format >= 0x4C {
            out.put_u32(self.icon_guid);
            out.put_u32(self.icon_table_index);
        }
        let entries = |out: &mut Vec<u8>, group: &[MotiveEntry]| group.iter().for_each(|e| e.write(out));
        match &self.motives {
            Motives::Groups(groups) => groups.iter().for_each(|g| entries(out, g)),
            Motives::Tables { human, animal } => {
                out.put_i32(human.len() as i32);
                for g in human {
                    out.put_i32(g.len() as i32);
                    entries(out, g);
                }
                out.put_i32(animal.len() as i32);
                for g in animal {
                    out.put_i32(g.len() as i32);
                    for slot in g {
                        out.put_i32(slot.len() as i32);
                        entries(out, slot);
                    }
                }
            }
        }
    }
}

/// An i32 count followed by that many elements.
fn list<T>(r: &mut Reader, mut element: impl FnMut(&mut Reader) -> Result<T>) -> Result<Vec<T>> {
    let n = r.count_i32()?;
    // Cap the preallocation: a corrupt count shouldn't allocate before the reads fail.
    let mut v = Vec::with_capacity(n.min(64));
    for _ in 0..n {
        v.push(element(r)?);
    }
    Ok(v)
}

impl MotiveEntry {
    fn parse(r: &mut Reader) -> Result<Self> {
        Ok(Self {
            min: r.i16()?,
            delta: r.i16()?,
            kind: r.i16()?,
        })
    }

    fn write(&self, out: &mut Vec<u8>) {
        out.put_i16(self.min);
        out.put_i16(self.delta);
        out.put_i16(self.kind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(n: i16) -> MotiveEntry {
        MotiveEntry {
            min: n,
            delta: -n,
            kind: 0,
        }
    }

    fn table(format: u32, name: Option<TableName>) -> Ttab {
        let motives = if has_tables(format) {
            Motives::Tables {
                human: vec![vec![entry(1); 16], vec![]],
                animal: vec![vec![vec![entry(2); 3], vec![]], vec![]],
            }
        } else {
            let mut groups = vec![vec![]; fixed_group_count(format)];
            groups[0] = vec![entry(3); 16];
            Motives::Groups(groups)
        };
        Ttab {
            filename: [0; 64],
            body: TtabBody::Table(Table {
                legacy: false,
                format,
                unknown: 0,
                interactions: vec![Interaction {
                    action: 0x1001,
                    guard: 0x1002,
                    attenuation_value: 0.5,
                    join_index: u32::MAX,
                    ui_display_type: (format >= 0x45) as u16,
                    facial_anim_type: (format >= 0x46) as u32 * 7,
                    motives,
                    ..Interaction::default()
                }],
                name,
                trailing: vec![],
            }),
        }
    }

    #[test]
    fn fixed_part_sizes_match_spec() {
        for (format, fixed) in [
            (0x3F, 32),
            (0x44, 56),
            (0x45, 58),
            (0x46, 62),
            (0x4A, 66),
            (0x4C, 74),
            (0x53, 90),
            (0x54, 46),
        ] {
            let mut t = table(format, None);
            let TtabBody::Table(tab) = &mut t.body else {
                unreachable!()
            };
            tab.interactions[0].motives = if has_tables(format) {
                Motives::default()
            } else {
                Motives::Groups(vec![vec![]; fixed_group_count(format)])
            };
            let motive_bytes = if has_tables(format) { 8 } else { 0 };
            assert_eq!(t.to_bytes().len(), 0x4E + fixed + motive_bytes, "format {format:#X}");
        }
    }

    #[test]
    fn round_trips_every_layout() {
        for format in [0x3F, 0x44, 0x45, 0x46, 0x4A, 0x4B, 0x4C, 0x53, 0x54, 0x55] {
            for name in [
                None,
                Some(TableName::Short(b"Interactions".to_vec())),
                Some(TableName::Long(b"untitled tree table".to_vec())),
            ] {
                let t = table(format, name);
                assert_eq!(Ttab::parse(&t.to_bytes()).unwrap(), t, "format {format:#X}");
            }
        }
    }

    #[test]
    fn reads_legacy_tables_and_keeps_unexplained_tails() {
        let mut stub = vec![0; 64];
        stub.extend_from_slice(&[0, 0, 8, 0]);
        let t = Ttab::parse(&stub).unwrap();
        let TtabBody::Table(tab) = &t.body else {
            panic!("a legacy table")
        };
        assert_eq!((tab.legacy, tab.format, tab.interactions.len()), (true, 8, 0));
        assert_eq!(t.to_bytes(), stub);

        let mut nine = vec![0; 64];
        nine.extend_from_slice(&[0, 0, 9, 0, 5, 0, 0, 0]);
        let t = Ttab::parse(&nine).unwrap();
        let TtabBody::Table(tab) = &t.body else {
            panic!("a legacy table")
        };
        assert_eq!((tab.format, tab.unknown), (9, 5));
        assert_eq!(t.to_bytes(), nine);

        let mut short = vec![0; 64];
        short.extend_from_slice(&[1, 0, 4, 0]);
        assert!(matches!(Ttab::parse(&short).unwrap().body, TtabBody::Opaque(_)));

        let mut bytes = table(0x48, None).to_bytes();
        bytes.extend_from_slice(&[0; 96]);
        bytes.extend_from_slice(b"\x02ab");
        let t = Ttab::parse(&bytes).unwrap();
        let TtabBody::Table(tab) = &t.body else { panic!() };
        assert_eq!((tab.name.as_ref(), tab.trailing.len()), (None, 99));
        assert_eq!(t.to_bytes(), bytes);
    }
}
