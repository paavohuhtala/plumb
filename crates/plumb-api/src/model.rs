//! An object's 3D model: the arguments of `model` (the `/api/model` route's query and the
//! `plumb resource model` command) and the summary of what it resolved to. The route answers
//! with binary glTF; the contract is in `docs/model-api.md`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// `model`: an object's static model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export, optional_fields)]
pub struct ModelRequest {
    /// An OBJD key URI, e.g. plumb:OBJD/7F7EDDE7/41DA, or a CRES key for a bare model.
    pub key: String,
    /// The entry of the object's model names (STR# 0x85) to draw; 1, the default model, when left
    /// out. Ignored for a CRES key.
    #[cfg_attr(feature = "clap", arg(long))]
    pub model: Option<u32>,
    /// The colour option to draw: a `family` value of the colours route's swatches. The default
    /// materials when left out.
    #[cfg_attr(feature = "clap", arg(long))]
    pub colour: Option<String>,
    /// The level of detail to draw; 0, full detail, when left out.
    #[cfg_attr(feature = "clap", arg(long))]
    pub lod: Option<i32>,
}

/// What a model request resolved to.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelInfo {
    /// The model's name, trimmed, e.g. `loveseatQuaint`.
    pub model: String,
    /// The CRES.
    pub cres: String,
    /// The object's GUID, for an OBJD key.
    pub guid: Option<u32>,
    /// The entries of the object's model names, the first being empty.
    pub models: Vec<String>,
    pub model_index: u32,
    pub lod: i32,
    /// The colour option applied.
    pub colour: Option<String>,
    /// The other models whose materials the geometry borrows (`tsMaterialsMeshName`).
    pub borrowed: Vec<String>,
    /// The nodes of the glTF.
    pub nodes: u32,
    pub shapes: Vec<ModelShape>,
    /// The glTF's content hash, its ETag.
    pub etag: String,
    pub glb_bytes: u32,
}

/// One shape of the model: a SHPE with the geometry it draws.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelShape {
    /// The CRES node that places it.
    pub node: String,
    pub shpe: String,
    pub gmnd: String,
    pub gmdc: String,
    pub subsets: Vec<ModelSubset>,
}

/// One mesh group (subset) with its material.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelSubset {
    pub name: String,
    pub material: String,
    /// The TXMT's key, when it is loaded.
    pub txmt: Option<String>,
    /// The material's shader family, e.g. `StandardMaterial`.
    pub kind: String,
    pub vertices: u32,
    pub triangles: u32,
    /// A drop shadow, by its name or material.
    pub shadow: bool,
    /// A `Null` material: drawn by nothing.
    pub hidden: bool,
    /// The colour option swapped this material in.
    pub recoloured: bool,
    /// A group that is no surface of the object and that a viewer hides by default: `null` (a Null material),
    /// `bounds` (a mirror's reflection volume) or `unresolved` (no material the install has).
    pub helper: Option<String>,
    pub textures: Vec<ModelTexture>,
}

/// A texture a material names.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelTexture {
    /// The TXMT property, e.g. `stdMatBaseTextureName`.
    pub property: String,
    pub name: String,
    /// The TXTR's key, when it is loaded.
    pub key: Option<String>,
}
