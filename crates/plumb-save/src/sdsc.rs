//! `SDSC`, a sim description: three header words, the sim's person data, its NID and sim ID, its
//! relation list and a tail ([r6](../../../docs/research/r6-saves.md#sdsc)). The person data is
//! indexed as SimAntics person data, so its fields take the names the Expression primitive's
//! operands decode to.

use plumb_resources::bin::{Error, Put, Reader, Result};

/// A sim description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sdsc {
    /// `0x71` in the final game's writes, `0x70` in base-game templates.
    pub format: u32,
    /// Selects how many person-data words are stored ([`person_data_len`]).
    pub data_version: u32,
    /// Person data is stored only when it is nonzero. Its meaning isn't traced.
    pub third: u32,
    pub person_data: Vec<u16>,
    pub nid: u16,
    /// The character file's `OBJD` GUID.
    pub sim_id: u32,
    pub relations: RelationList,
    /// The bytes after the relation list: a byte from format `0x70`, two words from `0x71`.
    pub tail: Vec<u8>,
}

/// The NIDs a sim has relationships with; the `SREL`s are separate resources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationList {
    pub version: u32,
    /// Stored for versions 2 and 3, each NID as a u32.
    pub nids: Option<Vec<u32>>,
}

/// The number of person-data words stored for a person-data version, for the versions seen in
/// the packs' saves (`sdsc_Read`, [r6](../../../docs/research/r6-saves.md#sdsc)).
pub fn person_data_len(version: u32) -> Option<usize> {
    Some(match version {
        0x20 => 170,
        0x22 => 179,
        0x29 => 195,
        0x2A => 199,
        0x2C => 200,
        0x2D => 201,
        0x2E | 0x2F => 204,
        0x33 => 228,
        0x36 => 231,
        _ => return None,
    })
}

/// Formats below this read a block before the person data that isn't traced.
const FIRST_FORMAT: u32 = 0x6F;

impl Sdsc {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let format = r.u32()?;
        if format < FIRST_FORMAT {
            return Err(Error::Invalid("SDSC format before 0x6F"));
        }
        let data_version = r.u32()?;
        let third = r.u32()?;
        let count = if third == 0 {
            0
        } else {
            person_data_len(data_version).ok_or(Error::Invalid("unknown SDSC person-data version"))?
        };
        let mut person_data = Vec::with_capacity(count);
        for _ in 0..count {
            person_data.push(r.u16()?);
        }
        let nid = r.u16()?;
        let sim_id = r.u32()?;
        let version = r.u32()?;
        let nids = if matches!(version, 2 | 3) {
            let n = r.u32()? as usize;
            if n > r.remaining() / 4 {
                return Err(Error::Invalid("SDSC relation count past the end"));
            }
            Some((0..n).map(|_| r.u32()).collect::<Result<Vec<_>>>()?)
        } else {
            None
        };
        Ok(Self {
            format,
            data_version,
            third,
            person_data,
            nid,
            sim_id,
            relations: RelationList { version, nids },
            tail: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(0x0C + 2 * self.person_data.len() + 32 + self.tail.len());
        out.put_u32(self.format);
        out.put_u32(self.data_version);
        out.put_u32(self.third);
        for &w in &self.person_data {
            out.put_u16(w);
        }
        out.put_u16(self.nid);
        out.put_u32(self.sim_id);
        out.put_u32(self.relations.version);
        if let Some(nids) = &self.relations.nids {
            out.put_u32(nids.len() as u32);
            for &n in nids {
                out.put_u32(n);
            }
        }
        out.extend_from_slice(&self.tail);
        out
    }

    /// Person data word `index`; words past the stored ones read as 0, as in the game.
    pub fn word(&self, index: usize) -> u16 {
        self.person_data.get(index).copied().unwrap_or(0)
    }

    /// Person data word `index` as a signed value.
    pub fn signed(&self, index: usize) -> i16 {
        self.word(index) as i16
    }

    /// Two person-data words as a GUID, the low word first.
    pub fn guid(&self, low: usize) -> u32 {
        u32::from(self.word(low)) | u32::from(self.word(low + 1)) << 16
    }

    /// The NIDs of the relation list, as u16s.
    pub fn relation_nids(&self) -> impl Iterator<Item = u16> + '_ {
        self.relations.nids.iter().flatten().map(|&n| n as u16)
    }
}

