//! Neighbourhood browsing: the answers of `/api/hoods`, `/api/sims` and the other save routes,
//! the MCP read tools of the same names and `plumb resource hoods` and its siblings. Design:
//! `docs/save-editing.md`. Entities are named by save URIs (`plumb:sim/N001/0x0012`).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Severity, UnknownValue};

/// Where a neighbourhood is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum HoodOrigin {
    /// The user's `Neighborhoods` folder.
    User,
    /// A Maxis template in the install.
    Template,
}

names!(HoodOrigin "origin" {
    User => "user",
    Template => "template",
});

/// A neighbourhood folder in a list.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HoodSummary {
    /// `plumb:hood/N001`, with `?template=<pack>` for a template.
    pub uri: String,
    /// The folder ID: `N001`.
    pub id: String,
    pub name: Option<String>,
    pub origin: HoodOrigin,
    /// A template's pack code.
    pub pack: Option<String>,
    pub subhoods: Vec<SubhoodSummary>,
}

/// A sub-neighbourhood: university, downtown, shopping district, vacation, hidden.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SubhoodSummary {
    pub uri: String,
    /// The file stem: `N001_University001`.
    pub stem: String,
    pub name: Option<String>,
    /// `university`, `downtown`, `suburb`, `vacation`, … from its `IDNO`.
    pub kind: Option<String>,
}

/// A sim named in another answer.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SimRef {
    /// `plumb:sim/N001/0x0012`.
    pub uri: String,
    pub nid: u32,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FamilyRef {
    /// `plumb:family/N001/3`.
    pub uri: String,
    pub id: u32,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LotRef {
    /// `plumb:lot/N001/11`.
    pub uri: String,
    pub id: u32,
    pub name: Option<String>,
}

/// An object named by GUID: a career, school, major or memory object, named from the game
/// index when it has the object.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GuidRef {
    pub guid: u32,
    pub name: Option<String>,
}

