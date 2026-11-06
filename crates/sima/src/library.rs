//! Library declarations (`docs/annotated-decompile.md`): `.sima` files under the
//! `library/` folders that refine the generated bindings. A tree's declaration gives its name,
//! its parameters' names and types, and its results:
//!
//! ```sima
//! impl TVGlobals {
//!     /// The channel `me` likes most.
//!     #[bhav(0x200A)]
//!     extern fn find_max_fun_channel(me: Person, _: i16) -> Option<(Like, Channel)>;
//! }
//!
//! #[bhav(0x0123)]
//! extern fn get_motive(sim: Person, motive: Motive) -> i16;
//! ```
//!
//! An `impl` block names its group by type (`TVGlobals`), resolved when the library is
//! [resolved](Library::resolve), or by number with `#[group(0x7F92832C)]`. Top-level trees are
//! global.
//!
//! Object types name an object's or a semi-global's attributes, and an interface the fields of
//! the semi-global its objects link:
//!
//! ```sima
//! semiglobal TelevisionChannelGlobals {
//!     requires_satellite_dish: bool,
//!     skill_to_gain: i16,
//! }
//!
//! #[group(0x7F2785FB)]
//! object Television: TVGlobals {
//!     power: bool @ 2,
//! }
//!
//! interface Channel: TelevisionChannelGlobals {}
//! ```
//!
//! A literal enum names values: `enum Like { Hate, Dislike, Neutral, Enjoy, Love }`, each
//! variant the value after the one before, from 0, or `= n`. An enum over a BCON names its
//! entries instead, each variant the entry after the one before or `@ n`, and a table lays
//! fields over a BCON's entries:
//!
//! ```sima
//! #[bcon(TVGlobals, 0x2002)]
//! enum Like { Hate, Dislike, Neutral, Enjoy, Love }
//!
//! #[bcon(TVGlobals, 0x2001)]
//! table ChannelTuning {
//!     fun_max: [i16; Like],
//!     fun_inc: [i16; Like],
//! }
//! ```
//!
//! `#[bcon(…)]` names the group as `impl` does, by number, or as `global`.
//!
//! An `#[inline]` wrapper has a body, which its calls expand to ([`crate::wrapper`]):
//!
//! ```sima
//! #[inline]
//! fn animate(anim: i16) {
//!     animate_object(anim: anim, object: stack.id, use_tree_owner_anims);
//! }
//! ```

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use simantics_asm::cursor::Cursor;
use simantics_asm::owner::{DataRef, TEMP};
use simantics_asm::symbols::Scope;

use crate::ast::Type;
use crate::parse::blank_block_comments;
use crate::wrapper::Wrapper;

/// The group a declaration belongs to, as written.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum GroupRef {
    Global,
    /// By its type's name: `impl TVGlobals`.
    Named(String),
    /// By number: `#[group(0x7F92832C)]`.
    Id(u32),
}

/// One tree's declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeDecl {
    pub group: GroupRef,
    pub instance: u16,
    pub name: String,
    /// The `///` lines above it, without the slashes.
    pub doc: Option<String>,
    /// `me`, with its type when it has one.
    pub me: Option<Option<Type>>,
    /// Whether `self` comes first: the tree reads the stack object it starts with.
    pub receiver: bool,
    pub params: Vec<ParamDecl>,
    /// `None` is `-> bool`.
    pub results: Option<ResultsDecl>,
    /// `#[effects(yield)]` or `#[effects(!yield)]`: whether the tree can yield. Where the tree
    /// can be analysed this is checked; where it can't, calls take it as it is.
    pub yields: Option<bool>,
    pub at: Location,
}

impl TreeDecl {
    /// The declaration's text from its first attribute to its `;`, which replaces
    /// [`Location::start`]`..`[`Location::end`]: lines after the first start with `indent`,
    /// the indentation of an item in its block.
    pub fn text(&self, indent: &str) -> String {
        let mut lines = vec![format!("#[bhav(0x{:04X})]", self.instance)];
        if let Some(r) = self
            .results
            .as_ref()
            .filter(|r| r.temps.iter().enumerate().any(|(i, &t)| usize::from(t) != i))
        {
            let temps: Vec<String> = r.temps.iter().map(|t| format!("temp[{t}]")).collect();
            lines.push(format!("#[results({})]", temps.join(", ")));
        }
        if let Some(yields) = self.yields {
            lines.push(effects_text(yields));
        }
        let mut params = Vec::new();
        if self.receiver {
            params.push("self".to_owned());
        }
        match &self.me {
            Some(Some(t)) => params.push(format!("me: {t}")),
            Some(None) => params.push("me".to_owned()),
            None => {}
        }
        for p in &self.params {
            params.push(format!("{}: {}", p.name.as_deref().unwrap_or("_"), p.ty));
        }
        let results = match &self.results {
            None => "bool".to_owned(),
            Some(r) => {
                let inner = match &r.types[..] {
                    [t] => t.to_string(),
                    types => Type::Tuple(types.to_vec()).to_string(),
                };
                if r.option { format!("Option<{inner}>") } else { inner }
            }
        };
        lines.push(format!("extern fn {}({}) -> {results};", self.name, params.join(", ")));
        lines.join(&format!("\n{indent}"))
    }

    /// The whole item for adding to a file: its doc comment and [`Self::text`], every line
    /// starting with `indent` and ending with a newline.
    pub fn item(&self, indent: &str) -> String {
        let mut out = String::new();
        for line in self.doc.iter().flat_map(|d| d.lines()) {
            out.push_str(indent);
            out.push_str("///");
            if !line.is_empty() {
                out.push(' ');
                out.push_str(line);
            }
            out.push('\n');
        }
        out.push_str(indent);
        out.push_str(&self.text(indent));
        out.push('\n');
        out
    }

    /// The results as a temp mask.
    pub fn result_mask(&self) -> u8 {
        self.results
            .as_ref()
            .map_or(0, |r| r.temps.iter().fold(0, |m, &t| m | 1 << t))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamDecl {
    /// `None` is `_`.
    pub name: Option<String>,
    pub ty: Type,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultsDecl {
    pub types: Vec<Type>,
    /// One per type: `0, 1, …` unless `#[results(…)]` says otherwise.
    pub temps: Vec<u16>,
    pub option: bool,
}

/// Where a declaration's text is: its file, and the byte range of the item from its first
/// attribute to its `;`, which an edit replaces. Doc comments lie before `start`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub path: Arc<Path>,
    pub start: usize,
    pub end: usize,
    /// 1-based.
    pub line: usize,
}

/// Something wrong with a library file, which leaves out the item it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub path: Arc<Path>,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// What an object type is the type of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeKind {
    /// An object definition's objects: its attributes, and its semi-global's.
    Object,
    /// Objects linking a semi-global: its attributes.
    Semiglobal,
    /// Objects that answer to a protocol, with the attributes of the semi-global they link.
    Interface,
}

/// An object type's declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDecl {
    pub kind: TypeKind,
    pub name: String,
    /// `#[group(0x…)]`; a semi-global without one is the group its name resolves to.
    pub group: Option<u32>,
    /// `: TVGlobals`: the semi-global type an object or interface's objects link.
    pub base: Option<String>,
    /// The attributes it names: the object's for an object, the semi-global's otherwise.
    pub fields: Vec<FieldDecl>,
    /// An interface's methods.
    pub methods: Vec<MethodDecl>,
    pub doc: Option<String>,
    pub at: Location,
}

/// An interface's method: the tree Run Tree by Name finds by `tree_name` in the stack
/// object's tree table, searching its private trees and, unless the search leaves them out,
/// its semi-global and global ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodDecl {
    pub name: String,
    pub tree_name: String,
    pub semiglobal: bool,
    pub global: bool,
    /// `me`, with its type; the tree runs in the caller's thread, with the caller's `me`.
    pub me: Option<Option<Type>>,
    /// `#[effects(yield)]`: the tree may yield, so calls push it and wait for it. Otherwise
    /// they run it at once, and a tree that yields there is error 1105.
    pub yields: bool,
    /// At most 4: Run Tree by Name passes up to 3 values, the caller's parameters or its temps.
    pub params: Vec<ParamDecl>,
    pub results: Option<ResultsDecl>,
    pub doc: Option<String>,
    pub at: Location,
}