/// The person-data words each expansion added, by pack, as `sdsc_Read` stores them for the
/// versions that have them (offsets from SimPE's `SDescWrapper.cs`, `SdscFreetime.cs` and
/// `SdscApartment.cs`, which are this array plus `0x0C`; names from
/// `simantics_asm::fields::PERSON_DATA`). University's grade and GPA and Pets' scratch decay
/// sit among the base game's words.
pub const BLOCKS: [(&str, &[usize]); 7] = [
    (
        "University",
        &[0x04, 0x53, 0xAA, 0xAB, 0xAC, 0xAD, 0xAE, 0xAF, 0xB0, 0xB1, 0xB2],
    ),
    (
        "Nightlife",
        &[
            0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF, 0xC0, 0xC1, 0xC2,
        ],
    ),
    ("Open for Business", &[0xC3, 0xC4, 0xC5, 0xC6]),
    ("Pets", &[0x6A, 0xC7]),
    ("Bon Voyage", &[0xC8, 0xC9, 0xCA, 0xCB]),
    (
        "FreeTime",
        &[
            0xCC, 0xCD, 0xCE, 0xCF, 0xD0, 0xD1, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA, 0xDB, 0xDC, 0xDD,
            0xDE, 0xDF, 0xE0, 0xE1, 0xE2, 0xE3,
        ],
    ),
    ("Apartment Life", &[0xE4, 0xE5, 0xE6]),
];

