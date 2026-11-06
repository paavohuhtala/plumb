//! Names from the resources around a BHAV, which the disassembler prints and the assembler
//! reads back: attribute labels, constant tables, tree names and strings of the groups a tree
//! runs with ([`Symbols`]), and the names of its parameters and locals ([`Frame`]). Values
//! without a name print by number, so a missing resource only costs readability.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::sync::Arc;

use crate::mnemonic;

/// Where a tree, constant table or string table lives, in the order of the constant scope code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    Private = 0,
    Semiglobal = 1,
    Global = 2,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::Private, Self::Semiglobal, Self::Global];

    /// The scope of a tree instance or call opcode.
    pub fn of_tree(instance: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.trees().contains(&instance))
    }

    /// The instances of this scope's trees.
    pub fn trees(self) -> RangeInclusive<u32> {
        match self {
            Self::Private => 0x1000..=0x1FFF,
            Self::Semiglobal => 0x2000..=0x2710,
            Self::Global => 0x0100..=0x0FFF,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Semiglobal => "semiglobal",
            Self::Global => "global",
        }
    }
}

/// Words that start other syntax, which a name can't take.
const RESERVED: &[&str] = &[
    "abs",
    "advert",
    "args",
    "call",
    "bcon",
    "const",
    "else",
    "error",
    "expr",
    "false",
    "global",
    "hood",
    "invalid",
    "job",
    "literals",
    "local",
    "locals",
    "me",
    "neighbor",
    "none",
    "op",
    "owner",
    "param",
    "params",
    "prim",
    "private",
    "room",
    "semiglobal",
    "stack",
    "temp",
    "temps",
    "true",
    "unscoped",
    "unused",
    "wide",
];

/// Whether `name` can be a symbol: an identifier that isn't a keyword or mnemonic.
pub fn is_symbol(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !RESERVED.contains(&name)
        && mnemonic::opcode(name).is_none()
}

/// A label shortened to an identifier: `Power (Off/On)` → `power`, `Last/Current Channel ID`
/// → `last_current_channel_id`. Notes after `--` and in brackets are dropped.
pub fn identifier(label: &str) -> Option<String> {
    let label = label.split("--").next().unwrap_or_default();
    let mut text = String::new();
    let mut depth = 0usize;
    for c in label.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => text.push(c),
            _ => {}
        }
    }
    let words: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(6)
        .map(str::to_ascii_lowercase)
        .collect();
    let mut name = words.join("_");
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        name.insert(0, 'n');
    }
    is_symbol(&name).then_some(name)
}

/// Names for the values 0, 1, 2, …: each name stands for one value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Table {
    names: BTreeMap<u16, String>,
    values: BTreeMap<String, u16>,
}

impl Table {
    pub const fn new() -> Self {
        Self {
            names: BTreeMap::new(),
            values: BTreeMap::new(),
        }
    }

    /// From labels by position. Labels that don't give an identifier, or give the same one
    /// as another label, stay numbered.
    pub fn from_labels<S: AsRef<str>>(labels: &[S]) -> Self {
        Self::from_names(labels.iter().map(|l| identifier(l.as_ref())))
    }

    /// From identifiers by position; `None` and repeated names stay numbered.
    pub fn from_names(names: impl IntoIterator<Item = Option<String>>) -> Self {
        let names: Vec<_> = names.into_iter().collect();
        let mut count = BTreeMap::<&str, usize>::new();
        for n in names.iter().flatten() {
            *count.entry(n).or_default() += 1;
        }
        let mut table = Self::new();
        for (i, n) in names.iter().enumerate() {
            if let Some(n) = n
                && count[n.as_str()] == 1
                && let Ok(i) = u16::try_from(i)
            {
                table.names.insert(i, n.clone());
                table.values.insert(n.clone(), i);
            }
        }
        table
    }

    pub fn name(&self, value: u16) -> Option<&str> {
        self.names.get(&value).map(String::as_str)
    }

