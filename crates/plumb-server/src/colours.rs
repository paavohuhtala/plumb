//! Colour options: the MMATs that give an object's mesh subsets other materials, grouped into
//! swatches by family. See `docs/research/r5-previews.md#from-object-to-resources`.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use anyhow::{Result, bail};
use plumb_api as api;
use plumb_core::{Package, TypeId};
use plumb_db::Index;
use plumb_resources::Objd;
use plumb_resources::cpf::Cpf;

use crate::workspace::{BadRequest, parse_key};

/// One MMAT: a material for a subset of a model, for an object.
#[derive(Debug, Clone)]
struct Option_ {
    key: String,
    model: String,
    subset: String,
    material: String,
    family: String,
    default: bool,
}

/// Every MMAT by the object GUID it names, scanned once per index generation.
type ByObject = HashMap<u32, Vec<Option_>>;

static SCAN: Mutex<Option<(u64, Arc<ByObject>)>> = Mutex::new(None);

/// A text property, binary or XML (bundles store MMATs as XML property sets).
fn text(cpf: &Cpf, name: &str) -> String {
    cpf.get_text(name)
        .or_else(|| cpf.get_u32(name).map(|v| format!("{v:#010x}")))
        .unwrap_or_default()
}

fn scan(index: &Index, generation: u64) -> Result<Arc<ByObject>> {
    if let Some((g, s)) = SCAN.lock().unwrap().as_ref()
        && *g == generation
    {
        return Ok(s.clone());
    }
    let mut out = ByObject::new();
    let mut packages: HashMap<String, Package> = HashMap::new();
    for c in index.live_of_type(TypeId::MMAT)? {
        if !packages.contains_key(&c.path) {
            let Ok(p) = Package::open_mapped(&c.path) else { continue };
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
        out.entry(guid).or_default().push(Option_ {
            key: key.to_string(),
            model: text(&cpf, "modelName"),
            subset: text(&cpf, "subsetName"),
            material: text(&cpf, "name"),
            family: text(&cpf, "family"),
            default: cpf.get_bool("defaultMaterial").unwrap_or(false),
        });
    }
    let out = Arc::new(out);
    *SCAN.lock().unwrap() = Some((generation, out.clone()));
    Ok(out)
}

/// The colour options of the object whose OBJD is `key`: its MMATs grouped by family, the
/// default swatch first.
pub fn colours(index: &Index, generation: u64, key: &str) -> Result<api::ColourOptions> {
    let query = parse_key(key)?;
    if query.type_id != TypeId::OBJD {
        bail!(BadRequest(format!("{query} is not an object definition")));
    }
    let Some(winner) = index.winner_of(&query)? else {
        bail!(BadRequest(format!("{query} is not loaded")));
    };
    let guid = Objd::parse(&index.contents(&winner)?)?.guid();
    let all = scan(index, generation)?;
    let mut families: BTreeMap<String, Vec<&Option_>> = BTreeMap::new();
    for o in all.get(&guid).into_iter().flatten() {
        families.entry(o.family.clone()).or_default().push(o);
    }
    let mut swatches: Vec<api::Swatch> = families
        .into_iter()
        .map(|(family, options)| -> Result<api::Swatch> {
            Ok(api::Swatch {
                family,
                default: options.iter().any(|o| o.default),
                materials: options
                    .iter()
                    .map(|o| -> Result<api::SwatchMaterial> {
                        let material = format!("{}_txmt", o.material);
                        let found = if o.material.is_empty() {
                            None
                        } else {
                            crate::image::find_named(
                                index,
                                TypeId(0x4959_6978),
                                &plumb_db::GroupQuery::Group(0x1C05_32FA),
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
