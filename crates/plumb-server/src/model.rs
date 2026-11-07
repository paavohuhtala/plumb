//! An object's static model as binary glTF: the object resolved to its CRES, SHPEs, geometry and
//! materials through the effective view, with the node tree in game space and each mesh group's
//! material in `extras`. The contract is `docs/model-api.md`; how the game finds the resources
//! is `docs/research/r5-previews.md#from-object-to-resources`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;

use plumb_api as api;
use plumb_core::{SCENEGRAPH_GROUP, TypeId};
use plumb_db::{GroupQuery, Index, KeyQuery};
use plumb_resources::Objd;
use plumb_resources::scenegraph::{Block, Gmdc, Group, Link, NO_JOINT, Rcol, Shape, StreamLink, Value, identity};
use plumb_resources::str::StrTable;
use plumb_resources::txmt::Txmt;
use plumb_resources::txtr::{self, Txtr};
use serde_json::{Map, Value as Json, json};

use crate::cache::At;
use crate::colours::{ByObject, Mmat};
use crate::glb::Buffer;
use crate::image::find_named;
use crate::workspace::{BadRequest, NotFound};

/// Why a model couldn't be resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    /// The request itself is wrong.
    BadRequest,
    /// The key names no loaded resource.
    NotLoaded,
    /// The object has no model name at the index asked.
    NoModelName,
    /// The model name is `noModel` or blank: the object is drawn by nothing.
    NoModel,
    MissingCres,
    /// The CRES places no shape.
    NoShapes,
    MissingShpe,
    MissingGmnd,
    MissingGmdc,
    /// A resource of the chain doesn't parse, or is of a form this doesn't read.
    Unreadable,
    /// The mesh contradicts itself: a face past its vertices, an element too short.
    BadGeometry,
    /// A failure of the index or the packages.
    Internal,
}

impl Reason {
    pub fn label(self) -> &'static str {
        match self {
            Reason::BadRequest => "bad request",
            Reason::NotLoaded => "key not loaded",
            Reason::NoModelName => "no model name at that index",
            Reason::NoModel => "noModel or blank model name",
            Reason::MissingCres => "CRES not loaded",
            Reason::NoShapes => "CRES places no shape",
            Reason::MissingShpe => "SHPE not loaded",
            Reason::MissingGmnd => "GMND not loaded",
            Reason::MissingGmdc => "GMDC not loaded",
            Reason::Unreadable => "resource unreadable",
            Reason::BadGeometry => "inconsistent mesh",
            Reason::Internal => "internal error",
        }
    }
}

/// A model that couldn't be resolved, and why.
#[derive(Debug, Clone)]
pub struct Problem {
    pub reason: Reason,
    pub detail: String,
}

impl Problem {
    fn new(reason: Reason, detail: impl Into<String>) -> Self {
        Self {
            reason,
            detail: detail.into(),
        }
    }

    /// The error a route or tool answers with: a bad request, a missing resource or a failure.
    pub fn into_error(self) -> anyhow::Error {
        match self.reason {
            Reason::BadRequest => anyhow::anyhow!(BadRequest(self.detail)),
            Reason::Internal | Reason::Unreadable | Reason::BadGeometry => anyhow::anyhow!(self.detail),
            _ => anyhow::anyhow!(NotFound(self.detail)),
        }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.reason.label(), self.detail)
    }
}

impl From<anyhow::Error> for Problem {
    fn from(e: anyhow::Error) -> Self {
        Problem::new(Reason::Internal, format!("{e:#}"))
    }
}

impl From<plumb_resources::bin::Error> for Problem {
    fn from(e: plumb_resources::bin::Error) -> Self {
        Problem::new(Reason::Unreadable, e.to_string())
    }
}

type Result<T, E = Problem> = std::result::Result<T, E>;

/// What to resolve.
#[derive(Debug, Clone)]
pub struct Request<'a> {
    pub key: &'a str,
    /// The entry of the model names to draw.
    pub model: usize,
    pub colour: Option<&'a str>,
    pub lod: i32,
}

impl<'a> Request<'a> {
    pub fn of(r: &'a api::ModelRequest) -> Self {
        Self {
            key: &r.key,
            model: r.model.unwrap_or(1) as usize,
            colour: r.colour.as_deref(),
            lod: r.lod.unwrap_or(0),
        }
    }
}

/// A resolved model.
pub struct Model {
    pub info: api::ModelInfo,
    pub glb: Vec<u8>,
    pub measures: Measures,
}

/// What building a model measured, for surveys.
#[derive(Debug, Clone, Default)]
pub struct Measures {
    /// Triangles that wind counterclockwise seen from where their vertex normals point, and the
    /// triangles measured.
    pub winding_agree: usize,
    pub winding_total: usize,
    /// Mesh groups with a measured triangle, of those the ones mostly winding the other way, and
    /// the ones with both.
    pub groups_measured: usize,
    pub groups_clockwise: usize,
    pub groups_mixed: usize,
    /// Nodes with a mesh somewhere under them whose rotation isn't the identity, and of those the
    /// ones that also translate.
    pub rotated_nodes: usize,
    pub rotated_translated_nodes: usize,
    /// Mesh groups without a loaded material, and texture properties without a loaded texture.
    pub groups_without_material: usize,
    pub textures_missing: usize,
    pub textures: usize,
}

/// Models built since the index last changed, by request.
#[derive(Default)]
pub struct Built(Mutex<HashMap<String, std::sync::Arc<Model>>>);

const MAX_BUILT: usize = 24;

/// The model for `request`, built once per index generation.
pub fn cached(
    index: &Index,
    mmats: &At<ByObject>,
    built: &At<Built>,
    request: &Request,
) -> anyhow::Result<std::sync::Arc<Model>> {
    let id = format!("{}|{}|{:?}|{}", request.key, request.model, request.colour, request.lod);
    let built = built.get(|| Ok(Built::default()))?;
    if let Some(m) = crate::cache::lock(&built.0).get(&id) {
        return Ok(m.clone());
    }
    let model = std::sync::Arc::new(build(index, mmats, request).map_err(Problem::into_error)?);
    let mut all = crate::cache::lock(&built.0);
    if all.len() >= MAX_BUILT {
        all.clear();
    }
    all.insert(id, model.clone());
    Ok(model)
}

#[cfg(test)]
mod chain;
#[cfg(test)]
mod fixture;

// The chain ---------------------------------------------------------------------------------

