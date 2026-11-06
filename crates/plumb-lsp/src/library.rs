//! The library's `.sima` files (`docs/annotated-decompile.md`): their problems as the daemon
//! resolves them, hover and go to definition for the names they declare, and formatting that
//! only touches layout.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sima::library::{Declarations, Library, Location, Problem};

use crate::Host;

/// The library as of one read, its open files' text over the disk's.
pub struct LibraryAnalysis {
    pub declarations: Arc<Declarations>,
    /// Problems by file: 1-based line and column, and the message.
    pub problems: BTreeMap<PathBuf, Vec<(usize, usize, String)>>,
}

/// Reads and resolves the library in `folders`, with `open` holding the text of the files an
/// editor has open.
pub fn analyse(folders: &[PathBuf], open: &HashMap<PathBuf, String>, host: &dyn Host) -> LibraryAnalysis {
    let text = |path: &Path| open.iter().find(|(p, _)| same_path(p, path)).map(|(_, t)| t.clone());
    let library = Library::load_with(folders, &text);
    let (declarations, problems) = host.resolve_library(&library);
    let mut by_file: BTreeMap<PathBuf, Vec<(usize, usize, String)>> = BTreeMap::new();
    for Problem {
        path,
        line,
        column,
        message,
    } in problems
    {
        by_file
            .entry(path.to_path_buf())
            .or_default()
            .push((line, column, message));
    }
    // Every file the library holds, so a fixed file's problems clear.
    for f in &library.files {
        by_file.entry(f.path.to_path_buf()).or_default();
    }
    LibraryAnalysis {
        declarations: Arc::new(declarations),
        problems: by_file,
    }
}

/// Whether two paths name one file, as Windows compares them: ignoring case and which slash
/// separates the parts (a file URI's path has `/`, a configured folder `\`).
pub fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        let norm = |p: &Path| {
            p.to_string_lossy()
                .replace('\\', "/")
                .trim_end_matches('/')
                .to_lowercase()
        };
        norm(a) == norm(b)
    } else {
        a == b
    }
}

/// Whether `path` is under `folder`, compared the same way.
pub fn is_under(path: &Path, folder: &Path) -> bool {
    path.ancestors().any(|p| same_path(p, folder))
}

/// What a name in a library file stands for: a hover and where it is declared.
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub hover: String,
    pub definition: Option<(PathBuf, usize)>,
}

fn place(at: &Location) -> Option<(PathBuf, usize)> {
    Some((at.path.to_path_buf(), at.start))
}

fn with_doc(code: String, doc: Option<&str>) -> String {
    let mut out = format!("```sima\n{code}\n```");
    if let Some(d) = doc.filter(|d| !d.is_empty()) {
        out.push_str("\n\n");
        out.push_str(d);
    }
    out
}

/// The declared name at `offset` of `text`: a type, enum, variant, table or tree.
pub fn name_at(d: &Declarations, text: &str, offset: usize) -> Option<Found> {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let offset = offset.min(text.len());
    let start = text[..offset].rfind(|c: char| !ident(c)).map_or(0, |i| i + 1);
    let end = text[offset..]
        .find(|c: char| !ident(c))
        .map_or(text.len(), |i| offset + i);
    let word = text.get(start..end).filter(|w| !w.is_empty())?;
    let found = |hover, definition| {
        Some(Found {
            start,
            end,
            hover,
            definition,
        })
    };
    // A variant, after its enum's name.
    if let Some(owner) = text[..start].strip_suffix("::") {
        let e_start = owner.rfind(|c: char| !ident(c)).map_or(0, |i| i + 1);
        if let Some(e) = d.enums().find(|e| e.name == owner[e_start..])
            && let Some((name, value)) = e.variants.iter().find(|(n, _)| n == word)
        {
            return found(format!("```sima\n{}::{name} = {value}\n```", e.name), place(&e.at));
        }
    }
    if let Some((t, group)) = d.types().find(|(t, _)| t.name == word) {
        let kind = format!("{:?}", t.kind).to_lowercase();
        let mut code = format!("{kind} {}", t.name);
        if let Some(base) = &t.base {
            code.push_str(&format!(": {base}"));
        }
        if let Some(g) = group {
            code = format!("// group 0x{g:08X}\n{code}");
        }
        return found(with_doc(code, t.doc.as_deref()), place(&t.at));
    }
    if let Some(e) = d.enums().find(|e| e.name == word) {
        let variants: Vec<&str> = e.variants.iter().map(|(n, _)| n.as_str()).collect();
        let code = format!("enum {} {{ {} }}", e.name, variants.join(", "));
        return found(with_doc(code, e.doc.as_deref()), place(&e.at));
    }
    if let Some(t) = d.tables().find(|t| t.name == word) {
        return found(with_doc(format!("table {}", t.name), t.doc.as_deref()), place(&t.at));
    }
    let trees: Vec<_> = d
        .named(word)
        .iter()
        .filter_map(|&(g, i)| Some((g, i, d.tree(g, i)?)))
        .collect();
    if let [(group, instance, tree)] = trees[..] {
        let code = format!("// plumb:tree/{group:08X}/{instance:04X}\n{}", tree.text("").trim_end());
        return found(with_doc(code, tree.doc.as_deref()), place(&tree.at));
    }
    None
}

/// `text` with each line indented by four spaces per open bracket, trailing whitespace trimmed,
/// runs of blank lines collapsed to one and one newline at the end. Nothing else changes, so
/// formatting never changes what the file declares.
pub fn format(text: &str) -> String {
    let mut out = String::new();
    let mut depth: usize = 0;
    let mut blank = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            if !out.is_empty() {
                blank = true;
            }
            continue;
        }
        if blank {
            out.push('\n');
            blank = false;
        }
        let (opens, closes_first) = brackets(line);
        let indent = depth.saturating_sub(closes_first);
        out.push_str(&"    ".repeat(indent));
        out.push_str(line);
        out.push('\n');
        depth = (depth as isize + opens).max(0) as usize;
    }
    out
}

/// A line's net change of bracket depth, outside strings and comments, and how many brackets
/// close before anything else on it.
fn brackets(line: &str) -> (isize, usize) {
    let mut net = 0isize;
    let mut leading = 0;
    let mut first = true;
    let mut chars = line.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '/' if chars.peek() == Some(&'/') => break,
            '"' => in_string = true,
            '{' | '[' | '(' => net += 1,
            '}' | ']' | ')' => {
                net -= 1;
                if first {
                    leading += 1;
                    continue;
                }
            }
            _ => {}
        }
        if !c.is_whitespace() {
            first = false;
        }
    }
    (net, leading)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_indents_by_brackets() {
        let messy = "enum Like { Hate, Love }\n\n\n\ntable T {\n  a: [i16; Like],   \n      b: i16, // {\n}\nimpl X {\n#[bhav(0x200A)]\n  extern fn f(me: Person) -> (i16, i16);\n}";
        let tidy = "enum Like { Hate, Love }\n\ntable T {\n    a: [i16; Like],\n    b: i16, // {\n}\nimpl X {\n    #[bhav(0x200A)]\n    extern fn f(me: Person) -> (i16, i16);\n}\n";
        assert_eq!(format(messy), tidy);
        assert_eq!(format(tidy), tidy);
    }
}
