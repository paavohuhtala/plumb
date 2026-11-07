//! A part of the effective view as [`Resources`]: the winning copies of every key in some
//! groups, read from their packages on demand. Unpacking code then writes the game's resources
//! with the same names from context a source tree gets.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_source::Resources;

use crate::index::Index;

/// The winning copies of the keys in a set of groups.
pub struct GroupView {
    /// Key → (package path, entry index).
    sources: HashMap<ResourceKey, (String, usize)>,
    /// BHAV names from the index, so naming files reads no trees.
    tree_names: HashMap<ResourceKey, String>,
    packages: Mutex<HashMap<String, Arc<Package>>>,
}

impl GroupView {
    fn package(&self, path: &str) -> Option<Arc<Package>> {
        let mut open = self.packages.lock().unwrap();
        if let Some(p) = open.get(path) {
            return Some(p.clone());
        }
        let p = Arc::new(crate::index::open_package(path, true).ok()?);
        open.insert(path.to_owned(), p.clone());
        Some(p)
    }
}

impl Resources for GroupView {
    fn keys(&self) -> Vec<ResourceKey> {
        let mut keys: Vec<ResourceKey> = self.sources.keys().copied().collect();
        keys.sort();
        keys
    }

    fn get(&self, key: &ResourceKey) -> Option<Cow<'_, [u8]>> {
        let (path, idx) = self.sources.get(key)?;
        let package = self.package(path)?;
        let data = package.read(package.entries.get(*idx)?).ok()?;
        Some(Cow::Owned(data.into_owned()))
    }

    fn tree_name(&self, key: &ResourceKey) -> Option<String> {
        // The same rule as `plumb_source::tree_name`: printable ASCII, not empty.
        let name = self.tree_names.get(key)?;
        (!name.is_empty() && name.chars().all(|c| (' '..'\x7F').contains(&c))).then(|| name.clone())
    }
}

impl Index {
    /// The winning live copies of every key in the groups with these scopes (local groups by
    /// their scope; their keys have group 0xFFFFFFFF, whether stored as 0xFFFFFFFF or
    /// 0xFFFFFFFE).
    pub fn group_view(&self, scopes: &[i64]) -> Result<GroupView> {
        let list = scopes.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
        self.view_where(&format!("e.scope IN ({list})"))
    }

    /// The winning live copies of every key of `type_id` in the shared groups, local groups
    /// left out, since their keys share group 0xFFFFFFFF.
    pub fn type_view(&self, type_id: TypeId) -> Result<GroupView> {
        self.view_where(&format!("w.type = {} AND w.scope < 4294967296", type_id.0))
    }

    fn view_where(&self, filter: &str) -> Result<GroupView> {
        let mut sources: HashMap<ResourceKey, (String, usize)> = HashMap::new();
        let mut tree_names = HashMap::new();
        for (schema, _) in self.schemas() {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT e.type, CASE WHEN e.scope >= 4294967296 THEN 4294967295 ELSE e.grp END, e.instance, e.resource, p.path, e.idx,
                        (SELECT n.name FROM {schema}.name n WHERE n.hash = w.hash AND n.kind = 'tree')
                 FROM {schema}.entry e
                 JOIN {schema}.live_winner w ON w.package = e.package AND w.idx = e.idx
                 JOIN {schema}.package p ON p.id = e.package
                 WHERE {filter}"
            ))?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    ResourceKey {
                        type_id: TypeId(r.get(0)?),
                        group: r.get(1)?,
                        instance: r.get(2)?,
                        resource: r.get(3)?,
                    },
                    r.get::<_, String>(4)?,
                    r.get::<_, usize>(5)?,
                    r.get::<_, Option<String>>(6)?,
                ))
            })?;
            for row in rows {
                let (key, path, idx, name) = row?;
                // The topmost layer is read first: its winner covers the layers beneath.
                if let std::collections::hash_map::Entry::Vacant(e) = sources.entry(key) {
                    e.insert((path, idx));
                    if let Some(name) = name {
                        tree_names.insert(key, name);
                    }
                }
            }
        }
        Ok(GroupView {
            sources,
            tree_names,
            packages: Mutex::default(),
        })
    }
}