/// `name: T`, or `name: T @ n` for attribute `n`; otherwise the attribute after the one
/// before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldDecl {
    pub name: String,
    pub ty: Type,
    pub index: u16,
}

/// An enum's declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumDecl {
    pub name: String,
    /// Each variant's value, or its entry in an enum over a BCON.
    pub variants: Vec<(String, i16)>,
    /// The BCON whose entries the variants are.
    pub bcon: Option<BconRef>,
    pub doc: Option<String>,
    pub at: Location,
}

/// The BCON an enum or table reads, as written: `#[bcon(TVGlobals, 0x2002)]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BconRef {
    pub group: GroupRef,
    pub instance: u16,
}

/// How many entries a table field has: `[i16; 5]`, or one for each position of an enum,
/// `[i16; Like]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Len {
    Count(u16),
    Enum(String),
}

/// `name: T`, `name: [T; len]`, either with `@ n` for its first entry; otherwise the entry
/// after the field before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableField {
    pub name: String,
    pub ty: Type,
    pub len: Option<Len>,
    pub entry: Option<u16>,
}

/// A table's declaration: fields over a BCON's entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableDecl {
    pub name: String,
    pub bcon: BconRef,
    pub fields: Vec<TableField>,
    pub doc: Option<String>,
    pub at: Location,
}

/// A table field's entries, once its enums are known: from `start`, one, or `len` indexed
/// by the positions of `index` when it names an enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldLayout {
    pub name: String,
    pub start: u16,
    pub len: Option<u16>,
    pub index: Option<String>,
}

impl EnumDecl {
    /// The positions its variants index a table field by: an enum over a BCON's entries, a
    /// literal enum's values from 0.
    pub fn positions(&self) -> impl Iterator<Item = (u16, &str)> {
        let bcon = self.bcon.is_some();
        self.variants
            .iter()
            .filter(move |(_, v)| bcon || *v >= 0)
            .map(|(n, v)| (*v as u16, n.as_str()))
    }
}

/// One library file, parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryFile {
    pub path: Arc<Path>,
    /// The position of the folder it was read from, the first winning.
    pub root: usize,
    pub trees: Vec<TreeDecl>,
    pub types: Vec<TypeDecl>,
    pub enums: Vec<EnumDecl>,
    pub tables: Vec<TableDecl>,
    pub wrappers: Vec<Wrapper>,
    pub problems: Vec<Problem>,
}

impl LibraryFile {
    /// Parses `text`, the contents of `path` in the `root`th folder.
    pub fn parse(path: &Path, root: usize, text: &str) -> Self {
        let path: Arc<Path> = Arc::from(path);
        let src = blank_block_comments(text);
        let mut c = Cursor::new(&src);
        let mut file = LibraryFile {
            path: path.clone(),
            root,
            trees: Vec::new(),
            types: Vec::new(),
            enums: Vec::new(),
            tables: Vec::new(),
            wrappers: Vec::new(),
            problems: Vec::new(),
        };
        let mut reader = Reader {
            src: &src,
            path,
            file: &mut file,
        };
        reader.items(&mut c, None);
        file
    }
}

/// Every library file, in precedence order.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub files: Vec<LibraryFile>,
}

impl Library {
    /// Reads every `.sima` file under each of `folders`, the first folder winning, and the
    /// files of one folder in path order. A folder that doesn't exist holds nothing.
    pub fn load(folders: &[PathBuf]) -> Self {
        Self::load_with(folders, &|_| None)
    }

    /// [`Library::load`], with `text` giving a file's text where an editor holds a newer one
    /// than the disk.
    pub fn load_with(folders: &[PathBuf], text: &dyn Fn(&Path) -> Option<String>) -> Self {
        let mut files = Vec::new();
        for (root, folder) in folders.iter().enumerate() {
            let mut paths = Vec::new();
            collect(folder, &mut paths);
            paths.sort();
            for path in paths {
                match text(&path).map_or_else(|| std::fs::read_to_string(&path), Ok) {
                    Ok(text) => files.push(LibraryFile::parse(&path, root, &text)),
                    Err(e) => files.push(LibraryFile {
                        path: Arc::from(path.as_path()),
                        root,
                        trees: Vec::new(),
                        types: Vec::new(),
                        enums: Vec::new(),
                        tables: Vec::new(),
                        wrappers: Vec::new(),
                        problems: vec![Problem {
                            path: Arc::from(path.as_path()),
                            line: 0,
                            column: 0,
                            message: format!("can't read it: {e}"),
                        }],
                    }),
                }
            }
        }
        Self { files }
    }

    /// The problems of every file.
    pub fn problems(&self) -> impl Iterator<Item = &Problem> {
        self.files.iter().flat_map(|f| &f.problems)
    }

    /// The declarations by group and tree, with `group_named` giving the group a type name
    /// stands for. Where two files declare one tree, the earlier folder's wins; two files of
    /// one folder declaring it is a problem, and the first in path order wins.
    pub fn resolve(&self, group_named: &dyn Fn(&str) -> Option<u32>) -> Declarations {
        let mut d = Declarations::default();
        let mut root_of: HashMap<(u32, u16), usize> = HashMap::new();
        for f in &self.files {
            for t in &f.trees {
                let group = match &t.group {
                    GroupRef::Global => GLOBAL_GROUP,
                    GroupRef::Id(g) => *g,
                    GroupRef::Named(n) => match group_named(n) {
                        Some(g) => g,
                        None => {
                            d.problems.push(problem_at(&t.at, format!("no group is named `{n}`")));
                            continue;
                        }
                    },
                };
                let key = (group, t.instance);
                match root_of.get(&key) {
                    Some(&r) if r == f.root => {
                        d.problems.push(problem_at(
                            &t.at,
                            format!("tree 0x{:04X} of group 0x{group:08X} is declared twice", t.instance),
                        ));
                    }
                    Some(_) => {}
                    None => {
                        root_of.insert(key, f.root);
                        d.by_name.entry(t.name.clone()).or_default().push(key);
                        d.trees.insert(key, Arc::new(t.clone()));
                    }
                }
            }
        }
        // Wrappers share the trees' names.
        let mut wrapper_root: HashMap<String, usize> = HashMap::new();
        for f in &self.files {
            for w in &f.wrappers {
                match wrapper_root.get(&w.name) {
                    Some(&r) if r == f.root => {
                        d.problems
                            .push(problem_at(&w.at, format!("`{}` is declared twice", w.name)));
                    }
                    Some(_) => {}
                    None if d.by_name.contains_key(&w.name) => {
                        d.problems
                            .push(problem_at(&w.at, format!("a tree is named `{}` too", w.name)));
                    }
                    None => {
                        wrapper_root.insert(w.name.clone(), f.root);
                        d.wrappers.insert(w.name.clone(), Arc::new(w.clone()));
                    }
                }
            }
        }
        // Object types, enums and tables share one namespace.
        let mut type_root: HashMap<String, usize> = HashMap::new();
        let mut claim = |name: &str, root: usize, at: &Location, d: &mut Declarations| match type_root.get(name) {
            Some(&r) if r == root => {
                d.problems.push(problem_at(at, format!("`{name}` is declared twice")));
                false
            }
            Some(_) => false,
            None => {
                type_root.insert(name.to_owned(), root);
                true
            }
        };
        for f in &self.files {
            for e in &f.enums {
                if claim(&e.name, f.root, &e.at, &mut d) {
                    d.enums.insert(e.name.clone(), Arc::new(e.clone()));
                }
            }
            for t in &f.types {
                let group = match (t.kind, t.group) {
                    (_, Some(g)) => Some(g),
                    (TypeKind::Semiglobal, None) => match group_named(&t.name) {
                        Some(g) => Some(g),
                        None => {
                            d.problems
                                .push(problem_at(&t.at, format!("no group is named `{}`", t.name)));
                            continue;
                        }
                    },
                    (TypeKind::Object, None) => {
                        d.problems
                            .push(problem_at(&t.at, "an object type needs `#[group(0x…)]`".to_owned()));
                        continue;
                    }
                    (TypeKind::Interface, None) => None,
                };
                if claim(&t.name, f.root, &t.at, &mut d) {
                    d.types.insert(t.name.clone(), (Arc::new(t.clone()), group));
                }
            }
            for t in &f.tables {
                if claim(&t.name, f.root, &t.at, &mut d) {
                    d.tables.insert(t.name.clone(), Arc::new(t.clone()));
                }
            }
        }
        self.resolve_bcons(&mut d, group_named);
        d
    }

