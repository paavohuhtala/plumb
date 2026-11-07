//! A tiny synthetic neighbourhood for tests: two sims married to each other in one family on one
//! lot, a townie without a character file, a memory, a token and an orphan `SDNA`. Written to a
//! folder the caller gives, never to a game folder.

use std::path::{Path, PathBuf};

use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
use plumb_core::{ResourceKey, TypeId};
use plumb_resources::str::{StrEntry, StrFormat};
use plumb_resources::{Objd, StrTable};

use crate::famt::{SimTies, Tie};
use crate::ltxt::Ltxt;
use crate::ngbh::{Item, Lists, Slot};
use crate::sdsc::{RelationList, field};
use crate::{Fami, Famt, HOOD_GROUP, Idno, Ngbh, Pops, Scid, Sdsc, Srel, types};

/// The sims' IDs.
pub const ADA: u32 = 0x1111_0001;
pub const BOB: u32 = 0x1111_0002;
pub const TOWNIE: u32 = 0x1111_0003;
/// The memory's object GUID, and Ada's career's.
pub const MEMORY: u32 = 0x5555_0001;
pub const CAREER: u32 = 0xAAAA_0001;

/// Writes `Neighborhoods/N001` under `root` and returns the folder.
pub fn write(root: &Path) -> std::io::Result<PathBuf> {
    let dir = root.join("Neighborhoods").join("N001");
    std::fs::create_dir_all(dir.join("Characters"))?;
    std::fs::create_dir_all(dir.join("Lots"))?;
    std::fs::write(dir.join("N001_Neighborhood.package"), hood_package())?;
    std::fs::write(
        dir.join("Characters/N001_User00000.package"),
        character(ADA, "Ada", "Tester"),
    )?;
    std::fs::write(
        dir.join("Characters/N001_User00001.package"),
        character(BOB, "Bob", "Tester"),
    )?;
    std::fs::write(
        dir.join("Lots/N001_Lot5.package"),
        PackageWriter::new(IndexFormat::Short).write().unwrap(),
    )?;
    Ok(dir)
}

fn key(type_id: TypeId, instance: u32) -> ResourceKey {
    ResourceKey::new(type_id, HOOD_GROUP, instance, 0)
}

fn strings(values: &[&str]) -> Vec<u8> {
    StrTable {
        filename: [0; 64],
        format: StrFormat::LanguageCoded,
        entries: values
            .iter()
            .map(|v| StrEntry {
                language: 1,
                value: v.as_bytes().to_vec(),
                description: Vec::new(),
            })
            .collect(),
        trailing: Vec::new(),
    }
    .to_bytes()
}

fn sdsc(nid: u16, sim_id: u32, words: &[(usize, u16)], related: &[u16]) -> Vec<u8> {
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
    .to_bytes()
}

fn srel(daily: i32, lifetime: i32, relation: i32) -> Vec<u8> {
    Srel {
        version: 2,
        values: vec![daily, (1 << 3) | (1 << 15), lifetime, relation],
        tail: Vec::new(),
    }
    .to_bytes()
}

fn item(guid: u32, flags: u16, owner: u16, subject: u32) -> Item {
    let mut data = vec![0; 13];
    data[4] = owner;
    data[5] = subject as u16;
    data[6] = (subject >> 16) as u16;
    Item {
        guid,
        flags,
        flags2: Some(0),
        inventory: Some(0),
        extra: Some(0),
        data,
    }
}

