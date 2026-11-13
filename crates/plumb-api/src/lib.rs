//! The types of Plumb's backend API: what `plumb daemon run` answers over HTTP and pushes over its
//! event websocket. The web UI's TypeScript types are generated from them by `cargo test -p
//! plumb-api` into `web/src/api/`. Design: `docs/ide-design.md#the-daemon`.
//!
//! Hashes are 32 hex digits of a content's xxh3-128; keys are key URIs
//! (`plumb:BHAV/7FD46CD0/2042`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A string that names none of an enum's values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownValue {
    /// What the enum is: `syntax`, `scope`, …
    pub what: &'static str,
    pub value: String,
    pub names: &'static [&'static str],
}

impl std::fmt::Display for UnknownValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown {} {}: ", self.what, self.value)?;
        for (i, name) in self.names.iter().enumerate() {
            let sep = match i {
                0 => "",
                i if i + 1 == self.names.len() => " or ",
                _ => ", ",
            };
            write!(f, "{sep}{name}")?;
        }
        Ok(())
    }
}

impl std::error::Error for UnknownValue {}

/// `as_str`, `Display` and `FromStr` for a unit enum, with the strings it serializes to.
macro_rules! names {
    ($ty:ident $what:literal { $($variant:ident => $name:literal),* $(,)? }) => {
        impl $ty {
            /// The JSON strings of its values, in declaration order.
            pub const NAMES: &'static [&'static str] = &[$($name),*];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),*
                }
            }
        }

        impl std::fmt::Display for $ty {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.pad(self.as_str())
            }
        }

        impl std::str::FromStr for $ty {
            type Err = UnknownValue;
            fn from_str(s: &str) -> Result<Self, UnknownValue> {
                match s {
                    $($name => Ok(Self::$variant),)*
                    _ => Err(UnknownValue {
                        what: $what,
                        value: s.to_owned(),
                        names: Self::NAMES,
                    }),
                }
            }
        }
    };
}

mod cloning;
mod saves;
mod tools;
pub use cloning::*;
pub use saves::*;
pub use tools::*;

mod game;
pub use game::*;

mod game_errors;
pub use game_errors::*;

mod patterns;
pub use patterns::*;

mod model;
pub use model::*;

mod facets;
pub use facets::*;

mod packs;
pub use packs::*;

/// What the daemon serves.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Status {
    pub version: String,
    pub game_dir: String,
    pub user_dir: Option<String>,
    pub game_index: IndexInfo,
    /// `None` without a user folder, or before it is first indexed.
    pub user_index: Option<IndexInfo>,
    /// Whether an index is being updated; an `indexed` event follows.
    pub indexing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct IndexInfo {
    pub path: String,
    pub packages: u32,
    pub entries: u32,
    /// Distinct contents.
    pub contents: u32,
}

/// What `POST /api/refresh` did: the game index's update, then the user-content index's.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Refreshed {
    pub layers: Vec<LayerRefreshed>,
}

/// One index brought up to date with its folder.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LayerRefreshed {
    pub layer: Layer,
    /// The index file.
    pub path: String,
    /// Why the update failed; the counts are zero then.
    pub failed: Option<String>,
    /// Packages read, because they are new or changed.
    pub read: u32,
    /// Entries of the packages read.
    pub entries: u32,
    pub unchanged: u32,
    pub removed: u32,
    /// Packages that couldn't be opened, and entries that couldn't be read.
    pub errors: Vec<String>,
    pub seconds: f32,
    /// What the update found besides, a line each: totals, compared fields, derived contents
    /// and keys shared between mods.
    pub notes: Vec<String>,
}

/// Which index a package is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Layer {
    Game,
    User,
}

/// What a package is to the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Role {
    /// Loaded: a layer of the effective view.
    Live,
    /// An older pack's copy of a folder the game reads from the newest pack only.
    History,
    /// A `Res/Locale/<language>/` variant.
    Locale,
    /// Shipped save data: the install's `Res/UserData/` and `Res/NeighborhoodTemplate/`.
    Template,
    /// The user's saves: the packages under the user folder's `Neighborhoods`.
    Save,
}

/// A pack of the install (`Base`, `EP1`, …) or the user folder (`User`), and how many of its
/// packages have each role.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Pack {
    pub code: String,
    /// The pack's name, `The Sims 2` for the base game; the code for packs Plumb doesn't know.
    pub name: String,
    pub layer: Layer,
    pub live: u32,
    /// The resources in its live packages.
    pub entries: u32,
    pub history: u32,
    pub locale: u32,
    pub template: u32,
    pub save: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Package {
    /// Its path on disk, with `/`: the package's address in the API.
    pub path: String,
    pub layer: Layer,
    pub pack: String,
    /// The path under the pack's `TSData`, or under the user folder.
    pub rel: String,
    pub role: Role,
    /// The place in registration order among live packages of its layer; the last wins.
    pub position: Option<u32>,
    pub size: u32,
    pub entries: u32,
    /// Why it couldn't be read.
    pub error: Option<String>,
    /// Where a game package comes from, or a user package in the folders the game fills from its
    /// templates and writes itself (`Collections`, `PetBreeds`, `PetCoats`); `None` for mods.
    pub provenance: Option<Provenance>,
    pub confidence: Option<Confidence>,
    /// The signals behind the provenance: `known_mod:<id>`, `sibling_mismatch`, `date_outlier`,
    /// `maxis_path`, `name_pattern`, `writer_created_date`; for user packages `template_match`,
    /// `template_changed` (written by the game over its template) or `no_template` (the player's).
    pub evidence: Vec<String>,
}