    /// The BCONs of enums and tables, and the entries each claims. A declaration whose group
    /// doesn't resolve, or that claims an entry another has, is left out.
    fn resolve_bcons(&self, d: &mut Declarations, group_named: &dyn Fn(&str) -> Option<u32>) {
        let group_of = |b: &BconRef| match &b.group {
            GroupRef::Global => Ok(GLOBAL_GROUP),
            GroupRef::Id(g) => Ok(*g),
            GroupRef::Named(n) => group_named(n).ok_or_else(|| format!("no group is named `{n}`")),
        };
        let mut claimed: HashMap<(u32, u16), BTreeMap<u16, String>> = HashMap::new();
        let mut claim = |key: (u32, u16), entries: &[u16], name: &str| -> Result<(), String> {
            let map = claimed.entry(key).or_default();
            if let Some((e, other)) = entries.iter().find_map(|e| Some((e, map.get(e)?))) {
                return Err(format!(
                    "entry {e} of BCON 0x{:04X} in group 0x{:08X} is `{other}`'s",
                    key.1, key.0
                ));
            }
            for &e in entries {
                map.insert(e, name.to_owned());
            }
            Ok(())
        };
        let applies = |d: &Declarations, e: &EnumDecl| d.enums.get(&e.name).is_some_and(|x| x.at == e.at);
        for f in &self.files {
            for e in f.enums.iter().filter(|e| e.bcon.is_some()) {
                if !applies(d, e) {
                    continue;
                }
                let b = e.bcon.as_ref().expect("a BCON enum");
                let mut entries: Vec<u16> = e.variants.iter().map(|(_, v)| *v as u16).collect();
                entries.sort_unstable();
                entries.dedup();
                let key = group_of(b).map(|g| (g, b.instance));
                match key.and_then(|key| claim(key, &entries, &e.name).map(|()| key)) {
                    Ok(key) => {
                        d.bcons.insert(e.name.clone(), key);
                    }
                    Err(m) => {
                        d.problems.push(problem_at(&e.at, m));
                        d.enums.remove(&e.name);
                    }
                }
            }
        }
        for f in &self.files {
            for t in &f.tables {
                if !d.tables.get(&t.name).is_some_and(|x| x.at == t.at) {
                    continue;
                }
                let laid = layout(t, d).and_then(|l| {
                    let mut entries = Vec::new();
                    for (k, x) in l.iter().enumerate() {
                        for e in x.start..x.start + x.len.unwrap_or(1) {
                            if let Some(y) = l[..k]
                                .iter()
                                .find(|y| (y.start..y.start + y.len.unwrap_or(1)).contains(&e))
                            {
                                return Err(format!("fields `{}` and `{}` share entry {e}", y.name, x.name));
                            }
                            entries.push(e);
                        }
                    }
                    let key = (group_of(&t.bcon)?, t.bcon.instance);
                    claim(key, &entries, &t.name)?;
                    Ok((key, l))
                });
                match laid {
                    Ok((key, l)) => {
                        d.bcons.insert(t.name.clone(), key);
                        d.layouts.insert(t.name.clone(), l);
                    }
                    Err(m) => {
                        d.problems.push(problem_at(&t.at, m));
                        d.tables.remove(&t.name);
                    }
                }
            }
        }
    }
}

/// A table's fields as entries, with the enums of `d` giving lengths by enum.
fn layout(t: &TableDecl, d: &Declarations) -> Result<Vec<FieldLayout>, String> {
    let mut out = Vec::new();
    let mut next = 0u16;
    for f in &t.fields {
        let start = f.entry.unwrap_or(next);
        let (len, index) = match &f.len {
            None => (None, None),
            Some(Len::Count(n)) => (Some(*n), None),
            Some(Len::Enum(e)) => {
                let decl = d.enums.get(e).ok_or_else(|| format!("no enum is named `{e}`"))?;
                let n = decl
                    .positions()
                    .map(|(p, _)| p + 1)
                    .max()
                    .ok_or_else(|| format!("`{e}` has no variant to index by"))?;
                (Some(n), Some(e.clone()))
            }
        };
        next = start
            .checked_add(len.unwrap_or(1))
            .ok_or_else(|| format!("`{}` runs past entry 0xFFFF", f.name))?;
        out.push(FieldLayout {
            name: f.name.clone(),
            start,
            len,
            index,
        });
    }
    Ok(out)
}

/// The global group's ID.
const GLOBAL_GROUP: u32 = 0x7FD4_6CD0;

/// The declarations of a [`Library`], by group and tree.
#[derive(Debug, Clone, Default)]
pub struct Declarations {
    trees: HashMap<(u32, u16), Arc<TreeDecl>>,
    by_name: HashMap<String, Vec<(u32, u16)>>,
    /// Object types by name, with the group each is of.
    types: BTreeMap<String, (Arc<TypeDecl>, Option<u32>)>,
    enums: BTreeMap<String, Arc<EnumDecl>>,
    tables: BTreeMap<String, Arc<TableDecl>>,
    /// The BCON each enum over one and each table reads, by group and instance.
    bcons: HashMap<String, (u32, u16)>,
    layouts: HashMap<String, Vec<FieldLayout>>,
    wrappers: BTreeMap<String, Arc<Wrapper>>,
    /// Declarations left out: a group name nothing resolves, a tree declared twice.
    pub problems: Vec<Problem>,
}

impl Declarations {
    /// The `#[inline]` wrapper named `name`.
    pub fn wrapper(&self, name: &str) -> Option<&Arc<Wrapper>> {
        self.wrappers.get(name)
    }

    /// The `#[inline]` wrappers, by name.
    pub fn wrappers(&self) -> impl Iterator<Item = &Arc<Wrapper>> {
        self.wrappers.values()
    }

    pub fn tree(&self, group: u32, instance: u16) -> Option<&Arc<TreeDecl>> {
        self.trees.get(&(group, instance))
    }

    /// The trees declared with the function name `name`, by group and ID.
    pub fn named(&self, name: &str) -> &[(u32, u16)] {
        self.by_name.get(name).map_or(&[], Vec::as_slice)
    }

    /// The object types, by name, with the group each is of.
    pub fn types(&self) -> impl Iterator<Item = (&Arc<TypeDecl>, Option<u32>)> {
        self.types.values().map(|(t, g)| (t, *g))
    }

    /// The literal enums, by name.
    pub fn enums(&self) -> impl Iterator<Item = &Arc<EnumDecl>> {
        self.enums.values()
    }

    /// The tables, by name.
    pub fn tables(&self) -> impl Iterator<Item = &Arc<TableDecl>> {
        self.tables.values()
    }

    /// The BCON an enum over one or a table reads, by group and instance.
    pub fn bcon(&self, name: &str) -> Option<(u32, u16)> {
        self.bcons.get(name).copied()
    }

    /// A table's fields as entries.
    pub fn layout(&self, table: &str) -> Option<&[FieldLayout]> {
        self.layouts.get(table).map(Vec::as_slice)
    }

