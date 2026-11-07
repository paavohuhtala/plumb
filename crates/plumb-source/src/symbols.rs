//! `.sasm` names from a set of resources: attribute labels (STR# 0x100), constant tables (BCON
//! with TRCN labels), tree names, the string tables primitives refer to, parameter and local
//! names (TPRP) and object names by GUID.
//!
//! The resources are a package or a source tree being built, optionally layered over a base
//! such as the game's `objects.package`: a key the top set holds replaces the base's, and a
//! group's names are those of both sets.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::bin::filename_text;
use plumb_resources::tprp::TprpBody;
use plumb_resources::trcn::TrcnBody;
use plumb_resources::{Bcon, Glob, Objd, StrTable, Tprp, Trcn};
use simantics_asm::{Frame, Layer, Scope, Symbols, Table};

/// Group of the global BHAVs in `objects.package`.
pub use plumb_core::GLOBAL_GROUP;
const ENGLISH: u8 = 1;
/// Attribute labels.
const ATTR_LABELS: u32 = 0x100;

/// String tables primitives refer to: animation tables, object animations, dialog strings and
/// tree names.
fn is_referenced_strings(instance: u32) -> bool {
    matches!(instance, 0x80..=0x9F | 0x12D | 0x12F)
}

/// Resources names are read from.
pub trait Resources: Sync {
    fn keys(&self) -> Vec<ResourceKey>;
    /// The decompressed contents, or `None` if they are missing or unreadable.
    fn get(&self, key: &ResourceKey) -> Option<Cow<'_, [u8]>>;
    /// The first `len` bytes of the contents, or all of them if there are fewer: what names
    /// are read from, which a package decompresses no further than it must.
    fn prefix(&self, key: &ResourceKey, len: usize) -> Option<Cow<'_, [u8]>> {
        Some(match self.get(key)? {
            Cow::Borrowed(d) => Cow::Borrowed(&d[..d.len().min(len)]),
            Cow::Owned(mut d) => {
                d.truncate(len);
                Cow::Owned(d)
            }
        })
    }
    /// A BHAV's name, which a source tree knows before its trees are assembled.
    fn tree_name(&self, key: &ResourceKey) -> Option<String> {
        tree_name(self.prefix(key, 64)?.get(..64)?)
    }
}

/// The name a BHAV's filename gives, if it survives quoting in `.sasm`: the bytes up to the
/// first NUL, printable and not empty.
pub fn tree_name(filename: &[u8]) -> Option<String> {
    let name = &filename[..filename.iter().position(|&b| b == 0).unwrap_or(filename.len())];
    (!name.is_empty() && name.iter().all(|b| (0x20..0x7F).contains(b)))
        .then(|| String::from_utf8_lossy(name).into_owned())
}

impl Resources for Package {
    fn keys(&self) -> Vec<ResourceKey> {
        self.entries.iter().map(|e| e.key).collect()
    }

    fn get(&self, key: &ResourceKey) -> Option<Cow<'_, [u8]>> {
        self.read(self.find(key)?).ok()
    }

    fn prefix(&self, key: &ResourceKey, len: usize) -> Option<Cow<'_, [u8]>> {
        self.read_prefix(self.find(key)?, len).ok()
    }
}

pub struct PackageSymbols<'a> {
    resources: &'a dyn Resources,
    base: Option<&'a PackageSymbols<'a>>,
    keys: HashSet<ResourceKey>,
    by_group: HashMap<u32, Vec<ResourceKey>>,
    /// Object group → its semi-global's group.
    semiglobals: HashMap<u32, u32>,
    /// Semi-global group → its name, from the GLOBs that link to it.
    semiglobal_names: HashMap<u32, String>,
    objects: Arc<BTreeMap<u32, String>>,
    /// GUID → the key of the first OBJD defining it.
    object_keys: Arc<BTreeMap<u32, ResourceKey>>,
    layers: Mutex<HashMap<u32, Arc<Layer>>>,
}

impl<'a> PackageSymbols<'a> {
    pub fn new(resources: &'a dyn Resources) -> Self {
        Self::layered(resources, None)
    }

