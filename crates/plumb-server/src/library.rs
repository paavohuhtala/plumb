//! The library's declarations and wrappers (`docs/annotated-decompile.md`): `.sima` files under the
//! `library/` folders, read again when one changes and resolved against the index's semi-global
//! names.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Result, bail};
use sima::library::{Declarations, Library, Problem};

use crate::cache::lock;
use crate::workspace::{BadRequest, NotFound};

/// The library folders, in precedence order, and what was last read from them.
pub struct Store {
    folders: Vec<PathBuf>,
    state: Mutex<Option<State>>,
    /// Held by an edit from reading the folders to writing the file, so concurrent edits each
    /// start from the last one's result.
    writing: Mutex<()>,
}

struct State {
    /// The files' paths, sizes and modification times, hashed.
    stamp: u64,
    checked: Instant,
    library: Arc<Library>,
    /// The declarations at an index generation.
    resolved: Option<(u64, Snapshot)>,
}

/// The declarations as of one read of the folders.
#[derive(Clone)]
pub struct Snapshot {
    pub declarations: Arc<Declarations>,
    /// Changes whenever a library file does; part of a source's version.
    pub stamp: u64,
    /// The files' parse problems, and declarations left out when resolving.
    pub problems: Arc<Vec<Problem>>,
}

/// The folders are looked at again after this long, so edits show up without a restart.
const RESCAN: Duration = Duration::from_secs(2);

impl Store {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self {
            folders,
            state: Mutex::new(None),
            writing: Mutex::new(()),
        }
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// Forgets what was read, so the next snapshot reads the folders again.
    pub fn invalidate(&self) {
        *lock(&self.state) = None;
    }

    /// The declarations, resolved over `index` at `generation`: an `impl` type names the
    /// semi-global library whose GLOB gives that name.
    pub fn snapshot(&self, index: &plumb_db::Index, generation: u64) -> Result<Snapshot> {
        let mut state = lock(&self.state);
        let fresh = state.as_ref().is_some_and(|s| s.checked.elapsed() < RESCAN);
        if !fresh {
            let stamp = stamp(&self.folders);
            match state.as_mut() {
                Some(s) if s.stamp == stamp => s.checked = Instant::now(),
                _ => {
                    *state = Some(State {
                        stamp,
                        checked: Instant::now(),
                        library: Arc::new(Library::load(&self.folders)),
                        resolved: None,
                    });
                }
            }
        }
        let s = state.as_mut().expect("read above");
        if let Some((g, snapshot)) = &s.resolved
            && *g == generation
        {
            return Ok(snapshot.clone());
        }
        let (declarations, problems) = resolve(&s.library, index)?;
        let snapshot = Snapshot {
            declarations: Arc::new(declarations),
            stamp: s.stamp,
            problems: Arc::new(problems),
        };
        s.resolved = Some((generation, snapshot.clone()));
        Ok(snapshot)
    }
}

/// A library's declarations over `index`, with every problem: the files', the ones resolving
/// gives, and enums and tables over a BCON the effective game doesn't have or past its end.
pub fn resolve(library: &Library, index: &plumb_db::Index) -> Result<(Declarations, Vec<Problem>)> {
    let names = group_names(index)?;
    let declarations = library.resolve(&|name| names.get(name).copied());
    let mut problems: Vec<Problem> = library.problems().chain(&declarations.problems).cloned().collect();
    let entries = |group: u32, instance: u16| -> Option<usize> {
        let bcon = plumb_core::TypeId::BCON;
        let winner = index.winner(bcon, i64::from(group), u32::from(instance), 0).ok()??;
        let data = index.contents(&winner).ok()?;
        Some(plumb_resources::bcon::Bcon::parse(&data).ok()?.values.len())
    };
    problems.extend(declarations.stale_bcons(&entries));
    Ok((declarations, problems))
}

/// Semi-global groups by the names an `impl` block can use: the GLOB's name, and the same
/// with everything but letters and digits left out (`TV Globals` as `TVGlobals`). A name two
/// groups share names neither.
fn group_names(index: &plumb_db::Index) -> Result<HashMap<String, u32>> {
    let mut found: HashMap<String, Option<u32>> = HashMap::new();
    for (group, name) in index.semiglobal_names()? {
        let Ok(group) = u32::try_from(group) else { continue };
        let squeezed: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
        let mut names = vec![name];
        if !squeezed.is_empty() && squeezed != names[0] {
            names.push(squeezed);
        }
        for n in names {
            found
                .entry(n)
                .and_modify(|g| {
                    if *g != Some(group) {
                        *g = None;
                    }
                })
                .or_insert(Some(group));
        }
    }
    Ok(found.into_iter().filter_map(|(n, g)| Some((n, g?))).collect())
}