    /// Variants and fields past the end of their BCON, with `len` giving a BCON's entry count,
    /// `None` where it is missing.
    pub fn stale_bcons(&self, len: &dyn Fn(u32, u16) -> Option<usize>) -> Vec<Problem> {
        let mut out = Vec::new();
        let missing = |(g, i): (u32, u16)| format!("BCON 0x{i:04X} of group 0x{g:08X} doesn't exist");
        for e in self.enums.values() {
            let Some(key) = self.bcon(&e.name) else { continue };
            let Some(n) = len(key.0, key.1) else {
                out.push(problem_at(&e.at, missing(key)));
                continue;
            };
            for (v, entry) in &e.variants {
                if *entry as u16 as usize >= n {
                    out.push(problem_at(
                        &e.at,
                        format!(
                            "`{}::{v}` is entry {entry}, past the end of BCON 0x{:04X} ({n} entries)",
                            e.name, key.1
                        ),
                    ));
                }
            }
        }
        for t in self.tables.values() {
            let (Some(key), Some(l)) = (self.bcon(&t.name), self.layout(&t.name)) else {
                continue;
            };
            let Some(n) = len(key.0, key.1) else {
                out.push(problem_at(&t.at, missing(key)));
                continue;
            };
            for f in l {
                let last = usize::from(f.start) + usize::from(f.len.unwrap_or(1)) - 1;
                if last >= n {
                    out.push(problem_at(
                        &t.at,
                        format!(
                            "`{}.{}` reaches entry {last}, past the end of BCON 0x{:04X} ({n} entries)",
                            t.name, f.name, key.1
                        ),
                    ));
                }
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.trees.is_empty() && self.types.is_empty() && self.enums.is_empty() && self.tables.is_empty()
    }

    pub fn len(&self) -> usize {
        self.trees.len()
    }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => collect(&path, out),
            Ok(t) if t.is_file() && path.extension().is_some_and(|x| x == "sima") => out.push(path),
            _ => {}
        }
    }
}

fn problem_at(at: &Location, message: String) -> Problem {
    Problem {
        path: at.path.clone(),
        line: at.line,
        column: 1,
        message,
    }
}

/// Words a parameter can't be named: keywords, and names that are places in every function.
pub const RESERVED: &[&str] = &[
    "as",
    "assert",
    "await",
    "break",
    "const",
    "continue",
    "defer",
    "else",
    "enum",
    "extern",
    "false",
    "fn",
    "for",
    "goto",
    "if",
    "impl",
    "in",
    "interaction",
    "interface",
    "let",
    "loop",
    "match",
    "me",
    "mod",
    "mut",
    "object",
    "pub",
    "return",
    "self",
    "Self",
    "semiglobal",
    "static",
    "struct",
    "table",
    "test",
    "true",
    "type",
    "use",
    "where",
    "while",
    "wrap",
    "temp",
    "param",
    "local",
    "stack",
    "global",
    "room",
    "hood",
    "neighbor",
    "job",
    "advert",
    "owner",
    "bcon",
    "bhav",
    "prim",
    "wide",
    "expression",
    "error",
    "chance",
    "_",
];

struct Reader<'s, 'f> {
    src: &'s str,
    path: Arc<Path>,
    file: &'f mut LibraryFile,
}

type Fail = (usize, String);

impl Reader<'_, '_> {
    /// Items up to the end, or to the `}` closing an `impl` block of `group`.
    fn items(&mut self, c: &mut Cursor, group: Option<&GroupRef>) {
        loop {
            let doc = self.doc(c);
            if group.is_some() && c.eat("}") {
                return;
            }
            if c.at_end() {
                if group.is_some() {
                    self.problem(c.pos(), "expected `}`".to_owned());
                }
                return;
            }
            let start = c.pos();
            if let Err((at, message)) = self.item(c, group, doc) {
                self.problem(at, message);
                c.set_pos(skip_item(self.src, start));
            }
        }
    }

    fn item(&mut self, c: &mut Cursor, group: Option<&GroupRef>, doc: Option<String>) -> Result<(), Fail> {
        let start = c.pos();
        let mut id = None;
        let mut temps = None;
        let mut by_number = None;
        let mut bcon = None;
        let mut yields = None;
        let mut inline = None;
        let mut attrs = 0;
        while c.eat("#[") {
            let at = c.pos();
            attrs += 1;
            match c.ident() {
                Some("inline") => inline = Some(at),
                Some("effects") => yields = Some((at, effects_attr(c)?)),
                Some("bhav") => {
                    c.expect("(").map_err(fail)?;
                    id = Some((at, c.u16().map_err(fail)?));
                    c.expect(")").map_err(fail)?;
                }
                Some("group") => {
                    c.expect("(").map_err(fail)?;
                    by_number = Some(c.u32().map_err(fail)?);
                    c.expect(")").map_err(fail)?;
                }
                Some("results") => temps = Some((at, results_attr(c, at)?)),
                Some("bcon") => {
                    c.expect("(").map_err(fail)?;
                    c.skip_ws();
                    let group = if matches!(c.peek(), Some(ch) if ch.is_ascii_digit()) {
                        GroupRef::Id(c.u32().map_err(fail)?)
                    } else {
                        match c.ident() {
                            Some("global") => GroupRef::Global,
                            Some(n) => GroupRef::Named(n.to_owned()),
                            None => return Err((c.pos(), "expected a group".to_owned())),
                        }
                    };
                    c.expect(",").map_err(fail)?;
                    let instance = c.u16().map_err(fail)?;
                    c.expect(")").map_err(fail)?;
                    bcon = Some(BconRef { group, instance });
                }
                // Attributes of the declarations read past.
                Some(_) => {
                    let mut depth = 1;
                    while depth > 0 {
                        c.skip_ws();
                        let rest = &self.src[c.pos()..];
                        let Some(ch) = rest.chars().next() else {
                            return Err((at, "expected `]`".to_owned()));
                        };
                        if ch == '"' {
                            c.string().map_err(fail)?;
                            continue;
                        }
                        depth += match ch {
                            '[' => 1,
                            ']' => -1,
                            _ => 0,
                        };
                        c.set_pos(c.pos() + ch.len_utf8());
                    }
                    continue;
                }
                None => return Err((at, "expected an attribute".to_owned())),
            }
            c.expect("]").map_err(fail)?;
        }
        let at = c.pos();
        if let Some(inline_at) = inline {
            if attrs > 1 {
                return Err((inline_at, "a wrapper takes only `#[inline]`".to_owned()));
            }
            if group.is_some() {
                return Err((inline_at, "a wrapper goes outside `impl` blocks".to_owned()));
            }
            if c.peek_ident() != Some("fn") {
                return Err((at, "`#[inline]` goes on a function".to_owned()));
            }
            return self.wrapper(c, doc, start);
        }
        if let (Some((effects_at, _)), false) = (yields, c.peek_ident() == Some("extern")) {
            return Err((effects_at, "`#[effects(…)]` goes on a tree or a method".to_owned()));
        }
        let table = c.peek_ident() == Some("table");
        if bcon.is_some() && !table && c.peek_ident() != Some("enum") {
            return Err((at, "`#[bcon(…)]` goes on an enum or a table".to_owned()));
        }
        if c.eat_keyword("impl") {
            if group.is_some() {
                return Err((at, "an `impl` block can't hold another".to_owned()));
            }
            let name = c.ident().ok_or_else(|| (c.pos(), "expected a type".to_owned()))?;
            if c.eat(":") {
                c.ident().ok_or_else(|| (c.pos(), "expected an interface".to_owned()))?;
            }
            let g = match by_number {
                Some(n) => GroupRef::Id(n),
                None => GroupRef::Named(name.to_owned()),
            };
            c.expect("{").map_err(fail)?;
            self.items(c, Some(&g));
            return Ok(());
        }
        let kind = match c.peek_ident() {
            Some("object") => Some(TypeKind::Object),
            Some("semiglobal") => Some(TypeKind::Semiglobal),
            Some("interface") => Some(TypeKind::Interface),
            _ => None,
        };
        if let Some(kind) = kind {
            if group.is_some() {
                return Err((at, "a type goes outside `impl` blocks".to_owned()));
            }
            if id.is_some() || temps.is_some() {
                return Err((at, "a type takes only `#[group(…)]`".to_owned()));
            }
            if kind == TypeKind::Interface && by_number.is_some() {
                return Err((at, "an interface has no group".to_owned()));
            }
            c.ident();
            return self.type_decl(c, kind, by_number, doc, start);
        }
        if table || c.peek_ident() == Some("enum") {
            if group.is_some() {
                return Err((at, "an enum or a table goes outside `impl` blocks".to_owned()));
            }
            if id.is_some() || temps.is_some() || by_number.is_some() {
                return Err((at, "an enum or a table takes only `#[bcon(…)]`".to_owned()));
            }
            c.ident();
            if table {
                let bcon = bcon.ok_or_else(|| (at, "a table needs `#[bcon(…)]`".to_owned()))?;
                return self.table_decl(c, bcon, doc, start);
            }
            return self.enum_decl(c, bcon, doc, start);
        }
        if by_number.is_some() {
            return Err((at, "`#[group(…)]` goes on an `impl` block or a type".to_owned()));
        }
        if !c.eat_keyword("extern") {
            // `enum`, `table`, `semiglobal`, `object`, `interface`, `use` and the rest.
            let at = c.pos();
            if c.ident().is_none() {
                return Err((at, "expected a declaration".to_owned()));
            }
            c.set_pos(skip_item(self.src, start));
            return Ok(());
        }
        c.expect_keyword("fn").map_err(fail)?;
        let name_at = c.pos();
        let name = c
            .ident()
            .ok_or_else(|| (c.pos(), "expected the function's name".to_owned()))?
            .to_owned();
        if RESERVED.contains(&name.as_str()) {
            return Err((name_at, format!("`{name}` is reserved")));
        }
        let Some((id_at, instance)) = id else {
            return Err((at, "a tree's declaration needs `#[bhav(0x…)]`".to_owned()));
        };
        let scope = Scope::of_tree(u32::from(instance));
        let group = match (group, scope) {
            (None, Some(Scope::Global)) => GroupRef::Global,
            (None, _) => {
                return Err((
                    id_at,
                    "a private or semi-global tree goes in the `impl` block of its group".to_owned(),
                ));
            }
            (Some(_), Some(Scope::Global) | None) => {
                return Err((id_at, "a global tree goes outside `impl` blocks".to_owned()));
            }
            (Some(g), _) => g.clone(),
        };
        let Signature {
            me,
            receiver,
            params,
            results,
        } = signature(c, temps)?;
        c.expect(";").map_err(fail)?;
        let end = c.end();
        let line = self.src[..start].matches('\n').count() + 1;
        self.file.trees.push(TreeDecl {
            group,
            instance,
            name,
            doc,
            me,
            receiver,
            params,
            results,
            yields: yields.map(|(_, y)| y),
            at: Location {
                path: self.path.clone(),
                start,
                end,
                line,
            },
        });
        Ok(())
    }