/// A neighbourhood or sub-neighbourhood: its families, lots and counts.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HoodView {
    pub uri: String,
    pub id: String,
    /// `N001`, or the file stem of a sub-hood.
    pub stem: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub origin: HoodOrigin,
    pub pack: Option<String>,
    /// `main`, `university`, … from its `IDNO`.
    pub kind: Option<String>,
    /// The `IDNO` UID.
    pub uid: Option<u32>,
    /// A sub-hood's main neighbourhood.
    pub parent: Option<String>,
    /// A main neighbourhood's sub-hoods.
    pub subhoods: Vec<SubhoodSummary>,
    pub families: Vec<FamilyRow>,
    pub lots: Vec<LotRow>,
    pub counts: HoodCounts,
    /// Resources that didn't parse.
    pub problems: Vec<SaveProblem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HoodCounts {
    pub sims: u32,
    pub families: u32,
    pub lots: u32,
    /// `SREL`s: one per direction.
    pub relationships: u32,
    /// Memory and gossip items over every sim.
    pub memories: u32,
    /// Character files in the folder.
    pub characters: u32,
    /// `SDNA`s, and those `POPS` doesn't list, which the game never reads.
    pub sdna: u32,
    pub orphan_sdna: u32,
    /// The `SCID` next-NID hint.
    pub next_nid: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FamilyRow {
    pub uri: String,
    pub id: u32,
    pub name: Option<String>,
    pub funds: i32,
    pub business_funds: Option<i32>,
    /// The members with a description in this package.
    pub members: Vec<SimRef>,
    pub lot: Option<LotRef>,
    pub flags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LotRow {
    pub uri: String,
    pub id: u32,
    pub name: Option<String>,
    /// `residential`, `community`, `dorm`, …
    pub kind: Option<String>,
    pub width: i32,
    pub depth: i32,
    /// The family living there.
    pub family: Option<FamilyRef>,
    /// The `LTXT` owner, from Business.
    pub owner: Option<SimRef>,
    /// Whether the folder has its lot package.
    pub has_package: bool,
}

/// A sim in a list.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SimRow {
    pub uri: String,
    pub nid: u32,
    /// The character file's `OBJD` GUID.
    pub sim_id: u32,
    pub name: Option<String>,
    pub family: Option<FamilyRef>,
    /// `baby`, `toddler`, `child`, `teen`, `young adult`, `adult`, `elder`.
    pub age: Option<String>,
    pub gender: Option<String>,
    pub species: Option<String>,
    pub aspiration: Option<String>,
    pub career: Option<GuidRef>,
    /// Whether the folder has its character file; NPCs and townies may not.
    pub has_character: bool,
}

/// A sim's sheet: its `SDSC` read as the game's person data, with names from its character
/// file.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SimSheet {
    pub uri: String,
    /// The neighbourhood's URI.
    pub hood: String,
    pub nid: u32,
    pub sim_id: u32,
    pub name: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub description: Option<String>,
    /// The character file's name; `None` for a sim without one.
    pub character: Option<String>,
    pub family: Option<FamilyRef>,
    pub age: Option<String>,
    /// Days left in the life stage.
    pub age_days_left: i32,
    pub gender: Option<String>,
    pub species: Option<String>,
    pub aspiration: Option<String>,
    pub aspiration_score: i32,
    pub career: Option<GuidRef>,
    pub career_level: u32,
    pub career_performance: i32,
    pub school: Option<GuidRef>,
    pub school_grade: u32,
    pub major: Option<GuidRef>,
    /// Current and genetic, 0–1000.
    pub personality: Vec<SimTrait>,
    pub skills: Vec<SimValue>,
    pub interests: Vec<SimValue>,
    /// Motive decay per day, which SimAntics sets; the motives themselves are on the sim's lot.
    pub decay: Vec<SimValue>,
    /// The `SDSC` format and person-data version.
    pub format: u32,
    pub data_version: u32,
    pub relationships: u32,
    pub memories: u32,
    /// The sim's descriptions in the neighbourhood's other packages, matched by sim ID.
    pub copies: Vec<SimRef>,
    /// Every stored person-data word.
    pub person_data: Vec<PersonDatum>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SimTrait {
    pub name: String,
    pub value: i32,
    pub genetic: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SimValue {
    pub name: String,
    pub value: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PersonDatum {
    pub index: u32,
    /// The person-data field's name, as the Expression primitive's operands name it.
    pub name: Option<String>,
    pub value: i32,
}

/// A sim's relationships both ways, and its family ties.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Relationships {
    pub sim: SimRef,
    pub items: Vec<RelationshipRow>,
    pub ties: Vec<TieRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RelationshipRow {
    pub other: SimRef,
    /// What the sim thinks of the other.
    pub outgoing: Option<RelationshipValues>,
    /// What the other thinks of the sim.
    pub incoming: Option<RelationshipValues>,
    /// Whether the sim's relation list names the other.
    pub listed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RelationshipValues {
    /// `plumb:relationship/N001/0x0012/0x0015`.
    pub uri: String,
    pub daily: i32,
    pub lifetime: i32,
    /// `crush`, `love`, `friend`, `married`, …
    pub flags: Vec<String>,
    /// What the first sim is to the second: `parent`, `child`, `sibling`, `spouse`, …
    pub family_relation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TieRow {
    /// What the other sim is to this one: `parent`, `spouse`, `sibling`, `child`.
    pub kind: String,
    pub other: SimRef,
}

/// What kind of item a sim's list holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MemoryKind {
    Memory,
    /// Another sim's memory this sim knows of.
    Gossip,
    Inventory,
    /// A badge, token skill, state or counter.
    Token,
}

names!(MemoryKind "memory kind" {
    Memory => "memory",
    Gossip => "gossip",
    Inventory => "inventory",
    Token => "token",
});

/// A sim's memories, gossip, inventory and tokens.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Memories {
    pub sim: SimRef,
    /// Memories and gossip, as the memory UI lists them.
    pub memories: Vec<MemoryRow>,
    /// Tokens and inventory items, the internal list's included.
    pub tokens: Vec<MemoryRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemoryRow {
    /// `plumb:memory/N001/0x0012/57`: the sim's NID and the item's index in its list; `None`
    /// in the internal list.
    pub uri: Option<String>,
    pub kind: MemoryKind,
    /// The memory or token object.
    pub object: GuidRef,
    /// The sim whose memory it is.
    pub owner: Option<SimRef>,
    /// The sim it is about.
    pub subject: Option<SimRef>,
    pub visible: bool,
    pub inventory_number: u32,
    /// In the internal list, which the memory UI doesn't show.
    pub internal: bool,
    pub flags: u32,
    pub data: Vec<u32>,
}

/// A lot's description.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LotView {
    pub uri: String,
    pub hood: String,
    pub id: u32,
    pub name: Option<String>,
    pub description: Option<String>,
    pub kind: Option<String>,
    pub width: i32,
    pub depth: i32,
    /// Road sides: `left`, `top`, `right`, `bottom`.
    pub roads: Vec<String>,
    pub x: i32,
    pub y: i32,
    pub elevation: f32,
    pub family: Option<FamilyRef>,
    pub residents: Vec<SimRef>,
    pub owner: Option<SimRef>,
    /// The lot package's file name.
    pub package: Option<String>,
    /// Apartment sub-lots.
    pub sublots: Vec<u32>,
    pub version: u32,
}

/// The invariants over a neighbourhood package.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SaveCheck {
    pub uri: String,
    /// Per decoded type: how its resources parse and serialise back.
    pub types: Vec<TypeCheck>,
    pub problems: Vec<SaveProblem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TypeCheck {
    pub type_name: String,
    pub resources: u32,
    /// Parsed and serialised back to the same bytes.
    pub round_trip: u32,
    pub differs: u32,
    pub failed: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SaveProblem {
    pub severity: Severity,
    /// The entity or resource: a save URI or a key URI.
    pub uri: String,
    pub message: String,
}
