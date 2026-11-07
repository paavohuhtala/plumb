//! Neighbourhood browsing: the user's neighbourhoods and the install's templates, read in place
//! and never written, as `plumb-api` answers. The HTTP routes, the MCP read tools and the
//! `plumb resource` save commands all answer from here. Design: `docs/save-editing.md`.
//!
//! Parsed packages are cached by path, size and modification time, so a view read after the
//! game saved is read again.

mod copies;
pub mod http;
pub(crate) mod mcp;
pub mod text;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Result, bail};
use plumb_api as api;
use plumb_save::layout::{self, HoodFolder, HoodPackage, Origin};
use plumb_save::ngbh::ItemKind;
use plumb_save::read::{self, Stamp};
use plumb_save::sdsc::{self, field};
use plumb_save::{Address, Characters, Hood, HoodRef, RoundTrip, Sdsc, Source, famt, idno, ltxt, srel};
use plumb_save::{Copies, WorkingCopy};

use crate::cache::lock;
use crate::workspace::{BadRequest, NotFound};

/// The MCP tools that change a working copy, each with the `plumb save` command that is the
/// same operation. They have no `plumb resource` command, since those only read.
pub const WRITE_TOOLS: [(&str, &str); 4] = [
    ("save_copy", "copy"),
    ("save_edit", "set"),
    ("save_rebase", "rebase"),
    ("save_discard", "discard"),
];

/// Object names by GUID, from the game index: memory objects, careers, schools and majors.
pub type ObjectNames = HashMap<u32, String>;

/// The character files a folder's characters were read from.
type FileStamps = Vec<(PathBuf, Stamp)>;

/// The neighbourhoods of an install and a user-data root, with their parsed packages cached.
pub struct Saves {
    game_dir: PathBuf,
    user_dir: Option<PathBuf>,
    /// Where working copies are kept.
    saves_dir: Option<PathBuf>,
    /// Held while a working copy changes, so edits to one copy never interleave.
    writes: Mutex<()>,
    packages: Mutex<HashMap<PathBuf, (Stamp, Arc<Hood>)>>,
    characters: Mutex<HashMap<PathBuf, (FileStamps, Arc<Characters>)>>,
}

/// A neighbourhood package opened for a request.
struct Opened {
    folder: HoodFolder,
    package: HoodPackage,
    /// The address of the package, a template's pack filled in.
    href: HoodRef,
    hood: Arc<Hood>,
    characters: Arc<Characters>,
}

impl Opened {
    fn sim_ref(&self, nid: u16) -> api::SimRef {
        api::SimRef {
            uri: self.href.sim(nid),
            nid: u32::from(nid),
            name: self.sim_name(nid),
        }
    }

    fn sim_name(&self, nid: u16) -> Option<String> {
        let sdsc = self.hood.sims.get(&nid)?;
        self.characters.get(sdsc.sim_id)?.full_name(self.language())
    }

    /// The sim with sim ID `sim_id`, by NID if it has a description here.
    fn sim_by_id(&self, sim_id: u32) -> Option<api::SimRef> {
        self.hood.nid_of(sim_id).map(|nid| self.sim_ref(nid))
    }

    fn family_ref(&self, id: u32) -> api::FamilyRef {
        api::FamilyRef {
            uri: self.href.family(id),
            id,
            name: self.hood.family_name(id, self.language()),
        }
    }

    fn lot_ref(&self, id: u32) -> api::LotRef {
        api::LotRef {
            uri: self.href.lot(id),
            id,
            name: self.hood.lot_name(id, self.language()),
        }
    }

    /// The family living on lot `lot`.
    fn family_on(&self, lot: u32) -> Option<u32> {
        self.hood
            .families
            .iter()
            .find(|(_, f)| f.lot == lot && lot != 0)
            .map(|(&id, _)| id)
    }

    fn language(&self) -> u8 {
        plumb_resources::str::DEFAULT_LANGUAGE
    }

    fn sdsc(&self, nid: u16) -> Result<&Sdsc> {
        match self.hood.sims.get(&nid) {
            Some(s) => Ok(s),
            None => bail!(NotFound(format!("{} has no sim {nid:#06X}", self.href.uri()))),
        }
    }
}

fn origin(o: &Origin) -> (api::HoodOrigin, Option<String>) {
    match o {
        Origin::User => (api::HoodOrigin::User, None),
        Origin::Copy(_) => (api::HoodOrigin::Copy, None),
        Origin::Template { pack } => (api::HoodOrigin::Template, Some((*pack).to_owned())),
    }
}