impl Sdsc {
    /// The words of each pack's block that this description stores: a block whose words are all
    /// past the stored ones is left out.
    pub fn blocks(&self) -> impl Iterator<Item = (&'static str, Vec<(usize, u16)>)> + '_ {
        BLOCKS.iter().filter_map(|&(pack, words)| {
            let stored: Vec<(usize, u16)> = words
                .iter()
                .filter(|&&i| i < self.person_data.len())
                .map(|&i| (i, self.person_data[i]))
                .collect();
            (!stored.is_empty()).then_some((pack, stored))
        })
    }

    /// The byte after the relation list, from format `0x70`.
    pub fn end_byte(&self) -> Option<u8> {
        self.tail.first().copied()
    }

    /// The Bon Voyage collectibles, a bit per collectible, in the two words after the end byte
    /// from format `0x71` (**SimPE** `SdscVoyage`).
    pub fn collectibles(&self) -> Option<u64> {
        let bytes = self.tail.get(1..9)?;
        Some(u64::from_le_bytes(bytes.try_into().ok()?))
    }
}

/// Person data indices the sim sheet reads. Names follow `simantics_asm::fields::PERSON_DATA`.
pub mod field {
    pub const NICE: usize = 0x02;
    pub const ACTIVE: usize = 0x03;
    pub const PLAYFUL: usize = 0x05;
    pub const OUTGOING: usize = 0x06;
    pub const NEAT: usize = 0x07;
    pub const CLEANING: usize = 0x09;
    pub const COOKING: usize = 0x0A;
    pub const CHARISMA: usize = 0x0B;
    pub const MECHANICAL: usize = 0x0C;
    pub const CREATIVITY: usize = 0x0F;
    pub const BODY: usize = 0x11;
    pub const LOGIC: usize = 0x12;
    pub const ASPIRATION: usize = 0x2E;
    pub const GENETIC_NEAT: usize = 0x2F;
    pub const GENETIC_NICE: usize = 0x30;
    pub const GENETIC_ACTIVE: usize = 0x31;
    pub const GENETIC_OUTGOING: usize = 0x32;
    pub const GENETIC_PLAYFUL: usize = 0x33;
    pub const SCHOOL_GRADE: usize = 0x38;
    pub const JOB_LEVEL: usize = 0x39;
    pub const AGE: usize = 0x3A;
    pub const FAMILY: usize = 0x3D;
    pub const JOB_PERFORMANCE: usize = 0x3F;
    pub const GENDER: usize = 0x41;
    pub const ZODIAC: usize = 0x46;
    /// The career's GUID, two words.
    pub const CAREER: usize = 0x59;
    pub const AGE_DAYS_LEFT: usize = 0x5B;
    /// Motive decay per day: hunger, comfort, bladder, energy, hygiene, social, shopping, fun.
    pub const DECAY: [(&str, usize); 8] = [
        ("hunger", 0x5D),
        ("comfort", 0x5E),
        ("bladder", 0x5F),
        ("energy", 0x60),
        ("hygiene", 0x61),
        ("social", 0x63),
        ("shopping", 0x64),
        ("fun", 0x65),
    ];
    /// The school's GUID, two words.
    pub const SCHOOL: usize = 0x6B;
    /// The interests, `i_politics` to `i_sci_fi`.
    pub const INTERESTS: [(&str, usize); 18] = [
        ("politics", 0x7C),
        ("money", 0x7D),
        ("environment", 0x7E),
        ("crime", 0x7F),
        ("entertainment", 0x80),
        ("culture", 0x81),
        ("food", 0x82),
        ("health", 0x83),
        ("fashion", 0x84),
        ("sports", 0x85),
        ("paranormal", 0x86),
        ("travel", 0x87),
        ("work", 0x88),
        ("weather", 0x89),
        ("animals", 0x8A),
        ("school", 0x8B),
        ("toys", 0x8C),
        ("sci_fi", 0x8D),
    ];
    pub const NPC_TYPE: usize = 0x9B;
    pub const ASPIRATION_SCORE: usize = 0xA0;
    pub const UNLINKED: usize = 0xA5;
    /// The college major's GUID, two words.
    pub const MAJOR: usize = 0xAA;
    pub const SPECIES: usize = 0xBA;
    pub const LIFETIME_WANT: usize = 0xD8;
    pub const REPUTATION: usize = 0xE4;
    /// The core skills.
    pub const SKILLS: [(&str, usize); 7] = [
        ("cooking", COOKING),
        ("mechanical", MECHANICAL),
        ("charisma", CHARISMA),
        ("body", BODY),
        ("logic", LOGIC),
        ("creativity", CREATIVITY),
        ("cleaning", CLEANING),
    ];
    /// Current and genetic personality.
    pub const PERSONALITY: [(&str, usize, usize); 5] = [
        ("neat", NEAT, GENETIC_NEAT),
        ("outgoing", OUTGOING, GENETIC_OUTGOING),
        ("active", ACTIVE, GENETIC_ACTIVE),
        ("playful", PLAYFUL, GENETIC_PLAYFUL),
        ("nice", NICE, GENETIC_NICE),
    ];
}

/// A life stage, from person data `0x3A`.
pub fn age_name(age: u16) -> Option<&'static str> {
    Some(match age {
        0x01 => "baby",
        0x02 => "toddler",
        0x03 => "child",
        0x10 => "teen",
        0x13 => "adult",
        0x33 => "elder",
        0x40 => "young adult",
        _ => return None,
    })
}

/// A gender, from person data `0x41`.
pub fn gender_name(gender: u16) -> Option<&'static str> {
    match gender {
        0 => Some("male"),
        1 => Some("female"),
        _ => None,
    }
}

