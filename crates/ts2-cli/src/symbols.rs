//! `.sasm` names from a package: attribute labels (STR# 0x100), constant tables (BCON with
//! TRCN labels), tree names, the string tables primitives refer to, parameter and local names
//! (TPRP) and object names by GUID.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use simantics_asm::{Frame, Layer, Scope, Symbols, Table};
use ts2_core::dbpf::Entry;
use ts2_core::{Package, ResourceKey, TypeId};
use ts2_resources::bin::filename_text;
use ts2_resources::tprp::TprpBody;
use ts2_resources::trcn::TrcnBody;
use ts2_resources::{Bcon, Glob, Objd, StrTable, Tprp, Trcn};

/// Group of the global BHAVs in `objects.package`.
pub const GLOBAL_GROUP: u32 = 0x7FD4_6CD0;
const ENGLISH: u8 = 1;
/// Attribute labels.
const ATTR_LABELS: u32 = 0x100;

/// String tables primitives refer to: animation tables, object animations, dialog strings and
/// tree names.
fn is_referenced_strings(instance: u32) -> bool {
    matches!(instance, 0x80..=0x9F | 0x12D | 0x12F)
}

pub struct PackageSymbols<'a> {
    package: &'a Package,
    entries: HashMap<ResourceKey, &'a Entry>,
    by_group: HashMap<u32, Vec<&'a Entry>>,
    /// Object group → its semi-global's group.
    semiglobals: HashMap<u32, u32>,
    objects: Arc<BTreeMap<u32, String>>,
    layers: RefCell<HashMap<u32, Arc<Layer>>>,
}

impl<'a> PackageSymbols<'a> {
    pub fn new(package: &'a Package) -> Self {
        let mut by_group: HashMap<u32, Vec<&Entry>> = HashMap::new();
        for e in &package.entries {
            by_group.entry(e.key.group).or_default().push(e);
        }
        let mut s = Self {
            package,
            entries: package.entries.iter().map(|e| (e.key, e)).collect(),
            by_group,
            semiglobals: HashMap::new(),
            objects: Arc::default(),
            layers: RefCell::default(),
        };
        for e in package.entries_of_type(TypeId::GLOB) {
            if let Some(g) = s.read(e).and_then(|d| Glob::parse(&d).ok()?.semiglobal_group()) {
                s.semiglobals.insert(e.key.group, g);
            }
        }
        let mut objects = BTreeMap::new();
        for e in package.entries_of_type(TypeId::OBJD) {
            if let Some(objd) = s.read(e).and_then(|d| Objd::parse(&d).ok()) {
                objects
                    .entry(objd.guid())
                    .or_insert_with(|| filename_text(&objd.filename));
            }
        }
        s.objects = Arc::new(objects);
        s
    }

    fn read(&self, entry: &Entry) -> Option<Vec<u8>> {
        self.package.read(entry).ok().map(|d| d.into_owned())
    }

    fn find(&self, type_id: TypeId, group: u32, instance: u32) -> Option<Vec<u8>> {
        self.read(self.entries.get(&ResourceKey::new(type_id, group, instance, 0))?)
    }

    pub fn semiglobal_of(&self, group: u32) -> Option<u32> {
        self.semiglobals.get(&group).copied()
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

    /// The names one group contributes, read once.
    fn layer(&self, group: u32) -> Arc<Layer> {
        if let Some(l) = self.layers.borrow().get(&group) {
            return l.clone();
        }
        let mut layer = Layer::default();
        if let Some(labels) = self.strings(group, ATTR_LABELS) {
            layer.attrs = Table::from_labels(&labels);
        }
        for &e in self.by_group.get(&group).into_iter().flatten() {
            let instance = e.key.instance;
            match e.key.type_id {
                TypeId::BHAV => {
                    // The name is the first field; only names that survive quoting are used.
                    if let Some(data) = self.read(e)
                        && let Some(filename) = data.get(..64)
                    {
                        let name = &filename[..filename.iter().position(|&b| b == 0).unwrap_or(64)];
                        if name.iter().all(|b| (0x20..0x7F).contains(b)) && !name.is_empty() {
                            layer.add_tree(instance as u16, String::from_utf8_lossy(name).into_owned());
                        }
                    }
                }
                TypeId::BCON => {
                    let Some(bcon) = self.read(e).and_then(|d| Bcon::parse(&d).ok()) else {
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
        self.layers.borrow_mut().insert(group, layer.clone());
        layer
    }

    fn symbols(&self, private: Option<u32>, semiglobal: Option<u32>) -> Symbols {
        let global = self.by_group.contains_key(&GLOBAL_GROUP).then_some(GLOBAL_GROUP);
        Symbols {
            layers: [private, semiglobal, global].map(|g| g.map(|g| self.layer(g))),
            objects: Some(self.objects.clone()),
        }
    }

    /// The names for a tree of this package: a private tree runs for its group's object, so
    /// all three scopes resolve; a semi-global or global tree runs for objects not known here,
    /// so only the scopes it belongs to do.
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