fn href_of(folder: &HoodFolder, sub: Option<&str>) -> HoodRef {
    let source = match &folder.origin {
        Origin::User => Source::User,
        Origin::Template { pack } => Source::Template(Some((*pack).to_owned())),
        Origin::Copy(id) => Source::Copy(id.clone()),
    };
    HoodRef {
        id: folder.id.clone(),
        sub: sub.map(str::to_owned),
        source,
    }
}

/// How to filter `sims`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SimFilter {
    pub family: Option<u32>,
    pub lot: Option<u32>,
}

impl Saves {
    pub fn new(game_dir: &Path, user_dir: Option<&Path>, saves_dir: Option<&Path>) -> Self {
        Self {
            game_dir: game_dir.to_owned(),
            user_dir: user_dir.map(Path::to_owned),
            saves_dir: saves_dir.map(Path::to_owned),
            writes: Mutex::default(),
            packages: Mutex::default(),
            characters: Mutex::default(),
        }
    }

    fn folders(&self, templates: bool) -> Vec<HoodFolder> {
        let mut out: Vec<HoodFolder> = self.user_dir.as_deref().map(layout::user_hoods).unwrap_or_default();
        if templates {
            out.extend(layout::template_hoods(&self.game_dir));
        }
        out
    }

    fn folder(&self, h: &HoodRef) -> Result<HoodFolder> {
        let found = match &h.source {
            Source::User => {
                let Some(user) = &self.user_dir else {
                    bail!(NotFound(
                        "no user_dir in the config: the user's neighbourhoods aren't known".into()
                    ));
                };
                layout::user_hoods(user).into_iter().find(|f| f.id == h.id)
            }
            Source::Template(pack) => layout::template_hoods(&self.game_dir).into_iter().rev().find(|f| {
                f.id == h.id
                    && pack
                        .as_deref()
                        .is_none_or(|p| f.origin == Origin::Template { pack: code(p) })
            }),
            Source::Copy(id) => {
                let copy = self.working_copy(id)?;
                Some(copy.folder()).filter(|f| f.id == h.id)
            }
        };
        match found {
            Some(f) => Ok(f),
            None => bail!(NotFound(format!("no neighbourhood {}", Address::Hood(h.clone())))),
        }
    }

    /// The working copies' directory.
    fn copies_dir(&self) -> Result<Copies> {
        let Some(dir) = &self.saves_dir else {
            bail!(BadRequest("no saves_dir: working copies have nowhere to live".into()));
        };
        match Copies::new(dir, self.user_dir.as_deref()) {
            Ok(c) => Ok(c),
            Err(e) => bail!(BadRequest(format!("{e:#}"))),
        }
    }

    /// The working copy `id`.
    fn working_copy(&self, id: &str) -> Result<WorkingCopy> {
        match self.copies_dir()?.open(id) {
            Ok(c) => Ok(c),
            Err(e) => bail!(NotFound(format!("{e:#}"))),
        }
    }

    /// The parsed package at `path`, from the cache while the file is unchanged.
    fn package(&self, path: &Path) -> Result<Arc<Hood>> {
        if let Ok(stamp) = Stamp::of(path)
            && let Some((cached, hood)) = lock(&self.packages).get(path)
            && *cached == stamp
        {
            return Ok(hood.clone());
        }
        let (stamp, package) = read::package(path)?;
        let hood = Arc::new(Hood::read(&package));
        lock(&self.packages).insert(path.to_owned(), (stamp, hood.clone()));
        Ok(hood)
    }

    fn characters(&self, folder: &HoodFolder) -> Arc<Characters> {
        let files = folder.character_files();
        let stamps: Vec<(PathBuf, Stamp)> = files
            .iter()
            .filter_map(|f| Some((f.clone(), Stamp::of(f).ok()?)))
            .collect();
        if let Some((cached, characters)) = lock(&self.characters).get(&folder.path)
            && *cached == stamps
        {
            return characters.clone();
        }
        let characters = Arc::new(Characters::read(&files));
        lock(&self.characters).insert(folder.path.clone(), (stamps, characters.clone()));
        characters
    }