/// The scenegraph resources of one shape, from its SHPE to its geometry.
struct ShapeData {
    shpe_key: KeyQuery,
    shape: Shape,
    gmnd_key: KeyQuery,
    gmnd: Rcol,
    gmdc_key: KeyQuery,
    gmdc: Rcol,
}

/// An object's model resolved down to its geometry.
pub struct Chain {
    pub models: Vec<String>,
    pub model_index: usize,
    pub guid: Option<u32>,
    /// The model's name, trimmed.
    pub model: String,
    cres_key: KeyQuery,
    cres: Rcol,
    /// By the CRES link index a shape-ref node names.
    shapes: BTreeMap<usize, ShapeData>,
}

/// The name in the cSGResource that starts a scenegraph resource's first block; a cResourceNode
/// has a type code byte before it.
fn rcol_name(data: &[u8]) -> Option<String> {
    let mut r = plumb_resources::bin::Reader::new(data);
    let class = plumb_resources::rcol::first_block(&mut r).ok()?;
    if class == "cResourceNode" {
        r.u32().ok()?;
        r.u8().ok()?;
        plumb_resources::rcol::string(&mut r).ok()?;
        r.u32().ok()?;
        r.u32().ok()?;
        return plumb_resources::rcol::string(&mut r).ok();
    }
    if class == "cGeometryNode" {
        // A node graph item precedes its cSGResource.
        return Rcol::parse(data).ok()?.name().map(str::to_owned);
    }
    plumb_resources::rcol::block_head(&mut r).ok().map(|(_, name)| name)
}

/// The winning copy of the resource a link or key names.
fn fetch(index: &Index, from: &KeyQuery, type_id: TypeId, link: &Link) -> Result<Option<(KeyQuery, Vec<u8>)>> {
    let find = |group: GroupQuery| -> Result<Option<(KeyQuery, Vec<u8>)>> {
        let key = KeyQuery {
            type_id,
            group,
            instance: link.instance,
            resource: Some(link.resource),
        };
        match index.winner_of(&key)? {
            Some(w) => Ok(Some((key, index.contents(&w)?))),
            None => Ok(None),
        }
    };
    if !plumb_db::is_local(link.group) {
        return find(GroupQuery::Group(link.group));
    }
    // A link into a package's local group names a resource of the package that holds the linking
    // one: the winning copy's, else those of the copies beneath it (a replacement of the linking
    // resource doesn't carry the mesh).
    for copy in index.copies(from)? {
        if copy.role != plumb_db::Role::Live {
            continue;
        }
        let stem = std::path::Path::new(&copy.path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if let Some(found) = find(GroupQuery::Local(stem))? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// A scenegraph resource by name, in the effective view.
fn by_name(index: &Index, type_id: TypeId, near: &GroupQuery, name: &str) -> Result<Option<(KeyQuery, Vec<u8>)>> {
    Ok(find_named(index, type_id, near, name, rcol_name)?)
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

/// The entries of an object group's model names (STR# 0x85), English entries if it has any.
fn model_names(index: &Index, group: &GroupQuery) -> Result<Vec<String>> {
    let key = KeyQuery {
        type_id: TypeId::STR,
        group: group.clone(),
        instance: 0x85,
        resource: None,
    };
    let Some(winner) = index.winner_of(&key)? else {
        return Ok(Vec::new());
    };
    let table = StrTable::parse(&index.contents(&winner)?)?;
    let english: Vec<_> = table.language(1).collect();
    let entries = if english.is_empty() {
        table.entries.iter().collect()
    } else {
        english
    };
    Ok(entries.iter().map(|e| latin1(&e.value)).collect())
}

/// Picks the item of a shape for a level of detail: the item with that level, else the one with
/// the largest level below it, else the first. A shape with one item draws it.
fn pick_item(shape: &Shape, lod: i32) -> Option<usize> {
    if shape.items.len() <= 1 {
        return (!shape.items.is_empty()).then_some(0);
    }
    let exact = shape.items.iter().position(|i| i.lod == lod);
    let below = shape
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.lod < lod)
        .max_by_key(|(_, i)| i.lod)
        .map(|(n, _)| n);
    exact.or(below).or(Some(0))
}

impl Chain {
    pub fn load(index: &Index, key: &str, model_index: usize, lod: i32) -> Result<Self> {
        let query: KeyQuery = key
            .parse()
            .map_err(|e| Problem::new(Reason::BadRequest, format!("{e:#}")))?;
        let (mut models, mut guid) = (Vec::new(), None);
        let (model, cres_key, cres_data) = match query.type_id {
            TypeId::OBJD => {
                let Some(winner) = index.winner_of(&query)? else {
                    return Err(Problem::new(Reason::NotLoaded, format!("{query} is not loaded")));
                };
                guid = Some(Objd::parse(&index.contents(&winner)?)?.guid());
                models = model_names(index, &query.group)?;
                let Some(name) = models.get(model_index) else {
                    return Err(Problem::new(
                        Reason::NoModelName,
                        format!("{query} has {} model names, none at {model_index}", models.len()),
                    ));
                };
                let model = name.trim().to_owned();
                if model.is_empty() || model.eq_ignore_ascii_case("nomodel") {
                    return Err(Problem::new(Reason::NoModel, format!("{query} model name is {name:?}")));
                }
                let cres_name = if model.to_ascii_lowercase().ends_with("_cres") {
                    model.clone()
                } else {
                    format!("{model}_cres")
                };
                let near = GroupQuery::Group(SCENEGRAPH_GROUP);
                let Some((k, d)) = by_name(index, TypeId::CRES, &near, &cres_name)? else {
                    return Err(Problem::new(Reason::MissingCres, format!("{cres_name} is not loaded")));
                };
                (model, k, d)
            }
            TypeId::CRES => {
                let Some(winner) = index.winner_of(&query)? else {
                    return Err(Problem::new(Reason::NotLoaded, format!("{query} is not loaded")));
                };
                let data = index.contents(&winner)?;
                let name = rcol_name(&data).unwrap_or_default();
                let model = name.strip_suffix("_cres").unwrap_or(&name).to_owned();
                (model, query.clone(), data)
            }
            _ => {
                return Err(Problem::new(
                    Reason::BadRequest,
                    format!("{query} is neither an object definition nor a model"),
                ));
            }
        };
        let cres =
            Rcol::parse(&cres_data).map_err(|e| Problem::new(Reason::Unreadable, format!("{} {e}", cres_key)))?;
        let mut chain = Self {
            models,
            model_index,
            guid,
            model,
            cres_key,
            cres,
            shapes: BTreeMap::new(),
        };
        chain.load_shapes(index, lod)?;
        Ok(chain)
    }

    fn load_shapes(&mut self, index: &Index, lod: i32) -> Result<()> {
        let wanted: Vec<usize> = self
            .cres
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::ShapeRefNode(n) => Some(n),
                _ => None,
            })
            .flat_map(|n| n.shapes.iter().filter_map(|&(_, i)| usize::try_from(i).ok()))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        if wanted.is_empty() {
            return Err(Problem::new(
                Reason::NoShapes,
                format!("{} places no shape", self.cres_key),
            ));
        }
        for n in wanted {
            let Some(link) = self.cres.links.get(n) else {
                return Err(Problem::new(
                    Reason::Unreadable,
                    format!("shape index {n} is past the links"),
                ));
            };
            if link.type_id != TypeId::SHPE.0 {
                return Err(Problem::new(Reason::Unreadable, format!("link {n} isn't a SHPE")));
            }
            let Some((shpe_key, data)) = fetch(index, &self.cres_key, TypeId::SHPE, link)? else {
                return Err(Problem::new(
                    Reason::MissingShpe,
                    format!("SHPE {:08X}/{:08X} is not loaded", link.group, link.instance),
                ));
            };
            let rcol = Rcol::parse(&data).map_err(|e| Problem::new(Reason::Unreadable, format!("{shpe_key} {e}")))?;
            let Some(shape) = rcol.shape().cloned() else {
                return Err(Problem::new(Reason::Unreadable, format!("{shpe_key} has no shape")));
            };
            let item = pick_item(&shape, lod)
                .ok_or_else(|| Problem::new(Reason::Unreadable, format!("{shpe_key} has no item")))?;
            let Some(gmnd_name) = shape.items[item].gmnd.clone() else {
                return Err(Problem::new(
                    Reason::Unreadable,
                    format!("{shpe_key} is of a version that names no GMND"),
                ));
            };
            let near = shpe_key.group.clone();
            let Some((gmnd_key, data)) = by_name(index, TypeId::GMND, &near, &gmnd_name)? else {
                return Err(Problem::new(Reason::MissingGmnd, format!("{gmnd_name} is not loaded")));
            };
            let gmnd = Rcol::parse(&data).map_err(|e| Problem::new(Reason::Unreadable, format!("{gmnd_key} {e}")))?;
            let Some(link) = gmnd.links.iter().find(|l| l.type_id == TypeId::GMDC.0) else {
                return Err(Problem::new(Reason::MissingGmdc, format!("{gmnd_key} links no GMDC")));
            };
            let Some((gmdc_key, data)) = fetch(index, &gmnd_key, TypeId::GMDC, link)? else {
                return Err(Problem::new(
                    Reason::MissingGmdc,
                    format!(
                        "GMDC {:08X}/{:08X} linked by {gmnd_key} is not loaded",
                        link.group, link.instance
                    ),
                ));
            };
            let gmdc = Rcol::parse(&data).map_err(|e| Problem::new(Reason::Unreadable, format!("{gmdc_key} {e}")))?;
            if gmdc.gmdc().is_none() {
                return Err(Problem::new(Reason::Unreadable, format!("{gmdc_key} has no mesh")));
            }
            self.shapes.insert(
                n,
                ShapeData {
                    shpe_key,
                    shape,
                    gmnd_key,
                    gmnd,
                    gmdc_key,
                    gmdc,
                },
            );
        }
        Ok(())
    }

    /// The names of the other models whose materials the geometry borrows.
    pub fn borrowed(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for s in self.shapes.values() {
            for item in s.gmnd.extension_items("tsMaterialsMeshName") {
                let name = match &item.value {
                    Value::Text(t) if !t.trim().is_empty() => t.trim(),
                    _ => item.name.trim(),
                };
                if !name.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(name)) {
                    out.push(name.to_owned());
                }
            }
        }
        out
    }

    /// Master subset to slave subsets (`tsDesignModeSlaveSubsets`).
    fn slaves(&self) -> Vec<(String, Vec<String>)> {
        let mut out = Vec::new();
        for s in self.shapes.values() {
            for item in s.gmnd.extension_items("tsDesignModeSlaveSubsets") {
                if let Value::Text(t) = &item.value {
                    let slaves: Vec<String> = t
                        .split(',')
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect();
                    out.push((item.name.trim().to_owned(), slaves));
                }
            }
        }
        out
    }

    /// The subsets that colour options can change (`tsDesignModeEnabled`).
    fn recolourable(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for s in self.shapes.values() {
            for item in s.gmnd.extension_items("tsDesignModeEnabled") {
                if !out.iter().any(|o| o.eq_ignore_ascii_case(&item.name)) {
                    out.push(item.name.clone());
                }
            }
        }
        out
    }
}