fn hood_package() -> Vec<u8> {
    let mut w = PackageWriter::new(IndexFormat::Short);
    let mut add = |type_id: TypeId, instance: u32, data: Vec<u8>| {
        w.add(key(type_id, instance), &data, Compression::RefPack).unwrap();
    };
    let idno = Idno {
        version: 0x0A,
        name: b"N001".to_vec(),
        uid: 0x1234,
        hood_type: Some(1),
        subname: None,
        tail: vec![0; 20],
    };
    add(types::IDNO, 1, idno.to_bytes());
    add(TypeId::CTSS, 1, strings(&["Testville", "A synthetic neighbourhood."]));
    let adult = 0x13;
    let married = [(field::FAMILY, 1), (field::AGE, adult)];
    let mut ada = married.to_vec();
    ada.extend([
        (field::GENDER, 1),
        (field::COOKING, 400),
        (field::CAREER, CAREER as u16),
        (field::CAREER + 1, (CAREER >> 16) as u16),
        (field::ASPIRATION, 4),
    ]);
    add(types::SDSC, 1, sdsc(1, ADA, &ada, &[1, 2]));
    add(types::SDSC, 2, sdsc(2, BOB, &married, &[1]));
    add(types::SDSC, 3, sdsc(3, TOWNIE, &[(field::FAMILY, 0x7FFE)], &[]));
    add(types::SREL, 0x0001_0002, srel(60, 40, 9));
    add(types::SREL, 0x0002_0001, srel(55, 45, 9));
    let fami = Fami {
        id: u32::from_le_bytes(*b"IMAF"),
        version: 0x55,
        unknown: 0,
        lot: 5,
        business_lot: Some(0),
        vacation_lot: Some(0),
        name_instance: 1,
        funds: 20_000,
        friends: 0,
        flags: 1,
        members: vec![ADA, BOB],
        album: 0,
        subhood: Some(0),
        business_funds: Some(0),
        tail: Vec::new(),
    };
    add(types::FAMI, 1, fami.to_bytes());
    add(TypeId::STR, 1, strings(&["Tester", "The test family."]));
    let townies = Fami {
        lot: 0,
        members: vec![TOWNIE],
        ..fami
    };
    add(types::FAMI, 0x7FFE, townies.to_bytes());
    add(TypeId::STR, 0x7FFE, strings(&["Townies"]));
    let famt = Famt {
        version: 1,
        sims: vec![
            SimTies {
                nid: 1,
                delimiter: 1,
                ties: vec![Tie { kind: 2, nid: 2 }],
            },
            SimTies {
                nid: 2,
                delimiter: 1,
                ties: vec![Tie { kind: 2, nid: 1 }],
            },
        ],
        tail: Vec::new(),
    };
    add(types::FAMT, 0, famt.to_bytes());
    let empty = Lists {
        version: Some(0xCB),
        internal: Vec::new(),
        items: Vec::new(),
    };
    let ngbh = Ngbh {
        id: *b"HBGN",
        version: 0xCB,
        header: [0, 0, 0, 0, 0x80, 0, 0, 0, 0x80, 0, 0, 0],
        zone: b"temperate".to_vec(),
        reserved: vec![0; 0x14],
        lists: [empty.clone(), empty.clone()],
        lots: Vec::new(),
        families: Vec::new(),
        sims: vec![
            Slot {
                id: 1,
                lists: Lists {
                    items: vec![item(0x6666_0001, 0, 0, 0), item(MEMORY, 0b11, 1, BOB)],
                    ..empty.clone()
                },
            },
            Slot { id: 2, lists: empty },
        ],
        tail: vec![0, 1, 0, 0, 0],
    };
    add(types::NGBH, 1, ngbh.to_bytes());
    let ltxt = Ltxt {
        version: 0x12,
        subversion: 0x0B,
        width: 3,
        depth: 2,
        lot_type: 0,
        roads: 0b0100,
        rotation: 0,
        unknown0: 0,
        name: b"Old name".to_vec(),
        description: Vec::new(),
        unknown1: Vec::new(),
        unknown3: Some(0.0),
        unknown4: Some(0),
        unknown5: vec![0; 14],
        y: 10,
        x: 20,
        elevation: 300.0,
        instance: 5,
        orientation: 0,
        texture: b"lot_grass".to_vec(),
        unknown2: 0,
        owner: Some(0),
        apartments: Some(crate::ltxt::Apartments {
            base: 0,
            unknown6: [0; 9],
            sublots: Vec::new(),
            unknown7: Vec::new(),
        }),
        tail: Vec::new(),
    };
    add(types::LTXT, 5, ltxt.to_bytes());
    add(TypeId::STR, 0x8005, strings(&["1 Test Lane", "A test house."]));
    let pops = Pops {
        version: 1,
        nids: vec![1, 2],
        tail: Vec::new(),
    };
    add(types::POPS, 0, pops.to_bytes());
    let scid = Scid {
        type_id: types::SCID.0,
        version: 0xCB,
        zero: 0,
        hint: 4,
        tail: Vec::new(),
    };
    add(types::SCID, 0, scid.to_bytes());
    for nid in [1, 2, 9] {
        add(types::SDNA, nid, vec![0; 16]);
    }
    w.write().unwrap()
}