    /// Names from `resources` over those of `base`.
    pub fn layered(resources: &'a dyn Resources, base: Option<&'a PackageSymbols<'a>>) -> Self {
        let keys = resources.keys();
        let mut by_group: HashMap<u32, Vec<ResourceKey>> = HashMap::new();
        for &k in &keys {
            by_group.entry(k.group).or_default().push(k);
        }
        let mut semiglobals = base.map(|b| b.semiglobals.clone()).unwrap_or_default();
        let mut semiglobal_names = base.map(|b| b.semiglobal_names.clone()).unwrap_or_default();
        let mut objects = BTreeMap::new();
        let mut object_keys = BTreeMap::new();
        for k in &keys {
            match k.type_id {
                TypeId::GLOB => {
                    let Some(glob) = resources.get(k).and_then(|d| Glob::parse(&d).ok()) else {
                        continue;
                    };
                    if let (Some(group), Some(name)) = (glob.semiglobal_group(), glob.semiglobal_name()) {
                        semiglobals.insert(k.group, group);
                        semiglobal_names.insert(group, String::from_utf8_lossy(name).trim().to_owned());
                    }
                }
                TypeId::OBJD => {
                    if let Some(objd) = resources.get(k).and_then(|d| Objd::parse(&d).ok()) {
                        objects
                            .entry(objd.guid())
                            .or_insert_with(|| filename_text(&objd.filename));
                        object_keys.entry(objd.guid()).or_insert(*k);
                    }
                }
                _ => {}
            }
        }
        let objects = match base {
            Some(b) if objects.is_empty() => b.objects.clone(),
            Some(b) => {
                let mut all = (*b.objects).clone();
                all.extend(objects);
                Arc::new(all)
            }
            None => Arc::new(objects),
        };
        let object_keys = match base {
            Some(b) if object_keys.is_empty() => b.object_keys.clone(),
            Some(b) => {
                let mut all = (*b.object_keys).clone();
                all.extend(object_keys);
                Arc::new(all)
            }
            None => Arc::new(object_keys),
        };
        Self {
            resources,
            base,
            keys: keys.into_iter().collect(),
            by_group,
            semiglobals,
            semiglobal_names,
            objects,
            object_keys,
            layers: Mutex::default(),
        }
    }