/// The other models an object's geometry borrows materials from, for its OBJD `key`.
pub fn borrowed_models(index: &Index, key: &str) -> Vec<String> {
    Chain::load(index, key, 1, 0).map(|c| c.borrowed()).unwrap_or_default()
}

// Materials ---------------------------------------------------------------------------------

struct Material {
    key: Option<KeyQuery>,
    txmt: Option<Txmt>,
}

struct TextureInfo {
    key: KeyQuery,
    name: String,
    width: u32,
    height: u32,
    format: u32,
    images: usize,
    /// The content hash, in the URLs so that a changed texture is another URL.
    version: String,
}

/// Resolves materials and textures by name once per build.
struct Resolver<'a> {
    index: &'a Index,
    materials: HashMap<String, Material>,
    textures: HashMap<String, Option<TextureInfo>>,
}

impl<'a> Resolver<'a> {
    fn material(&mut self, near: &GroupQuery, name: &str) -> Result<&Material> {
        let full = format!("{name}_txmt");
        let id = full.to_ascii_lowercase();
        if !self.materials.contains_key(&id) {
            let found = by_name(self.index, TypeId::TXMT, near, &full)?;
            let m = match found {
                Some((key, data)) => Material {
                    key: Some(key),
                    txmt: Txmt::parse(&data).ok(),
                },
                None => Material { key: None, txmt: None },
            };
            self.materials.insert(id.clone(), m);
        }
        Ok(&self.materials[&id])
    }