    /// An `#[inline]` wrapper, at its `fn`.
    fn wrapper(&mut self, c: &mut Cursor, doc: Option<String>, start: usize) -> Result<(), Fail> {
        let at = c.pos();
        let end = skip_item(self.src, at);
        let (f, returns) = crate::parse::wrapper(&self.src[at..end]).map_err(|e| (at + e.offset, e.message))?;
        let line = self.src[..start].matches('\n').count() + 1;
        let location = Location {
            path: self.path.clone(),
            start,
            end,
            line,
        };
        let w = Wrapper::new(f, returns, doc, location).map_err(|m| (at, m))?;
        self.file.wrappers.push(w);
        c.set_pos(end);
        Ok(())
    }

    /// An object type after its keyword.
    fn type_decl(
        &mut self,
        c: &mut Cursor,
        kind: TypeKind,
        group: Option<u32>,
        doc: Option<String>,
        start: usize,
    ) -> Result<(), Fail> {
        let name_at = c.pos();
        let name = c
            .ident()
            .ok_or_else(|| (c.pos(), "expected the type's name".to_owned()))?
            .to_owned();
        if RESERVED.contains(&name.as_str()) || crate::types::BUILT_IN.contains(&name.as_str()) {
            return Err((name_at, format!("`{name}` is reserved")));
        }
        let base = if c.eat(":") {
            if kind == TypeKind::Semiglobal {
                return Err((c.pos(), "a semi-global links nothing".to_owned()));
            }
            Some(
                c.ident()
                    .ok_or_else(|| (c.pos(), "expected a semi-global type".to_owned()))?
                    .to_owned(),
            )
        } else {
            None
        };
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        if kind == TypeKind::Interface {
            if !c.eat(";") {
                c.expect("{").map_err(fail)?;
                loop {
                    let doc = self.doc(c);
                    if c.eat("}") {
                        break;
                    }
                    let m = self.method(c, doc)?;
                    if methods.iter().any(|n: &MethodDecl| n.name == m.name) {
                        return Err((m.at.start, format!("two methods are named `{}`", m.name)));
                    }
                    methods.push(m);
                }
            }
        } else if !c.eat(";") {
            c.expect("{").map_err(fail)?;
            let mut next = 0u16;
            while !c.eat("}") {
                if !fields.is_empty() {
                    c.expect(",").map_err(fail)?;
                    if c.eat("}") {
                        break;
                    }
                }
                let at = c.pos();
                let f = c.ident().ok_or_else(|| (c.pos(), "expected a field".to_owned()))?;
                if crate::types::is_member(f) || RESERVED.contains(&f) {
                    return Err((at, format!("`{f}` can't name a field")));
                }
                if fields.iter().any(|g: &FieldDecl| g.name == f) {
                    return Err((at, format!("two fields are named `{f}`")));
                }
                c.expect(":").map_err(fail)?;
                let t = ty(c)?;
                let index = if c.eat("@") { c.u16().map_err(fail)? } else { next };
                if fields.iter().any(|g: &FieldDecl| g.index == index) {
                    return Err((at, format!("two fields are attribute {index}")));
                }
                next = index.wrapping_add(1);
                fields.push(FieldDecl {
                    name: f.to_owned(),
                    ty: t,
                    index,
                });
            }
        }
        let line = self.src[..start].matches('\n').count() + 1;
        self.file.types.push(TypeDecl {
            kind,
            name,
            group,
            base,
            fields,
            methods,
            doc,
            at: Location {
                path: self.path.clone(),
                start,
                end: c.end(),
                line,
            },
        });
        Ok(())
    }

    /// A literal enum after its keyword.
    fn enum_decl(
        &mut self,
        c: &mut Cursor,
        bcon: Option<BconRef>,
        doc: Option<String>,
        start: usize,
    ) -> Result<(), Fail> {
        let name_at = c.pos();
        let name = c
            .ident()
            .ok_or_else(|| (c.pos(), "expected the enum's name".to_owned()))?
            .to_owned();
        if RESERVED.contains(&name.as_str()) || crate::types::BUILT_IN.contains(&name.as_str()) {
            return Err((name_at, format!("`{name}` is reserved")));
        }
        c.expect("{").map_err(fail)?;
        let mut variants: Vec<(String, i16)> = Vec::new();
        let mut next = 0i64;
        while !c.eat("}") {
            if !variants.is_empty() {
                c.expect(",").map_err(fail)?;
                if c.eat("}") {
                    break;
                }
            }
            let at = c.pos();
            let v = c.ident().ok_or_else(|| (c.pos(), "expected a variant".to_owned()))?;
            if RESERVED.contains(&v) {
                return Err((at, format!("`{v}` is reserved")));
            }
            if variants.iter().any(|(w, _)| w == v) {
                return Err((at, format!("two variants are named `{v}`")));
            }
            let value = if bcon.is_some() && c.eat("=") {
                return Err((at, "an enum over a BCON names entries: `@ n`".to_owned()));
            } else if bcon.is_some() && c.eat("@") {
                c.int_in(0, 0x7FFF).map_err(fail)?
            } else if bcon.is_none() && c.eat("=") {
                c.int_in(-0x8000, 0xFFFF).map_err(fail)?
            } else if next > 0x7FFF {
                return Err((at, format!("`{v}` would be {next}, past `i16`")));
            } else {
                next
            };
            let value = value as u16 as i16;
            next = i64::from(value) + 1;
            variants.push((v.to_owned(), value));
        }
        let line = self.src[..start].matches('\n').count() + 1;
        self.file.enums.push(EnumDecl {
            name,
            variants,
            bcon,
            doc,
            at: Location {
                path: self.path.clone(),
                start,
                end: c.end(),
                line,
            },
        });
        Ok(())
    }