/// Where a game package comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Provenance {
    Maxis,
    /// A Maxis path whose contents differ from Maxis's.
    MaxisReplaced,
    /// A package Maxis didn't ship.
    Added,
    /// Signs that it isn't Maxis's, too weak to say how.
    Unknown,
}

/// How sure a provenance is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Confidence {
    High,
    Medium,
    Low,
}

/// The mods installed in the game folder: every game package that isn't Maxis's, grouped.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GameMods {
    /// Known mods by name, then replaced Maxis files, added packages, packages that are probably
    /// not Maxis's, and premade neighbourhoods.
    pub groups: Vec<GameModGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GameModGroup {
    pub kind: GameModKind,
    /// The mod's name, for a known mod.
    pub name: Option<String>,
    /// In pack order, then by path.
    pub packages: Vec<Package>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum GameModKind {
    /// A mod recognised by its file names.
    Known,
    /// Maxis files with other contents.
    Replaced,
    /// Packages Maxis didn't ship.
    Added,
    /// Packages with signs of not being Maxis's.
    Unknown,
    /// Premade-neighbourhood templates whose dates differ from their pack's.
    Neighbourhoods,
}

/// One page of a list.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Page<T> {
    /// How many items the whole list has.
    pub total: u32,
    pub offset: u32,
    pub items: Vec<T>,
}

/// An entry of a package.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Entry {
    /// The place in the package's index.
    pub idx: u32,
    pub key: String,
    /// FourCC or hex.
    pub type_name: String,
    pub type_id: u32,
    pub group: u32,
    pub instance: u32,
    pub resource: u32,
    /// The size in the package, compressed or not.
    pub stored: u32,
    /// Decompressed; `None` if the contents can't be read.
    pub size: Option<u32>,
    pub hash: Option<String>,
    /// The contents' name: a tree's, an object's or a constant table's.
    pub name: Option<String>,
}

/// A resource type with the number of keys of it the game loads.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ResourceType {
    /// FourCC or hex.
    pub type_name: String,
    pub type_id: u32,
    pub count: u32,
}

/// What a resource type is, in plain words, for the editor's hover labels.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TypeSummary {
    /// The name the API uses for the type elsewhere: a known name, FourCC or hex.
    pub type_name: String,
    pub type_id: u32,
    pub summary: String,
}

/// The winning copy of a key, in a listing of one type.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ResourceSummary {
    pub key: String,
    /// The contents' name: a tree's, an object's or a constant table's.
    pub name: Option<String>,
    pub layer: Layer,
    pub package: String,
    /// Decompressed.
    pub size: Option<u32>,
    pub hash: String,
}

/// Every copy of a key the game loads, the winning one first.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OverrideStack {
    pub key: String,
    pub copies: Vec<LiveCopy>,
    /// Copies outside the load order: pack history, locale variants, save data.
    pub others: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LiveCopy {
    pub layer: Layer,
    pub package: String,
    pub pack: String,
    pub rel: String,
    pub resource: u32,
    pub hash: Option<String>,
    /// Whether the next copy of the same resource word beneath it has the same contents.
    pub same_as_beneath: bool,
    /// The fields it changes in the copy beneath it, when asked for and the two differ.
    pub changes: Option<Changes>,
}

/// The fields that differ between two copies.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[ts(export)]
pub enum Changes {
    Fields {
        fields: Vec<FieldChange>,
        /// Changed fields left out of `fields`.
        more: u32,
    },
    /// The type has no fields to compare.
    None,
}

/// A field's value in each copy, as TOML; `None` where the copy doesn't have it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FieldChange {
    pub path: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

/// A key's versions across the packs' copies of each file holding it that the game reads from
/// the newest pack only.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct History {
    pub key: String,
    pub files: Vec<HistoryFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HistoryFile {
    pub rel: String,
    pub resource: u32,
    pub versions: Vec<Version>,
}

/// A run of packs whose copies hold the same contents.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Version {
    pub packs: Vec<String>,
    /// `None` where the packs' copies lack the key.
    pub hash: Option<String>,
    /// What changed from the version before, when asked for.
    pub changes: Option<Changes>,
}

/// What the daemon pushes over `/api/events`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Event {
    /// Sent first on every connection.
    Hello {
        version: String,
    },
    Indexing {
        layer: Layer,
    },
    /// An index was updated: lists and copies may have changed.
    Indexed {
        layer: Layer,
        read: u32,
        removed: u32,
    },
    IndexFailed {
        layer: Layer,
        message: String,
    },
    /// A tree's annotations changed: its sources may have changed.
    Annotated {
        tree: String,
    },
    /// A game with the debugger plugin started or stopped; `processes` are all that run now.
    GameChanged {
        processes: Vec<u32>,
    },
    /// The connection fell behind and events were dropped: anything may have changed.
    Resync,
}

/// What `/api/events?agents=true` pushes besides [`Event`]s: MCP sessions coming and going and
/// the tools they call.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum AgentEvent {
    Agent {
        /// The MCP session id.
        session: String,
        /// The name the client gave when it connected.
        client_name: String,
        status: AgentStatus,
        /// The tool called.
        tool: Option<String>,
        /// The resource the call names: its `key`, `uri` or `address` argument.
        uri: Option<String>,
    },
}

/// What an agent event reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AgentStatus {
    /// A session started, or came back after going idle.
    Connected,
    /// A session called a tool.
    Called,
    /// A session ended, or went idle.
    Disconnected,
}

