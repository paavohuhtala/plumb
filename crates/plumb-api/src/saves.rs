//! Neighbourhood browsing: the answers of `/api/hoods`, `/api/sims` and the other save routes,
//! the MCP read tools of the same names and `plumb resource hoods` and its siblings. Design:
//! `docs/save-editing.md`. Entities are named by save URIs (`plumb:sim/N001/0x0012`).

use schemars::JsonSchema;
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
    /// A working copy, read with `?copy=`.
    Copy,
}

names!(HoodOrigin "origin" {
    User => "user",
    Template => "template",
    Copy => "copy",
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
    /// The words each pack's block adds, for the packs the sim's format stores.
    pub blocks: Vec<SimBlock>,
    /// The byte after the relation list, from format 0x70.
    pub end_byte: Option<u32>,
    /// The Bon Voyage collectibles the sim has, by bit, from format 0x71.
    pub collectibles: Vec<u32>,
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

/// The person-data words an expansion or stuff pack added.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SimBlock {
    /// `University`, `Nightlife`, `Open for Business`, …
    pub pack: String,
    pub values: Vec<PersonDatum>,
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

/// A working copy of a neighbourhood: a snapshot with the edits made to it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CopySummary {
    /// The copy's ID, UTC to the minute: `2026-11-06-1915`.
    pub id: String,
    /// The copy as a neighbourhood: `plumb:hood/N001?copy=<id>`.
    pub hood: String,
    /// The neighbourhood it was taken from: `plumb:hood/N001`, with `?template=<pack>` for a
    /// template's.
    pub source: String,
    /// When the snapshot was taken, UTC: `2026-11-06T19:15:02Z`.
    pub taken: String,
    pub edits: u32,
    /// The files the edits changed, relative to `Neighborhoods/`.
    pub changed_files: Vec<String>,
    /// Whether the source still matches the snapshot. Not fresh when `changed_since` lists files
    /// or the source can't be read.
    pub fresh: bool,
    /// The snapshot's files that differ in the source now, were added or were removed.
    pub changed_since: Vec<String>,
}

/// One field edit asked for: `field` of `target` set to `value`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[ts(export)]
pub struct SaveEditRequest {
    /// The entity: `plumb:sim/N001/0x0012`, `plumb:relationship/N001/0x0012/0x0015` or
    /// `plumb:family/N001/3`, with or without `?copy=` of this copy.
    pub target: String,
    /// `skills.cooking`, `personality.neat`, `interests.food` on a sim; `daily` or `lifetime`
    /// on a relationship; `funds` on a family.
    pub field: String,
    /// Sim fields 0 to 1000, relationship values -100 to 100, funds 0 to 999999999.
    pub value: i32,
}

/// `save_copy`: a new working copy of a neighbourhood.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export, optional_fields)]
pub struct SaveCopyRequest {
    /// The neighbourhood: its URI or folder ID, e.g. plumb:hood/N001 or N001.
    pub uri: String,
    /// A pack whose Maxis template to copy instead, e.g. EP1.
    #[cfg_attr(feature = "clap", arg(long))]
    pub template: Option<String>,
}

impl SaveCopyRequest {
    /// The URI with `template` added to its query.
    pub fn address(&self) -> String {
        match &self.template {
            Some(t) => format!(
                "{}{}template={t}",
                self.uri,
                if self.uri.contains('?') { '&' } else { '?' }
            ),
            None => self.uri.clone(),
        }
    }
}

/// `save_copies`: the working copies.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export, optional_fields)]
pub struct SaveCopiesRequest {
    /// Only the copies of this neighbourhood, by folder ID, e.g. N001.
    #[cfg_attr(feature = "clap", arg(long))]
    pub hood: Option<String>,
}

/// `save_diff`, `save_rebase` and `save_discard`: a working copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export)]
pub struct SaveCopyRef {
    /// The copy's ID, as `save_copies` lists it.
    pub copy: String,
}

/// `save_edit`: edits to one working copy, applied together or not at all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[ts(export)]
pub struct SaveEditsRequest {
    /// The copy's ID, as `save_copies` lists it.
    pub copy: String,
    pub edits: Vec<SaveEditRequest>,
}

/// One field's change in a working copy.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FieldDiff {
    /// The entity: `plumb:sim/N001/0x0012`.
    pub target: String,
    /// The entity's name: a sim's, a family's, `Bob and Alice` for a relationship.
    pub label: Option<String>,
    /// `skills.cooking`.
    pub field: String,
    /// The snapshot's value.
    pub old: i32,
    pub new: i32,
    /// The resource the field lives in, as a key URI.
    pub resource: String,
    /// The package the resource is in, relative to `Neighborhoods/`.
    pub file: String,
    /// Whether the field has been checked in game.
    pub verified: bool,
}

/// A working copy's edits as field diffs.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SaveDiff {
    pub copy: CopySummary,
    pub edits: Vec<FieldDiff>,
}

/// What `save_edit` did.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SaveEdited {
    pub copy: CopySummary,
    /// The edits asked for, each with the snapshot's value as `old`.
    pub edits: Vec<FieldDiff>,
    /// Edits that are allowed but not what the game does, e.g. a personality total over 2500.
    pub warnings: Vec<SaveProblem>,
}

/// What a rebase did.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SaveRebase {
    pub copy: CopySummary,
    /// The edits applied again.
    pub replayed: Vec<FieldDiff>,
    /// The edits dropped.
    pub conflicts: Vec<RebaseConflict>,
}

/// An edit a rebase dropped.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RebaseConflict {
    pub target: String,
    pub label: Option<String>,
    pub field: String,
    pub old: i32,
    pub new: i32,
    /// The value the new snapshot holds; `None` when the entity is gone.
    pub now: Option<i32>,
    pub reason: String,
}