    fn texture(&mut self, near: &GroupQuery, name: &str) -> Result<Option<&TextureInfo>> {
        let full = format!("{name}_txtr");
        let id = full.to_ascii_lowercase();
        if !self.textures.contains_key(&id) {
            let info = match by_name(self.index, TypeId::TXTR, near, &full)? {
                Some((key, data)) => Txtr::parse(&data).ok().map(|t| TextureInfo {
                    key,
                    name: t.name.clone(),
                    width: t.width,
                    height: t.height,
                    format: t.format,
                    images: t.textures.len(),
                    version: format!("{:016x}", xxhash_rust::xxh3::xxh3_64(&data)),
                }),
                None => None,
            };
            self.textures.insert(id.clone(), info);
        }
        Ok(self.textures[&id].as_ref())
    }
}

fn property<'a>(m: &'a Txmt, name: &str) -> Option<&'a str> {
    m.property(name).map(str::trim)
}

fn number(m: &Txmt, name: &str) -> f32 {
    property(m, name)
        .and_then(|v| v.split(',').next())
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0.0)
}

fn flag(m: &Txmt, name: &str) -> bool {
    property(m, name).is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1")
}

/// The URL path of an image of a texture.
fn image_url(t: &TextureInfo, extra: &str) -> String {
    format!("/api/image?key={}&v={}{extra}", t.key, t.version)
}

/// A texture reference for the glTF material: URLs the viewer fetches itself.
fn texture_json(t: &TextureInfo, property: &str) -> Json {
    let normal = property.eq_ignore_ascii_case("stdMatNormalMapTextureName") && matches!(t.format, 6 | 7);
    // The image route reads `normal` as a boolean, which takes `true`, not `1`.
    let normal = if normal { "&normal=true" } else { "" };
    let dxt = matches!(t.format, 4 | 5 | 8);
    let mut out = json!({
        "key": t.key.to_string(),
        "name": t.name,
        "width": t.width,
        "height": t.height,
        "format": txtr::format_name(t.format),
    });
    if t.images == 6 {
        out["faces"] = (0..6)
            .map(|f| Json::String(image_url(t, &format!("&face={f}{normal}"))))
            .collect();
        if dxt {
            out["ktxFaces"] = (0..6)
                .map(|f| Json::String(image_url(t, &format!("&face={f}&fmt=ktx"))))
                .collect();
        }
    } else {
        out["url"] = Json::String(image_url(t, normal));
        if dxt {
            out["ktx"] = Json::String(image_url(t, "&fmt=ktx"));
        }
    }
    if !normal.is_empty() {
        out["normalMap"] = Json::Bool(true);
    }
    out
}

// Geometry ----------------------------------------------------------------------------------

/// A vertex stream's attributes, de-aliased.
struct Stream {
    positions: Vec<f32>,
    normals: Option<Vec<f32>>,
    uvs: [Option<Vec<f32>>; 2],
}

fn stream(gmdc: &Gmdc, link: &StreamLink) -> Result<Stream> {
    let bad = |m: String| Problem::new(Reason::BadGeometry, m);
    let count = usize::try_from(link.size).map_err(|_| bad("a negative stream size".into()))?;
    let mut out = Stream {
        positions: Vec::new(),
        normals: None,
        uvs: [None, None],
    };
    for (n, &ei) in link.elements.iter().enumerate() {
        let element = usize::try_from(ei)
            .ok()
            .and_then(|i| gmdc.elements.get(i))
            .ok_or_else(|| bad(format!("a link names element {ei}, past the list")))?;
        let (components, slot) = match (element.identity, element.repeat) {
            (identity::VERTEX, _) if out.positions.is_empty() => (3, 0),
            (identity::NORMAL, _) if out.normals.is_none() => (3, 1),
            (identity::UV, 0) if out.uvs[0].is_none() => (2, 2),
            (identity::UV, 1) if out.uvs[1].is_none() => (2, 3),
            _ => continue,
        };
        if element.components() != Some(components) {
            return Err(bad(format!(
                "element {ei} has {} floats per value",
                element.block_format
            )));
        }
        let data = element.floats();
        let alias = (n < 3 && !link.aliases[n].is_empty()).then(|| &link.aliases[n]);
        let mut values = Vec::with_capacity(count * components);
        for i in 0..count {
            let at = match alias {
                Some(a) => usize::try_from(
                    *a.get(i)
                        .ok_or_else(|| bad("an alias list shorter than its stream".into()))?,
                )
                .map_err(|_| bad("a negative alias".into()))?,
                None => i,
            };
            let Some(v) = data.get(at * components..(at + 1) * components) else {
                return Err(bad(format!(
                    "element {ei} is shorter than its stream ({at} of {})",
                    data.len() / components
                )));
            };
            values.extend_from_slice(v);
        }
        match slot {
            0 => out.positions = values,
            1 => out.normals = Some(values),
            s => out.uvs[s - 2] = Some(values),
        }
    }
    if out.positions.is_empty() {
        return Err(bad("a stream without positions".into()));
    }
    Ok(out)
}

/// How many triangles wind counterclockwise as seen from the side their vertex normals point
/// to, and how many were measured; `None` without normals.
pub fn winding_agreement(positions: &[f32], normals: &[f32], faces: &[u32]) -> (usize, usize) {
    let p = |i: u32| {
        let i = i as usize * 3;
        [positions[i], positions[i + 1], positions[i + 2]]
    };
    let n = |i: u32| {
        let i = i as usize * 3;
        [normals[i], normals[i + 1], normals[i + 2]]
    };
    let (mut agree, mut total) = (0, 0);
    for t in faces.as_chunks::<3>().0 {
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let cross = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let sum: [f32; 3] = std::array::from_fn(|k| n(t[0])[k] + n(t[1])[k] + n(t[2])[k]);
        let d = cross[0] * sum[0] + cross[1] * sum[1] + cross[2] * sum[2];
        if d != 0.0 {
            total += 1;
            agree += usize::from(d > 0.0);
        }
    }
    (agree, total)
}

// Building ----------------------------------------------------------------------------------

struct NodeOut {
    name: String,
    translation: [f32; 3],
    rotation: [f32; 4],
    children: Vec<usize>,
    mesh: Option<usize>,
    joint: Option<i32>,
}

/// A stream's positions and normals.
type Raw = (Vec<f32>, Option<Vec<f32>>);

/// The accessors of a stream: position, normal, uv0 and uv1.
type Accessors = (usize, Option<usize>, Option<usize>, Option<usize>);

struct Builder<'a> {
    chain: &'a Chain,
    resolver: Resolver<'a>,
    buffer: Buffer,
    materials: Vec<Json>,
    meshes: Vec<Json>,
    nodes: Vec<NodeOut>,
    /// Accessors of each (shape, link): position, normal, uv0, uv1.
    streams: HashMap<(usize, usize), Accessors>,
    /// Material overrides: lower-case subset to material name.
    swaps: HashMap<String, String>,
    shapes: Vec<api::ModelShape>,
    done: HashSet<usize>,
    /// The streams as measured, to check the winding.
    raw: HashMap<(usize, usize), Raw>,
    measures: Measures,
}