    /// The contents of `key`, from the top set if it holds the key.
    pub fn get(&self, key: &ResourceKey) -> Option<Cow<'_, [u8]>> {
        if self.keys.contains(key) {
            self.resources.get(key)
        } else {
            self.base?.get(key)
        }
    }

    fn find(&self, type_id: TypeId, group: u32, instance: u32) -> Option<Cow<'_, [u8]>> {
        self.get(&ResourceKey::new(type_id, group, instance, 0))
    }

    fn tree_name_of(&self, key: &ResourceKey) -> Option<String> {
        if self.keys.contains(key) {
            self.resources.tree_name(key)
        } else {
            self.base?.tree_name_of(key)
        }
    }

    /// The key of the OBJD defining `guid`: the top set's, else the base's. Of several in one
    /// set, the first it lists.
    pub fn object_key(&self, guid: u32) -> Option<ResourceKey> {
        self.object_keys.get(&guid).copied()
    }

    /// Every key of a group, from both sets.
    pub(crate) fn group_keys(&self, group: u32) -> Vec<ResourceKey> {
        let mut keys = self.base.map(|b| b.group_keys(group)).unwrap_or_default();
        keys.retain(|k| !self.keys.contains(k));
        keys.extend(self.by_group.get(&group).into_iter().flatten());
        keys
    }

    fn has_group(&self, group: u32) -> bool {
        self.by_group.contains_key(&group) || self.base.is_some_and(|b| b.has_group(group))
    }

    pub fn semiglobal_of(&self, group: u32) -> Option<u32> {
        self.semiglobals.get(&group).copied()
    }

    /// Every semi-global group a GLOB links to, with its name.
    pub fn semiglobals(&self) -> Vec<(u32, String)> {
        self.semiglobal_names.iter().map(|(&g, n)| (g, n.clone())).collect()
    }

    /// A group's attribute labels (STR# 0x100), by attribute.
    pub fn attr_labels(&self, group: u32) -> Vec<String> {
        self.strings(group, ATTR_LABELS).unwrap_or_default()
    }

    /// The name of a semi-global group, if a GLOB links to it.
    pub fn semiglobal_name(&self, group: u32) -> Option<&str> {
        self.semiglobal_names.get(&group).map(String::as_str)
    }

    fn strings(&self, group: u32, instance: u32) -> Option<Vec<String>> {
        let table = StrTable::parse(&self.find(TypeId::STR, group, instance)?).ok()?;
        let english: Vec<_> = table.language(ENGLISH).collect();
        let entries = if english.is_empty() {
            table.entries.iter().collect()
        } else {
            english
        };
        Some(
            entries
                .iter()
                .map(|e| String::from_utf8_lossy(&e.value).into_owned())
                .collect(),
        )
    }

    /// The names one group contributes, read once. A group the top set doesn't touch is the
    /// base's, cached there.
    fn layer(&self, group: u32) -> Arc<Layer> {
        if !self.by_group.contains_key(&group)
            && let Some(base) = self.base
        {
            return base.layer(group);
        }
        if let Some(l) = self.layers.lock().unwrap().get(&group) {
            return l.clone();
        }
        let mut layer = Layer::default();
        layer.group = Some(group);
        if let Some(labels) = self.strings(group, ATTR_LABELS) {
            layer.attrs = Table::from_labels(&labels);
        }
        let mut keys = self.group_keys(group);
        keys.sort();
        for key in &keys {
            let instance = key.instance;
            match key.type_id {
                TypeId::BHAV => {
                    if let Some(name) = self.tree_name_of(key) {
                        layer.add_tree(instance as u16, name);
                    }
                }
                TypeId::BCON => {
                    let Some(bcon) = self.get(key).and_then(|d| Bcon::parse(&d).ok()) else {
                        continue;
                    };
                    let labels: Vec<String> = self
                        .find(TypeId::TRCN, group, instance)
                        .and_then(|d| Trcn::parse(&d).ok())
                        .map(|t| match t.body {
                            TrcnBody::Labels(l) => l
                                .items
                                .iter()
                                .map(|i| String::from_utf8_lossy(&i.name).into_owned())
                                .collect(),
                            TrcnBody::Opaque(_) => Vec::new(),
                        })
                        .unwrap_or_default();
                    layer.add_constants(instance as u16, &filename_text(&bcon.filename), &labels);
                    layer.set_constant_values(instance as u16, bcon.values);
                }
                TypeId::STR if is_referenced_strings(instance) => {
                    if let Some(strings) = self.strings(group, instance) {
                        layer.add_strings(instance as u16, strings);
                    }
                }
                _ => {}
            }
        }
        let layer = Arc::new(layer);
        self.layers.lock().unwrap().insert(group, layer.clone());
        layer
    }

    fn symbols(&self, private: Option<u32>, semiglobal: Option<u32>) -> Symbols {
        let global = self.has_group(GLOBAL_GROUP).then_some(GLOBAL_GROUP);
        Symbols {
            layers: [private, semiglobal, global].map(|g| g.map(|g| self.layer(g))),
            objects: Some(self.objects.clone()),
        }
    }

    /// The names for a tree of this set: a private tree runs for its group's object, so all
    /// three scopes resolve; a semi-global or global tree runs for objects not known here, so
    /// only the scopes it belongs to do.
    pub fn for_tree(&self, group: u32, instance: u32) -> Symbols {
        match Scope::of_tree(instance) {
            Some(Scope::Global) => self.symbols(None, None),
            Some(Scope::Semiglobal) => self.symbols(None, Some(self.semiglobal_of(group).unwrap_or(group))),
            _ => self.symbols(Some(group), self.semiglobal_of(group)),
        }
    }

    /// The names for any tree run by the object in `group`.
    pub fn for_object(&self, group: u32) -> Symbols {
        self.symbols(Some(group), self.semiglobal_of(group))
    }

    /// Parameter and local names from the tree's TPRP.
    pub fn frame(&self, group: u32, instance: u32) -> Frame {
        let labels = self
            .find(TypeId::TPRP, group, instance)
            .and_then(|d| Tprp::parse(&d).ok())
            .and_then(|t| match t.body {
                TprpBody::Labels(l) => Some(l),
                TprpBody::Opaque(_) => None,
            });
        let Some(labels) = labels else { return Frame::new() };
        let text =
            |v: &[Vec<u8>]| -> Vec<String> { v.iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect() };
        Frame {
            params: Table::from_labels(&text(&labels.params)),
            locals: Table::from_labels(&text(&labels.locals)),
        }
    }
}