    fn open(&self, h: &HoodRef) -> Result<Opened> {
        let folder = self.folder(h)?;
        let Some(package) = folder.package(&h.stem()) else {
            bail!(NotFound(format!("{} has no package {}", folder.id, h.stem())));
        };
        let hood = self.package(&package.path)?;
        let characters = self.characters(&folder);
        let href = href_of(&folder, package.sub.as_deref());
        Ok(Opened {
            folder,
            package,
            href,
            hood,
            characters,
        })
    }

    fn subhoods(&self, folder: &HoodFolder) -> Vec<api::SubhoodSummary> {
        folder
            .packages()
            .into_iter()
            .filter(|p| p.sub.is_some())
            .map(|p| {
                let hood = self.package(&p.path).ok();
                let idno = hood.as_ref().and_then(|h| h.idno.as_ref());
                api::SubhoodSummary {
                    uri: href_of(folder, p.sub.as_deref()).uri(),
                    stem: p.stem.clone(),
                    name: hood
                        .as_ref()
                        .and_then(|h| h.name(plumb_resources::str::DEFAULT_LANGUAGE)),
                    kind: idno
                        .and_then(|i| i.hood_type)
                        .and_then(idno::hood_type_name)
                        .map(str::to_owned),
                }
            })
            .collect()
    }

    /// The user's neighbourhoods, then with `templates` the install's.
    pub fn hoods(&self, templates: bool) -> Vec<api::HoodSummary> {
        self.folders(templates)
            .into_iter()
            .map(|folder| {
                let hood = self.package(&folder.main_package()).ok();
                let (origin, pack) = origin(&folder.origin);
                api::HoodSummary {
                    uri: href_of(&folder, None).uri(),
                    id: folder.id.clone(),
                    name: hood.and_then(|h| h.name(plumb_resources::str::DEFAULT_LANGUAGE)),
                    origin,
                    pack,
                    subhoods: self.subhoods(&folder),
                }
            })
            .collect()
    }

    /// A neighbourhood or sub-neighbourhood with its families, lots and counts.
    pub fn hood(&self, address: &str) -> Result<api::HoodView> {
        let h = parse_as("hood", address)?;
        let o = self.open(h.hood())?;
        let lang = o.language();
        let hood = &o.hood;
        let families = hood
            .families
            .iter()
            .map(|(&id, f)| api::FamilyRow {
                uri: o.href.family(id),
                id,
                name: hood.family_name(id, lang),
                funds: f.funds,
                business_funds: f.business_funds,
                members: f.members.iter().filter_map(|&m| o.sim_by_id(m)).collect(),
                lot: (f.lot != 0).then(|| o.lot_ref(f.lot)),
                flags: f.flag_names().into_iter().map(str::to_owned).collect(),
            })
            .collect();
        let lots = self.lot_rows(&o);
        let pops: BTreeSet<u16> = hood
            .pops
            .iter()
            .flat_map(|p| p.nids.iter().map(|&n| n as u16))
            .collect();
        let memories = hood.ngbh.iter().flat_map(|n| &n.sims).map(|slot| {
            slot.lists
                .items
                .iter()
                .filter(|i| matches!(i.kind(slot.id), ItemKind::Memory | ItemKind::Gossip))
                .count()
        });
        let counts = api::HoodCounts {
            sims: hood.sims.len() as u32,
            families: hood.families.len() as u32,
            lots: hood.lots.len() as u32,
            relationships: hood.relationships.len() as u32,
            memories: memories.sum::<usize>() as u32,
            characters: o.characters.by_guid.len() as u32,
            sdna: hood.sdna.len() as u32,
            orphan_sdna: hood.sdna.difference(&pops).count() as u32,
            next_nid: hood.scid.as_ref().map(|s| u32::from(s.hint)),
        };
        let (origin, pack) = origin(&o.folder.origin);
        let idno = hood.idno.as_ref();
        let mut problems: Vec<api::SaveProblem> = hood.problems.iter().map(|p| problem(&o, p)).collect();
        problems.extend(o.characters.unreadable.iter().map(|(path, message)| api::SaveProblem {
            severity: api::Severity::Warning,
            uri: file_name(path),
            message: message.clone(),
        }));
        Ok(api::HoodView {
            uri: o.href.uri(),
            id: o.folder.id.clone(),
            stem: o.href.stem(),
            name: hood.name(lang),
            description: hood.description(lang),
            origin,
            pack,
            kind: idno
                .and_then(|i| i.hood_type)
                .and_then(idno::hood_type_name)
                .map(str::to_owned),
            uid: idno.map(|i| i.uid),
            parent: o.package.sub.is_some().then(|| o.href.with_sub(None).uri()),
            subhoods: if o.package.sub.is_none() {
                self.subhoods(&o.folder)
            } else {
                Vec::new()
            },
            families,
            lots,
            counts,
            problems,
        })
    }