/// A connected MCP session, with its last tool call.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Agent {
    pub session: String,
    pub client_name: String,
    pub tool: Option<String>,
    pub uri: Option<String>,
}

/// The answer to an annotation edit.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Annotated {
    /// `plumb:tree/<group>/<instance>`.
    pub tree: String,
    /// The annotation file written.
    pub path: String,
}

/// A source text file to open in the user's editor: an annotation or library file now, project
/// files later.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OpenFile {
    /// Absolute, as the API gives it (`SourceAnnotations.path`).
    pub path: String,
    /// 1-based.
    pub line: Option<u32>,
}

/// An annotation edit, the arguments of `annotate`: `field` at `address` set to `value`, or
/// removed without one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export)]
pub struct Annotate {
    /// plumb:tree/<GROUP>/<INSTANCE>#n<node> for a node, #local[0]@n4 or #temp[1]@entry for a
    /// variable, as Sima tokens' targets give them; #fn, #param[0] or #result[0] for the tree's
    /// library declaration.
    pub address: String,
    /// comment for a node; name or type for a variable, parameter or result; name for #fn.
    #[schemars(extend("enum" = ["comment", "name", "type"]))]
    pub field: String,
    /// The text; empty or absent removes the annotation.
    pub value: Option<String>,
}

/// The body of every error response.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ApiError {
    pub message: String,
}

/// A loaded key and its name, if it has one.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Named {
    pub key: String,
    pub name: Option<String>,
}

/// What a resource refers to and what refers to it, counting winning copies only.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct References {
    pub key: String,
    pub name: Option<String>,
    /// What to know about the resource when reading its references: a Lua script of the user
    /// layer never loads.
    #[serde(default)]
    pub note: Option<String>,
    pub outgoing: Vec<OutgoingRef>,
    pub incoming: Vec<IncomingRef>,
    /// Incoming references left out of `incoming`.
    pub more_incoming: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OutgoingRef {
    /// The node, interaction or hook it is made at; 0 for a field.
    pub site: u32,
    /// `call`, `const`, `strings`, `object`, `action`, `guard`, `hook`, `hook guard`,
    /// `interactions`, `catalog`, `slots`, `lua`, `lua inline`, `script` (the script a Lua
    /// primitive names), or from a Lua script `global` (a script defining a global it reads),
    /// `call` (an engine function) or `slot`.
    pub via: String,
    pub type_name: String,
    pub scope: Scope,
    /// The instance, or the GUID.
    pub instance: u32,
    /// The constant or string index read, if known.
    pub sub: Option<u32>,
    pub targets: Vec<Named>,
    /// The target is the running object's: a private or semi-global reference from shared code.
    pub depends_on_object: bool,
    /// What is named rather than numbered: a Lua script, a global, an engine function (`Owner.f`),
    /// or for inline Lua the global it runs under.
    #[serde(default)]
    pub symbol: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct IncomingRef {
    pub key: String,
    pub name: Option<String>,
    pub layer: Layer,
    pub package: String,
    pub pack: String,
    pub rel: String,
    pub site: u32,
    pub via: String,
    pub sub: Option<u32>,
    /// The Lua global a script reads that the key defines.
    #[serde(default)]
    pub symbol: Option<String>,
}

/// A search result: a key whose name or string matched.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SearchHit {
    pub key: String,
    pub kind: SearchKind,
    /// The name or string found.
    pub text: String,
    /// The string's index in its table.
    pub index: Option<u32>,
    /// The code of the string's language; `None` for keys, GUIDs and names.
    pub language: Option<String>,
    pub layer: Layer,
    pub pack: String,
    pub rel: String,
}

/// A page of the search hits of one kind.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SearchPage {
    pub hits: Vec<SearchHit>,
    pub offset: u32,
    /// Whether more hits follow the page.
    pub has_more: bool,
}

/// What a search hit matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SearchKind {
    /// The key URI searched for.
    Key,
    /// An object with the GUID searched for.
    Guid,
    Tree,
    Object,
    Constants,
    Semiglobal,
    /// An object whose catalog name matched, in `language`.
    Catalog,
    String,
    /// A Lua engine function, with no layer, pack or package, or a script, both keyed by their
    /// `plumb:lua/…` id.
    Lua,
}

names!(SearchKind "search kind" {
    Key => "key",
    Guid => "guid",
    Tree => "tree",
    Object => "object",
    Constants => "constants",
    Semiglobal => "semiglobal",
    Catalog => "catalog",
    String => "string",
    Lua => "lua",
});

/// The languages an install has translations in, for `lang` parameters.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Languages {
    /// The code of the language the game plays in, if the install records one.
    pub game: Option<String>,
    pub languages: Vec<Language>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Language {
    /// The language byte of string tables.
    pub id: u8,
    /// `en-us`, `fi`, `pt-br`, `zh-hans`, …
    pub code: String,
    /// In English.
    pub name: String,
    /// In the language itself.
    pub native: String,
    /// Whether strings are searchable in it. Catalog names and descriptions are listed in every
    /// language, the rest of its strings shown on entity pages.
    pub indexed: bool,
    /// Objects whose catalog name or description is translated into it (every object for US
    /// English).
    pub tables: u32,
}

