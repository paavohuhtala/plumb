//! A neighbourhood package parsed: its sims, families, relationships, ties, item lists, lots and
//! genetics table. A resource that doesn't parse is a [`Problem`], not a failure, so one bad
//! resource doesn't hide the rest of the neighbourhood.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::StrTable;

use crate::character::pick;
use crate::{Fami, Famt, Idno, Ltxt, Ngbh, Pops, Scid, Sdsc, Srel, srel, types};

/// The hood `STR#` instances of lot names are the lot's instance with this bit.
pub const LOT_NAME_BIT: u32 = 0x8000;
/// The hood `CTSS` with the neighbourhood's name and description.
pub const NAME_INSTANCE: u32 = 1;

#[derive(Debug, Clone, Default)]
pub struct Hood {
    pub idno: Option<Idno>,
    /// The neighbourhood's name (0) and description (1), per language.
    pub names: Option<StrTable>,
    pub sims: BTreeMap<u16, Sdsc>,
    pub families: BTreeMap<u32, Fami>,
    /// Keyed by (whose, with whom).
    pub relationships: BTreeMap<(u16, u16), Srel>,
    pub ties: Option<Famt>,
    pub ngbh: Option<Ngbh>,
    pub lots: BTreeMap<u32, Ltxt>,
    pub pops: Option<Pops>,
    pub scid: Option<Scid>,
    /// The hood's string tables by instance: family names, lot names.
    pub strings: HashMap<u32, StrTable>,
    /// The NIDs with an `SDNA`.
    pub sdna: BTreeSet<u16>,
    /// Resources per type.
    pub counts: BTreeMap<TypeId, u32>,
    pub problems: Vec<Problem>,
}

/// A resource that didn't parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub key: ResourceKey,
    pub message: String,
}

impl Hood {
    /// Parses the save resources of `package`. Of a key listed twice, the first copy counts.
    pub fn read(package: &Package) -> Self {
        let mut hood = Self::default();
        let mut seen = std::collections::HashSet::new();
        for entry in &package.entries {
            let key = entry.key;
            if !seen.insert(key) {
                continue;
            }
            *hood.counts.entry(key.type_id).or_default() += 1;
            let wanted = crate::type_name(key.type_id).is_some()
                || key.type_id == TypeId::STR
                || (key.type_id == TypeId::CTSS && key.instance == NAME_INSTANCE);
            if key.type_id == types::SDNA {
                hood.sdna.insert(key.instance as u16);
            }
            if !wanted {
                continue;
            }
            let data = match package.read(entry) {
                Ok(d) => d,
                Err(e) => {
                    hood.problem(key, e.to_string());
                    continue;
                }
            };
            if let Err(message) = hood.add(key, &data) {
                hood.problem(key, message);
            }
        }
        hood
    }

    fn problem(&mut self, key: ResourceKey, message: String) {
        self.problems.push(Problem { key, message });
    }

    fn add(&mut self, key: ResourceKey, data: &[u8]) -> Result<(), String> {
        let e = |e: crate::Error| e.to_string();
        match key.type_id {
            types::SDSC => {
                let sdsc = Sdsc::parse(data).map_err(e)?;
                self.sims.insert(sdsc.nid, sdsc);
            }
            types::SREL => {
                self.relationships
                    .insert(srel::nids(key.instance), Srel::parse(data).map_err(e)?);
            }
            types::FAMI => {
                self.families.insert(key.instance, Fami::parse(data).map_err(e)?);
            }
            types::FAMT => self.ties = Some(Famt::parse(data).map_err(e)?),
            types::NGBH => self.ngbh = Some(Ngbh::parse(data).map_err(e)?),
            types::LTXT => {
                self.lots.insert(key.instance, Ltxt::parse(data).map_err(e)?);
            }
            types::IDNO => self.idno = Some(Idno::parse(data).map_err(e)?),
            types::POPS => self.pops = Some(Pops::parse(data).map_err(e)?),
            types::SCID => self.scid = Some(Scid::parse(data).map_err(e)?),
            TypeId::STR => {
                self.strings.insert(key.instance, StrTable::parse(data).map_err(e)?);
            }
            TypeId::CTSS => self.names = Some(StrTable::parse(data).map_err(e)?),
            _ => {}
        }
        Ok(())
    }

    /// The neighbourhood's name.
    pub fn name(&self, language: u8) -> Option<String> {
        pick(self.names.as_ref()?, 0, language)
    }

    /// The neighbourhood's description.
    pub fn description(&self, language: u8) -> Option<String> {
        pick(self.names.as_ref()?, 1, language)
    }

    /// The name of family `family`: entry 0 of the hood `STR#` with the family's instance.
    pub fn family_name(&self, family: u32, language: u8) -> Option<String> {
        pick(self.strings.get(&family)?, 0, language)
    }

    /// The description of family `family`: entry 1 of its name `STR#`.
    pub fn family_description(&self, family: u32, language: u8) -> Option<String> {
        pick(self.strings.get(&family)?, 1, language)
    }

    /// The name of lot `lot`, as the game shows it: the hood `STR#` `0x8000 | lot`, else the
    /// `LTXT`'s.
    pub fn lot_name(&self, lot: u32, language: u8) -> Option<String> {
        self.lot_string(lot, 0, language)
            .or_else(|| self.lots.get(&lot).map(Ltxt::name_text).filter(|s| !s.is_empty()))
    }

    /// The description of lot `lot`, as [`lot_name`](Self::lot_name) finds it.
    pub fn lot_description(&self, lot: u32, language: u8) -> Option<String> {
        self.lot_string(lot, 1, language).or_else(|| {
            self.lots
                .get(&lot)
                .map(Ltxt::description_text)
                .filter(|s| !s.is_empty())
        })
    }

    fn lot_string(&self, lot: u32, index: usize, language: u8) -> Option<String> {
        let table = self.strings.get(&(LOT_NAME_BIT | lot))?;
        let entry = table.get(language, index).filter(|e| !e.value.is_empty())?;
        Some(String::from_utf8_lossy(&entry.value).into_owned())
    }

    /// The family whose members include `sim_id`, else the one person data `0x3D` names.
    pub fn family_of(&self, sdsc: &Sdsc) -> Option<u32> {
        self.families
            .iter()
            .find(|(_, f)| f.members.contains(&sdsc.sim_id))
            .map(|(&id, _)| id)
            .or_else(|| {
                let id = u32::from(sdsc.word(crate::sdsc::field::FAMILY));
                self.families.contains_key(&id).then_some(id)
            })
    }

    /// The NID of the sim with sim ID `sim_id`.
    pub fn nid_of(&self, sim_id: u32) -> Option<u16> {
        self.sims.values().find(|s| s.sim_id == sim_id).map(|s| s.nid)
    }
}