    fn lot_rows(&self, o: &Opened) -> Vec<api::LotRow> {
        let lang = o.language();
        o.hood
            .lots
            .iter()
            .map(|(&id, l)| api::LotRow {
                uri: o.href.lot(id),
                id,
                name: o.hood.lot_name(id, lang),
                kind: ltxt::lot_type_name(l.lot_type).map(str::to_owned),
                width: l.width,
                depth: l.depth,
                family: o.family_on(id).map(|f| o.family_ref(f)),
                owner: l.owner.filter(|&n| n != 0).map(|n| o.sim_ref(n as u16)),
                has_package: o.folder.lot_package(id).is_some(),
            })
            .collect()
    }

    /// The sims of a neighbourhood, by NID, a page at a time.
    pub fn sims(
        &self,
        address: &str,
        filter: SimFilter,
        names: &ObjectNames,
        offset: usize,
        limit: usize,
    ) -> Result<api::Page<api::SimRow>> {
        let h = parse_as("hood", address)?;
        let o = self.open(h.hood())?;
        let lot_family = filter.lot.map(|lot| o.family_on(lot));
        let rows: Vec<api::SimRow> = o
            .hood
            .sims
            .values()
            .filter(|s| {
                let family = o.hood.family_of(s);
                filter.family.is_none_or(|f| family == Some(f)) && lot_family.is_none_or(|f| f.is_some() && family == f)
            })
            .map(|s| sim_row(&o, s, names))
            .collect();
        Ok(api::Page {
            total: rows.len() as u32,
            offset: offset as u32,
            items: rows.into_iter().skip(offset).take(limit).collect(),
        })
    }

    /// A sim's sheet.
    pub fn sim(&self, address: &str, names: &ObjectNames) -> Result<api::SimSheet> {
        let a = parse_as("sim", address)?;
        let Address::Sim(h, nid) = &a else { unreachable!() };
        let o = self.open(h)?;
        let s = o.sdsc(*nid)?;
        let lang = o.language();
        let character = o.characters.get(s.sim_id);
        let value = |name: &str, i: usize| api::SimValue {
            name: name.to_owned(),
            value: i32::from(s.signed(i)),
        };
        let guid_ref = |low: usize| {
            let guid = s.guid(low);
            (guid != 0).then(|| api::GuidRef {
                guid,
                name: names.get(&guid).cloned(),
            })
        };
        let relationships = o.hood.relationships.keys().filter(|(a, _)| a == nid).count();
        let memories = o.hood.ngbh.as_ref().and_then(|n| n.sim(*nid)).map_or(0, |slot| {
            slot.lists
                .items
                .iter()
                .filter(|i| matches!(i.kind(slot.id), ItemKind::Memory | ItemKind::Gossip))
                .count()
        });
        let named: HashMap<u32, &str> = simantics_asm::fields::PERSON_DATA.iter().copied().collect();
        Ok(api::SimSheet {
            uri: o.href.sim(*nid),
            hood: o.href.uri(),
            nid: u32::from(*nid),
            sim_id: s.sim_id,
            name: character.and_then(|c| c.full_name(lang)),
            first_name: character.and_then(|c| c.first_name(lang)),
            last_name: character.and_then(|c| c.last_name(lang)),
            description: character.and_then(|c| c.description(lang)),
            character: character.map(|c| c.file_name()),
            family: o.hood.family_of(s).map(|f| o.family_ref(f)),
            age: sdsc::age_name(s.word(field::AGE)).map(str::to_owned),
            age_days_left: i32::from(s.signed(field::AGE_DAYS_LEFT)),
            gender: sdsc::gender_name(s.word(field::GENDER)).map(str::to_owned),
            species: sdsc::species_name(s.word(field::SPECIES)).map(str::to_owned),
            aspiration: sdsc::aspiration_name(s.word(field::ASPIRATION)).map(str::to_owned),
            aspiration_score: i32::from(s.signed(field::ASPIRATION_SCORE)),
            career: guid_ref(field::CAREER),
            career_level: u32::from(s.word(field::JOB_LEVEL)),
            career_performance: i32::from(s.signed(field::JOB_PERFORMANCE)),
            school: guid_ref(field::SCHOOL),
            school_grade: u32::from(s.word(field::SCHOOL_GRADE)),
            major: guid_ref(field::MAJOR),
            personality: field::PERSONALITY
                .iter()
                .map(|&(name, now, genetic)| api::SimTrait {
                    name: name.to_owned(),
                    value: i32::from(s.signed(now)),
                    genetic: i32::from(s.signed(genetic)),
                })
                .collect(),
            skills: field::SKILLS.iter().map(|&(n, i)| value(n, i)).collect(),
            interests: field::INTERESTS.iter().map(|&(n, i)| value(n, i)).collect(),
            decay: field::DECAY.iter().map(|&(n, i)| value(n, i)).collect(),
            blocks: s
                .blocks()
                .map(|(pack, words)| api::SimBlock {
                    pack: pack.to_owned(),
                    values: words
                        .into_iter()
                        .map(|(i, w)| api::PersonDatum {
                            index: i as u32,
                            name: named.get(&(i as u32)).map(|n| (*n).to_owned()),
                            value: i32::from(w as i16),
                        })
                        .collect(),
                })
                .collect(),
            end_byte: s.end_byte().map(u32::from),
            collectibles: s
                .collectibles()
                .map(|bits| (0..64).filter(|b| bits >> b & 1 == 1).collect())
                .unwrap_or_default(),
            format: s.format,
            data_version: s.data_version,
            relationships: relationships as u32,
            memories: memories as u32,
            copies: self.sim_copies(&o, s.sim_id),
            person_data: s
                .person_data
                .iter()
                .enumerate()
                .map(|(i, &w)| api::PersonDatum {
                    index: i as u32,
                    name: named.get(&(i as u32)).map(|n| (*n).to_owned()),
                    value: i32::from(w as i16),
                })
                .collect(),
        })
    }