/// Two copies of a resource compared as bytes: the span between their common start and end, and how many bytes in
/// it differ. `window` holds the bytes around the span as hex, only when the span is small enough to read.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BytesDiff {
    pub a_size: u32,
    pub b_size: u32,
    /// Offset of the first differing byte.
    pub from: u32,
    pub a_span: u32,
    pub b_span: u32,
    /// Bytes that differ: within same-length spans the ones that changed, otherwise the longer span.
    pub differing: u32,
    pub window: Option<ByteWindow>,
}

/// Each side's bytes from `offset` (a multiple of 16) to a little past the changed span, as lower-case hex.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ByteWindow {
    pub offset: u32,
    pub a: String,
    pub b: String,
}

/// A loaded resource's text form, as `plumb unpack` writes it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ResourceText {
    pub key: String,
    /// Its path in a source tree of its group.
    pub path: String,
    pub form: ResourceForm,
    /// `None` for a raw resource, unless it has a read-only view (a Lua script's disassembly).
    pub text: Option<String>,
    /// Why a resource with a text form is raw, or what a raw resource's text is.
    pub note: Option<String>,
    pub size: u32,
    pub layer: Layer,
    pub package: String,
}

/// How `plumb unpack` writes a resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ResourceForm {
    Sasm,
    Toml,
    /// Plain text: a lighting script.
    Text,
    Group,
    Raw,
}

names!(ResourceForm "form" {
    Sasm => "sasm",
    Toml => "toml",
    Text => "text",
    Group => "group",
    Raw => "raw",
});

/// The syntaxes a tree can be read in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Syntax {
    Sima,
    /// `.sasm` with only what the game reads.
    Sasm,
    /// `.sasm` byte for byte, as source trees store it.
    SasmExact,
    /// For a Lua script: the listing of its instructions, which reads as source without a
    /// syntax.
    Disasm,
}

names!(Syntax "syntax" {
    Sima => "sima",
    Sasm => "sasm",
    SasmExact => "sasm_exact",
    Disasm => "disasm",
});

/// Where a source's text comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SourceOrigin {
    /// A project file, at the source's `path`.
    Project,
    Decompiled,
    Disassembled,
}

names!(SourceOrigin "origin" {
    Project => "project",
    Decompiled => "decompiled",
    Disassembled => "disassembled",
});

/// A tree's code in one syntax, with what code views, the debugger and diffs need around it.
/// Design: `docs/tree-source-design.md`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Source {
    pub key: String,
    /// The syntax produced: the one asked for, or `sasm_exact` when decompiling failed.
    pub syntax: Syntax,
    pub origin: SourceOrigin,
    pub path: Option<String>,
    /// The owner group the tree was read for, in hex; `None` for all users of a shared tree.
    pub owner: Option<String>,
    /// What the output couldn't use yet, when it is less than the full result.
    pub partial: Option<String>,
    pub text: String,
    /// Syntax tokens in text order; Sima's only so far.
    pub tokens: Vec<Token>,
    /// The ranges each node's code occupies.
    pub map: Vec<NodeSpans>,
    pub diagnostics: Vec<SourceDiagnostic>,
    /// Changes whenever any input changes; the ETag.
    pub version: String,
    /// The tree's annotation file, if it has one.
    pub annotations: Option<SourceAnnotations>,
    /// The library declarations the source follows: the tree's own and its callees'.
    pub declarations: Vec<SourceDeclaration>,
}

/// A library declaration a source follows.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourceDeclaration {
    /// The tree it declares, `plumb:tree/<group>/<instance>`.
    pub tree: String,
    /// The function name it gives the tree.
    pub name: String,
    pub path: String,
    /// The 1-based line its item starts on.
    pub line: u32,
}

/// What a tree's annotation file holds.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourceAnnotations {
    pub path: String,
    /// Written against another copy of the tree, so not applied.
    pub stale: bool,
    pub variables: Vec<VariableAnnotation>,
    pub comments: Vec<NodeComment>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct VariableAnnotation {
    /// `plumb:tree/<group>/<instance>#local[0]@n4`.
    pub address: String,
    pub name: Option<String>,
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub type_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NodeComment {
    pub node: u16,
    pub text: String,
}

/// A range of a source's text with a syntax kind, and what it names.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Token {
    pub range: TextRange,
    pub kind: TokenKind,
    /// A key URI or annotation address the token refers to.
    pub target: Option<String>,
    /// For a constant, its value in the BCON the tree reaches.
    pub value: Option<String>,
}

/// A token's syntax kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TokenKind {
    Keyword,
    Name,
    Call,
    Primitive,
    Operator,
    Number,
    String,
    Comment,
    Constant,
    Label,
    Anchor,
}

names!(TokenKind "token kind" {
    Keyword => "keyword",
    Name => "name",
    Call => "call",
    Primitive => "primitive",
    Operator => "operator",
    Number => "number",
    String => "string",
    Comment => "comment",
    Constant => "constant",
    Label => "label",
    Anchor => "anchor",
});

/// The ranges a node's code occupies: one, or several for a copied tail.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NodeSpans {
    pub node: u16,
    pub ranges: Vec<TextRange>,
}

/// Something worth knowing about a source: how the decompiler shaped it, or why it failed.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourceDiagnostic {
    pub severity: Severity,
    /// `goto`, `labelled_jump`, `copied_tail`, `unreachable`, `dead_store`, `divergent_call`,
    /// `unresolved_call`, `stale_annotations` or `decompile_failed`.
    pub code: String,
    pub message: String,
    pub range: Option<TextRange>,
    pub nodes: Vec<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

