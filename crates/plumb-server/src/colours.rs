//! Colour options: the MMATs that give an object's mesh subsets other materials, grouped into
//! swatches by family. See `docs/research/r5-previews.md#from-object-to-resources`.

use std::collections::{BTreeMap, HashMap};

use anyhow::{Result, bail};
use plumb_api as api;
use plumb_core::{Package, TypeId};
use plumb_db::Index;
use plumb_resources::Objd;
use plumb_resources::cpf::Cpf;

use crate::cache::At;
use crate::workspace::{BadRequest, NotFound, parse_key};

/// One MMAT: a material for a subset of a model, for an object.
#[derive(Debug, Clone)]
pub struct Mmat {
    pub(crate) key: String,
    pub(crate) model: String,
    pub(crate) subset: String,
    pub(crate) material: String,
    pub(crate) family: String,
    pub(crate) default: bool,
    /// `materialStateFlags`: bit 0 lit, bit 1 dirty. 0 is the plain state a preview draws.
    pub(crate) state_flags: u32,
}

/// Every MMAT, by the object GUID it names and by the model it names, scanned once per index
/// generation.
#[derive(Default)]
pub struct ByObject {
    by_guid: HashMap<u32, Vec<Mmat>>,
    by_model: HashMap<String, Vec<Mmat>>,
}

/// A model name as MMATs and geometry nodes spell it: lower case, without `_cres`.
fn model_id(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    lower.strip_suffix("_cres").unwrap_or(&lower).to_owned()
}

impl ByObject {
    /// The MMATs of the object with `guid`, and those of the models it borrows materials from.
    pub fn of_object(&self, guid: u32, borrowed: &[String]) -> Vec<&Mmat> {
        let mut seen = std::collections::HashSet::new();
        let own = self.by_guid.get(&guid).into_iter().flatten();
        let lent = borrowed
            .iter()
            .filter_map(|m| self.by_model.get(&model_id(m)))
            .flatten();
        own.chain(lent).filter(|m| seen.insert(m.key.as_str())).collect()
    }
}

/// A text property, binary or XML (bundles store MMATs as XML property sets).
fn text(cpf: &Cpf, name: &str) -> String {
    cpf.get_text(name)
        .or_else(|| cpf.get_u32(name).map(|v| format!("{v:#010x}")))
        .unwrap_or_default()
}

pub(crate) fn scan(index: &Index) -> Result<ByObject> {
    let mut out = ByObject::default();
    let mut packages: HashMap<String, Package> = HashMap::new();
    for c in index.live_of_type(TypeId::MMAT)? {
        if !packages.contains_key(&c.path) {
            let Ok(p) = crate::budget::open(std::path::Path::new(&c.path)) else {
                continue;
            };
            packages.insert(c.path.clone(), p);
        }
        let package = &packages[&c.path];
        let Some(entry) = package.entries.get(c.idx) else {
            continue;
        };
        let Ok(data) = package.read(entry) else { continue };
        let Ok(cpf) = Cpf::parse(&data) else { continue };
        let Some(guid) = cpf.get_u32("objectGUID") else {
            continue;
        };
        let key = index.key_of(TypeId::MMAT, c.scope, c.instance, c.resource)?;
        let mmat = Mmat {
            key: key.to_string(),
            model: text(&cpf, "modelName"),
            subset: text(&cpf, "subsetName"),
            material: text(&cpf, "name"),
            family: text(&cpf, "family"),
            default: cpf.get_bool("defaultMaterial").unwrap_or(false),
            state_flags: cpf.get_u32("materialStateFlags").unwrap_or(0),
        };
        out.by_model
            .entry(model_id(&mmat.model))
            .or_default()
            .push(mmat.clone());
        out.by_guid.entry(guid).or_default().push(mmat);
    }
    Ok(out)
}

/// A swatch's MMATs for a preview: of the state variants of one subset (lit, dirty) the plain one,
/// else the first.
pub(crate) fn preview_variants<'a>(options: &[&'a Mmat]) -> Vec<&'a Mmat> {
    let mut out: Vec<&Mmat> = Vec::new();
    for &o in options {
        match out.iter().position(|p| p.subset.eq_ignore_ascii_case(&o.subset)) {
            Some(at) if o.state_flags == 0 && out[at].state_flags != 0 => out[at] = o,
            Some(_) => {}
            None => out.push(o),
        }
    }
    out
}

/// The colour options of the object whose OBJD is `key`: its MMATs grouped by family, the
/// default swatch first.
pub fn colours(index: &Index, mmats: &At<ByObject>, key: &str) -> Result<api::ColourOptions> {
    let query = parse_key(key)?;
    if query.type_id != TypeId::OBJD {
        bail!(BadRequest(format!("{query} is not an object definition")));
    }
    let Some(winner) = index.winner_of(&query)? else {
        bail!(NotFound(format!("{query} is not loaded")));
    };
    let guid = Objd::parse(&index.contents(&winner)?)?.guid();
    let all = mmats.get(|| scan(index))?;
    let borrowed = crate::model::borrowed_models(index, key);
    let mut families: BTreeMap<String, Vec<&Mmat>> = BTreeMap::new();
    for o in all.of_object(guid, &borrowed) {
        families.entry(o.family.clone()).or_default().push(o);
    }
    let mut swatches: Vec<api::Swatch> = families
        .into_iter()
        .map(|(family, options)| -> Result<api::Swatch> {
            Ok(api::Swatch {
                family,
                default: options.iter().any(|o| o.default),
                materials: preview_variants(&options)
                    .iter()
                    .map(|o| -> Result<api::SwatchMaterial> {
                        let material = format!("{}_txmt", o.material);
                        let found = if o.material.is_empty() {
                            None
                        } else {
                            crate::image::find_named(
                                index,
                                TypeId::TXMT,
                                &plumb_db::GroupQuery::Group(plumb_core::SCENEGRAPH_GROUP),
                                &material,
                                |d| plumb_resources::txmt::Txmt::parse(d).ok().map(|m| m.name),
                            )?
                        };
                        Ok(api::SwatchMaterial {
                            key: o.key.clone(),
                            model: o.model.clone(),
                            subset: o.subset.clone(),
                            material_key: found.map(|(k, _)| k.to_string()),
                            material,
                        })
                    })
                    .collect::<Result<_>>()?,
            })
        })
        .collect::<Result<_>>()?;
    swatches.sort_by_key(|s| !s.default);
    Ok(api::ColourOptions { guid, swatches })
}