/// An aspiration, from person data `0x2E` (**SimPE** `AspirationTypes`).
pub fn aspiration_name(aspiration: u16) -> Option<&'static str> {
    Some(match aspiration {
        0x00 => "none",
        0x01 => "romance",
        0x02 => "family",
        0x04 => "fortune",
        0x10 => "popularity",
        0x20 => "knowledge",
        0x40 => "grow up",
        0x80 => "pleasure",
        0x100 => "grilled cheese",
        _ => return None,
    })
}

/// A species, from person data `0xBA` (**SimPE**).
pub fn species_name(species: u16) -> Option<&'static str> {
    Some(match species {
        0 => "human",
        1 => "large dog",
        2 => "small dog",
        3 => "cat",
        _ => return None,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A final-game description of `nid` with sim ID `sim_id`, the given person data words set,
    /// relations with `related`.
    pub fn sample(nid: u16, sim_id: u32, words: &[(usize, u16)], related: &[u16]) -> Sdsc {
        let mut person_data = vec![0; 231];
        for &(i, v) in words {
            person_data[i] = v;
        }
        Sdsc {
            format: 0x71,
            data_version: 0x36,
            third: 0x36,
            person_data,
            nid,
            sim_id,
            relations: RelationList {
                version: 2,
                nids: Some(related.iter().map(|&n| u32::from(n)).collect()),
            },
            tail: vec![1, 0, 0, 0, 0, 0, 0, 0, 0],
        }
    }

    #[test]
    fn round_trips_and_reads_person_data() {
        let sdsc = sample(
            0x12,
            0xDEAD_BEEF,
            &[
                (field::COOKING, 400),
                (field::CAREER, 0x1234),
                (field::CAREER + 1, 0xABCD),
            ],
            &[3, 4],
        );
        let bytes = sdsc.to_bytes();
        // Person data index i is at 0x0C + 2i.
        assert_eq!(
            u16::from_le_bytes([bytes[0x0C + 2 * 0x0A], bytes[0x0D + 2 * 0x0A]]),
            400
        );
        let parsed = Sdsc::parse(&bytes).unwrap();
        assert_eq!(parsed, sdsc);
        assert_eq!(parsed.to_bytes(), bytes);
        assert_eq!(parsed.guid(field::CAREER), 0xABCD_1234);
        assert_eq!(parsed.relation_nids().collect::<Vec<_>>(), [3, 4]);
        assert_eq!(parsed.word(500), 0);
    }

    #[test]
    fn base_game_layout_puts_the_nid_at_0x160() {
        let mut sdsc = sample(7, 1, &[], &[]);
        sdsc.format = 0x70;
        sdsc.data_version = 0x20;
        sdsc.person_data.truncate(170);
        let bytes = sdsc.to_bytes();
        assert_eq!(u16::from_le_bytes([bytes[0x160], bytes[0x161]]), 7);
        assert_eq!(Sdsc::parse(&bytes).unwrap(), sdsc);
    }

    #[test]
    fn reads_pack_blocks_and_the_tail() {
        let mut sdsc = sample(1, 1, &[(field::REPUTATION, 7)], &[]);
        sdsc.tail = vec![1, 0b101, 0, 0, 0, 0, 0, 0, 0];
        let blocks: Vec<_> = sdsc.blocks().map(|(pack, _)| pack).collect();
        assert_eq!(blocks.len(), 7);
        let (_, apartment) = sdsc.blocks().last().unwrap();
        assert_eq!(apartment[0], (field::REPUTATION, 7));
        assert_eq!((sdsc.end_byte(), sdsc.collectibles()), (Some(1), Some(0b101)));
        sdsc.person_data.truncate(170);
        assert_eq!(
            sdsc.blocks().map(|(pack, _)| pack).collect::<Vec<_>>(),
            ["University", "Pets"]
        );
    }

    #[test]
    fn rejects_unknown_versions() {
        let mut bytes = sample(1, 1, &[], &[]).to_bytes();
        bytes[4] = 0x37;
        assert!(Sdsc::parse(&bytes).is_err());
    }
}