names!(Severity "severity" {
    Info => "info",
    Warning => "warning",
    Error => "error",
});

/// A range of text, end exclusive.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TextRange {
    pub start: Position,
    pub end: Position,
}

/// A place in text: 0-based line, and column in UTF-16 code units as LSP and JavaScript count.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Position {
    pub line: u32,
    pub column: u32,
}

/// An object's colour options: the swatches its MMATs offer.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ColourOptions {
    pub guid: u32,
    /// The default swatch first.
    pub swatches: Vec<Swatch>,
}

/// One colour option: a family of MMATs applied together.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Swatch {
    /// The GUID tying the swatch's subsets together.
    pub family: String,
    /// One of its MMATs is marked as the default material.
    pub default: bool,
    pub materials: Vec<SwatchMaterial>,
}

/// One subset's material in a swatch.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SwatchMaterial {
    /// The MMAT's key.
    pub key: String,
    pub model: String,
    pub subset: String,
    /// The TXMT's resource name.
    pub material: String,
    /// The TXMT's key, when it is loaded.
    pub material_key: Option<String>,
}

/// A material definition (TXMT): its shader family, parameters and the textures it samples.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Material {
    pub name: String,
    pub description: String,
    /// The shader family, e.g. `StandardMaterial`.
    pub kind: String,
    pub properties: Vec<MaterialProperty>,
    pub textures: Vec<MaterialTexture>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MaterialProperty {
    pub name: String,
    pub value: String,
}

/// A texture a material names in one of its `…TextureName` properties.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MaterialTexture {
    pub property: String,
    /// The TXTR's resource name.
    pub name: String,
    /// The texture's key, when it is loaded.
    pub key: Option<String>,
}

/// A texture: its size, pixel format and mip levels.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Texture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// `ARGB8`, `RGB8`, `A8` (alpha only), `DXT1`, `DXT3`, `DXT5`, `L8` or `L16` (height maps).
    pub format: String,
    pub alpha: bool,
    /// 1, or 6 for a cube map; previews show the first.
    pub images: u32,
    /// The mip levels, the full size first.
    pub mips: Vec<Size>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// The installed mods: every user-content package outside the game's own folders, in load order.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Mods {
    pub packages: Vec<ModPackage>,
}

/// What one user package does, in counts of resource keys.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModPackage {
    pub path: String,
    /// The path under the user folder.
    pub rel: String,
    /// Its place in the load order; later wins.
    #[ts(type = "number")]
    pub position: i64,
    pub entries: u32,
    /// Keys neither the game nor another mod has.
    pub adds: u32,
    /// Keys it carries over a game copy.
    pub overrides_game: u32,
    /// Keys another mod also carries.
    pub conflicts: u32,
    /// Of those, the ones whose copy in use is this package's.
    pub wins: u32,
    /// Of those, the ones whose copies are all the same, so sharing them changes nothing.
    pub identical: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TypeCount {
    pub type_name: String,
    pub count: u32,
}

/// Another mod carrying some of the same keys.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModOverlap {
    pub path: String,
    pub keys: u32,
    /// Of those keys, the ones the package listing it wins.
    pub wins: u32,
}

/// One package's keys by what it does with them.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModDetail {
    pub path: String,
    pub adds: Vec<ModKey>,
    pub overrides_game: Vec<ModKey>,
    /// Keys another mod also carries, whether or not the game has them.
    pub conflicts: Vec<ModKey>,
    /// Keys left out of each list by the limit. Keys that differ from the copy beneath come first, so a
    /// list that shows an identical key has shown every one that differs.
    pub more: ModMore,
    /// Keys of each list, shown or left out, byte-identical to the copy beneath.
    #[serde(default)]
    pub identical: ModMore,
    /// Its resources by type, the commonest first.
    pub types: Vec<TypeCount>,
    /// The mods it shares keys with, the most shared first.
    pub with: Vec<ModOverlap>,
    /// Its Lua scripts (OLUA, GLUA), which never load: only the newest pack's `ObjectScripts.package` does.
    #[serde(default)]
    pub lua_no_effect: u32,
}

/// A count for each of a mod's key lists.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModMore {
    pub adds: u32,
    pub overrides_game: u32,
    pub conflicts: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModKey {
    pub key: String,
    pub name: Option<String>,
    pub type_name: String,
    /// Whether this package's copy is the one in use.
    pub wins: bool,
    /// The package whose copy is in use, when not this one.
    pub winner: Option<String>,
    /// The next copy down, another mod's or the game's, to compare against.
    pub beneath: Option<ModCopy>,
    /// This package's copy.
    pub hash: Option<String>,
    /// Byte-identical to the copy beneath, so the override changes nothing.
    pub same_as_beneath: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModCopy {
    pub package: String,
    pub layer: Layer,
    pub hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Conflict {
    pub key: String,
    pub name: Option<String>,
    pub type_name: String,
    /// The mods' copies, the one in use first.
    pub copies: Vec<ConflictCopy>,
    /// Every mod's copy has the same content, so the conflict changes nothing.
    pub identical: bool,
    /// The game has the key too.
    pub overrides_game: bool,
    pub category: ConflictCategory,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ConflictCopy {
    pub package: String,
    pub hash: Option<String>,
    #[ts(type = "number")]
    pub position: i64,
}

/// What a conflicting resource does in game, the most severe first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ConflictCategory {
    /// SimAntics and object data: trees, constants, definitions, interactions, slots, Lua.
    Behaviour,
    /// Meshes, materials, textures, lights and CAS parts.
    Visual,
    /// String tables, catalog strings and interaction names.
    Text,
    Other,
}

/// The keys installed mods carry in differing copies, grouped by the set of mods involved.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ConflictGroups {
    /// Groups without a patch that applies first, then by category and size.
    pub groups: Vec<ConflictGroup>,
    /// Keys whose copies are all identical, listed by `/api/conflicts/duplicates`.
    pub duplicates: u32,
}

/// The keys one set of mods all carry, and whose copies differ.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ConflictGroup {
    /// The packages in load order: the last one's copies are the ones in use.
    pub packages: Vec<String>,
    /// Their common folder under Downloads, when they share one.
    pub folder: Option<String>,
    /// A package that looks like a fix of another in the group.
    pub patch: Option<ConflictPatch>,
    /// The categories of the items, the most severe first.
    pub categories: Vec<ConflictCategory>,
    pub items: Vec<Conflict>,
}

