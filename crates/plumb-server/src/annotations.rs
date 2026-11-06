//! Annotations on decompiled trees: variable names and types and node comments, one TOML file
//! per tree. Design: `docs/tree-source-design.md#annotations`.
//!
//! ```toml
//! tree = "plumb:tree/7F92832C/200A"
//! hash = "9c41…"          # the copy they were written against
//!
//! [variables]
//! "local[0]@n4" = { name = "best_fun", type = "i16" }
//!
//! [comments]
//! n15 = "Below every like value, so the first channel that answers is always taken."
//! ```

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use toml_edit::{DocumentMut, InlineTable, Item, Table, value};

use crate::workspace::{BadRequest, NotFound};

/// One tree's annotations, as read from its file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TreeAnnotations {
    pub path: PathBuf,
    /// The tree's key URI, `plumb:tree/<group>/<instance>`.
    pub tree: String,
    /// The content hash of the copy they were written against, 32 hex digits.
    pub hash: String,
    /// By variable (`local[0]@n4`): its name and type, either optional.
    pub variables: BTreeMap<String, (Option<String>, Option<String>)>,
    pub comments: BTreeMap<u16, String>,
    /// The file's text, which feeds the source's version.
    pub text: String,
}

/// What an annotation address names inside a tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Node(u16),
    /// A variable by its slot and defining site: `local[0]@n4`, `temp[1]@entry`.
    Variable(String),
}

/// An address split into the tree's URI and what it names: `plumb:tree/7F92832C/200A#n15`.
pub fn parse_address(address: &str) -> Result<(String, Target)> {
    let bad = || {
        BadRequest(format!(
            "{address} is not an annotation address (plumb:tree/G/I#n15 or #local[0]@n4)"
        ))
    };
    let Some((tree, fragment)) = address.rsplit_once('#') else {
        bail!(bad());
    };
    let tree = tree.split('?').next().unwrap_or(tree);
    let Some(path) = tree.strip_prefix("plumb:tree/") else {
        bail!(bad());
    };
    let mut parts = path.split('/');
    let (Some(group), Some(instance), None) = (parts.next(), parts.next(), parts.next()) else {
        bail!(bad());
    };
    let Ok(query) = format!("BHAV/{group}/{instance}").parse::<plumb_db::KeyQuery>() else {
        bail!(bad());
    };
    let tree = format!("plumb:tree/{}/{:X}", query.group, query.instance);
    if let Some(n) = fragment.strip_prefix('n')
        && let Ok(n) = n.parse::<u16>()
    {
        return Ok((tree, Target::Node(n)));
    }
    // `local[0]@n4`, `temp[1]@entry`, or `stack@n4` for the stack object as a loop variable.
    let variable = fragment.split_once('@').and_then(|(slot, def)| {
        let def_ok = def == "entry" || def.strip_prefix('n').is_some_and(|n| n.parse::<u16>().is_ok());
        let slot_ok = slot == "stack"
            || slot
                .strip_suffix(']')
                .and_then(|s| s.split_once('['))
                .is_some_and(|(kind, index)| {
                    ["local", "temp", "param"].contains(&kind) && index.parse::<u16>().is_ok()
                });
        (slot_ok && def_ok).then(|| fragment.to_owned())
    });
    match variable {
        Some(v) => Ok((tree, Target::Variable(v))),
        None => bail!(bad()),
    }
}

/// Words a variable name can't be: Sima's keywords and the prelude's place names.
const RESERVED: &[&str] = &[
    "if",
    "else",
    "loop",
    "while",
    "for",
    "in",
    "match",
    "break",
    "continue",
    "goto",
    "return",
    "assert",
    "let",
    "mut",
    "fn",
    "me",
    "self",
    "true",
    "false",
    "error",
    "await",
    "wide",
    "expression",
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
    "extern",
    "struct",
    "enum",
    "impl",
    "const",
    "static",
    "use",
    "mod",
    "pub",
    "as",
    "_",
];

/// Whether `name` can name a variable in Sima: an identifier that isn't reserved.
pub fn is_variable_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !RESERVED.contains(&name)
}

/// The annotation folders and an index of their files by tree.
pub struct Store {
    /// Read in order, the first holding a tree's file winning; edits go to the first.
    folders: Vec<PathBuf>,
    /// The files by tree, and when the folders were scanned for them.
    files: RwLock<Option<(Arc<Files>, Instant)>>,
    /// Held while a file is read, edited and written, so concurrent edits don't lose one.
    writing: Mutex<()>,
}

/// Annotation files by tree.
type Files = HashMap<String, PathBuf>;

/// A tree without a file is looked for again after this long, so files that people and agents
/// create show up without a restart. Edits to existing files are read on every request.
const RESCAN: Duration = Duration::from_secs(2);