    /// An interface's method, from its attributes to its `;`.
    fn method(&mut self, c: &mut Cursor, doc: Option<String>) -> Result<MethodDecl, Fail> {
        let start = c.pos();
        let (mut tree_name, mut temps) = (None, None);
        let (mut semiglobal, mut global) = (true, true);
        let mut yields = false;
        while c.eat("#[") {
            let at = c.pos();
            match c.ident() {
                Some("effects") => yields = effects_attr(c)?,
                Some("tree_name") => {
                    c.expect("(").map_err(fail)?;
                    c.skip_ws();
                    let name = c.string().map_err(fail)?;
                    tree_name = Some(String::from_utf8_lossy(&name).into_owned());
                    let mut scopes = Vec::new();
                    while c.eat(",") {
                        let s_at = c.pos();
                        match c.ident() {
                            Some(s @ ("private" | "semiglobal" | "global")) if !scopes.contains(&s) => scopes.push(s),
                            _ => return Err((s_at, "expected `private`, `semiglobal` or `global` once".to_owned())),
                        }
                    }
                    c.expect(")").map_err(fail)?;
                    if !scopes.is_empty() {
                        if !scopes.contains(&"private") {
                            return Err((at, "the search always takes the private trees".to_owned()));
                        }
                        semiglobal = scopes.contains(&"semiglobal");
                        global = scopes.contains(&"global");
                    }
                }
                Some("results") => temps = Some((at, results_attr(c, at)?)),
                _ => {
                    return Err((
                        at,
                        "a method takes `#[tree_name(…)]`, `#[results(…)]` and `#[effects(…)]`".to_owned(),
                    ));
                }
            }
            c.expect("]").map_err(fail)?;
        }
        let at = c.pos();
        c.expect_keyword("fn").map_err(fail)?;
        let name_at = c.pos();
        let name = c
            .ident()
            .ok_or_else(|| (c.pos(), "expected the method's name".to_owned()))?
            .to_owned();
        if RESERVED.contains(&name.as_str()) || crate::types::is_member(&name) {
            return Err((name_at, format!("`{name}` is reserved")));
        }
        let tree_name = tree_name.ok_or_else(|| (at, "a method needs `#[tree_name(\"…\")]`".to_owned()))?;
        let sig = signature(c, temps)?;
        if sig.receiver {
            return Err((
                at,
                "a method is called on the stack object; it takes no `self`".to_owned(),
            ));
        }
        if sig.params.len() > 4 {
            return Err((at, "a method takes at most 4 arguments".to_owned()));
        }
        c.expect(";").map_err(fail)?;
        let line = self.src[..start].matches('\n').count() + 1;
        Ok(MethodDecl {
            name,
            tree_name,
            semiglobal,
            global,
            me: sig.me,
            yields,
            params: sig.params,
            results: sig.results,
            doc,
            at: Location {
                path: self.path.clone(),
                start,
                end: c.end(),
                line,
            },
        })
    }

    /// A table after its keyword.
    fn table_decl(&mut self, c: &mut Cursor, bcon: BconRef, doc: Option<String>, start: usize) -> Result<(), Fail> {
        let name_at = c.pos();
        let name = c
            .ident()
            .ok_or_else(|| (c.pos(), "expected the table's name".to_owned()))?
            .to_owned();
        if RESERVED.contains(&name.as_str()) || crate::types::BUILT_IN.contains(&name.as_str()) {
            return Err((name_at, format!("`{name}` is reserved")));
        }
        c.expect("{").map_err(fail)?;
        let mut fields: Vec<TableField> = Vec::new();
        while !c.eat("}") {
            if !fields.is_empty() {
                c.expect(",").map_err(fail)?;
                if c.eat("}") {
                    break;
                }
            }
            let at = c.pos();
            let f = c.ident().ok_or_else(|| (c.pos(), "expected a field".to_owned()))?;
            if RESERVED.contains(&f) {
                return Err((at, format!("`{f}` can't name a field")));
            }
            if fields.iter().any(|g| g.name == f) {
                return Err((at, format!("two fields are named `{f}`")));
            }
            c.expect(":").map_err(fail)?;
            let (t, len) = if c.eat("[") {
                let t = ty(c)?;
                c.expect(";").map_err(fail)?;
                c.skip_ws();
                let len = if matches!(c.peek(), Some(ch) if ch.is_ascii_digit()) {
                    Len::Count(c.int_in(1, 0x7FFF).map_err(fail)? as u16)
                } else {
                    Len::Enum(
                        c.ident()
                            .ok_or_else(|| (c.pos(), "expected a length or an enum".to_owned()))?
                            .to_owned(),
                    )
                };
                c.expect("]").map_err(fail)?;
                (t, Some(len))
            } else {
                (ty(c)?, None)
            };
            let entry = if c.eat("@") {
                Some(c.int_in(0, 0x7FFF).map_err(fail)? as u16)
            } else {
                None
            };
            fields.push(TableField {
                name: f.to_owned(),
                ty: t,
                len,
                entry,
            });
        }
        let line = self.src[..start].matches('\n').count() + 1;
        self.file.tables.push(TableDecl {
            name,
            bcon,
            fields,
            doc,
            at: Location {
                path: self.path.clone(),
                start,
                end: c.end(),
                line,
            },
        });
        Ok(())
    }

