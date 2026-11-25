//! What the window shows, independent of how: the profile as read, the selections and the
//! filters, and the changes the player makes to the profile's records.

use std::collections::BTreeSet;

use plumb_mods::{Install, Inventory, ModList, PackageDigest, Profile, ProfileState, mod_list};

/// A profile as read: its packages and the launcher's records about it.
pub struct Loaded {
    pub inventory: Inventory,
    pub state: ProfileState,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Parts,
}

pub mod tab {
    pub const MODS: i32 = 0;
    pub const LOAD_ORDER: i32 = 1;
    pub const ADD_MODS: i32 = 2;
}

/// The name dialog: renaming one mod, or grouping several.
pub enum Dialog {
    Rename(usize),
    Group(Vec<usize>),
}

pub struct State {
    pub install: Option<Install>,
    pub profile: Option<Profile>,
    pub loaded: Option<Loaded>,
    pub list: Option<ModList>,
    /// A read is running.
    pub loading: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
    /// 0 Profiles, 1 the workspace.
    pub screen: i32,
    pub tab: i32,

    pub selected: BTreeSet<usize>,
    pub anchor: Option<usize>,
    pub sort: (SortBy, bool),
    pub search: String,
    pub only_new: bool,

    pub package: Option<usize>,
    pub package_search: String,
    /// Scroll the load order to `package` on the next refresh.
    pub reveal_package: bool,

    pub checked: BTreeSet<usize>,
    pub suggestion: Option<usize>,

    /// The mod the open context menu acts on.
    pub menu: Option<usize>,
    pub dialog: Option<Dialog>,
}

impl State {
    pub fn new(install: Option<Install>) -> Self {
        let profile = install.as_ref().map(Profile::default_of);
        Self {
            install,
            profile,
            loaded: None,
            list: None,
            loading: false,
            error: None,
            notice: None,
            screen: 0,
            tab: tab::MODS,
            selected: BTreeSet::new(),
            anchor: None,
            sort: (SortBy::Name, true),
            search: String::new(),
            only_new: false,
            package: None,
            package_search: String::new(),
            reveal_package: false,
            checked: BTreeSet::new(),
            suggestion: None,
            menu: None,
            dialog: None,
        }
    }

    /// Takes a fresh read, keeping the selections when the mods are the same.
    pub fn loaded(&mut self, loaded: Loaded) {
        self.loaded = Some(loaded);
        self.rebuild(true);
    }

    /// Rebuilds the mod list from the records.
    fn rebuild(&mut self, keep_selection: bool) {
        let before = self.list.as_ref().map(|l| (l.mods.len(), l.suggestions.len()));
        if let Some(loaded) = &self.loaded {
            self.list = Some(mod_list(&loaded.inventory, &loaded.state));
        }
        let same = before == self.list.as_ref().map(|l| (l.mods.len(), l.suggestions.len()));
        if !keep_selection || !same {
            self.selected.clear();
            self.anchor = None;
            self.menu = None;
            self.checked.clear();
            self.suggestion = None;
        }
        if !keep_selection {
            self.package = None;
        }
    }

    /// Saves the records and rebuilds the list from them.
    fn save(&mut self) {
        if let Some(loaded) = &self.loaded
            && let Err(e) = loaded.state.save()
        {
            self.error = Some(format!("Couldn't save the profile: {e:#}"));
        }
        self.rebuild(false);
    }

    /// The mods in the Mods tab's order, filtered.
    pub fn mod_order(&self) -> Vec<usize> {
        let (Some(list), Some(loaded)) = (&self.list, &self.loaded) else {
            return Vec::new();
        };
        let search = self.search.to_lowercase();
        let mut order: Vec<usize> = (0..list.mods.len())
            .filter(|&i| {
                let m = &list.mods[i];
                (!self.only_new || m.new)
                    && (search.is_empty()
                        || m.name.to_lowercase().contains(&search)
                        || m.packages
                            .iter()
                            .any(|&p| loaded.inventory.packages[p].file_name.to_lowercase().contains(&search)))
            })
            .collect();
        let (by, ascending) = self.sort;
        order.sort_by(|&a, &b| {
            let (a, b) = (&list.mods[a], &list.mods[b]);
            let ordering = match by {
                SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortBy::Parts => a.packages.len().cmp(&b.packages.len()),
            };
            if ascending { ordering } else { ordering.reverse() }
        });
        order
    }

    /// The mod each package belongs to.
    pub fn mod_of(&self) -> Vec<Option<usize>> {
        let (Some(list), Some(loaded)) = (&self.list, &self.loaded) else {
            return Vec::new();
        };
        let mut mod_of = vec![None; loaded.inventory.packages.len()];
        for (m, md) in list.mods.iter().enumerate() {
            for &p in &md.packages {
                mod_of[p] = Some(m);
            }
        }
        mod_of
    }

    pub fn problem_count(&self) -> usize {
        self.loaded
            .as_ref()
            .map_or(0, |l| l.inventory.packages.iter().filter(|p| p.error.is_some()).count())
    }

