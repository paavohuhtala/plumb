//! Floor and wall patterns: the answer of `/api/patterns`, the `patterns` MCP tool and `plumb
//! resource patterns`. The game's pattern scripts and XOBJ property sets define them; a pattern's
//! material names the texture it draws. Design: `docs/research/r5-previews.md`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Bounded, Layer, Provenance, UnknownValue};

/// What a pattern covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PatternKind {
    Floor,
    Wall,
}

names!(PatternKind "kind" {
    Floor => "floor",
    Wall => "wall",
});

/// Where a pattern is defined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PatternSource {
    /// `floorPatterns.txt` or `wallPatterns.txt` in a pack's `Res/Catalog/Scripts`.
    Script,
    /// An XOBJ property set (`0xCCA8E925`) in a catalog bundle or a mod.
    Xobj,
}

names!(PatternSource "source" {
    Script => "script",
    Xobj => "xobj",
});

/// `patterns`: the floor and wall patterns of the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export, optional_fields)]
pub struct PatternsRequest {
    /// Part of the name, material, pattern name or GUID (`0x` and hex); every pattern if empty.
    #[serde(default)]
    #[ts(as = "Option<String>", optional)]
    #[cfg_attr(feature = "clap", arg(default_value = "", hide_default_value = true))]
    pub text: String,
    /// Only floors or only walls.
    #[cfg_attr(feature = "clap", arg(long))]
    pub kind: Option<PatternKind>,
    /// Only this subsort, e.g. carpet, tile, wood, paint or wallpaper.
    #[cfg_attr(feature = "clap", arg(long))]
    pub subsort: Option<String>,
    /// Also the patterns the catalog doesn't offer: deprecated ones and ones it hides.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    #[cfg_attr(feature = "clap", arg(long))]
    pub hidden: bool,
    /// The patterns to skip.
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t))]
    pub offset: u32,
    /// Most patterns to list (default 100, at most 10000).
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t, hide_default_value = true))]
    pub limit: Bounded<1, 100, 10_000>,
}

/// A floor or wall pattern in a listing.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PatternSummary {
    /// `plumb:pattern/floor/<guid>` for an XOBJ pattern, `plumb:pattern/floor/<name>` for a script's.
    pub uri: String,
    pub kind: PatternKind,
    pub source: PatternSource,
    /// The catalog name, or the script's pattern name where there is no catalog text.
    pub name: String,
    pub description: Option<String>,
    /// The name the pattern scripts and the game's thumbnail cache know it by.
    pub pattern: Option<String>,
    /// The catalog GUID of an XOBJ pattern.
    pub guid: Option<u32>,
    pub price: Option<u32>,
    pub subsort: String,
    /// The surface type that picks footstep sounds: `wood`, `cpet`, `marble`, …
    pub surface: String,
    /// Offered by the catalog: not deprecated and not hidden.
    pub listed: bool,
    pub deprecated: bool,
    /// The material's name.
    pub material: String,
    /// The TXMT the material name finds, if loaded.
    pub material_key: Option<String>,
    /// The TXTR the material's base texture names, if loaded.
    pub texture_key: Option<String>,
    pub texture_name: Option<String>,
    /// How many tiles one repeat of the texture spans (`floorMaterialScaleU` and `V`); 1 for walls.
    pub scale_u: f32,
    pub scale_v: f32,
    /// The game's own thumbnail of the pattern is in a pack's seed cache, at `/api/pattern/thumbnail`.
    pub thumbnail: bool,
    /// The XOBJ's key.
    pub resource: Option<String>,
    /// Where the pattern comes from: a pack code, or `User` for user content.
    pub pack: String,
    pub layer: Layer,
    /// The package's path under the pack's `TSData`, or the pattern script's.
    pub rel: String,
    /// A game package that isn't Maxis's, as `Provenance` says it; `None` for Maxis content.
    pub provenance: Option<Provenance>,
    /// The known mod a game package belongs to, e.g. Color Enable Package.
    pub mod_name: Option<String>,
}

/// One property of a catalog record (an XML or binary property set).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RecordProperty {
    pub name: String,
    /// `string`, `uint32`, `int32`, `float32`, `bool` or `other`.
    pub kind: String,
    pub value: String,
}

/// A catalog record: an XOBJ property set, read as a table, with the floor or wall pattern it defines.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CatalogRecord {
    pub key: String,
    pub properties: Vec<RecordProperty>,
    /// The pattern an XOBJ of type floor or wall defines, if it is the loaded copy.
    pub pattern: Option<PatternSummary>,
}
