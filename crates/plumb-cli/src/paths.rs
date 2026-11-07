//! Path checks for what Plumb writes and deletes. Names that become path components are
//! validated as plain names, and paths are compared component by component once resolved
//! through the file system, so `..`, links and differences in case can't move a write or a
//! delete somewhere else.

use std::path::{Component, Path, PathBuf, Prefix};

use anyhow::{Context as _, Result, bail, ensure};

/// A neighbourhood folder name: a letter and three digits, such as `N001`.
pub fn is_hood_code(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() == 4 && bytes[0].is_ascii_alphabetic() && bytes[1..].iter().all(u8::is_ascii_digit)
}

/// A plain name: ASCII letters, digits, `-` and `_`, starting with a letter or digit, at most 64
/// characters.
pub fn is_slug(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|&c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

/// `path` as the file system sees it: absolute, with `.` and `..` applied, and the deepest part
/// that exists canonicalized, which follows links and junctions. The part that doesn't exist yet
/// is appended as given.
pub fn resolve(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path).with_context(|| format!("resolving {}", path.display()))?;
    let normal = normalize(&absolute);
    let mut existing = normal.as_path();
    let mut rest = Vec::new();
    loop {
        if let Ok(mut resolved) = existing.canonicalize() {
            for name in rest.iter().rev() {
                resolved.push(name);
            }
            return Ok(resolved);
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                existing = parent;
            }
            _ => return Ok(normal),
        }
    }
}

/// `path` with `.` left out and each `..` taking away the name before it.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Whether the resolved `path` is `root` or inside it, comparing component by component, without
/// case on Windows, as its file systems compare names.
pub fn is_within(path: &Path, root: &Path) -> bool {
    let mut components = path.components();
    root.components()
        .all(|r| components.next().is_some_and(|p| component_key(p) == component_key(r)))
}

/// A component as it compares: a drive or share the same with or without the `\\?\` prefix,
/// names without case on Windows.
fn component_key(component: Component) -> String {
    let text = match component {
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => format!("{}:", drive as char),
            Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                format!(r"\\{}\{}", server.to_string_lossy(), share.to_string_lossy())
            }
            _ => prefix.as_os_str().to_string_lossy().into_owned(),
        },
        c => c.as_os_str().to_string_lossy().into_owned(),
    };
    if cfg!(windows) { text.to_lowercase() } else { text }
}

/// Resolves `path` and checks that it lies strictly inside `root`: what may be deleted as part of
/// `root`'s contents. Returns the resolved path.
pub fn resolve_under(path: &Path, root: &Path) -> Result<PathBuf> {
    let resolved = resolve(path)?;
    let root = resolve(root)?;
    ensure!(
        is_within(&resolved, &root) && !is_within(&root, &resolved),
        "{} is not inside {}",
        resolved.display(),
        root.display()
    );
    Ok(resolved)
}

/// Refuses `path` when it resolves into one of `folders` or is one of them.
pub fn refuse_inside(path: &Path, folders: &[PathBuf]) -> Result<()> {
    let resolved = resolve(path)?;
    for folder in folders {
        if is_within(&resolved, &resolve(folder)?) {
            bail!(
                "{} is in the game's user folder {}, which Plumb only reads",
                path.display(),
                folder.display()
            );
        }
    }
    Ok(())
}

/// A fresh folder under the temporary directory for a test, deleted when dropped.
#[cfg(test)]
pub(crate) struct TempDir(pub PathBuf);

#[cfg(test)]
impl TempDir {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("plumb-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hood_codes() {
        for good in ["N001", "N004", "n999", "E001"] {
            assert!(is_hood_code(good), "{good}");
        }
        for bad in [
            "",
            "..",
            ".",
            "N01",
            "N0001",
            "NN01",
            "1001",
            "N00a",
            "N001/..",
            "../N001",
            "N001\\x",
            r"C:\Users",
            r"\\server\share",
            "/N001",
            "N001 ",
            "Ｎ001",
        ] {
            assert!(!is_hood_code(bad), "{bad}");
        }
    }

    #[test]
    fn slugs() {
        for good in ["calls", "vm-basics", "set_to_next", "A1", "x"] {
            assert!(is_slug(good), "{good}");
        }
        let long = "a".repeat(65);
        for bad in [
            "",
            "..",
            ".",
            "-x",
            "_x",
            "a/b",
            "a\\b",
            "../x",
            "a b",
            "a.b",
            r"C:\x",
            r"\\srv\share",
            "ä",
            long.as_str(),
        ] {
            assert!(!is_slug(bad), "{bad}");
        }
    }

    #[test]
    fn normalize_applies_dots() {
        let base = std::env::temp_dir();
        assert_eq!(normalize(&base.join("a/./b/../c")), base.join("a").join("c"));
        // `..` never climbs above the root.
        let root = base.ancestors().last().unwrap().to_owned();
        assert_eq!(normalize(&root.join("../../x")), root.join("x"));
    }

    #[test]
    fn is_within_compares_components() {
        let root = std::env::temp_dir().join("plumb-root");
        assert!(is_within(&root.join("a"), &root));
        assert!(is_within(&root, &root));
        assert!(!is_within(&root, &root.join("a")));
        // A shared text prefix isn't containment.
        assert!(!is_within(&std::env::temp_dir().join("plumb-root-other"), &root));
    }

