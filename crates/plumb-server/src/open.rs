//! Opening a file the IDE shows in the user's editor. Only source text files under the
//! annotation and library folders can be opened; project folders join them once projects exist.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, bail};

use crate::workspace::BadRequest;

/// The extensions of the text files sources are written in.
const SOURCE_TEXT: [&str; 5] = ["toml", "sima", "sasm", "xml", "txt"];

/// Opens `path` at `line` with `editor`, a command line where `{path}` and `{line}` are
/// replaced (`code --goto {path}:{line}`), or with the system's handler for the file without
/// one. `path` must be a source text file in one of `roots`.
pub fn open(roots: &[PathBuf], editor: Option<&str>, path: &Path, line: Option<u32>) -> Result<()> {
    let Ok(file) = path.canonicalize() else {
        bail!(BadRequest(format!("{} doesn't exist", path.display())));
    };
    let inside = roots
        .iter()
        .filter_map(|r| r.canonicalize().ok())
        .any(|root| file.starts_with(root));
    let text = file
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| SOURCE_TEXT.iter().any(|t| x.eq_ignore_ascii_case(t)));
    if !inside || !text || !file.is_file() {
        bail!(BadRequest(format!("{} is not a file Plumb can open", path.display())));
    }
    let shown = file.display().to_string();
    let shown = shown.strip_prefix(r"\\?\").unwrap_or(&shown).to_owned();
    let mut command = match editor {
        Some(template) => {
            let line = line.unwrap_or(1).to_string();
            let mut words = template
                .split_whitespace()
                .map(|w| w.replace("{path}", &shown).replace("{line}", &line));
            let Some(program) = words.next() else {
                bail!("the editor setting is empty");
            };
            let mut c = Command::new(program);
            c.args(words);
            c
        }
        None => system_open(&shown),
    };
    command.spawn().with_context(|| format!("opening {shown}"))?;
    Ok(())
}

fn system_open(path: &str) -> Command {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut c = Command::new(program);
    c.arg(path);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_files_outside_the_roots() {
        let root = std::env::temp_dir().join(format!("plumb-open-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let outside = std::env::temp_dir().join(format!("plumb-open-{}.txt", std::process::id()));
        std::fs::write(&outside, "x").unwrap();
        let err = open(std::slice::from_ref(&root), Some("true"), &outside, None).unwrap_err();
        assert!(err.downcast_ref::<BadRequest>().is_some());
        assert!(
            open(
                std::slice::from_ref(&root),
                Some("true"),
                &root.join("missing.toml"),
                None
            )
            .is_err()
        );
        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn opens_only_source_text() {
        let root = std::env::temp_dir().join(format!("plumb-open-text-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let roots = std::slice::from_ref(&root);
        for name in ["run.bat", "page.html", "no-extension"] {
            std::fs::write(root.join(name), "x").unwrap();
            let err = open(roots, Some("true"), &root.join(name), None).unwrap_err();
            assert!(err.downcast_ref::<BadRequest>().is_some(), "{name}");
        }
        // Spawning the editor may fail where `true` isn't a program; the file passed the checks.
        for name in ["tree.sima", "notes.TOML"] {
            std::fs::write(root.join(name), "x").unwrap();
            if let Err(e) = open(roots, Some("true"), &root.join(name), None) {
                assert!(!e.is::<BadRequest>(), "{name}: {e}");
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