fn quaternion(q: [f32; 4]) -> [f32; 4] {
    let len = q.iter().map(|x| x * x).sum::<f32>().sqrt();
    if len < 1e-6 || !len.is_finite() {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        q.map(|x| x / len)
    }
}

impl<'a> Builder<'a> {
    fn node(&mut self, block: usize, depth: usize, seen: &mut HashSet<usize>) -> Result<Option<usize>> {
        if depth > 64 || !seen.insert(block) {
            return Ok(None);
        }
        let cres = &self.chain.cres;
        let (name, t, r, joint, children, shapes): (String, [f32; 3], [f32; 4], i32, Vec<usize>, Vec<i32>) =
            match cres.blocks.get(block) {
                Some(Block::ResourceNode(n)) => (
                    self.chain.model.clone(),
                    [0.0; 3],
                    [0.0, 0.0, 0.0, 1.0],
                    NO_JOINT,
                    n.children
                        .iter()
                        .filter_map(|&(_, v)| {
                            let hi = ((v >> 24) & 0xFF) as usize;
                            let lo = usize::try_from(v).ok();
                            [Some(hi), lo].into_iter().flatten().find(|&i| i < cres.blocks.len())
                        })
                        .collect(),
                    Vec::new(),
                ),
                Some(Block::TransformNode(n)) => (
                    n.ogn.name.clone().unwrap_or_default(),
                    n.translation,
                    n.rotation,
                    n.joint,
                    child_blocks(&n.children),
                    Vec::new(),
                ),
                Some(Block::ShapeRefNode(n)) => (
                    n.transform.ogn.name.clone().unwrap_or_else(|| n.name.clone()),
                    n.transform.translation,
                    n.transform.rotation,
                    n.transform.joint,
                    child_blocks(&n.transform.children),
                    n.shapes.iter().map(|&(_, i)| i).collect(),
                ),
                Some(Block::LightRefNode(n)) => (
                    n.transform.ogn.name.clone().unwrap_or_default(),
                    n.transform.translation,
                    n.transform.rotation,
                    n.transform.joint,
                    child_blocks(&n.transform.children),
                    Vec::new(),
                ),
                Some(Block::ViewerRefNode(n)) => (
                    n.head.transform.ogn.name.clone().unwrap_or_default(),
                    n.head.transform.translation,
                    n.head.transform.rotation,
                    n.head.transform.joint,
                    child_blocks(&n.head.transform.children),
                    Vec::new(),
                ),
                Some(Block::ViewerRefNodeRecursive(n)) => (
                    n.head.transform.ogn.name.clone().unwrap_or_default(),
                    n.head.transform.translation,
                    n.head.transform.rotation,
                    n.head.transform.joint,
                    child_blocks(&n.head.transform.children),
                    Vec::new(),
                ),
                _ => return Ok(None),
            };
        let index = self.nodes.len();
        self.nodes.push(NodeOut {
            name: name.clone(),
            translation: t,
            rotation: quaternion(r),
            children: Vec::new(),
            mesh: None,
            joint: (joint != NO_JOINT).then_some(joint),
        });
        let mesh = self.mesh(&name, &shapes)?;
        self.nodes[index].mesh = mesh;
        for c in children {
            if let Some(child) = self.node(c, depth + 1, seen)? {
                self.nodes[index].children.push(child);
            }
        }
        Ok(Some(index))
    }

    /// One mesh with the primitives of every shape a node places.
    fn mesh(&mut self, node: &str, shapes: &[i32]) -> Result<Option<usize>> {
        let mut primitives = Vec::new();
        for &s in shapes {
            let Ok(s) = usize::try_from(s) else { continue };
            primitives.extend(self.shape(node, s)?);
        }
        if primitives.is_empty() {
            return Ok(None);
        }
        self.meshes.push(json!({ "name": node, "primitives": primitives }));
        Ok(Some(self.meshes.len() - 1))
    }

    fn shape(&mut self, node: &str, s: usize) -> Result<Vec<Json>> {
        let chain = self.chain;
        let Some(data) = chain.shapes.get(&s) else {
            return Ok(Vec::new());
        };
        let gmdc = data.gmdc.gmdc().expect("checked when loading");
        let near = data.shpe_key.group.clone();
        let mut primitives = Vec::new();
        let mut subsets = Vec::new();
        let first_time = self.done.insert(s);
        for (gi, group) in gmdc.groups.iter().enumerate() {
            if group.faces.len() < 3 {
                continue;
            }
            let link = usize::try_from(group.link)
                .ok()
                .and_then(|l| gmdc.links.get(l).map(|k| (l, k)))
                .ok_or_else(|| {
                    Problem::new(
                        Reason::BadGeometry,
                        format!("group {} names link {}", group.name, group.link),
                    )
                })?;
            let acc = self.accessors(s, link.0, gmdc, link.1)?;
            let faces: Vec<u32> = group.faces.iter().map(|&f| gmdc.index(f)).collect();
            let count = link.1.size.max(0) as u32;
            if let Some(&bad) = faces.iter().find(|&&f| f >= count) {
                return Err(Problem::new(
                    Reason::BadGeometry,
                    format!("group {} has face index {bad} past its {count} vertices", group.name),
                ));
            }
            if first_time && let Some((p, Some(n))) = self.raw.get(&(s, link.0)) {
                let (agree, total) = winding_agreement(p, n, &faces);
                if total > 0 {
                    let m = &mut self.measures;
                    m.winding_agree += agree;
                    m.winding_total += total;
                    m.groups_measured += 1;
                    m.groups_clockwise += usize::from(agree * 2 < total);
                    m.groups_mixed += usize::from(agree != 0 && agree != total);
                }
            }
            let indices = self.buffer.indices(&faces);
            let mut attributes = Map::new();
            attributes.insert("POSITION".into(), json!(acc.0));
            if let Some(n) = acc.1 {
                attributes.insert("NORMAL".into(), json!(n));
            }
            if let Some(t) = acc.2 {
                attributes.insert("TEXCOORD_0".into(), json!(t));
            }
            if let Some(t) = acc.3 {
                attributes.insert("TEXCOORD_1".into(), json!(t));
            }
            let (material, subset) = self.material(data, &near, group, gi, faces.len() / 3, count)?;
            if first_time {
                subsets.push(subset);
            }
            primitives.push(json!({
                "attributes": attributes,
                "indices": indices,
                "material": material,
                "mode": 4,
            }));
        }
        if first_time {
            self.shapes.push(api::ModelShape {
                node: node.to_owned(),
                shpe: data.shpe_key.to_string(),
                gmnd: data.gmnd_key.to_string(),
                gmdc: data.gmdc_key.to_string(),
                subsets,
            });
        }
        Ok(primitives)
    }