/// A hash of every `.sima` file's path, size and modification time under `folders`.
fn stamp(folders: &[PathBuf]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for folder in folders {
        folder.hash(&mut h);
        let mut files: Vec<(PathBuf, u64, Option<SystemTime>)> = walkdir::WalkDir::new(folder)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "sima"))
            .map(|e| {
                let meta = e.metadata().ok();
                (
                    e.path().to_path_buf(),
                    meta.as_ref().map_or(0, |m| m.len()),
                    meta.and_then(|m| m.modified().ok()),
                )
            })
            .collect();
        files.sort();
        files.hash(&mut h);
    }
    h.finish()
}

/// What a declaration address names: the tree's function name, a parameter or a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Fn,
    Param(usize),
    Result(usize),
}

/// A declaration address split into the tree's URI and the part it names:
/// `plumb:tree/7F92832C/200A#param[1]`. `None` when the fragment names no declaration part.
pub fn parse_address(address: &str) -> Option<(String, Part)> {
    let (tree, fragment) = address.rsplit_once('#')?;
    let indexed = |prefix: &str| fragment.strip_prefix(prefix)?.strip_suffix(']')?.parse::<usize>().ok();
    let part = match fragment {
        "fn" => Part::Fn,
        _ => match (indexed("param["), indexed("result[")) {
            (Some(i), _) => Part::Param(i),
            (_, Some(i)) => Part::Result(i),
            _ => return None,
        },
    };
    let (tree, _) = crate::annotations::parse_address(&format!("{tree}#n0")).ok()?;
    Some((tree, part))
}

