//! The types of Plumb's backend API: what `plumb daemon run` answers over HTTP and pushes over its
//! event websocket. The web UI's TypeScript types are generated from them by `cargo test -p
//! plumb-api` into `web/src/api/`. Design: `docs/ide-design.md#the-daemon`.
//!
//! Hashes are 32 hex digits of a content's xxh3-128; keys are key URIs
//! (`plumb:BHAV/7FD46CD0/2042`).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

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
    /// Save data: neighbourhood templates and the user's `Neighborhoods`.
    Template,
}

/// A pack of the install (`Base`, `EP1`, …) or the user folder (`User`), and how many of its
/// packages have each role.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Pack {
    pub code: String,
    pub layer: Layer,
    pub live: u32,
    pub history: u32,
    pub locale: u32,
    pub template: u32,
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
    /// `interactions`, `catalog` or `slots`.
    pub via: String,
    pub type_name: String,
    /// `private`, `semiglobal`, `global`, `own` (the referring resource's group) or `guid`.
    pub scope: String,
    /// The instance, or the GUID.
    pub instance: u32,
    /// The constant or string index read, if known.
    pub sub: Option<u32>,
    pub targets: Vec<Named>,
    /// The target is the running object's: a private or semi-global reference from shared code.
    pub depends_on_object: bool,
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
}

/// A search result: a key whose name or string matched.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SearchHit {
    pub key: String,
    /// `key`, `tree`, `object`, `constants`, `semiglobal` or `string`.
    pub kind: String,
    /// The name or string found.
    pub text: String,
    /// The string's index in its table.
    pub index: Option<u32>,
    pub layer: Layer,
    pub pack: String,
    pub rel: String,
}

/// A loaded resource's text form, as `plumb unpack` writes it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ResourceText {
    pub key: String,
    /// Its path in a source tree of its group.
    pub path: String,
    /// `sasm`, `toml`, `group` or `raw`.
    pub form: String,
    /// `None` for a raw resource.
    pub text: Option<String>,
    /// Why a resource with a text form is raw.
    pub note: Option<String>,
    pub size: u32,
    pub layer: Layer,
    pub package: String,
}