impl Store {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self {
            folders,
            files: RwLock::new(None),
            writing: Mutex::new(()),
        }
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// Forgets the file index, so the next read scans the folders again.
    pub fn invalidate(&self) {
        *self.files.write().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn index(&self) -> Arc<Files> {
        if let Some((files, _)) = self.files.read().unwrap_or_else(PoisonError::into_inner).as_ref() {
            return files.clone();
        }
        let mut files = HashMap::new();
        // Later folders first, so the earlier ones replace their entries.
        for folder in self.folders.iter().rev() {
            for entry in walkdir::WalkDir::new(folder).into_iter().filter_map(Result::ok) {
                let path = entry.path();
                if !entry.file_type().is_file() || path.extension().is_none_or(|e| e != "toml") {
                    continue;
                }
                if let Ok(a) = read(path) {
                    files.insert(a.tree, path.to_path_buf());
                }
            }
        }
        let files = Arc::new(files);
        *self.files.write().unwrap_or_else(PoisonError::into_inner) = Some((files.clone(), Instant::now()));
        files
    }

    /// The annotations of the tree `tree` (`plumb:tree/<group>/<instance>`), if it has any.
    pub fn get(&self, tree: &str) -> Option<TreeAnnotations> {
        let mut path = self.index().get(tree).cloned();
        let stale = |at: &Instant| at.elapsed() > RESCAN;
        if path.is_none()
            && self
                .files
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
                .is_some_and(|(_, at)| stale(at))
        {
            self.invalidate();
            path = self.index().get(tree).cloned();
        }
        read(&path?).ok()
    }

    /// Sets or, with `None`, removes `field` (`comment` for a node; `name` or `type` for a
    /// variable) at `address`, in the tree's file in the first folder. `hash` is the content
    /// hash of the tree's effective copy and `file_name` where a new file goes, relative to the
    /// folder. Returns the file written.
    pub fn annotate(
        &self,
        address: &str,
        field: &str,
        text: Option<&str>,
        hash: &str,
        file_name: &Path,
    ) -> Result<PathBuf> {
        let (tree, target) = parse_address(address)?;
        let Some(first) = self.folders.first() else {
            bail!("no annotation folder is configured");
        };
        let _writing = crate::cache::lock(&self.writing);
        let existing = self.index().get(&tree).cloned();
        // A file found in a later folder is copied into the first before it changes.
        let path = match &existing {
            Some(p) if p.starts_with(first) => p.clone(),
            _ => first.join(file_name),
        };
        let mut doc = match &existing {
            Some(p) => std::fs::read_to_string(p)?.parse::<DocumentMut>()?,
            None => {
                let mut doc = DocumentMut::new();
                doc["tree"] = value(tree.as_str());
                doc["hash"] = value(hash);
                doc
            }
        };
        if doc.get("hash").and_then(Item::as_str).is_some_and(|h| h != hash) {
            bail!(BadRequest(format!(
                "the annotations of {tree} were written against another copy of the tree; review them in {} first",
                path.display()
            )));
        }
        let text = text.map(str::trim).filter(|t| !t.is_empty());
        match (&target, field) {
            (Target::Node(n), "comment") => {
                let comments = table(&mut doc, "comments");
                let key = format!("n{n}");
                match text {
                    Some(t) => comments[key.as_str()] = value(t),
                    None => {
                        comments.remove(&key);
                    }
                }
            }
            (Target::Variable(_), "name") if text.is_some_and(|t| !is_variable_name(t)) => {
                bail!(BadRequest(format!(
                    "{} is not a variable name: letters, digits and _, not starting with a digit, and not a keyword",
                    text.unwrap_or_default()
                )));
            }
            (Target::Variable(v), "name" | "type") => {
                let variables = table(&mut doc, "variables");
                let mut entry = variables
                    .get(v)
                    .and_then(Item::as_inline_table)
                    .cloned()
                    .unwrap_or_else(InlineTable::new);
                match text {
                    Some(t) => {
                        entry.insert(field, t.into());
                    }
                    None => {
                        entry.remove(field);
                    }
                }
                if entry.is_empty() {
                    variables.remove(v);
                } else {
                    variables[v.as_str()] = value(entry);
                }
            }
            (Target::Node(_), _) => bail!(BadRequest(format!("a node takes a comment, not a {field}"))),
            (Target::Variable(_), _) => bail!(BadRequest(format!("a variable takes a name or type, not a {field}"))),
        }
        for section in ["comments", "variables"] {
            if doc.get(section).and_then(Item::as_table).is_some_and(Table::is_empty) {
                doc.remove(section);
            }
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let only_header = doc.iter().all(|(k, _)| k == "tree" || k == "hash");
        if only_header {
            if path.exists() {
                std::fs::remove_file(&path)?;
            }
        } else {
            std::fs::write(&path, doc.to_string())?;
        }
        self.invalidate();
        Ok(path)
    }
}

/// Where annotations and declarations are written.
#[derive(Clone, Copy)]
pub struct Stores<'a> {
    pub annotations: &'a Store,
    pub library: &'a crate::library::Store,
    /// The index generation, which the library's declarations are resolved at.
    pub generation: u64,
}

/// Annotates the effective copy of the tree an address names: sets `field` to `text`, or
/// removes it without. A declaration address (`#fn`, `#param[i]`, `#result[i]`) edits the
/// tree's library declaration ([`crate::library::declare`]). A new annotation file goes where
/// the tree's `.sasm` goes in a source tree, without the `bhav` folder.
pub fn annotate(
    index: &plumb_db::Index,
    groups: &plumb_db::Groups,
    stores: Stores,
    address: &str,
    field: &str,
    text: Option<&str>,
) -> Result<plumb_api::Annotated> {
    if crate::library::parse_address(address).is_some() {
        return crate::library::declare(index, groups, stores.library, stores.generation, address, field, text);
    }
    let store = stores.annotations;
    let (tree, target) = parse_address(address)?;
    if let (Target::Variable(_), "type", Some(t)) = (&target, field, text.map(str::trim).filter(|t| !t.is_empty())) {
        let types = crate::source::types_for_tree(index, groups, stores.library, stores.generation, &tree)?;
        crate::source::known_type(&types, t)?;
    }
    let key = tree.replacen("plumb:tree/", "plumb:BHAV/", 1);
    let query = crate::workspace::parse_key(&key)?;
    let Some(winner) = index.winner_of(&query)? else {
        bail!(NotFound(format!("{tree} is not loaded")));
    };
    let hash = plumb_core::hash::to_hex(&winner.hash);
    let sasm = crate::workspace::read(index, &key)?.path;
    let file_name: PathBuf = Path::new(&sasm)
        .components()
        .filter(|c| c.as_os_str() != "bhav")
        .collect::<PathBuf>()
        .with_extension("toml");
    let path = store.annotate(address, field, text, &hash, &file_name)?;
    Ok(plumb_api::Annotated {
        tree,
        path: path.display().to_string(),
    })
}

fn table<'d>(doc: &'d mut DocumentMut, name: &str) -> &'d mut Table {
    if !doc.contains_table(name) {
        doc[name] = Item::Table(Table::new());
    }
    doc[name].as_table_mut().expect("a table")
}