/// A package classified as a patch of another: an intentional override.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ConflictPatch {
    pub patch: String,
    pub base: String,
    /// The patch's copies are the ones the game uses.
    pub applies: bool,
    /// Why it counts as a patch, as short phrases.
    pub signals: Vec<String>,
}

/// A page of conflicting keys.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ConflictPage {
    pub items: Vec<Conflict>,
    pub total: u32,
}

/// The game's Lua engine API, as the executable registers it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LuaApi {
    /// The Lua version, `5.0`.
    pub lua: String,
    /// The Lua states and what runs in each.
    pub states: Vec<LuaTerm>,
    /// The effect classes functions are sorted into.
    pub effects: Vec<LuaTerm>,
    /// Globals (`name` empty), namespace tables and classes, by name.
    pub owners: Vec<LuaOwner>,
}

/// A name and what it means.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LuaTerm {
    pub name: String,
    pub description: String,
}

/// The globals, a namespace table or a class, with its functions and constants.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LuaOwner {
    pub name: String,
    pub kind: LuaOwnerKind,
    pub functions: Vec<LuaFunction>,
    pub constants: Vec<LuaConstant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LuaOwnerKind {
    Global,
    Namespace,
    /// Has `new()` and methods called with `:`.
    Class,
}

names!(LuaOwnerKind "Lua owner kind" {
    Global => "global",
    Namespace => "namespace",
    Class => "class",
});

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LuaFunction {
    /// `plumb:lua/GetString`, `plumb:lua/nBusiness.LotHasBusiness`, `plumb:lua/Inventory:Method`.
    pub id: String,
    pub name: String,
    /// `function` (a global), `field` (in a namespace table) or `method`.
    pub call: String,
    /// The states that have it: `vm`, `ui`.
    pub states: Vec<String>,
    /// The parameters the analysis recovered; empty where the handler reads them through a helper.
    pub params: Vec<LuaParam>,
    pub variadic: bool,
    /// The number of results.
    pub results: u32,
    /// Their types, where known.
    pub result_types: Vec<String>,
    /// One of the API's effect classes.
    pub effect: String,
    /// The error messages it can raise.
    pub errors: Vec<String>,
    /// Its handler in the executable.
    pub address: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LuaParam {
    /// 1-based.
    pub index: u32,
    pub types: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LuaConstant {
    pub name: String,
    /// As Lua source.
    pub value: String,
}

/// A tree's control flow as basic blocks, in node order.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Graph {
    pub key: String,
    pub blocks: Vec<Block>,
    /// Every node, by index, for the node inspector.
    pub nodes: Vec<GraphNode>,
}

/// A run of nodes with one way in and one way out. Edges are those a node can take: a node
/// that never takes its false edge has a single exit.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Block {
    pub nodes: Vec<u16>,
    /// Whether node 0 reaches it.
    pub reachable: bool,
    pub exits: Vec<BlockExit>,
}

/// A node as the node inspector shows it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GraphNode {
    pub node: u16,
    /// The primitive number, or the instance of the tree it calls (0x100 and up).
    pub opcode: u16,
    /// The primitive's mnemonic, or the name of the tree it calls.
    pub runs: String,
    pub version: u8,
    pub true_target: NodeTarget,
    pub false_target: NodeTarget,
    /// The operands as named fields, as `.sasm` writes them.
    pub operands: Vec<OperandField>,
    /// The 16 stored operand bytes in hex.
    pub bytes: String,
}

/// Where a node's exit goes: another node, or out of the tree.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NodeTarget {
    pub node: Option<u16>,
    /// `true`, `false`, `error` or `invalid` when it leaves the tree.
    pub exit: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OperandField {
    pub name: String,
    pub value: String,
}

/// Where a block's last node goes: another block, or out of the tree.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BlockExit {
    pub kind: ExitKind,
    /// The block it goes to, by index.
    pub block: Option<u32>,
    /// `true`, `false`, `error` or `invalid` when it leaves the tree.
    pub exit: Option<String>,
}

/// Which of a node's exits a block exit is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ExitKind {
    True,
    False,
    /// The exit of a node with one exit.
    Single,
}

names!(ExitKind "exit kind" {
    True => "true",
    False => "false",
    Single => "single",
});

/// A tree an object or interaction runs, by the instance it names; `tree` is `None` when no
/// loaded tree has it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TreeLink {
    pub instance: u32,
    pub tree: Option<Named>,
}