fn character(guid: u32, first: &str, last: &str) -> Vec<u8> {
    let mut fields = [0; plumb_resources::objd::FIELD_COUNT];
    fields[plumb_resources::objd::field::GUID] = guid as u16;
    fields[plumb_resources::objd::field::GUID + 1] = (guid >> 16) as u16;
    let objd = Objd {
        filename: [0; 64],
        fields,
        name: None,
        trailing: Vec::new(),
    };
    let mut w = PackageWriter::new(IndexFormat::Long);
    w.add(
        ResourceKey::new(TypeId::OBJD, HOOD_GROUP, crate::character::OBJD_INSTANCE, 0),
        &objd.to_bytes(),
        Compression::RefPack,
    )
    .unwrap();
    w.add(
        ResourceKey::new(TypeId::CTSS, HOOD_GROUP, crate::character::NAMES_INSTANCE, 0),
        &strings(&[first, "A synthetic sim.", last]),
        Compression::None,
    )
    .unwrap();
    w.write().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout;

    #[test]
    fn the_fixture_reads_back() {
        let root = std::env::temp_dir().join(format!("plumb-save-fixture-{}", std::process::id()));
        let dir = write(&root).unwrap();
        let folder = &layout::user_hoods(&root)[0];
        assert_eq!(folder.path, dir);
        let (_, package) = crate::read::package(&folder.main_package()).unwrap();
        for entry in &package.entries {
            let data = package.read(entry).unwrap();
            if let Some(rt) = crate::round_trip(entry.key.type_id, &data) {
                assert!(matches!(rt, crate::RoundTrip::Same { .. }), "{}: {rt:?}", entry.key);
            }
        }
        let hood = crate::Hood::read(&package);
        assert!(hood.problems.is_empty(), "{:?}", hood.problems);
        assert_eq!(hood.sims.len(), 3);
        assert_eq!(hood.name(1).as_deref(), Some("Testville"));
        assert_eq!(hood.family_name(1, 1).as_deref(), Some("Tester"));
        assert_eq!(hood.lot_name(5, 1).as_deref(), Some("1 Test Lane"));
        assert_eq!(hood.lot_description(5, 1).as_deref(), Some("A test house."));
        assert_eq!(hood.family_of(&hood.sims[&3]), Some(0x7FFE));
        let characters = crate::Characters::read(&folder.character_files());
        assert_eq!(characters.get(ADA).unwrap().full_name(1).as_deref(), Some("Ada Tester"));
        assert!(characters.get(TOWNIE).is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The bytes at the end of a resource of `type_id` its parser keeps raw.
    fn tail_len(type_id: TypeId, data: &[u8]) -> usize {
        match type_id {
            types::SDSC => Sdsc::parse(data).unwrap().tail.len(),
            types::SREL => Srel::parse(data).unwrap().tail.len(),
            types::FAMI => Fami::parse(data).unwrap().tail.len(),
            types::FAMT => Famt::parse(data).unwrap().tail.len(),
            types::NGBH => Ngbh::parse(data).unwrap().tail.len(),
            types::LTXT => Ltxt::parse(data).unwrap().tail.len(),
            types::IDNO => Idno::parse(data).unwrap().tail.len(),
            types::POPS => Pops::parse(data).unwrap().tail.len(),
            types::SCID => Scid::parse(data).unwrap().tail.len(),
            _ => unreachable!("{type_id:?} has no parser"),
        }
    }

    /// Every prefix of every resource the fixture's neighbourhood holds, and of the package
    /// files themselves, is an error and never a panic, but a cut within the raw bytes a
    /// resource ends with, which reads as the same resource ending sooner.
    #[test]
    fn truncated_saves_are_errors() {
        let hood = hood_package();
        let package = plumb_core::Package::parse(hood.clone()).unwrap();
        let mut checked = 0;
        for entry in &package.entries {
            let data = package.read(entry).unwrap();
            if crate::round_trip(entry.key.type_id, &data).is_none() {
                continue;
            }
            for cut in 0..data.len() {
                let prefix = &data[..cut];
                let parsed = std::panic::catch_unwind(|| crate::round_trip(entry.key.type_id, prefix));
                let Ok(Some(parsed)) = parsed else {
                    panic!("{}: parsing {cut} of {} bytes panicked", entry.key, data.len());
                };
                // A cut within the bytes kept raw at the end leaves a shorter resource.
                let decoded = data.len() - tail_len(entry.key.type_id, &data);
                if cut < decoded {
                    assert!(
                        matches!(parsed, crate::RoundTrip::Failed(_)),
                        "{}: {cut} of {} bytes parsed: {parsed:?}",
                        entry.key,
                        data.len()
                    );
                } else {
                    assert!(
                        matches!(parsed, crate::RoundTrip::Same { .. }),
                        "{}: {cut} bytes: {parsed:?}",
                        entry.key
                    );
                }
                checked += 1;
            }
        }
        assert!(checked > 1000, "{checked} prefixes");
        for file in [hood, character(ADA, "Ada", "Tester")] {
            for cut in 0..file.len() {
                let parsed = std::panic::catch_unwind(|| plumb_core::Package::parse(file[..cut].to_vec()));
                assert!(matches!(parsed, Ok(Err(_))), "a package cut at {cut} of {}", file.len());
            }
        }
    }
}
