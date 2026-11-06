//! Library declarations (`docs/annotated-decompile.md`): bodiless `.sima` files under the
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
//! variant the value after the one before, from 0, or `= n`. Enums over a BCON
//! (`#[bcon(…)]`) and tables are read past.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use simantics_asm::cursor::Cursor;
use simantics_asm::owner::{DataRef, TEMP};
use simantics_asm::symbols::Scope;

use crate::ast::Type;
use crate::parse::blank_block_comments;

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

/// A literal enum's declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumDecl {
    pub name: String,
    pub variants: Vec<(String, i16)>,
    pub doc: Option<String>,
    pub at: Location,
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
        let mut files = Vec::new();
        for (root, folder) in folders.iter().enumerate() {
            let mut paths = Vec::new();
            collect(folder, &mut paths);
            paths.sort();
            for path in paths {
                match std::fs::read_to_string(&path) {
                    Ok(text) => files.push(LibraryFile::parse(&path, root, &text)),
                    Err(e) => files.push(LibraryFile {
                        path: Arc::from(path.as_path()),
                        root,
                        trees: Vec::new(),
                        types: Vec::new(),
                        enums: Vec::new(),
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
        // Object types and enums share one namespace.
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
        }
        d
    }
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
    /// Declarations left out: a group name nothing resolves, a tree declared twice.
    pub problems: Vec<Problem>,
}

impl Declarations {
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

    pub fn is_empty(&self) -> bool {
        self.trees.is_empty() && self.types.is_empty() && self.enums.is_empty()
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
        let mut bcon = false;
        while c.eat("#[") {
            let at = c.pos();
            match c.ident() {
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
                Some("results") => {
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
                    temps = Some((at, list));
                }
                // Attributes of the declarations read past.
                Some(name) => {
                    bcon |= name == "bcon";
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
        if !bcon && c.peek_ident() == Some("enum") {
            if group.is_some() {
                return Err((at, "an enum goes outside `impl` blocks".to_owned()));
            }
            if id.is_some() || temps.is_some() || by_number.is_some() {
                return Err((at, "an enum takes no attributes".to_owned()));
            }
            c.ident();
            return self.enum_decl(c, doc, start);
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
            at: Location {
                path: self.path.clone(),
                start,
                end,
                line,
            },
        });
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
        if kind == TypeKind::Interface {
            // Methods come with interfaces' calls; their bodies are read past.
            if !c.eat(";") {
                c.expect("{").map_err(fail)?;
                let open = c.pos() - 1;
                c.set_pos(skip_item(self.src, open));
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
    fn enum_decl(&mut self, c: &mut Cursor, doc: Option<String>, start: usize) -> Result<(), Fail> {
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
            let value = if c.eat("=") {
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
    fn a_broken_item_leaves_the_rest() {
        let f = LibraryFile::parse(
            Path::new("x.sima"),
            0,
            "#[bhav(0x0101)] extern fn a(x: ) -> bool;\n#[bhav(0x1001)] extern fn b() -> bool;\ntable T { a: [i16; 3] }\n#[bhav(0x0102)] extern fn c() -> i16;",
        );
        let names: Vec<&str> = f.trees.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["c"]);
        assert_eq!(f.problems.len(), 2, "{:?}", f.problems);
        assert_eq!(f.problems[1].line, 2);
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
        assert_eq!(f.enums.len(), 1, "{:?}", f.problems);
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
}