/// An object: one OBJD and the parts of its group, as the effective view has them.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Object {
    /// `plumb:object/<guid>`.
    pub uri: String,
    /// The OBJD's key.
    pub key: String,
    /// The OBJD's name.
    pub definition: String,
    /// The catalog name and description in the requested language, each falling back to US
    /// English.
    pub name: Option<String>,
    pub description: Option<String>,
    /// The US English catalog name and description, where they differ.
    pub name_en: Option<String>,
    pub description_en: Option<String>,
    pub guid: u32,
    pub price: u32,
    /// The catalog category path, as in [`ObjectSummary`]; `none` outside the catalog.
    pub category: String,
    /// The nonzero needs ratings, in the catalog's order.
    pub ratings: Vec<Rating>,
    /// The group as key URIs write it: hex, or `local:<stem>`.
    pub group: String,
    pub layer: Layer,
    pub pack: String,
    pub package: String,
    pub library: Option<Library>,
    /// The other OBJDs of the same multi-tile object.
    pub tiles: Vec<Named>,
    /// Other OBJDs in the group.
    pub others: Vec<Named>,
    /// The OBJD with the same GUID the game uses instead of this one: the copy loaded last.
    pub shadowed_by: Option<Named>,
    /// The OBJDs with the same GUID this one hides.
    pub shadows: Vec<Named>,
    pub interactions: Vec<Interaction>,
    /// The OBJf hooks, in event order.
    pub events: Vec<EventHook>,
    /// The trees of the group.
    pub trees: Vec<Named>,
    /// Constant tables, with their number of values.
    pub constants: Vec<Table>,
    /// String tables (STR#, CTSS, TTAs), with their number of US English strings.
    pub strings: Vec<Table>,
    /// Every resource in the group, by type and instance.
    pub files: Vec<Named>,
}

/// A semi-global library.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Library {
    pub group: String,
    pub name: Option<String>,
    pub trees: u32,
    /// Groups whose GLOB names it.
    pub users: u32,
}

/// A library in the list of libraries: a semi-global group, or the global group.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LibrarySummary {
    /// `plumb:library/<group>`.
    pub key: String,
    pub name: Option<String>,
    /// Whether it is the global group, which every object uses.
    pub global: bool,
    pub trees: u32,
    /// The listed objects using it: those whose GLOB names it, or every object for the global
    /// group. `/api/objects?library=` lists them.
    pub users: u32,
}

/// A semi-global library with its parts.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LibraryEntity {
    /// `plumb:library/<group>`.
    pub uri: String,
    pub library: Library,
    /// The first OBJD of each group whose GLOB names it.
    pub users: Vec<Named>,
    pub trees: Vec<Named>,
    pub constants: Vec<Table>,
    pub strings: Vec<Table>,
}

/// An entry of an interaction table.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Interaction {
    pub index: u32,
    /// The pie menu text in the requested language, falling back to US English.
    pub menu: Option<String>,
    pub action: TreeLink,
    /// `None` without a guard.
    pub guard: Option<TreeLink>,
    /// The names of the set bits of both flag words, e.g. `adults`, `teens`, `visitor`, `can_join`;
    /// unlabelled bits as `bit_<n>`.
    pub flags: Vec<String>,
    /// The US English menu text, where it differs from `menu`.
    pub menu_en: Option<String>,
    /// Who may use it, as the game reads the flags: `adults` (young adults included),
    /// `children`, `teens`, `elders`, `toddlers`, `babies`, then `adult_big_dogs`,
    /// `elder_big_dogs`, `adult_small_dogs`, `elder_small_dogs`, `puppies`, `adult_cats`,
    /// `elder_cats`, `kittens`. Empty when no bit allows anyone.
    pub who: Vec<String>,
    pub autonomy: u32,
    /// What the interaction advertises to the Sims' autonomy, for humans.
    pub adverts: Vec<Advert>,
}

/// A motive advertisement, with the age groups giving it the same values.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Advert {
    /// `fun`, `comfort`, `hunger`, … (`motive_<n>` without a name).
    pub motive: String,
    pub delta: i32,
    pub min: i32,
    /// `adult`, `child`, `toddler`, `teen`, `elder` (other names in old formats).
    pub groups: Vec<String>,
}

/// An OBJf hook.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EventHook {
    pub index: u32,
    pub event: String,
    pub action: Option<TreeLink>,
    pub guard: Option<TreeLink>,
}

/// A constant or string table and how many entries it has.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Table {
    pub key: String,
    pub name: Option<String>,
    pub count: u32,
}

/// A tree: a BHAV with its names, owners, and what runs it and what it calls.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Tree {
    /// `plumb:tree/<group>/<instance>`.
    pub uri: String,
    pub key: String,
    pub name: Option<String>,
    /// Private, semi-global or global, by the group it is in.
    pub scope: Scope,
    /// The objects of its group, for a private tree.
    pub objects: Vec<Named>,
    /// Its library, for a semi-global tree.
    pub library: Option<Library>,
    pub args: u32,
    pub locals: u32,
    pub nodes: u32,
    /// Parameter and local names from its TPRP.
    pub param_names: Vec<String>,
    pub local_names: Vec<String>,
    pub layer: Layer,
    pub pack: String,
    pub package: String,
    /// Live copies of its key, the winning one included.
    pub copies: u32,
    /// Trees calling it.
    pub callers: Vec<Named>,
    /// Interactions and OBJf hooks running it.
    pub runs: Vec<Run>,
    /// Callers and runs left out.
    pub more: u32,
    /// What it calls, each instance once.
    pub callees: Vec<Callee>,
}

