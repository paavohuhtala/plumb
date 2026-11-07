//! One read of a source tree: its problems as `plumb check` reports them, and what the names of
//! its `.sima` files refer to.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use plumb_core::{Package, ResourceKey, TypeId};
use plumb_source::sima::{Compiled, Declared, Map, Sima, SimaFile};
use plumb_source::{Diagnostic, Diagnostics, Manifest, Names, PackageSymbols, Resources, SourceTree};
use sima::library::Declarations;
use sima::parse::Name;
use sima_source::Compiler;
use simantics_asm::Scope;
use simantics_asm::symbols::Symbols;

use crate::Host;

/// A problem in a file of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Byte range; `None` for the whole file.
    pub span: Option<std::ops::Range<usize>>,
    pub message: String,
    pub warning: bool,
}

/// What a name refers to: what a hover says, and where its definition is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub start: usize,
    pub end: usize,
    /// Markdown.
    pub hover: String,
    pub definition: Option<Place>,
}

/// A place in a file: in the tree (by its path) or elsewhere, such as a library file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Tree { path: String, offset: usize },
    File { path: PathBuf, offset: usize },
}

/// A definition before the tree's files are known.
#[derive(Debug, Clone)]
enum Target {
    /// A resource of the tree, and text that its file holds where the definition is.
    Key(ResourceKey, Vec<String>, Option<Place>),
    File(PathBuf, usize),
}

#[derive(Debug, Default)]
pub struct Analysis {
    /// By the file's path in the tree.
    pub problems: BTreeMap<String, Vec<Problem>>,
    /// By the `.sima` file's path in the tree, in order.
    pub names: BTreeMap<String, Vec<Resolved>>,
}

impl Analysis {
    /// What the name at `offset` of `path` refers to.
    pub fn name_at(&self, path: &str, offset: usize) -> Option<&Resolved> {
        self.names
            .get(path)?
            .iter()
            .filter(|n| n.start <= offset && offset <= n.end)
            .min_by_key(|n| n.end - n.start)
    }
}

/// The tree at `root`, with `open` (paths in the tree to text) over its files.
pub fn read(root: &Path, open: &HashMap<String, String>) -> anyhow::Result<SourceTree> {
    let mut tree = SourceTree::read(root)?;
    for (path, text) in open {
        tree.files.insert(path.clone(), text.as_bytes().to_vec());
    }
    Ok(tree)
}

/// The game, if `tree`'s manifest needs it.
pub fn game_for(tree: &SourceTree, host: &dyn Host) -> Option<Arc<Package>> {
    let manifest = Manifest::of(tree).ok()?;
    (manifest.names == Names::Game || manifest.omit_unchanged)
        .then(|| host.game())
        .flatten()
}

/// Reads `tree`, building it as `plumb check` does.
pub fn analyse(tree: &SourceTree, host: &dyn Host) -> Analysis {
    let game = game_for(tree, host);
    let base = game.as_deref().map(|g| PackageSymbols::new(g));
    let hook = Hook {
        declarations: host.declarations(),
        failed: Mutex::new(Vec::new()),
        warned: Mutex::new(Vec::new()),
        names: Mutex::new(BTreeMap::new()),
    };
    let built = plumb_source::build(
        tree,
        &plumb_source::BuildOptions {
            base: base.as_ref(),
            sima: Some(&hook),
            colours: None,
        },
    );
    let mut out = Analysis::default();
    let mut problems: Vec<(Diagnostic, bool)> = Vec::new();
    let origin: BTreeMap<ResourceKey, String> = match &built {
        Err(Diagnostics(found)) => {
            problems.extend(found.iter().cloned().map(|d| (d, false)));
            BTreeMap::new()
        }
        Ok(b) => {
            let resources = Map(&b.resources);
            let symbols = PackageSymbols::layered(&resources, base.as_ref());
            for g in sima_source::yielding_guards(&resources, &symbols) {
                let file = b.origin.get(&g.ttab).copied().unwrap_or_default();
                let text = String::from_utf8_lossy(tree.files.get(file).map_or(&[][..], |d| d.as_slice()));
                let message = format!(
                    "the guard 0x{:04X} may yield, and the game runs guards at once: error 1105",
                    g.guard
                );
                let key = format!("interaction[{}].guard", g.interaction);
                problems.push((Diagnostic::at_key(file, &text, &key, message), true));
            }
            b.origin.iter().map(|(k, p)| (*k, (*p).to_owned())).collect()
        }
    };
    problems.extend(lock(&hook.failed).drain(..).map(|d| (d, false)));
    problems.extend(lock(&hook.warned).drain(..).map(|d| (d, true)));
    for (d, warning) in problems {
        out.problems.entry(d.file.clone()).or_default().push(Problem {
            span: d.at.as_ref().map(|l| l.span.clone()),
            message: d.message,
            warning,
        });
    }
    for (path, names) in std::mem::take(&mut *lock(&hook.names)) {
        let resolved = names
            .into_iter()
            .map(|(start, end, hover, target)| Resolved {
                start,
                end,
                hover,
                definition: target.and_then(|t| place(t, &origin, tree)),
            })
            .collect();
        out.names.insert(path, resolved);
    }
    out
}