/// Reads one annotation file.
pub fn read(path: &Path) -> Result<TreeAnnotations> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let doc: toml::Table = toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    let str_of = |v: Option<&toml::Value>| v.and_then(toml::Value::as_str).map(str::to_owned);
    let Some(tree) = str_of(doc.get("tree")) else {
        bail!("{} has no tree", path.display());
    };
    let (tree, _) = parse_address(&format!("{tree}#n0")).with_context(|| format!("tree in {}", path.display()))?;
    let mut out = TreeAnnotations {
        path: path.to_path_buf(),
        tree,
        hash: str_of(doc.get("hash")).unwrap_or_default(),
        text: text.clone(),
        ..TreeAnnotations::default()
    };
    if let Some(vars) = doc.get("variables").and_then(toml::Value::as_table) {
        for (k, v) in vars {
            out.variables
                .insert(k.clone(), (str_of(v.get("name")), str_of(v.get("type"))));
        }
    }
    if let Some(comments) = doc.get("comments").and_then(toml::Value::as_table) {
        for (k, v) in comments {
            if let (Some(n), Some(t)) = (k.strip_prefix('n').and_then(|n| n.parse().ok()), v.as_str()) {
                out.comments.insert(n, t.to_owned());
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_addresses() {
        assert_eq!(
            parse_address("plumb:tree/7f92832c/200A#n15").unwrap(),
            ("plumb:tree/7F92832C/200A".to_owned(), Target::Node(15))
        );
        assert_eq!(
            parse_address("plumb:tree/7F92832C/200A?owner=7F2785FB#local[0]@n4")
                .unwrap()
                .1,
            Target::Variable("local[0]@n4".to_owned())
        );
        assert_eq!(
            parse_address("plumb:tree/7F92832C/200A#stack@n4").unwrap().1,
            Target::Variable("stack@n4".to_owned())
        );
        assert!(parse_address("plumb:tree/7F92832C/200A#local[0]").is_err());
        assert!(parse_address("plumb:BCON/7F92832C/2002#4").is_err());
    }

    #[test]
    fn writes_and_reads_back_a_file() {
        let dir = std::env::temp_dir().join(format!("plumb-annotations-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::new(vec![dir.clone()]);
        let tree = "plumb:tree/7F92832C/200A";
        let hash = "0".repeat(32);
        let name = Path::new("semiglobals/tv/200A find.toml");
        store
            .annotate(
                &format!("{tree}#n15"),
                "comment",
                Some("Always the first."),
                &hash,
                name,
            )
            .unwrap();
        store
            .annotate(&format!("{tree}#local[0]@n4"), "name", Some("best_fun"), &hash, name)
            .unwrap();
        let a = store.get(tree).unwrap();
        assert_eq!(a.comments[&15], "Always the first.");
        assert_eq!(a.variables["local[0]@n4"], (Some("best_fun".to_owned()), None));
        assert!(
            store
                .annotate(&format!("{tree}#n15"), "name", Some("x"), &hash, name)
                .is_err()
        );
        assert!(
            store
                .annotate(&format!("{tree}#n1"), "comment", Some("x"), &"1".repeat(32), name)
                .is_err()
        );
        store
            .annotate(&format!("{tree}#n15"), "comment", None, &hash, name)
            .unwrap();
        store
            .annotate(&format!("{tree}#local[0]@n4"), "name", Some(""), &hash, name)
            .unwrap();
        assert!(store.get(tree).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