    fn accessors(&mut self, shape: usize, link_index: usize, gmdc: &Gmdc, link: &StreamLink) -> Result<Accessors> {
        if let Some(a) = self.streams.get(&(shape, link_index)) {
            return Ok(*a);
        }
        let s = stream(gmdc, link)?;
        let a = (
            self.buffer.floats(&s.positions, 3),
            s.normals.as_ref().map(|n| self.buffer.floats(n, 3)),
            s.uvs[0].as_ref().map(|n| self.buffer.floats(n, 2)),
            s.uvs[1].as_ref().map(|n| self.buffer.floats(n, 2)),
        );
        self.streams.insert((shape, link_index), a);
        self.raw.insert((shape, link_index), (s.positions, s.normals));
        Ok(a)
    }

    /// The glTF material of a group, and its summary.
    fn material(
        &mut self,
        data: &ShapeData,
        near: &GroupQuery,
        group: &Group,
        group_index: usize,
        triangles: usize,
        vertices: u32,
    ) -> Result<(usize, api::ModelSubset)> {
        let part = data
            .shape
            .parts
            .iter()
            .find(|p| p.subset.eq_ignore_ascii_case(&group.name));
        let mut material_name = part.map(|p| p.material.clone()).unwrap_or_default();
        let mut recoloured = false;
        if let Some(swapped) = self.swaps.get(&group.name.to_ascii_lowercase()) {
            material_name = swapped.clone();
            recoloured = true;
        }
        let (key, txmt, kind) = if material_name.is_empty() {
            (None, None, String::new())
        } else {
            let m = self.resolver.material(near, &material_name)?;
            (
                m.key.clone(),
                m.txmt.clone(),
                m.txmt.as_ref().map(|t| t.kind.clone()).unwrap_or_default(),
            )
        };
        let hidden = kind.eq_ignore_ascii_case("Null");
        let shadow_kind = shadow_kind(&group.name, &material_name);
        let shadow = shadow_kind.is_some();
        let helper = helper_kind(&group.name, &material_name, hidden, txmt.is_some());
        let mut textures = Vec::new();
        let mut plumb = Map::new();
        plumb.insert("subset".into(), json!(group.name));
        plumb.insert("group".into(), json!(group_index));
        plumb.insert("opacity".into(), json!(group.opacity));
        plumb.insert("shadow".into(), json!(shadow));
        plumb.insert("shadowKind".into(), json!(shadow_kind));
        plumb.insert("hidden".into(), json!(hidden));
        plumb.insert("helper".into(), json!(helper));
        plumb.insert(
            "defaultVisible".into(),
            json!(helper.is_none() && shadow_kind != Some("directional")),
        );
        plumb.insert("recoloured".into(), json!(recoloured));
        plumb.insert("materialName".into(), json!(material_name));
        let mut gltf = json!({
            "name": group.name,
            "pbrMetallicRoughness": { "baseColorFactor": [1.0, 1.0, 1.0, 1.0], "metallicFactor": 0.0, "roughnessFactor": 1.0 },
        });
        if let Some(t) = &txmt {
            let blend = property(t, "stdMatAlphaBlendMode").is_some_and(|m| !m.eq_ignore_ascii_case("none"));
            let order = number(t, "stdMatLayer") * 18.0 + number(t, "stdMatAddLayer") + if blend { 17.0 } else { 0.0 };
            plumb.insert("order".into(), json!(order));
            gltf["alphaMode"] = json!(if blend {
                "BLEND"
            } else if flag(t, "stdMatAlphaTestEnabled") {
                "MASK"
            } else {
                "OPAQUE"
            });
            let cull = property(t, "stdMatCullMode").unwrap_or("cullClockwise");
            plumb.insert("cull".into(), json!(cull));
            if cull.eq_ignore_ascii_case("none") {
                gltf["doubleSided"] = json!(true);
            }
            let mut properties = Map::new();
            let mut refs = Map::new();
            for (name, value) in &t.properties {
                properties.insert(name.clone(), json!(value));
                if !name.to_ascii_lowercase().ends_with("texturename") || value.trim().is_empty() {
                    continue;
                }
                let tex = self.resolver.texture(near, value.trim())?;
                textures.push(api::ModelTexture {
                    property: name.clone(),
                    name: format!("{}_txtr", value.trim()),
                    key: tex.map(|t| t.key.to_string()),
                });
                if let Some(tex) = tex {
                    refs.insert(name.clone(), texture_json(tex, name));
                }
            }
            plumb.insert(
                "txmt".into(),
                json!({
                    "key": key.as_ref().map(ToString::to_string),
                    "type": t.kind,
                    "name": t.name,
                    "properties": properties,
                }),
            );
            plumb.insert("textures".into(), Json::Object(refs));
        } else {
            plumb.insert("order".into(), json!(0));
            plumb.insert("txmt".into(), Json::Null);
            plumb.insert("textures".into(), json!({}));
        }
        gltf["extras"] = json!({ "plumb": plumb });
        self.materials.push(gltf);
        let subset = api::ModelSubset {
            name: group.name.clone(),
            material: material_name,
            txmt: key.map(|k| k.to_string()),
            kind,
            vertices,
            triangles: triangles as u32,
            shadow,
            hidden,
            recoloured,
            helper: helper.map(str::to_owned),
            textures,
        };
        Ok((self.materials.len() - 1, subset))
    }
}

/// What kind of drop shadow a group is, by its name or its material's: `ground`, `wall`, one of
/// the four `directional` wall shadows (hidden until a wall runs along that edge) or `other`.
fn shadow_kind(group: &str, material: &str) -> Option<&'static str> {
    let group = group.to_ascii_lowercase();
    match group.as_str() {
        "groundshadow" => Some("ground"),
        "wallshadow" => Some("wall"),
        "northwallshadow" | "southwallshadow" | "eastwallshadow" | "westwallshadow" => Some("directional"),
        g if g.contains("shadow") => Some("other"),
        // A shadow's material is `<model>_shadows_alpha` or the like; a surface that merely has the word in its
        // name, such as `paintingshadowbox_box_whiteframe`, is not one.
        _ => {
            let m = material.to_ascii_lowercase();
            (m.contains("shadow") && m.ends_with("_alpha")).then_some("other")
        }
    }
}

