//! `plumb fmt`: a source tree's `.sima` files in canonical form, read and printed with the names
//! and types their build gives them, with every comment where it was written.

use std::collections::BTreeMap;
use std::sync::Mutex;

use anyhow::Result;
use plumb_core::ResourceKey;
use plumb_source::sima::{Compiled, Declared, Sima, SimaFile};
use plumb_source::{Diagnostic, Diagnostics, PackageSymbols, Resources, SourceTree};
use sima::program::Program;
use sima_program::OwnerEnv;

use crate::{Compiler, first_tree, types};

/// A `.sima` file formatted, or why it can't be.
pub type Formatted = Result<String, Diagnostic>;

/// The `.sima` files of `tree`, or those at or under `paths`, formatted, by path. A file
/// formats where it parses, whatever problems the trees have, once the build has read the
/// tree's other files; until then, the build's problems are the error.
pub fn format(
    tree: &SourceTree,
    base: Option<&PackageSymbols>,
    paths: Option<&[String]>,
) -> Result<BTreeMap<String, Formatted>, Diagnostics> {
    let formatter = Formatter {
        paths,
        out: Mutex::new(BTreeMap::new()),
    };
    let built = plumb_source::build(
        tree,
        &plumb_source::BuildOptions {
            base,
            sima: Some(&formatter),
            colours: None,
        },
    )
    .err();
    let out = std::mem::take(&mut *formatter.out.lock().unwrap_or_else(|e| e.into_inner()));
    let unread = tree
        .files
        .keys()
        .any(|p| p.ends_with(".sima") && formatter.wanted(p) && !out.contains_key(p));
    match built {
        Some(problems) if unread => Err(problems),
        _ => Ok(out),
    }
}

/// `text`, a `.sima` file, formatted with `symbols` and the object types they give, or why it
/// can't be.
pub fn format_text(
    path: &str,
    group: u32,
    first: u32,
    text: &str,
    resources: &dyn Resources,
    symbols: &PackageSymbols,
) -> Formatted {
    let types = types(symbols);
    let at = |e: simantics_asm::AsmError| Diagnostic::at(path, text, e.offset..e.offset, &e.message);
    let parsed = sima::parse::parse_with(text, symbols.for_tree(group, first), Some(types.clone())).map_err(at)?;
    let env = OwnerEnv::for_tree(resources, symbols, group, first);
    let extras = sima::print::Extras {
        types: Some(types.clone()),
        without_notes: true,
        ..Default::default()
    };
    let out = sima::print::file_with(&parsed, env.context(), &extras);
    // A formatter never changes what a file says: it reads back to the same trees, with the same
    // comments.
    let again = sima::parse::parse_with(&out, symbols.for_tree(group, first), Some(types)).map_err(at)?;
    let sorted = |t: &str| {
        let mut c = sima::parse::comments(t);
        c.sort();
        c
    };
    if again != parsed || sorted(&out) != sorted(text) {
        return Err(Diagnostic::file(
            path,
            "the formatter would change what the file says, so it leaves it",
        ));
    }
    Ok(out)
}

/// Formats the files the build hands to the compiler, with the symbols it has then.
struct Formatter<'p> {
    paths: Option<&'p [String]>,
    out: Mutex<BTreeMap<String, Formatted>>,
}

impl Formatter<'_> {
    fn wanted(&self, path: &str) -> bool {
        self.paths.is_none_or(|ps| {
            ps.iter().any(|p| {
                let p = p.trim_end_matches('/');
                path == p || path.strip_prefix(p).is_some_and(|r| r.starts_with('/'))
            })
        })
    }
}

impl Sima for Formatter<'_> {
    fn declared(&self, path: &str, text: &str) -> Result<Vec<Declared>, Diagnostic> {
        Compiler.declared(path, text)
    }

    fn compile(&self, files: &[SimaFile], resources: &dyn Resources, symbols: &PackageSymbols) -> Vec<Compiled> {
        let mut out = self.out.lock().unwrap_or_else(|e| e.into_inner());
        for f in files.iter().filter(|f| self.wanted(f.path)) {
            let formatted = match first_tree(f) {
                Some(first) => format_text(f.path, f.group, first, f.text, resources, symbols),
                None => Err(Diagnostic::file(f.path, "declares no tree")),
            };
            out.insert(f.path.to_owned(), formatted);
        }
        files.iter().map(|_| Ok(Vec::new())).collect()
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