    pub fn value(&self, name: &str) -> Option<u16> {
        self.values.get(name).copied()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Only the names of values below `len`.
    pub fn truncated(&self, len: u16) -> Self {
        let names: BTreeMap<u16, String> = self.names.range(..len).map(|(&v, n)| (v, n.clone())).collect();
        let values = names.iter().map(|(&v, n)| (n.clone(), v)).collect();
        Self { names, values }
    }
}

/// A BCON's name and its entries' labels (TRCN).
#[derive(Debug, Clone)]
struct Constants {
    name: Option<String>,
    labels: Table,
    values: Vec<i16>,
}

/// The names one group contributes.
#[derive(Debug, Default)]
pub struct Layer {
    /// The group the names come from, where the producer knows it.
    pub group: Option<u32>,
    /// Attribute labels (STR# 0x100): `me.attr` in the private layer, `me.semi_attr` in the
    /// semi-global one.
    pub attrs: Table,
    trees: BTreeMap<u16, String>,
    /// Tree names to instances; `None` when two trees share the name.
    tree_names: BTreeMap<String, Option<u16>>,
    /// Tree names shortened to identifiers ([`identifier`]), to instances; `None` when two
    /// trees share the identifier.
    tree_identifiers: BTreeMap<String, Option<u16>>,
    constants: BTreeMap<u16, Constants>,
    constant_names: BTreeMap<String, usize>,
    strings: BTreeMap<u16, Vec<String>>,
}

impl Layer {
    pub fn add_tree(&mut self, instance: u16, name: String) {
        self.tree_names
            .entry(name.clone())
            .and_modify(|i| *i = None)
            .or_insert(Some(instance));
        if let Some(id) = identifier(&name) {
            self.tree_identifiers
                .entry(id)
                .and_modify(|i| *i = None)
                .or_insert(Some(instance));
        }
        self.trees.insert(instance, name);
    }

    pub fn add_constants<S: AsRef<str>>(&mut self, instance: u16, name: &str, labels: &[S]) {
        let name = identifier(name);
        if let Some(n) = &name {
            *self.constant_names.entry(n.clone()).or_default() += 1;
        }
        let labels = Table::from_labels(labels);
        self.constants.insert(
            instance,
            Constants {
                name,
                labels,
                values: Vec::new(),
            },
        );
    }

    /// The entries of a constant table [`Layer::add_constants`] added.
    pub fn set_constant_values(&mut self, instance: u16, values: Vec<i16>) {
        if let Some(c) = self.constants.get_mut(&instance) {
            c.values = values;
        }
    }

    pub fn add_strings(&mut self, instance: u16, strings: Vec<String>) {
        self.strings.insert(instance, strings);
    }
}

/// The names in effect for a tree: its own group's and those of the groups it reaches.
#[derive(Debug, Default, Clone)]
pub struct Symbols {
    /// By [`Scope`]. A tree's private layer is its object's group, even for semi-global and
    /// global trees run for that object.
    pub layers: [Option<Arc<Layer>>; 3],
    /// Object names by GUID.
    pub objects: Option<Arc<BTreeMap<u32, String>>>,
}

impl Symbols {
    pub const fn new() -> Self {
        Self {
            layers: [None, None, None],
            objects: None,
        }
    }

    fn layer(&self, scope: Scope) -> Option<&Layer> {
        self.layers[scope as usize].as_deref()
    }

    /// Whether names of this scope are known at all.
    pub fn has(&self, scope: Scope) -> bool {
        self.layer(scope).is_some()
    }

    /// The group a scope's names come from, where its layer says.
    pub fn group(&self, scope: Scope) -> Option<u32> {
        self.layer(scope)?.group
    }

    /// The first scope whose names come from `group`.
    pub fn scope_of_group(&self, group: u32) -> Option<Scope> {
        Scope::ALL.into_iter().find(|&s| self.group(s) == Some(group))
    }

    pub fn attrs(&self, scope: Scope) -> Option<&Table> {
        self.layer(scope).map(|l| &l.attrs)
    }

    /// The name of the tree a call opcode reaches.
    pub fn tree(&self, opcode: u16) -> Option<&str> {
        let scope = Scope::of_tree(opcode as u32)?;
        self.layer(scope)?.trees.get(&opcode).map(String::as_str)
    }

    /// The tree's name if it names only this tree in its scope, so a call can be written by it.
    pub fn unique_tree(&self, opcode: u16) -> Option<&str> {
        let scope = Scope::of_tree(opcode as u32)?;
        let name = self.tree(opcode)?;
        (self.tree_by_name(scope, name) == Some(opcode)).then_some(name)
    }

    /// The tree's name as an identifier, if no other tree in any scope shortens to it, so a
    /// call can be written by it in any language that resolves [`Self::tree_by_identifier`].
    pub fn tree_identifier(&self, opcode: u16) -> Option<String> {
        let id = identifier(self.tree(opcode)?)?;
        (self.tree_by_identifier(&id) == Some(opcode)).then_some(id)
    }