/// Whether a group is a helper the game never draws as a surface: `null` (a Null material, parts the
/// game shows and hides by state), `bounds` (the reflection volume of a mirror, whose
/// `mirrorboundingboxmaterial` is no TXMT) or `unresolved` (no SHPE part names it, or its TXMT isn't in
/// the install). A viewer hides them by default: drawn as an untextured surface they are an opaque
/// white box or sheet over the object (survey of the Buy mode objects: 48 bounds groups, 126 null, 19
/// unresolved).
fn helper_kind(group: &str, material: &str, null: bool, resolved: bool) -> Option<&'static str> {
    let named = |s: &str| {
        let s = s.to_ascii_lowercase();
        s.contains("boundingbox") || s.contains("bounding_box")
    };
    if null {
        Some("null")
    } else if named(group) || named(material) {
        Some("bounds")
    } else if !resolved {
        Some("unresolved")
    } else {
        None
    }
}

fn child_blocks(children: &[(u16, i32)]) -> Vec<usize> {
    children.iter().filter_map(|&(_, i)| usize::try_from(i).ok()).collect()
}

/// A slave subset's material: the master's with `_<master>_` replaced by `_<slave>_`.
fn slave_material(material: &str, master: &str, slave: &str) -> Option<String> {
    let from = format!("_{}_", master.to_ascii_lowercase());
    let at = material.to_ascii_lowercase().find(&from)?;
    Some(format!(
        "{}_{}_{}",
        &material[..at],
        slave,
        &material[at + from.len()..]
    ))
}

/// The material names a colour option swaps in, by lower-case subset name, with the slaves of
/// design-mode masters following their master (`tsDesignModeSlaveSubsets`).
fn swaps(chain: &Chain, mmats: &[&Mmat]) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    for m in mmats {
        if !m.material.is_empty() && !m.subset.is_empty() {
            out.insert(m.subset.to_ascii_lowercase(), m.material.clone());
        }
    }
    for (master, slaves) in chain.slaves() {
        let Some(material) = out.get(&master.to_ascii_lowercase()).cloned() else {
            continue;
        };
        for slave in slaves {
            if out.contains_key(&slave.to_ascii_lowercase()) {
                continue;
            }
            if let Some(replaced) = slave_material(&material, &master, &slave) {
                out.insert(slave.to_ascii_lowercase(), replaced);
            }
        }
    }
    out
}

/// The camera of the thumbnail CRES a model names with its `thumbnailExtension`, which the game uses in
/// place of its default object thumbnail camera: the translation and rotation of the CRES's viewer node
/// in the model's own space, the camera looking along the rotation of +Y, and its field of view in radians
/// (the float at a fixed place in the node's opaque tail, kept only when it is a plausible angle).
/// RE-confirmed: the camera of "The Tragic Stock-n-Stack Cube" looks at its bounding box's centre, and a
/// 39.9 degree field of view frames it as its seed thumbnail does.
fn thumbnail_camera(index: &Index, chain: &Chain) -> Option<Json> {
    let items = chain.cres.extension_items("thumbnailExtension");
    let item = items.first()?;
    let name = match &item.value {
        Value::Text(t) if !t.trim().is_empty() => t.trim(),
        _ => item.name.trim(),
    };
    let cres_name = if name.to_ascii_lowercase().ends_with("_cres") {
        name.to_owned()
    } else {
        format!("{name}_cres")
    };
    let near = GroupQuery::Group(SCENEGRAPH_GROUP);
    let (key, data) = by_name(index, TypeId::CRES, &near, &cres_name).ok()??;
    let rcol = Rcol::parse(&data).ok()?;
    let node = rcol.blocks.iter().find_map(|b| match b {
        Block::ViewerRefNode(n) => Some(n),
        _ => None,
    })?;
    let t = &node.head.transform;
    // Versions 13 and 14: near, far and three more floats, then the field of view, 60 bytes before the end.
    let fov = if node.tail.len() >= 64 {
        let at = node.tail.len() - 60;
        let f = f32::from_le_bytes([node.tail[at], node.tail[at + 1], node.tail[at + 2], node.tail[at + 3]]);
        (0.05..3.0).contains(&f).then_some(f)
    } else {
        None
    };
    Some(json!({
        "cres": key.to_string(),
        "node": t.ogn.name,
        "translation": t.translation,
        "rotation": t.rotation,
        "fov": fov,
    }))
}