    /// The descriptions of `sim_id` in the folder's other packages.
    fn sim_copies(&self, o: &Opened, sim_id: u32) -> Vec<api::SimRef> {
        o.folder
            .packages()
            .into_iter()
            .filter(|p| p.path != o.package.path)
            .filter_map(|p| {
                let hood = self.package(&p.path).ok()?;
                let nid = hood.nid_of(sim_id)?;
                let href = href_of(&o.folder, p.sub.as_deref());
                Some(api::SimRef {
                    uri: href.sim(nid),
                    nid: u32::from(nid),
                    name: o.characters.get(sim_id).and_then(|c| c.full_name(o.language())),
                })
            })
            .collect()
    }

    /// A sim's relationships both ways, with its family ties.
    pub fn relationships(&self, address: &str) -> Result<api::Relationships> {
        let a = parse_as("sim", address)?;
        let Address::Sim(h, nid) = &a else { unreachable!() };
        let o = self.open(h)?;
        let s = o.sdsc(*nid)?;
        let listed: BTreeSet<u16> = s.relation_nids().filter(|n| n != nid).collect();
        let mut others: BTreeSet<u16> = listed.clone();
        for &(a, b) in o.hood.relationships.keys() {
            if a == *nid {
                others.insert(b);
            } else if b == *nid {
                others.insert(a);
            }
        }
        let values = |a: u16, b: u16| {
            o.hood.relationships.get(&(a, b)).map(|r| api::RelationshipValues {
                uri: o.href.relationship(a, b),
                daily: r.daily(),
                lifetime: r.lifetime(),
                flags: r.flags().into_iter().map(str::to_owned).collect(),
                family_relation: srel::family_relation_name(r.family_relation()).map(str::to_owned),
            })
        };
        let items = others
            .into_iter()
            .map(|other| api::RelationshipRow {
                other: o.sim_ref(other),
                outgoing: values(*nid, other),
                incoming: values(other, *nid),
                listed: listed.contains(&other),
            })
            .collect();
        let ties = o
            .hood
            .ties
            .as_ref()
            .map(|t| t.ties_of(*nid).to_vec())
            .unwrap_or_default()
            .into_iter()
            .map(|t| api::TieRow {
                kind: famt::tie_name(t.kind).map_or_else(|| format!("tie {}", t.kind), str::to_owned),
                other: o.sim_ref(t.nid),
            })
            .collect();
        Ok(api::Relationships {
            sim: o.sim_ref(*nid),
            items,
            ties,
        })
    }