    /// The `///` lines before the next item, leaving the cursor at the item.
    fn doc(&mut self, c: &mut Cursor) -> Option<String> {
        let mut lines = Vec::new();
        let mut pos = c.pos();
        loop {
            let rest = &self.src[pos..];
            let trimmed = rest.trim_start();
            pos += rest.len() - trimmed.len();
            let line_end = trimmed.find('\n').unwrap_or(trimmed.len());
            if let Some(text) = trimmed.strip_prefix("///").filter(|t| !t.starts_with('/')) {
                let text = &text[..line_end - 3];
                lines.push(text.strip_prefix(' ').unwrap_or(text).trim_end().to_owned());
            } else if trimmed.starts_with("//") {
                lines.clear();
            } else {
                break;
            }
            pos += line_end;
        }
        c.set_pos(pos);
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    fn problem(&mut self, at: usize, message: String) {
        let before = &self.src[..at.min(self.src.len())];
        self.file.problems.push(Problem {
            path: self.path.clone(),
            line: before.matches('\n').count() + 1,
            column: before.rfind('\n').map_or(before.len(), |n| before.len() - n - 1) + 1,
            message,
        });
    }
}

/// A function's parameters and results, from `(`, with `temps` from `#[results(…)]`.
struct Signature {
    me: Option<Option<Type>>,
    receiver: bool,
    params: Vec<ParamDecl>,
    results: Option<ResultsDecl>,
}

fn signature(c: &mut Cursor, temps: Option<(usize, Vec<u16>)>) -> Result<Signature, Fail> {
    c.expect("(").map_err(fail)?;
    let (mut me, mut receiver, mut params) = (None, false, Vec::new());
    let mut first = true;
    while !c.eat(")") {
        if !first {
            c.expect(",").map_err(fail)?;
            if c.eat(")") {
                break;
            }
        }
        let at = c.pos();
        first = false;
        if c.eat_keyword("self") {
            if receiver || me.is_some() || !params.is_empty() {
                return Err((at, "`self` comes first".to_owned()));
            }
            receiver = true;
            continue;
        }
        if c.eat_keyword("me") {
            if !params.is_empty() || me.is_some() {
                return Err((at, "`me` comes before the parameters".to_owned()));
            }
            me = Some(if c.eat(":") { Some(ty(c)?) } else { None });
            continue;
        }
        let p = c.ident().ok_or_else(|| (c.pos(), "expected a parameter".to_owned()))?;
        if p != "_" && RESERVED.contains(&p) {
            return Err((at, format!("`{p}` is reserved")));
        }
        if p != "_" && params.iter().any(|q: &ParamDecl| q.name.as_deref() == Some(p)) {
            return Err((at, format!("two parameters are named `{p}`")));
        }
        c.expect(":").map_err(fail)?;
        let t = ty(c)?;
        params.push(ParamDecl {
            name: (p != "_").then(|| p.to_owned()),
            ty: t,
        });
    }
    c.expect("->").map_err(fail)?;
    let rt_at = c.pos();
    let rt = ty(c)?;
    let (option, types) = match rt {
        Type::Name(n) if n == "bool" => (false, Vec::new()),
        Type::Option(inner) => match *inner {
            Type::Tuple(items) => (true, items),
            t => (true, vec![t]),
        },
        Type::Tuple(items) => (false, items),
        t => (false, vec![t]),
    };
    let results = if types.is_empty() {
        if option {
            return Err((rt_at, "`Option` holds a value".to_owned()));
        }
        if let Some((at, _)) = temps {
            return Err((at, "`#[results(…)]` needs results".to_owned()));
        }
        None
    } else {
        let temps = match temps {
            Some((_, list)) if list.len() == types.len() => list,
            Some((at, _)) => return Err((at, "`#[results(…)]` names a temp per result".to_owned())),
            None if types.len() > 8 => return Err((rt_at, "at most 8 results".to_owned())),
            None => (0..types.len() as u16).collect(),
        };
        if temps.windows(2).any(|w| w[0] >= w[1]) {
            return Err((rt_at, "results are in increasing temps".to_owned()));
        }
        Some(ResultsDecl { types, temps, option })
    };
    Ok(Signature {
        me,
        receiver,
        params,
        results,
    })
}

/// The temps of `#[results(…)]`, after its name.
/// `(yield)` or `(!yield)` after `#[effects`: whether the tree can yield.
fn effects_attr(c: &mut Cursor) -> Result<bool, Fail> {
    c.expect("(").map_err(fail)?;
    let yields = !c.eat("!");
    c.skip_ws();
    let at = c.pos();
    if c.ident() != Some("yield") {
        return Err((at, "expected `yield` or `!yield`".to_owned()));
    }
    c.expect(")").map_err(fail)?;
    Ok(yields)
}

/// The attribute [`effects_attr`] reads.
pub fn effects_text(yields: bool) -> String {
    format!("#[effects({}yield)]", if yields { "" } else { "!" })
}

fn results_attr(c: &mut Cursor, at: usize) -> Result<Vec<u16>, Fail> {
    c.expect("(").map_err(fail)?;
    let mut list = Vec::new();
    while !c.eat(")") {
        if !list.is_empty() {
            c.expect(",").map_err(fail)?;
        }
        c.skip_ws();
        let r = DataRef::parse(c).map_err(fail)?;
        if r.owner != TEMP || r.value >= 8 {
            return Err((at, "results are temps 0 to 7".to_owned()));
        }
        list.push(r.value);
    }
    Ok(list)
}

fn fail(e: simantics_asm::AsmError) -> Fail {
    (e.offset, e.message)
}

/// A type: a name, `Option<T>`, or a tuple.
pub fn ty(c: &mut Cursor) -> Result<Type, Fail> {
    if c.eat("(") {
        let mut items = Vec::new();
        while !c.eat(")") {
            if !items.is_empty() {
                c.expect(",").map_err(fail)?;
                if c.eat(")") {
                    break;
                }
            }
            items.push(ty(c)?);
        }
        if items.len() < 2 {
            return Err((c.pos(), "a tuple has two types or more".to_owned()));
        }
        return Ok(Type::Tuple(items));
    }
    let at = c.pos();
    let name = c.ident().ok_or_else(|| (c.pos(), "expected a type".to_owned()))?;
    if name == "Option" {
        c.expect("<").map_err(fail)?;
        let inner = ty(c)?;
        c.expect(">").map_err(fail)?;
        if matches!(inner, Type::Option(_)) {
            return Err((at, "`Option` of an `Option`".to_owned()));
        }
        return Ok(Type::Option(Box::new(inner)));
    }
    Ok(Type::Name(name.to_owned()))
}

/// Where the item starting at `start` ends: after the `;` or the `}` that closes it at depth
/// 0, past strings and line comments. Block comments are already blank.
fn skip_item(src: &str, start: usize) -> usize {
    let b = src.as_bytes();
    let (mut i, mut depth) = (start, 0usize);
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                i += src[i..].find('\n').unwrap_or(src.len() - i);
                continue;
            }
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'{' => depth += 1,
            b'}' => {
                if depth <= 1 {
                    return i + 1;
                }
                depth -= 1;
            }
            b';' if depth == 0 => return i + 1,
            _ => {}
        }
        i += 1;
    }
    src.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TV: &str = r#"
/// How much a Sim likes a TV channel.
#[bcon(TVGlobals, 0x2002)]
enum Like { Hate, Dislike, Neutral, Enjoy, Love }

impl TVGlobals {
    /// The channel `me` likes most.
    /// Ties are broken at random.
    #[bhav(0x200A)]
    extern fn find_max_fun_channel(me: Person, _: i16) -> Option<(Like, Channel)>;

    #[bhav(0x2016)]
    #[results(temp[1], temp[2])]
    #[effects(!yield)]
    extern fn channel_fun(me: Person, channel: Channel) -> (i16, i16);
}

#[group(0x7FE69D2A)]
impl TelevisionChannelGlobals {
    #[bhav(0x2001)]
    extern fn broken(param: i16) -> bool;
    #[bhav(0x2002)]
    extern fn fine(self) -> bool;
}