/// Where a reference finds its target. A tree's is private, semi-global or global.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Scope {
    Private,
    Semiglobal,
    Global,
    /// The referring resource's group.
    Own,
    /// An object, by GUID.
    Guid,
    /// A Lua script, by name.
    Name,
}

names!(Scope "scope" {
    Private => "private",
    Semiglobal => "semiglobal",
    Global => "global",
    Own => "own",
    Guid => "guid",
    Name => "name",
});

/// An interaction or OBJf hook running a tree.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Run {
    /// The TTAB or OBJf.
    pub key: String,
    /// `action`, `guard`, `hook` or `hook guard`.
    pub via: String,
    /// The interaction or event index.
    pub site: u32,
    /// The pie menu text or the event's name.
    pub label: Option<String>,
}

/// A tree another tree calls.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Callee {
    /// Private, semi-global or global, as the call names it.
    pub scope: Scope,
    pub instance: u32,
    /// The tree it lands on; `None` when that depends on the running object or nothing loaded
    /// has it.
    pub tree: Option<Named>,
    pub depends_on_object: bool,
}

/// Callers or callees of a tree to some depth, in preorder.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CallTree {
    pub key: String,
    pub name: Option<String>,
    /// `callers` or `callees`.
    pub direction: String,
    pub nodes: Vec<CallNode>,
    /// The root's children left out by the per-node limit.
    pub more: u32,
    /// Whether the node limit cut the tree short.
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CallNode {
    /// 1 for the root's direct callers or callees.
    pub depth: u32,
    /// The tree, TTAB or OBJf; `None` for a call that doesn't resolve.
    pub key: Option<String>,
    pub name: Option<String>,
    /// `call`, `action`, `guard`, `hook` or `hook guard`.
    pub via: String,
    /// The pie menu text or event name of an interaction or hook, or why a call doesn't resolve.
    pub label: Option<String>,
    /// Already listed above, so not expanded again.
    pub repeat: bool,
    /// Children left out by the per-node limit.
    pub more: u32,
}

/// A resource without a richer entity type.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Summary {
    pub key: String,
    pub name: Option<String>,
    pub type_name: String,
    pub layer: Layer,
    pub pack: String,
    pub package: String,
    /// Live copies of its key, the winning one included.
    pub copies: u32,
    pub refers_to: u32,
    pub referred_to_by: u32,
}

/// A catalog category with how many objects are under it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Category {
    /// `buy`, `buy/electronics`, `buy/electronics/tvs-and-computers`, `build/…` or `none`.
    pub path: String,
    pub name: String,
    pub count: u32,
    pub children: Vec<Category>,
}

/// An object in a catalog listing.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ObjectSummary {
    /// The OBJD's key.
    pub key: String,
    /// `plumb:object/<guid>`.
    pub uri: String,
    /// The catalog name in the requested language, or the OBJD's name without one.
    pub name: String,
    /// The US English catalog name, where it differs from `name`.
    pub name_en: Option<String>,
    pub definition: Option<String>,
    /// The category path; `none` outside the catalog.
    pub category: String,
    pub price: u32,
    /// The first pack that has it; `None` for user content.
    pub pack: Option<String>,
    pub layer: Layer,
    pub library: Option<String>,
    /// The nonzero needs ratings, in the catalog's order.
    pub ratings: Vec<Rating>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Rating {
    /// `hunger`, `comfort`, `hygiene`, `bladder`, `energy`, `fun`, `environment`, `scratch` or
    /// `chew`.
    pub need: String,
    pub value: i32,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every name parses to a value that serializes to it, and nothing else parses.
    fn names_are_json<T>(names: &[&str])
    where
        T: std::str::FromStr<Err = UnknownValue> + Serialize + for<'de> Deserialize<'de> + std::fmt::Display,
    {
        for &name in names {
            let value: T = name.parse().unwrap();
            assert_eq!(value.to_string(), name);
            assert_eq!(serde_json::to_value(&value).unwrap(), name);
            assert_eq!(serde_json::from_value::<T>(name.into()).unwrap().to_string(), name);
        }
        assert!("nonsense".parse::<T>().is_err());
    }

    #[test]
    fn enum_names_match_their_json() {
        names_are_json::<SearchKind>(SearchKind::NAMES);
        names_are_json::<ObjectSort>(ObjectSort::NAMES);
        names_are_json::<ResourceForm>(ResourceForm::NAMES);
        names_are_json::<Syntax>(Syntax::NAMES);
        names_are_json::<SourceOrigin>(SourceOrigin::NAMES);
        names_are_json::<TokenKind>(TokenKind::NAMES);
        names_are_json::<Severity>(Severity::NAMES);
        names_are_json::<LuaOwnerKind>(LuaOwnerKind::NAMES);
        names_are_json::<ExitKind>(ExitKind::NAMES);
        names_are_json::<Scope>(Scope::NAMES);
        names_are_json::<HoodOrigin>(HoodOrigin::NAMES);
        names_are_json::<MemoryKind>(MemoryKind::NAMES);
        names_are_json::<TestResultKind>(TestResultKind::NAMES);
        names_are_json::<PatternKind>(PatternKind::NAMES);
        names_are_json::<PatternSource>(PatternSource::NAMES);
    }

    #[test]
    fn unknown_values_list_the_known_ones() {
        let err = "sasm2".parse::<Syntax>().unwrap_err();
        assert_eq!(
            err.to_string(),
            "unknown syntax sasm2: sima, sasm, sasm_exact or disasm"
        );
    }
}