    fn digests(&self, mods: &[usize]) -> Vec<PackageDigest> {
        let (Some(list), Some(loaded)) = (&self.list, &self.loaded) else {
            return Vec::new();
        };
        mods.iter()
            .flat_map(|&m| &list.mods[m].packages)
            .filter_map(|&p| loaded.inventory.packages[p].digest)
            .collect()
    }

    pub fn select_mod(&mut self, index: usize, add: bool, range: bool) {
        if range && let Some(anchor) = self.anchor {
            let order = self.mod_order();
            let (a, b) = (
                order.iter().position(|&i| i == anchor),
                order.iter().position(|&i| i == index),
            );
            if let (Some(a), Some(b)) = (a, b) {
                self.selected = order[a.min(b)..=a.max(b)].iter().copied().collect();
                return;
            }
        }
        if add {
            if !self.selected.remove(&index) {
                self.selected.insert(index);
            }
        } else {
            self.selected = BTreeSet::from([index]);
        }
        self.anchor = Some(index);
    }

    /// Right-clicking a mod keeps a selection it belongs to; otherwise it selects just that mod.
    pub fn context_mod(&mut self, index: usize) {
        if !self.selected.contains(&index) {
            self.selected = BTreeSet::from([index]);
            self.anchor = Some(index);
        }
        self.menu = Some(index);
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
    }

    /// Opens a mod in the Mods tab, with the filters cleared so it shows.
    pub fn show_mod(&mut self, index: usize) {
        self.selected = BTreeSet::from([index]);
        self.anchor = Some(index);
        self.search.clear();
        self.only_new = false;
        self.screen = 1;
        self.tab = tab::MODS;
    }

    /// Opens a package in the load order, scrolled into view.
    pub fn show_package(&mut self, package: usize) {
        self.package = Some(package);
        self.package_search.clear();
        self.reveal_package = true;
        self.screen = 1;
        self.tab = tab::LOAD_ORDER;
    }

    pub fn first_package(&self, index: usize) -> Option<usize> {
        self.list
            .as_ref()
            .and_then(|l| l.mods.get(index))
            .map(|m| m.packages[0])
    }

    pub fn group(&mut self, name: &str, mods: &[usize]) {
        let digests = self.digests(mods);
        if let Some(loaded) = &mut self.loaded {
            loaded.state.group(name, &digests);
        }
        self.notice = Some(format!("Grouped {} mods as {name}", mods.len()));
        self.save();
    }

    pub fn rename(&mut self, index: usize, name: &str) {
        let digests = self.digests(&[index]);
        let record = self.list.as_ref().and_then(|l| l.mods[index].record);
        if let Some(loaded) = &mut self.loaded {
            loaded.state.rename(record, &digests, name);
        }
        self.notice = Some(format!("Renamed to {name}"));
        self.save();
    }

    pub fn ungroup(&mut self, index: usize) {
        let record = self.list.as_ref().and_then(|l| l.mods[index].record);
        if let (Some(loaded), Some(record)) = (&mut self.loaded, record) {
            loaded.state.ungroup(record);
        }
        self.save();
    }

    pub fn mark_reviewed(&mut self, mods: &[usize]) {
        let digests = self.digests(mods);
        if let Some(loaded) = &mut self.loaded {
            loaded.state.mark_reviewed(&digests);
        }
        self.save();
    }

    pub fn new_mods(&self) -> Vec<usize> {
        self.list
            .as_ref()
            .map(|l| (0..l.mods.len()).filter(|&i| l.mods[i].new).collect())
            .unwrap_or_default()
    }

    fn suggestion_digests(&self, index: usize) -> Vec<PackageDigest> {
        let (Some(list), Some(loaded)) = (&self.list, &self.loaded) else {
            return Vec::new();
        };
        list.suggestions[index]
            .packages
            .iter()
            .filter_map(|&p| loaded.inventory.packages[p].digest)
            .collect()
    }

    pub fn group_checked(&mut self) {
        let checked: Vec<usize> = self.checked.iter().copied().collect();
        let groups: Vec<(String, Vec<PackageDigest>)> = checked
            .iter()
            .filter_map(|&s| {
                let name = self.list.as_ref()?.suggestions[s].name();
                Some((name, self.suggestion_digests(s)))
            })
            .collect();
        if let Some(loaded) = &mut self.loaded {
            for (name, digests) in &groups {
                loaded.state.group(name, digests);
            }
        }
        self.notice = Some(match groups.len() {
            1 => "Grouped 1 suggestion".into(),
            n => format!("Grouped {n} suggestions"),
        });
        self.save();
    }

    pub fn dismiss(&mut self, index: usize) {
        let digests = self.suggestion_digests(index);
        if let Some(loaded) = &mut self.loaded {
            loaded.state.dismissed.insert(ProfileState::suggestion_key(&digests));
        }
        self.save();
    }
}