#[bhav(0x0123)]
extern fn get_motive(sim: Person, motive: Motive) -> i16;
"#;

    #[test]
    fn parses_tree_declarations() {
        let f = LibraryFile::parse(Path::new("tv.sima"), 0, TV);
        assert_eq!(f.problems.len(), 1, "{:?}", f.problems);
        assert!(f.problems[0].message.contains("`param` is reserved"));
        let names: Vec<&str> = f.trees.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["find_max_fun_channel", "channel_fun", "fine", "get_motive"]);
        let find = &f.trees[0];
        assert_eq!(find.group, GroupRef::Named("TVGlobals".to_owned()));
        assert_eq!(
            find.doc.as_deref(),
            Some("The channel `me` likes most.\nTies are broken at random.")
        );
        assert_eq!(find.me, Some(Some(Type::Name("Person".to_owned()))));
        assert_eq!(find.params.len(), 1);
        assert_eq!(find.params[0].name, None);
        let r = find.results.as_ref().unwrap();
        assert!(r.option);
        assert_eq!(r.temps, [0, 1]);
        assert!(TV[find.at.start..find.at.end].starts_with("#[bhav(0x200A)]"));
        assert!(TV[find.at.start..find.at.end].ends_with(";"));
        assert_eq!(f.trees[1].results.as_ref().unwrap().temps, [1, 2]);
        assert_eq!((find.yields, f.trees[1].yields), (None, Some(false)));
        assert_eq!(f.trees[2].group, GroupRef::Id(0x7FE6_9D2A));
        assert!(f.trees[2].receiver);
        assert_eq!(f.trees[3].group, GroupRef::Global);
    }

    #[test]
    fn printed_declarations_parse_back() {
        let f = LibraryFile::parse(Path::new("tv.sima"), 0, TV);
        let mut text = String::new();
        for t in &f.trees {
            if t.group != GroupRef::Global {
                text.push_str(&format!("impl X {{\n{}}}\n", t.item("    ")));
            } else {
                text.push_str(&t.item(""));
            }
        }
        let again = LibraryFile::parse(Path::new("tv.sima"), 0, &text);
        assert!(again.problems.is_empty(), "{:?}\n{text}", again.problems);
        let strip = |t: &TreeDecl| TreeDecl {
            group: GroupRef::Global,
            at: Location {
                path: Arc::from(Path::new("")),
                start: 0,
                end: 0,
                line: 0,
            },
            ..t.clone()
        };
        let a: Vec<_> = f.trees.iter().map(strip).collect();
        let b: Vec<_> = again.trees.iter().map(strip).collect();
        assert_eq!(a, b, "{text}");
        // The text replaces exactly the item's range.
        let find = &f.trees[1];
        let spliced = format!("{}{}{}", &TV[..find.at.start], find.text("    "), &TV[find.at.end..]);
        assert_eq!(spliced, TV);
    }

    #[test]
    fn resolves_with_the_first_folder_winning() {
        let a = LibraryFile::parse(
            Path::new("a.sima"),
            0,
            "impl TVGlobals { #[bhav(0x200A)] extern fn mine() -> bool; }",
        );
        let b = LibraryFile::parse(
            Path::new("b.sima"),
            1,
            "impl TVGlobals { #[bhav(0x200A)] extern fn shared() -> bool; }\nimpl Nobody { #[bhav(0x2000)] extern fn x() -> bool; }",
        );
        let c = LibraryFile::parse(
            Path::new("c.sima"),
            1,
            "#[group(0x7F92832C)] impl Tv { #[bhav(0x200B)] extern fn y() -> bool; #[bhav(0x200B)] extern fn z() -> bool; }",
        );
        let lib = Library { files: vec![a, b, c] };
        let d = lib.resolve(&|n| (n == "TVGlobals").then_some(0x7F92_832C));
        assert_eq!(d.tree(0x7F92_832C, 0x200A).unwrap().name, "mine");
        assert_eq!(d.tree(0x7F92_832C, 0x200B).unwrap().name, "y");
        assert_eq!(d.named("shared"), &[]);
        assert_eq!(d.len(), 2);
        assert_eq!(d.problems.len(), 2, "{:?}", d.problems);
    }

    #[test]
    fn effects_go_on_trees_and_methods() {
        let f = LibraryFile::parse(
            Path::new("e.sima"),
            0,
            "#[effects(yield)] enum E { A }\n#[bhav(0x0101)] #[effects(yield)] extern fn w() -> bool;",
        );
        assert_eq!(f.problems.len(), 1, "{:?}", f.problems);
        assert!(f.problems[0].message.contains("goes on a tree or a method"));
        assert_eq!(f.trees[0].yields, Some(true));
        assert!(f.trees[0].text("").contains("#[effects(yield)]"));
    }

    #[test]
    fn a_broken_item_leaves_the_rest() {
        let f = LibraryFile::parse(
            Path::new("x.sima"),
            0,
            "#[bhav(0x0101)] extern fn a(x: ) -> bool;\n#[bhav(0x1001)] extern fn b() -> bool;\ntable T { a: [i16; 3] }\n#[bhav(0x0102)] extern fn c() -> i16;",
        );
        let names: Vec<&str> = f.trees.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["c"]);
        let lines: Vec<usize> = f.problems.iter().map(|p| p.line).collect();
        assert_eq!(lines, [1, 2, 3], "{:?}", f.problems);
    }

    #[test]
    fn enums_count_on_from_the_variant_before() {
        let f = LibraryFile::parse(
            Path::new("x.sima"),
            0,
            "/// Moods.
enum Mood { Sad, Glum = 5, Happy, Low = -2, Lower, Top = 0xFFFF, }
#[bcon(TVGlobals, 0x2002)]
enum Like { Hate }
enum Over { A = 0x7FFF, B }
enum Twice { A, A }",
        );
        assert_eq!(f.enums.len(), 2, "{:?}", f.problems);
        assert!(f.enums[1].bcon.is_some());
        let e = &f.enums[0];
        assert_eq!(e.doc.as_deref(), Some("Moods."));
        let values: Vec<i16> = e.variants.iter().map(|(_, v)| *v).collect();
        assert_eq!(values, [0, 5, 6, -2, -1, -1]);
        let messages: Vec<&str> = f.problems.iter().map(|p| p.message.as_str()).collect();
        assert_eq!(
            messages,
            ["`B` would be 32768, past `i16`", "two variants are named `A`"]
        );
        let d = Library { files: vec![f] }.resolve(&|_| None);
        let types = crate::types::Types::build(&d, &[], &|_| Vec::new());
        let mood = types.enum_named("Mood").unwrap();
        assert_eq!((mood.variant(-1), mood.value("Happy")), (Some("Lower"), Some(6)));
    }

    #[test]
    fn bcon_declarations_claim_their_entries() {
        let f = LibraryFile::parse(
            Path::new("x.sima"),
            0,
            "#[bcon(T, 0x2002)] enum Like { Hate, Love @ 4 }
#[bcon(T, 0x2001)] table Tuning { fun_max: [i16; Like], extra: [bool; 2] @ 8 }
#[bcon(T, 0x2001)] table Clash { other: i16 @ 9 }
#[bcon(T, 0x2002)] enum Alias { Hated }
#[bcon(T, 0x2002)] enum Far { Gone @ 6 }
#[bcon(Nobody, 0x2003)] enum Lost { A }
#[bcon(T, 0x2004)] table Inner { a: [i16; 3], b: i16 @ 1 }
#[bcon(T, 0x2005)] enum Wrong { A = 1 }
#[bcon(T, 0x2005)] extern fn x() -> bool;
table Bare { a: i16 }",
        );
        let messages: Vec<&str> = f.problems.iter().map(|p| p.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "an enum over a BCON names entries: `@ n`",
                "`#[bcon(…)]` goes on an enum or a table",
                "a table needs `#[bcon(…)]`"
            ]
        );
        let d = Library { files: vec![f] }.resolve(&|n| (n == "T").then_some(0x7F00_0002));
        let messages: Vec<&str> = d.problems.iter().map(|p| p.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "entry 0 of BCON 0x2002 in group 0x7F000002 is `Like`'s",
                "no group is named `Nobody`",
                "entry 9 of BCON 0x2001 in group 0x7F000002 is `Tuning`'s",
                "fields `a` and `b` share entry 1",
            ]
        );
        let layout = d.layout("Tuning").unwrap();
        assert_eq!((layout[0].start, layout[0].len, layout[1].start), (0, Some(5), 8));
        let stale = d.stale_bcons(&|_, i| (i == 0x2002).then_some(5));
        let messages: Vec<&str> = stale.iter().map(|p| p.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "`Far::Gone` is entry 6, past the end of BCON 0x2002 (5 entries)",
                "BCON 0x2001 of group 0x7F000002 doesn't exist",
            ]
        );
        let types = crate::types::Types::build(&d, &[], &|_| Vec::new());
        assert_eq!(
            types.constant(0x7F00_0002, 0x2001, 4).as_deref(),
            Some("Tuning.fun_max[Like::Love]")
        );
        assert_eq!(
            types.constant(0x7F00_0002, 0x2001, 2).as_deref(),
            Some("Tuning.fun_max[2]")
        );
        assert_eq!(
            types.constant(0x7F00_0002, 0x2001, 9).as_deref(),
            Some("Tuning.extra[1]")
        );
        assert_eq!(types.constant(0x7F00_0002, 0x2002, 4).as_deref(), Some("Like::Love"));
        assert_eq!(types.constant(0x7F00_0002, 0x2002, 6).as_deref(), Some("Far::Gone"));
        assert!(types.enumeration(&Type::Name("Like".to_owned())).is_none());
        assert!(types.knows(&Type::Name("Like".to_owned())));
    }
}