/// Resolves a request and writes its glTF.
pub fn build(index: &Index, mmats: &At<ByObject>, request: &Request) -> Result<Model> {
    let chain = Chain::load(index, request.key, request.model, request.lod)?;
    let borrowed = chain.borrowed();
    let mut swap = HashMap::new();
    if let Some(family) = request.colour {
        let Some(guid) = chain.guid else {
            return Err(Problem::new(
                Reason::BadRequest,
                "colour options belong to objects, not bare models",
            ));
        };
        let all = mmats.get(|| crate::colours::scan(index))?;
        let options: Vec<&Mmat> = all
            .of_object(guid, &borrowed)
            .into_iter()
            .filter(|m| m.family.eq_ignore_ascii_case(family))
            .collect();
        if options.is_empty() {
            return Err(Problem::new(
                Reason::BadRequest,
                format!("{} has no colour option {family}", request.key),
            ));
        }
        swap = swaps(&chain, &crate::colours::preview_variants(&options));
    }
    let mut b = Builder {
        chain: &chain,
        resolver: Resolver {
            index,
            materials: HashMap::new(),
            textures: HashMap::new(),
        },
        buffer: Buffer::default(),
        materials: Vec::new(),
        meshes: Vec::new(),
        nodes: Vec::new(),
        streams: HashMap::new(),
        swaps: swap,
        shapes: Vec::new(),
        done: HashSet::new(),
        raw: HashMap::new(),
        measures: Measures::default(),
    };
    let root = b.node(0, 0, &mut HashSet::new())?;
    let Some(root) = root else {
        return Err(Problem::new(
            Reason::Unreadable,
            format!("{} has no root node", chain.cres_key),
        ));
    };
    let nodes: Vec<Json> = b
        .nodes
        .iter()
        .map(|n| {
            let mut node = json!({ "name": n.name });
            if n.translation != [0.0; 3] {
                node["translation"] = json!(n.translation);
            }
            if n.rotation != [0.0, 0.0, 0.0, 1.0] {
                node["rotation"] = json!(n.rotation);
            }
            if !n.children.is_empty() {
                node["children"] = json!(n.children);
            }
            if let Some(m) = n.mesh {
                node["mesh"] = json!(m);
            }
            if let Some(j) = n.joint {
                node["extras"] = json!({ "plumb": { "joint": j } });
            }
            node
        })
        .collect();
    let colour = request.colour.map(str::to_owned);
    let mut asset = json!({ "version": "2.0", "generator": "plumb" });
    asset["extras"] = json!({
        "plumb": {
            "model": chain.model,
            "cres": chain.cres_key.to_string(),
            "key": request.key,
            "guid": chain.guid,
            "models": chain.models,
            "modelIndex": chain.model_index,
            "lod": request.lod,
            "thumbnailCamera": thumbnail_camera(index, &chain),
            "colour": colour,
            "borrowed": borrowed,
            "recolourable": chain.recolourable(),
            "space": "game: right-handed, Z-up, 1 unit = 1 tile, no axis conversion",
            "uv": "Direct3D: v grows downward; do not flip",
        }
    });
    let root_json = json!({
        "asset": asset,
        "scene": 0,
        "scenes": [{ "name": chain.model, "nodes": [root] }],
        "nodes": nodes,
        "meshes": b.meshes,
        "materials": b.materials,
    });
    let node_count = b.nodes.len() as u32;
    let shapes = std::mem::take(&mut b.shapes);
    fn has_mesh(nodes: &[NodeOut], i: usize) -> bool {
        nodes[i].mesh.is_some() || nodes[i].children.iter().any(|&c| has_mesh(nodes, c))
    }
    for i in 0..b.nodes.len() {
        let n = &b.nodes[i];
        if n.rotation != [0.0, 0.0, 0.0, 1.0] && has_mesh(&b.nodes, i) {
            b.measures.rotated_nodes += 1;
            b.measures.rotated_translated_nodes += usize::from(n.translation != [0.0; 3]);
        }
    }
    for subset in shapes.iter().flat_map(|s| &s.subsets) {
        b.measures.groups_without_material += usize::from(subset.txmt.is_none());
        b.measures.textures += subset.textures.len();
        b.measures.textures_missing += subset.textures.iter().filter(|t| t.key.is_none()).count();
    }
    let glb = b.buffer.finish(root_json);
    let etag = format!("{:032x}", xxhash_rust::xxh3::xxh3_128(&glb));
    let info = api::ModelInfo {
        model: chain.model.clone(),
        cres: chain.cres_key.to_string(),
        guid: chain.guid,
        models: chain.models.clone(),
        model_index: chain.model_index as u32,
        lod: request.lod,
        colour,
        borrowed,
        nodes: node_count,
        shapes,
        etag,
        glb_bytes: glb.len() as u32,
    };
    Ok(Model {
        info,
        glb,
        measures: b.measures,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_item_of_a_level() {
        use plumb_resources::scenegraph::{Ogn, Sgres, ShapeItem};
        let item = |lod| ShapeItem {
            lod,
            flag: 1,
            old: None,
            gmnd: Some(format!("m{lod}_gmnd")),
        };
        let shape = |items: Vec<ShapeItem>| Shape {
            version: 8,
            resource: Sgres {
                version: 2,
                name: "s".into(),
            },
            referent_version: 1,
            ogn: Ogn {
                version: 3,
                items: vec![],
                name: None,
            },
            lods: vec![],
            items,
            parts: vec![],
        };
        assert_eq!(pick_item(&shape(vec![item(90)]), 0), Some(0));
        assert_eq!(pick_item(&shape(vec![item(90), item(0)]), 0), Some(1));
        assert_eq!(pick_item(&shape(vec![item(0), item(90)]), 90), Some(1));
        assert_eq!(pick_item(&shape(vec![item(0), item(90)]), 45), Some(0));
        assert_eq!(pick_item(&shape(vec![]), 0), None);
    }

    #[test]
    fn shadows_are_told_by_name_then_material() {
        assert_eq!(shadow_kind("groundShadow", "m"), Some("ground"));
        assert_eq!(shadow_kind("eastwallshadow", "m"), Some("directional"));
        assert_eq!(shadow_kind("wallshadow", "m"), Some("wall"));
        assert_eq!(shadow_kind("glow", "lamp_shadows_alpha"), Some("other"));
        assert_eq!(shadow_kind("fabric", "sofa_fabric"), None);
    }

    #[test]
    fn slaves_follow_their_master_material() {
        assert_eq!(
            slave_material("sofa_Seat_blue", "seat", "cushion").as_deref(),
            Some("sofa_cushion_blue")
        );
        assert_eq!(slave_material("sofa_arm_blue", "seat", "cushion"), None);
    }

    #[test]
    fn helper_groups_are_not_surfaces_a_viewer_draws() {
        // Null materials, a mirror's bounding box (whose material is no TXMT) and groups without a material.
        assert_eq!(helper_kind("x", "x_null", true, true), Some("null"));
        assert_eq!(
            helper_kind("subset0", "mirrorboundingboxmaterial", false, false),
            Some("bounds")
        );
        assert_eq!(helper_kind("unknown", "", false, false), Some("unresolved"));
        assert_eq!(
            helper_kind("glowsphere", "bulb_glowsphere", false, false),
            Some("unresolved")
        );
        assert_eq!(helper_kind("seat", "sofa_seat", false, true), None);
    }

    #[test]
    fn shadows_are_found_by_their_group_or_an_alpha_shadow_material() {
        assert_eq!(shadow_kind("groundshadow", "m"), Some("ground"));
        assert_eq!(shadow_kind("southwallshadow", "m"), Some("directional"));
        assert_eq!(shadow_kind("gshadow", "m"), Some("other"));
        assert_eq!(shadow_kind("shadows", "mirror_shadows_alpha"), Some("other"));
        assert_eq!(shadow_kind("quad", "mirror_shadows_alpha"), Some("other"));
        // A surface that has the word in its material name is not a shadow.
        assert_eq!(shadow_kind("box", "paintingshadowbox_box_whiteframe"), None);
    }

    #[test]
    fn winding_agrees_with_the_normals_it_was_measured_against() {
        let positions = [0., 0., 0., 1., 0., 0., 0., 1., 0.];
        let up = [0., 0., 1., 0., 0., 1., 0., 0., 1.];
        assert_eq!(winding_agreement(&positions, &up, &[0, 1, 2]), (1, 1));
        assert_eq!(winding_agreement(&positions, &up, &[0, 2, 1]), (0, 1));
    }
}
