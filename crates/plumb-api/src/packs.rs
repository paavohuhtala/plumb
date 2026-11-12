//! What a game pack changed: the keys it adds and the keys whose contents it changes against the
//! newest earlier pack's copy. The answer of `/api/packs/changes`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Page;

/// How a pack's copy of a key relates to the earlier packs'.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PackChangeKind {
    /// No earlier pack has the key.
    Added,
    /// An earlier pack has the key with other contents.
    Changed,
}

/// A key a pack adds or changes.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PackChange {
    pub key: String,
    /// The resource type's short name (`BHAV`, `OBJD`, …).
    pub type_name: String,
    /// The contents' name: a tree's, an object's or a constant table's.
    pub name: Option<String>,
    pub kind: PackChangeKind,
    /// The package holding the pack's copy.
    pub package: String,
    /// The contents of the pack's copy.
    pub hash: String,
    /// The newest earlier pack with the key and its contents; absent for an added key.
    pub before_pack: Option<String>,
    pub before_hash: Option<String>,
    /// How many fields differ, if the two copies' fields were compared.
    pub fields: Option<u32>,
}

/// One page of a pack's changes. The counts are the whole pack's; the page lists the added and
/// changed keys, of one type if asked, in key order.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PackChanges {
    pub pack: String,
    pub added: u32,
    pub changed: u32,
    /// Keys whose contents are the newest earlier copy's.
    pub unchanged: u32,
    pub page: Page<PackChange>,
}