    /// A sim's memories and gossip, and its tokens and inventory.
    pub fn memories(&self, address: &str, names: &ObjectNames) -> Result<api::Memories> {
        let a = parse_as("sim", address)?;
        let Address::Sim(h, nid) = &a else { unreachable!() };
        let o = self.open(h)?;
        o.sdsc(*nid)?;
        let (mut memories, mut tokens) = (Vec::new(), Vec::new());
        if let Some(slot) = o.hood.ngbh.as_ref().and_then(|n| n.sim(*nid)) {
            for (internal, list) in [(false, &slot.lists.items), (true, &slot.lists.internal)] {
                for (i, item) in list.iter().enumerate() {
                    let kind = item.kind(slot.id);
                    let nid_ref = |n: u16| (n != 0 && o.hood.sims.contains_key(&n)).then(|| o.sim_ref(n));
                    let row = api::MemoryRow {
                        uri: (!internal).then(|| o.href.memory(*nid, i as u32)),
                        kind: match kind {
                            ItemKind::Memory => api::MemoryKind::Memory,
                            ItemKind::Gossip => api::MemoryKind::Gossip,
                            ItemKind::Inventory => api::MemoryKind::Inventory,
                            ItemKind::Token => api::MemoryKind::Token,
                        },
                        object: api::GuidRef {
                            guid: item.guid,
                            name: names.get(&item.guid).cloned(),
                        },
                        owner: nid_ref(item.owner()),
                        subject: o
                            .sim_by_id(item.subject())
                            .filter(|_| item.subject() != 0)
                            .or_else(|| nid_ref(item.subject_nid())),
                        visible: item.visible(),
                        inventory_number: item.inventory_number(),
                        internal,
                        flags: u32::from(item.flags),
                        data: item.data.iter().map(|&w| u32::from(w)).collect(),
                    };
                    if !internal && matches!(kind, ItemKind::Memory | ItemKind::Gossip) {
                        memories.push(row);
                    } else {
                        tokens.push(row);
                    }
                }
            }
        }
        Ok(api::Memories {
            sim: o.sim_ref(*nid),
            memories,
            tokens,
        })
    }

    /// A neighbourhood's lots.
    pub fn lots(&self, address: &str) -> Result<Vec<api::LotRow>> {
        let h = parse_as("hood", address)?;
        let o = self.open(h.hood())?;
        Ok(self.lot_rows(&o))
    }

    /// A lot's description.
    pub fn lot(&self, address: &str) -> Result<api::LotView> {
        let a = parse_as("lot", address)?;
        let Address::Lot(h, id) = &a else { unreachable!() };
        let o = self.open(h)?;
        let Some(l) = o.hood.lots.get(id) else {
            bail!(NotFound(format!("{} has no lot {id}", o.href.uri())));
        };
        let lang = o.language();
        let family = o.family_on(*id);
        let residents = family
            .and_then(|f| o.hood.families.get(&f))
            .map(|f| f.members.iter().filter_map(|&m| o.sim_by_id(m)).collect())
            .unwrap_or_default();
        Ok(api::LotView {
            uri: o.href.lot(*id),
            hood: o.href.uri(),
            id: *id,
            name: o.hood.lot_name(*id, lang),
            description: o.hood.lot_description(*id, lang),
            kind: ltxt::lot_type_name(l.lot_type).map(str::to_owned),
            width: l.width,
            depth: l.depth,
            roads: l.road_names().into_iter().map(str::to_owned).collect(),
            x: l.x,
            y: l.y,
            elevation: l.elevation,
            family: family.map(|f| o.family_ref(f)),
            residents,
            owner: l.owner.filter(|&n| n != 0).map(|n| o.sim_ref(n as u16)),
            package: o.folder.lot_package(*id).map(|p| file_name(&p)),
            sublots: l
                .apartments
                .iter()
                .flat_map(|a| a.sublots.iter().map(|s| s[0]))
                .collect(),
            version: u32::from(l.version),
        })
    }