    /// The tree whose name shortens to `id`, if only one in all scopes does.
    pub fn tree_by_identifier(&self, id: &str) -> Option<u16> {
        let mut found = None;
        for layer in self.layers.iter().flatten() {
            match layer.tree_identifiers.get(id) {
                None => {}
                Some(None) => return None,
                Some(Some(i)) if found.is_none() => found = Some(*i),
                Some(Some(_)) => return None,
            }
        }
        found
    }

    pub fn tree_by_name(&self, scope: Scope, name: &str) -> Option<u16> {
        self.layer(scope)?.tree_names.get(name).copied().flatten()
    }

    /// The name of a constant table, and whether it needs its scope to be unambiguous
    /// (`semiglobal.tuning`): only when the name is unique within the scope.
    pub fn constant_table(&self, scope: Scope, instance: u16) -> Option<(&str, bool)> {
        let layer = self.layer(scope)?;
        let name = layer.constants.get(&instance)?.name.as_deref()?;
        if layer.constant_names.get(name) != Some(&1) {
            return None;
        }
        let uses: usize = Scope::ALL
            .iter()
            .filter_map(|&s| self.layer(s)?.constant_names.get(name))
            .sum();
        Some((name, uses > 1))
    }

    /// The label of a constant table entry.
    pub fn constant_label(&self, scope: Scope, instance: u16, entry: u16) -> Option<&str> {
        self.layer(scope)?.constants.get(&instance)?.labels.name(entry)
    }

    /// The value of a constant table entry.
    pub fn constant_value(&self, scope: Scope, instance: u16, entry: u16) -> Option<i16> {
        self.layer(scope)?
            .constants
            .get(&instance)?
            .values
            .get(entry as usize)
            .copied()
    }

    /// The table an unqualified constant table name stands for, with its entry labels.
    pub fn constant_by_name(&self, name: &str) -> Option<(Scope, u16, &Table)> {
        Scope::ALL.iter().find_map(|&s| {
            let (instance, labels) = self.constant_in(s, name)?;
            (self.constant_table(s, instance) == Some((name, false))).then_some((s, instance, labels))
        })
    }

    /// The table a constant table name stands for within one scope.
    pub fn constant_in(&self, scope: Scope, name: &str) -> Option<(u16, &Table)> {
        let layer = self.layer(scope)?;
        if layer.constant_names.get(name) != Some(&1) {
            return None;
        }
        layer
            .constants
            .iter()
            .find_map(|(&i, c)| (c.name.as_deref() == Some(name)).then_some((i, &c.labels)))
    }

    /// A string table of a scope.
    pub fn strings(&self, scope: Scope, instance: u16) -> Option<&[String]> {
        self.layer(scope)?.strings.get(&instance).map(Vec::as_slice)
    }

    pub fn string(&self, scope: Scope, instance: u16, index: usize) -> Option<&str> {
        self.layer(scope)?
            .strings
            .get(&instance)?
            .get(index)
            .map(String::as_str)
    }

    pub fn object(&self, guid: u32) -> Option<&str> {
        self.objects.as_ref()?.get(&guid).map(String::as_str)
    }
}

/// Parameter and local names of one tree (TPRP).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Frame {
    pub params: Table,
    pub locals: Table,
}

impl Frame {
    pub const fn new() -> Self {
        Self {
            params: Table::new(),
            locals: Table::new(),
        }
    }
}

static NO_SYMBOLS: Symbols = Symbols::new();
static NO_FRAME: Frame = Frame::new();

/// What names are in effect where a value is printed or read.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub symbols: &'a Symbols,
    pub frame: &'a Frame,
}

impl Context<'static> {
    /// No names beyond the engine's fixed ones.
    pub fn empty() -> Self {
        Self {
            symbols: &NO_SYMBOLS,
            frame: &NO_FRAME,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers() {
        assert_eq!(identifier("Power (Off/On)").as_deref(), Some("power"));
        assert_eq!(identifier("Broken[No | Yes]").as_deref(), Some("broken"));
        assert_eq!(
            identifier("Last/Current Channel ID").as_deref(),
            Some("last_current_channel_id")
        );
        assert_eq!(
            identifier("Interaction  -- Watch/Repair").as_deref(),
            Some("interaction")
        );
        assert_eq!(identifier("2nd Floor").as_deref(), Some("n2nd_floor"));
        assert_eq!(identifier("Temp"), None);
        assert_eq!(identifier("sleep"), None);
        assert_eq!(identifier("(x)"), None);
    }

    #[test]
    fn repeated_labels_stay_numbered() {
        let t = Table::from_labels(&["Count", "Count", "Target"]);
        assert_eq!(t.name(0), None);
        assert_eq!(t.name(2), Some("target"));
        assert_eq!(t.value("target"), Some(2));
    }
}