fn place(t: Target, origin: &BTreeMap<ResourceKey, String>, tree: &SourceTree) -> Option<Place> {
    match t {
        Target::File(path, offset) => Some(Place::File { path, offset }),
        Target::Key(key, texts, fallback) => match origin.get(&key) {
            Some(path) => {
                let text = tree
                    .files
                    .get(path)
                    .map(|d| String::from_utf8_lossy(d).into_owned())
                    .unwrap_or_default();
                let offset = texts.iter().find_map(|t| text.find(t.as_str())).unwrap_or(0);
                Some(Place::Tree {
                    path: path.clone(),
                    offset,
                })
            }
            None => fallback,
        },
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

type Found = Vec<(usize, usize, String, Option<Target>)>;

/// Compiles as the build does, keeping each file's problems aside so the build goes on to
/// give every file's place, and reads what the files' names refer to.
struct Hook {
    declarations: Option<Arc<Declarations>>,
    failed: Mutex<Vec<Diagnostic>>,
    /// What compiled but may not be meant.
    warned: Mutex<Vec<Diagnostic>>,
    names: Mutex<BTreeMap<String, Found>>,
}

impl Sima for Hook {
    fn declared(&self, path: &str, text: &str) -> Result<Vec<Declared>, Diagnostic> {
        Compiler.declared(path, text)
    }

    fn compile(&self, files: &[SimaFile], resources: &dyn Resources, symbols: &PackageSymbols) -> Vec<Compiled> {
        let mut warned = Vec::new();
        let compiled = Compiler.compile_warning(files, resources, symbols, &mut warned);
        lock(&self.warned).extend(warned);
        let types = sima_source::types(symbols);
        for f in files {
            let Some(first) = sima_source::first_tree(f) else {
                continue;
            };
            let names = symbols.for_tree(f.group, first);
            let Ok((_, named)) = sima::parse::parse_names(f.text, names.clone(), Some(types.clone())) else {
                continue;
            };
            let cx = Cx {
                symbols: &names,
                group: f.group,
                declarations: self.declarations.as_deref(),
            };
            let resolved = named
                .into_iter()
                .filter_map(|n| {
                    let (hover, target) = cx.resolve(&n.name)?;
                    Some((n.start, n.end, hover, target))
                })
                .collect();
            lock(&self.names).insert(f.path.to_owned(), resolved);
        }
        compiled
            .into_iter()
            .map(|c| match c {
                Ok(trees) => Ok(trees),
                Err(found) => {
                    lock(&self.failed).extend(found);
                    Ok(Vec::new())
                }
            })
            .collect()
    }

    fn decompile(
        &self,
        resources: &dyn Resources,
        symbols: &PackageSymbols,
        keys: &[ResourceKey],
    ) -> Vec<Result<String, String>> {
        Compiler.decompile(resources, symbols, keys)
    }

    fn equivalent(
        &self,
        resources: &dyn Resources,
        symbols: &PackageSymbols,
        key: ResourceKey,
        built: &[u8],
    ) -> Result<(), String> {
        Compiler.equivalent(resources, symbols, key, built)
    }
}

/// What a file's names resolve with.
struct Cx<'a> {
    symbols: &'a Symbols,
    group: u32,
    declarations: Option<&'a Declarations>,
}

fn code(text: &str) -> String {
    format!("```sima\n{text}\n```")
}

fn with_doc(head: String, doc: Option<&str>) -> String {
    match doc {
        Some(d) => format!("{head}\n\n{d}"),
        None => head,
    }
}

impl Cx<'_> {
    fn group_of(&self, scope: Scope) -> u32 {
        match scope {
            Scope::Private => self.group,
            Scope::Global => plumb_core::GLOBAL_GROUP,
            s => self.symbols.group(s).unwrap_or(self.group),
        }
    }

    fn resolve(&self, name: &Name) -> Option<(String, Option<Target>)> {
        match name {
            Name::Call(n) => match self.symbols.tree_by_identifier(n) {
                Some(id) => Some(self.tree(id)),
                None => {
                    let w = self.declarations?.wrapper(n)?;
                    let params: Vec<String> = w
                        .params
                        .iter()
                        .zip(&w.param_types)
                        .map(|(p, t)| format!("{p}: {}", t.as_ref().map_or("i16".to_owned(), |t| t.to_string())))
                        .collect();
                    let ret = if w.returns { " -> bool" } else { "" };
                    let head = code(&format!("#[inline]\nfn {}({}){ret}", w.name, params.join(", ")));
                    Some((
                        with_doc(head, w.doc.as_deref()),
                        Some(Target::File(w.at.path.to_path_buf(), w.at.start)),
                    ))
                }
            },
            Name::Tree(id) => Some(self.tree(*id)),
            Name::Method(n) => {
                let (ty, m) = self
                    .declarations?
                    .types()
                    .find_map(|(t, _)| t.methods.iter().find(|m| &m.name == n).map(|m| (t, m)))?;
                let head = code(&format!("{}::{}  // runs \"{}\"", ty.name, m.name, m.tree_name));
                Some((
                    with_doc(head, m.doc.as_deref()),
                    Some(Target::File(m.at.path.to_path_buf(), m.at.start)),
                ))
            }
            Name::Primitive(op) => {
                let name = simantics_asm::mnemonic::name(*op).unwrap_or("?");
                Some((format!("primitive 0x{op:02X} `{name}`"), None))
            }
            Name::Place(r) => {
                let (Some(scope), instance, Some(entry)) = r.constant()? else {
                    return None;
                };
                let table = self.symbols.constant_table(scope, instance).map(|(n, _)| n.to_owned());
                let label = self.symbols.constant_label(scope, instance, entry);
                let value = self.symbols.constant_value(scope, instance, entry);
                let mut hover = format!(
                    "BCON 0x{instance:04X} {}, entry {entry}",
                    table.as_deref().unwrap_or("")
                );
                if let Some(l) = label {
                    hover.push_str(&format!(" `{l}`"));
                }
                if let Some(v) = value {
                    hover.push_str(&format!(" = {v}"));
                }
                let key = ResourceKey::new(TypeId::BCON, self.group_of(scope), u32::from(instance), 0);
                let texts = label.map(|l| vec![format!("\"{l}\"")]).unwrap_or_default();
                Some((hover, Some(Target::Key(key, texts, None))))
            }
            Name::Field { ty, name, attribute } => {
                let hover = code(&format!("{ty}.{name}  // attribute {}", attribute.value));
                let decl = self.declarations.and_then(|d| {
                    d.types()
                        .find(|(t, _)| t.name == ty.to_string())
                        .map(|(t, _)| Target::File(t.at.path.to_path_buf(), t.at.start))
                });
                Some((hover, decl))
            }
        }
    }

    /// A tree by its ID in this file's scope.
    fn tree(&self, id: u16) -> (String, Option<Target>) {
        let scope = Scope::of_tree(id as u32).unwrap_or(Scope::Private);
        let group = self.group_of(scope);
        let decl = self.declarations.and_then(|d| d.tree(group, id));
        let name = self.symbols.tree(id).unwrap_or("");
        let head = match decl {
            Some(d) => code(&d.text("")),
            None => format!("{} tree 0x{id:04X} \"{name}\"", scope.name()),
        };
        let hover = with_doc(head, decl.and_then(|d| d.doc.as_deref()));
        let key = ResourceKey::new(TypeId::BHAV, group, u32::from(id), 0);
        let mut texts = vec![format!("bhav 0x{id:04X}"), format!("#[bhav(0x{id:04X}")];
        if let Some(ident) = self.symbols.tree_identifier(id) {
            texts.push(format!("fn {ident}("));
        }
        let fallback = decl.map(|d| Place::File {
            path: d.at.path.to_path_buf(),
            offset: d.at.start,
        });
        (hover, Some(Target::Key(key, texts, fallback)))
    }
}