    /// The invariants over a neighbourhood package, read-only: every decoded resource parses
    /// and serialises back to its bytes, and the references between them resolve.
    pub fn check(&self, address: &str) -> Result<api::SaveCheck> {
        let h = parse_as("hood", address)?;
        let o = self.open(h.hood())?;
        let (_, package) = read::package(&o.package.path)?;
        let mut types: Vec<api::TypeCheck> = plumb_save::DECODED
            .iter()
            .map(|(name, _)| api::TypeCheck {
                type_name: (*name).to_owned(),
                resources: 0,
                round_trip: 0,
                differs: 0,
                failed: 0,
            })
            .collect();
        let mut problems = Vec::new();
        for entry in &package.entries {
            let Some(i) = plumb_save::DECODED.iter().position(|(_, t)| *t == entry.key.type_id) else {
                continue;
            };
            let t = &mut types[i];
            t.resources += 1;
            let key_uri = copies::key_uri(&entry.key);
            let outcome = match package.read(entry) {
                Ok(data) => plumb_save::round_trip(entry.key.type_id, &data),
                Err(e) => Some(RoundTrip::Failed(e.to_string())),
            };
            match outcome {
                Some(RoundTrip::Same { .. }) => t.round_trip += 1,
                Some(RoundTrip::Differs { .. }) => {
                    t.differs += 1;
                    problems.push(error(key_uri, "serialises to other bytes"));
                }
                Some(RoundTrip::Failed(e)) => {
                    t.failed += 1;
                    problems.push(error(key_uri, &e));
                }
                None => {}
            }
        }
        types.retain(|t| t.resources > 0);
        references(&o, &mut problems);
        if let Origin::Copy(id) = &o.folder.origin {
            self.check_copy(&o, id, &mut problems);
        }
        if o.folder.origin == Origin::User && o.package.sub.is_none() {
            self.unique_uids(&o, &mut problems);
        }
        Ok(api::SaveCheck {
            uri: o.href.uri(),
            types,
            problems,
        })
    }

    /// The `IDNO` UID of `o` is unique among the user's neighbourhood packages.
    fn unique_uids(&self, o: &Opened, problems: &mut Vec<api::SaveProblem>) {
        let Some(uid) = o.hood.idno.as_ref().map(|i| i.uid) else {
            return;
        };
        for folder in self.folders(false) {
            for p in folder.packages() {
                if p.path == o.package.path {
                    continue;
                }
                if let Ok(hood) = self.package(&p.path)
                    && hood.idno.as_ref().is_some_and(|i| i.uid == uid)
                {
                    let other = href_of(&folder, p.sub.as_deref()).uri();
                    problems.push(warning(o.href.uri(), &format!("IDNO UID {uid:#X} is also {other}'s")));
                }
            }
        }
    }
}