/// Sets `field` of the declaration part `address` names to `text`, or with `None` returns it
/// to the generated binding's: `name` of `#fn`, `name` or `type` of `#param[i]`, `type` of
/// `#result[i]`. The tree's declaration in the first library folder is edited in place;
/// without one there, the declaration in force (or the generated binding) is copied into the
/// group's file in that folder first.
pub fn declare(
    index: &plumb_db::Index,
    groups: &plumb_db::Groups,
    store: &Store,
    generation: u64,
    address: &str,
    field: &str,
    text: Option<&str>,
) -> Result<plumb_api::Annotated> {
    let bad = |m: String| anyhow::Error::new(BadRequest(m));
    let Some((tree_uri, part)) = parse_address(address) else {
        bail!(bad(format!(
            "{address} is not a declaration address (#fn, #param[i] or #result[i])"
        )));
    };
    let Some(first) = store.folders.first() else {
        bail!("no library folder is configured");
    };
    // Held from the read to the write, and the folders read again under it, so the declaration
    // edited and the file written include every earlier edit.
    let _writing = lock(&store.writing);
    store.invalidate();
    let snapshot = store.snapshot(index, generation)?;
    let mut reach = crate::source::Reach::new(index, groups, &tree_uri, None)?;
    let Ok(group) = u32::try_from(reach.tree_group) else {
        bail!(bad(format!(
            "{tree_uri} is local to its package, and the library declares only shared groups' trees"
        )));
    };
    reach.declarations = Some(snapshot.declarations.clone());
    let view = index.group_view(&reach.scopes)?;
    let symbols = plumb_source::PackageSymbols::new(&view);
    let types = crate::source::types(index, &symbols, Some(&snapshot.declarations))?;
    let env = reach.env(&view, &symbols, Some(types.clone()));
    let tree = reach.instance as u16;
    let binding = || {
        env.owner
            .binding(tree, &|t, b| sima_decompile::tree_uses_me(t, b, &env.owner))
    };
    let current = env.owner.declared(tree).cloned();
    let mut decl = match &current {
        Some(d) => (**d).clone(),
        None => match binding() {
            Some(b) => b,
            None => bail!(NotFound(format!("{tree_uri} can't be read"))),
        },
    };
    let text = text.map(str::trim).filter(|t| !t.is_empty());
    let name = |t: &str, what: &str| -> Result<String> {
        if sima::program::function_name(t).as_deref() == Some(t) {
            Ok(t.to_owned())
        } else {
            Err(bad(format!(
                "{t} is not a {what} name: letters, digits and _, not starting with a digit, and not a keyword"
            )))
        }
    };
    let ty = |t: Option<&str>| -> Result<sima::ast::Type> {
        match t {
            Some(t) => crate::source::known_type(&types, t),
            None => Ok(sima::ast::Type::i16()),
        }
    };
    let count = |n: usize, what: &str, i: usize| -> Result<()> {
        if i < n {
            Ok(())
        } else {
            Err(bad(format!("{tree_uri} has no {what} {i}: it has {n}")))
        }
    };
    match (part, field) {
        (Part::Fn, "name") => {
            decl.name = match text {
                Some(t) => name(t, "function")?,
                None => binding().map_or(decl.name.clone(), |b| b.name),
            };
        }
        (Part::Param(i), "name") => {
            count(decl.params.len(), "parameter", i)?;
            decl.params[i].name = text.map(|t| name(t, "parameter")).transpose()?;
        }
        (Part::Param(i), "type") => {
            count(decl.params.len(), "parameter", i)?;
            decl.params[i].ty = ty(text)?;
        }
        (Part::Result(i), "type") => {
            let n = decl.results.as_ref().map_or(0, |r| r.types.len());
            count(n, "result", i)?;
            if let Some(r) = decl.results.as_mut() {
                r.types[i] = ty(text)?;
            }
        }
        (Part::Fn, _) => bail!(bad(format!("#fn takes a name, not a {field}"))),
        (Part::Param(_), _) => bail!(bad(format!("a parameter takes a name or type, not a {field}"))),
        (Part::Result(_), _) => bail!(bad(format!("a result takes a type, not a {field}"))),
    }
    let names = group_names(index)?;
    let type_name = index
        .semiglobal_name(i64::from(group))?
        .map(|n| n.chars().filter(char::is_ascii_alphanumeric).collect::<String>())
        .filter(|n| names.get(n) == Some(&group));
    let path = match current.as_ref().filter(|c| c.at.path.starts_with(first)) {
        Some(c) => c.at.path.to_path_buf(),
        None => match (group == plumb_db::GLOBAL_GROUP, &type_name) {
            (true, _) => first.join("global.sima"),
            (false, Some(n)) => first.join("semiglobals").join(format!("{n}.sima")),
            (false, None) => first.join("groups").join(format!("{group:08X}.sima")),
        },
    };
    let file = match std::fs::read_to_string(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    // The offsets come from this read of the file, which an editor may have changed since.
    let parsed = sima::library::LibraryFile::parse(&path, 0, &file);
    let existing = parsed
        .trees
        .iter()
        .filter(|t| t.instance == tree && in_group(t, group, &names))
        .max_by_key(|t| t.at.end);
    let file = match existing {
        Some(t) => {
            let mut file = file;
            let indent = indent_at(&file, t.at.start);
            file.replace_range(t.at.start..t.at.end, &decl.text(&indent));
            file
        }
        None => add_declaration(&file, &parsed, group, type_name.as_deref(), &names, &decl),
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, file)?;
    store.invalidate();
    Ok(plumb_api::Annotated {
        tree: tree_uri,
        path: path.display().to_string(),
    })
}

/// The whitespace a line starts with, up to `at`.
fn indent_at(file: &str, at: usize) -> String {
    let line = file[..at].rfind('\n').map_or(0, |n| n + 1);
    file[line..at].chars().take_while(|c| c.is_whitespace()).collect()
}

/// Whether `decl` declares a tree of `group`.
fn in_group(decl: &sima::library::TreeDecl, group: u32, names: &HashMap<String, u32>) -> bool {
    use sima::library::GroupRef;
    match &decl.group {
        GroupRef::Global => group == plumb_db::GLOBAL_GROUP,
        GroupRef::Id(g) => *g == group,
        GroupRef::Named(n) => names.get(n) == Some(&group),
    }
}

/// `file`, parsed as `parsed`, with `decl` added: after the last declaration of the same group
/// in it, or in a new block at the end (top level for the global group).
fn add_declaration(
    file: &str,
    parsed: &sima::library::LibraryFile,
    group: u32,
    type_name: Option<&str>,
    names: &HashMap<String, u32>,
    decl: &sima::library::TreeDecl,
) -> String {
    let same = parsed
        .trees
        .iter()
        .filter(|t| in_group(t, group, names))
        .max_by_key(|t| t.at.end);
    if let Some(last) = same {
        let indent = indent_at(file, last.at.start);
        let line_end = file[last.at.end..]
            .find('\n')
            .map_or(file.len(), |n| last.at.end + n + 1);
        let mut out = String::with_capacity(file.len() + 200);
        out.push_str(&file[..line_end]);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
        out.push_str(&decl.item(&indent));
        out.push_str(&file[line_end..]);
        return out;
    }
    let mut out = file.to_owned();
    if !out.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    if group == plumb_db::GLOBAL_GROUP {
        out.push_str(&decl.item(""));
    } else {
        match type_name {
            Some(n) => out.push_str(&format!("impl {n} {{\n")),
            None => out.push_str(&format!("#[group(0x{group:08X})]\nimpl Group{group:08X} {{\n")),
        }
        out.push_str(&decl.item("    "));
        out.push_str("}\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_follows_edits() {
        let dir = std::env::temp_dir().join(format!("plumb-library-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let folders = vec![dir.clone(), dir.join("missing")];
        let empty = stamp(&folders);
        std::fs::write(dir.join("a.sima"), "#[bhav(0x0123)]\nextern fn a();\n").unwrap();
        let one = stamp(&folders);
        assert_ne!(empty, one);
        std::fs::write(dir.join("notes.txt"), "not a library file").unwrap();
        assert_eq!(stamp(&folders), one);
        std::fs::write(dir.join("a.sima"), "#[bhav(0x0123)]\nextern fn longer_name();\n").unwrap();
        assert_ne!(stamp(&folders), one);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn declaration_addresses_parse() {
        let tree = "plumb:tree/7F92832C/200A".to_owned();
        assert_eq!(
            parse_address("plumb:tree/7f92832c/200A#fn"),
            Some((tree.clone(), Part::Fn))
        );
        assert_eq!(
            parse_address("plumb:tree/7F92832C/200A?owner=7F2785FB#param[1]"),
            Some((tree.clone(), Part::Param(1)))
        );
        assert_eq!(
            parse_address("plumb:tree/7F92832C/200A#result[0]"),
            Some((tree, Part::Result(0)))
        );
        assert_eq!(parse_address("plumb:tree/7F92832C/200A#local[0]@n4"), None);
        assert_eq!(parse_address("plumb:tree/7F92832C/200A#n15"), None);
    }

    fn decl(file: &str, instance: u16) -> sima::library::TreeDecl {
        let parsed = sima::library::LibraryFile::parse(std::path::Path::new("t.sima"), 0, file);
        assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
        parsed.trees.into_iter().find(|t| t.instance == instance).unwrap()
    }

    #[test]
    fn declarations_join_their_group() {
        let names: HashMap<String, u32> = [("TVGlobals".to_owned(), 0x7F92_832C)].into();
        let add_declaration = |file: &str, group, type_name, names: &HashMap<String, u32>, decl| {
            let parsed = sima::library::LibraryFile::parse(std::path::Path::new("t.sima"), 0, file);
            add_declaration(file, &parsed, group, type_name, names, decl)
        };
        let new = decl(
            "#[group(0x7F92832C)]\nimpl X {\n    #[bhav(0x2016)]\n    extern fn fun(_: i16) -> bool;\n}\n",
            0x2016,
        );
        let file =
            "impl TVGlobals {\n    /// Most liked.\n    #[bhav(0x200A)]\n    extern fn best(_: i16) -> bool;\n}\n";
        let added = add_declaration(file, 0x7F92_832C, Some("TVGlobals"), &names, &new);
        assert_eq!(
            added,
            "impl TVGlobals {\n    /// Most liked.\n    #[bhav(0x200A)]\n    extern fn best(_: i16) -> bool;\n\n    #[bhav(0x2016)]\n    extern fn fun(_: i16) -> bool;\n}\n"
        );
        assert_eq!(decl(&added, 0x2016).name, "fun");
        let other = add_declaration(file, 0x7F00_0001, None, &names, &new);
        assert!(other.ends_with("}\n\n#[group(0x7F000001)]\nimpl Group7F000001 {\n    #[bhav(0x2016)]\n    extern fn fun(_: i16) -> bool;\n}\n"));
        let global = decl("#[bhav(0x0123)]\nextern fn motive(_: i16) -> bool;\n", 0x0123);
        assert_eq!(
            add_declaration("", plumb_db::GLOBAL_GROUP, None, &names, &global),
            "#[bhav(0x0123)]\nextern fn motive(_: i16) -> bool;\n"
        );
    }

    /// An index of one package: a GLOB naming the semi-global library `Thing Globals` and
    /// `trees` of its trees, from 0x2000.
    fn semiglobal_index(dir: &std::path::Path, trees: u16) -> (std::path::PathBuf, u32) {
        use plumb_core::ResourceKey;
        use plumb_core::TypeId;
        use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
        use plumb_db::scan::{Found, Role};

        let semiglobal = plumb_core::hash::group_hash(b"Thing Globals");
        let mut writer = PackageWriter::new(IndexFormat::Long);
        let glob = plumb_resources::Glob {
            filename: [0; 64],
            name: plumb_resources::glob::GlobName::Pascal {
                name: b"Thing Globals".to_vec(),
                filler_len: 0,
            },
        };
        let key = |type_id, group, instance| ResourceKey::new(type_id, group, instance, 0);
        writer
            .add(key(TypeId::GLOB, 0x7F00_0001, 1), &glob.to_bytes(), Compression::None)
            .unwrap();
        for i in 0..trees {
            let instance = 0x2000 + u32::from(i);
            let src = format!("bhav 0x{instance:04X} \"Tree {i}\" {{\n    temp[0] = 1 -> true\n}}");
            let bhav = simantics_asm::assemble(&src).unwrap().remove(0).bhav.to_bytes();
            writer
                .add(key(TypeId::BHAV, semiglobal, instance), &bhav, Compression::None)
                .unwrap();
        }
        let package = dir.join("game/objects.package");
        std::fs::create_dir_all(package.parent().unwrap()).unwrap();
        std::fs::write(&package, writer.write().unwrap()).unwrap();
        let db = dir.join("game.db");
        let mut index = plumb_db::Index::open_writer(&db).unwrap();
        index
            .update(&[Found {
                path: package,
                pack: "Base",
                pack_order: 0,
                rel: "Res/Objects/objects.package".to_owned(),
                role: Role::Live,
                position: Some(0),
            }])
            .unwrap();
        index.derive(&[1]).unwrap();
        (db, semiglobal)
    }

    #[test]
    fn concurrent_declarations_all_land() {
        const TREES: u16 = 16;
        let dir = std::env::temp_dir().join(format!("plumb-library-declare-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (db, semiglobal) = semiglobal_index(&dir, TREES);
        let library = dir.join("library");
        let store = Store::new(vec![library.clone()]);
        // Each tree named at once, then renamed at once: new declarations, then edits in place
        // whose lengths move the others.
        let rounds: [&dyn Fn(u16) -> String; 2] = [&|i| format!("first_{i}"), &|i| {
            format!("renamed_{i}{}", "x".repeat(usize::from(i)))
        }];
        for name in rounds {
            let indexes: Vec<plumb_db::Index> = (0..TREES).map(|_| plumb_db::Index::open(&db).unwrap()).collect();
            let start = std::sync::Barrier::new(usize::from(TREES));
            std::thread::scope(|s| {
                for (i, index) in (0..TREES).zip(indexes) {
                    let (store, start) = (&store, &start);
                    let name = name(i);
                    s.spawn(move || {
                        let groups = index.groups().unwrap();
                        let address = format!("plumb:tree/{semiglobal:08X}/{:X}#fn", 0x2000 + i);
                        start.wait();
                        declare(&index, &groups, store, 1, &address, "name", Some(&name)).unwrap();
                    });
                }
            });
            let path = library.join("semiglobals/ThingGlobals.sima");
            let text = std::fs::read_to_string(&path).unwrap();
            let parsed = sima::library::LibraryFile::parse(&path, 0, &text);
            assert!(parsed.problems.is_empty(), "{:?}\n{text}", parsed.problems);
            assert_eq!(parsed.trees.len(), usize::from(TREES), "{text}");
            for i in 0..TREES {
                let found: Vec<&str> = parsed
                    .trees
                    .iter()
                    .filter(|t| t.instance == 0x2000 + i)
                    .map(|t| t.name.as_str())
                    .collect();
                assert_eq!(found, [name(i).as_str()], "{text}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