    #[cfg(windows)]
    #[test]
    fn is_within_matches_windows_forms() {
        let p = |s: &str| PathBuf::from(s);
        assert!(is_within(&p(r"C:\Users\Me\Documents\x"), &p(r"c:\users\me\DOCUMENTS")));
        assert!(is_within(&p(r"\\?\C:\Users\Me\x"), &p(r"C:\Users\Me")));
        assert!(is_within(&p(r"C:\Users\Me\x"), &p(r"\\?\c:\users\me")));
        assert!(is_within(
            &p(r"\\?\UNC\Server\Share\Docs\x"),
            &p(r"\\server\share\docs")
        ));
        assert!(is_within(
            &p(r"\\server\share\docs\x"),
            &p(r"\\?\UNC\SERVER\Share\Docs")
        ));
        assert!(!is_within(&p(r"\\server\other\docs\x"), &p(r"\\server\share\docs")));
        assert!(!is_within(&p(r"D:\Users\Me\x"), &p(r"C:\Users\Me")));
    }

    #[test]
    fn resolve_applies_dot_dot_in_missing_parts() {
        let dir = TempDir::new("resolve");
        let resolved = resolve(&dir.0.join("missing/deeper/../../b")).unwrap();
        assert_eq!(resolved, dir.0.canonicalize().unwrap().join("b"));
        // The existing part is canonical, so the result compares with a canonical root.
        assert!(is_within(
            &resolve(&dir.0.join("x/y")).unwrap(),
            &dir.0.canonicalize().unwrap()
        ));
    }

    #[test]
    fn resolve_under_refuses_escapes() {
        let dir = TempDir::new("under");
        let root = dir.0.join("game-test");
        std::fs::create_dir_all(root.join("N001")).unwrap();
        assert!(resolve_under(&root.join("N001"), &root).is_ok());
        assert!(resolve_under(&root.join("N002"), &root).is_ok());
        assert!(resolve_under(&root.join("N001/../N002"), &root).is_ok());
        assert!(resolve_under(&root, &root).is_err());
        assert!(resolve_under(&root.join("."), &root).is_err());
        assert!(resolve_under(&root.join(".."), &root).is_err());
        assert!(resolve_under(&root.join("N001/../.."), &root).is_err());
        assert!(resolve_under(&root.join("../other"), &root).is_err());
        assert!(resolve_under(&dir.0.join("game-test-other/N001"), &root).is_err());
        assert!(resolve_under(&std::env::temp_dir(), &root).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn resolve_under_ignores_case_on_windows() {
        let dir = TempDir::new("case");
        let root = dir.0.join("Game-Test");
        std::fs::create_dir_all(&root).unwrap();
        let shouted = PathBuf::from(dir.0.to_string_lossy().to_uppercase())
            .join("GAME-TEST")
            .join("N001");
        assert!(resolve_under(&shouted, &root).is_ok());
        let verbatim = PathBuf::from(format!(r"\\?\{}", root.display())).join("N001");
        assert!(resolve_under(&verbatim, &root).is_ok());
    }

    #[test]
    fn refuse_inside_guards_the_folder() {
        let dir = TempDir::new("refuse");
        let documents = dir.0.join("Documents/EA Games/The Sims 2 Ultimate Collection");
        std::fs::create_dir_all(documents.join("Neighborhoods")).unwrap();
        let guarded = [documents.clone()];
        assert!(refuse_inside(&documents, &guarded).is_err());
        assert!(refuse_inside(&documents.join("Neighborhoods/N001"), &guarded).is_err());
        assert!(refuse_inside(&documents.join("Downloads/new/x.package"), &guarded).is_err());
        assert!(
            refuse_inside(
                &dir.0.join("out/../Documents/EA Games/The Sims 2 Ultimate Collection/x"),
                &guarded
            )
            .is_err()
        );
        assert!(refuse_inside(&documents.join("../../other"), &guarded).is_ok());
        assert!(refuse_inside(&dir.0.join("out/x.package"), &guarded).is_ok());
        assert!(
            refuse_inside(
                &dir.0.join("Documents/EA Games/The Sims 2 Ultimate Collection Copy"),
                &guarded
            )
            .is_ok()
        );
        // A folder that doesn't exist is guarded as well.
        let missing = [dir.0.join("Missing Documents")];
        assert!(refuse_inside(&dir.0.join("Missing Documents/Downloads"), &missing).is_err());
        assert!(refuse_inside(&dir.0.join("out"), &missing).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn refuse_inside_ignores_case_on_windows() {
        let dir = TempDir::new("refuse-case");
        let documents = dir.0.join("The Sims 2");
        std::fs::create_dir_all(&documents).unwrap();
        let shouted = PathBuf::from(documents.to_string_lossy().to_uppercase()).join("SAVES");
        assert!(refuse_inside(&shouted, &[documents]).is_err());
    }

    #[test]
    fn relative_paths_resolve_against_the_working_folder() {
        let here = std::env::current_dir().unwrap();
        assert!(refuse_inside(Path::new("some-output"), std::slice::from_ref(&here)).is_err());
        assert!(refuse_inside(Path::new("../some-output"), &[here]).is_ok());
    }
}