/// The reference invariants of [`Saves::check`].
fn references(o: &Opened, problems: &mut Vec<api::SaveProblem>) {
    let hood = &o.hood;
    let has = |nid: u16| hood.sims.contains_key(&nid);
    let pops: BTreeSet<u16> = hood
        .pops
        .iter()
        .flat_map(|p| p.nids.iter().map(|&n| n as u16))
        .collect();
    for s in hood.sims.values() {
        let uri = o.href.sim(s.nid);
        let family = s.word(field::FAMILY);
        if family != 0 && hood.family_of(s).is_none() {
            problems.push(warning(uri.clone(), &format!("family {family} has no FAMI")));
        }
        // Many sims list themselves, with no SREL (**Seen** in the templates).
        for other in s.relation_nids().filter(|&n| n != s.nid) {
            if !hood.relationships.contains_key(&(s.nid, other)) {
                problems.push(warning(
                    uri.clone(),
                    &format!("relation list names {other:#06X} without an SREL"),
                ));
            }
        }
        if hood.pops.is_some() && !pops.contains(&s.nid) {
            problems.push(info(uri.clone(), "not in POPS: the game doesn't read its SDNA"));
        }
        if o.package.sub.is_none() && s.word(field::NPC_TYPE) == 0 && o.characters.get(s.sim_id).is_none() {
            problems.push(info(
                uri.clone(),
                &format!("no character file has sim ID {:#010X}", s.sim_id),
            ));
        }
    }
    for &(a, b) in hood.relationships.keys() {
        let uri = o.href.relationship(a, b);
        if !has(a) || !has(b) {
            problems.push(warning(uri, "names a NID without an SDSC"));
        } else if !hood.sims[&a].relation_nids().any(|n| n == b) {
            problems.push(info(uri, "not in the first sim's relation list"));
        }
    }
    for (&id, f) in &hood.families {
        let uri = o.href.family(id);
        for &m in &f.members {
            if hood.nid_of(m).is_none() {
                problems.push(warning(uri.clone(), &format!("member {m:#010X} has no SDSC")));
            }
        }
        if f.lot != 0 && !hood.lots.contains_key(&f.lot) {
            problems.push(warning(uri.clone(), &format!("home lot {} has no LTXT", f.lot)));
        }
    }
    for (&id, l) in &hood.lots {
        if let Some(owner) = l.owner.filter(|&n| n != 0)
            && !has(owner as u16)
        {
            problems.push(warning(o.href.lot(id), &format!("owner {owner:#06X} has no SDSC")));
        }
    }
    if let Some(ties) = &hood.ties {
        for sim in &ties.sims {
            if !has(sim.nid) {
                problems.push(warning(o.href.sim(sim.nid), "has family ties but no SDSC"));
            }
            for t in sim.ties.iter().filter(|t| !has(t.nid)) {
                problems.push(warning(
                    o.href.sim(sim.nid),
                    &format!("tie to {:#06X}, which has no SDSC", t.nid),
                ));
            }
        }
    }
    if let Some(ngbh) = &hood.ngbh {
        for slot in &ngbh.sims {
            let nid = slot.id as u16;
            let uri = o.href.sim(nid);
            if !has(nid) {
                problems.push(warning(uri.clone(), "has an NGBH slot but no SDSC"));
            }
            let mut numbers = BTreeSet::new();
            for item in slot.lists.internal.iter().chain(&slot.lists.items) {
                let n = item.inventory_number();
                if n != 0 && !numbers.insert(n) {
                    problems.push(warning(uri.clone(), &format!("inventory number {n} twice")));
                }
                if item.owner() != 0 && !has(item.owner()) {
                    problems.push(info(
                        uri.clone(),
                        &format!(
                            "memory {:#010X} owned by {:#06X}, which has no SDSC",
                            item.guid,
                            item.owner()
                        ),
                    ));
                }
            }
        }
    }
}

fn sim_row(o: &Opened, s: &Sdsc, names: &ObjectNames) -> api::SimRow {
    let career = s.guid(field::CAREER);
    api::SimRow {
        uri: o.href.sim(s.nid),
        nid: u32::from(s.nid),
        sim_id: s.sim_id,
        name: o.sim_name(s.nid),
        family: o.hood.family_of(s).map(|f| o.family_ref(f)),
        age: sdsc::age_name(s.word(field::AGE)).map(str::to_owned),
        gender: sdsc::gender_name(s.word(field::GENDER)).map(str::to_owned),
        species: sdsc::species_name(s.word(field::SPECIES)).map(str::to_owned),
        aspiration: sdsc::aspiration_name(s.word(field::ASPIRATION)).map(str::to_owned),
        career: (career != 0).then(|| api::GuidRef {
            guid: career,
            name: names.get(&career).cloned(),
        }),
        has_character: o.characters.get(s.sim_id).is_some(),
    }
}

fn problem(o: &Opened, p: &plumb_save::hood::Problem) -> api::SaveProblem {
    api::SaveProblem {
        severity: api::Severity::Error,
        uri: copies::key_uri(&p.key),
        message: format!("{} ({})", p.message, o.package.stem),
    }
}

fn error(uri: String, message: &str) -> api::SaveProblem {
    api::SaveProblem {
        severity: api::Severity::Error,
        uri,
        message: message.to_owned(),
    }
}

fn warning(uri: String, message: &str) -> api::SaveProblem {
    api::SaveProblem {
        severity: api::Severity::Warning,
        uri,
        message: message.to_owned(),
    }
}

fn info(uri: String, message: &str) -> api::SaveProblem {
    api::SaveProblem {
        severity: api::Severity::Info,
        uri,
        message: message.to_owned(),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A pack code as the install knows it, so templates compare by `&'static str`.
fn code(pack: &str) -> &'static str {
    plumb_core::install::UC_PACKS
        .iter()
        .find(|p| p.code.eq_ignore_ascii_case(pack))
        .map_or("", |p| p.code)
}

fn parse_as(kind: &str, address: &str) -> Result<Address> {
    match Address::parse_as(kind, address) {
        Ok(a) => Ok(a),
        Err(e) => bail!(BadRequest(format!("{e:#}"))),
    }
}

#[cfg(test)]
mod tests;
