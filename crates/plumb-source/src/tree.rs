//! A source tree in memory and its manifest.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use plumb_core::dbpf::IndexFormat;
use toml::Spanned;

use crate::build::read_toml;
use crate::diag::Diagnostic;

pub const MANIFEST: &str = "package.toml";
pub const GROUP_FILE: &str = "group.toml";
/// The group a package's own resources use; the game gives every package a group of its own.
pub const LOCAL_GROUP: u32 = 0xFFFF_FFFF;

/// A source tree in memory: paths relative to its root, separated by `/`, to file contents.
#[derive(Debug, Default)]
pub struct SourceTree {
    pub files: BTreeMap<String, Vec<u8>>,
}

impl SourceTree {
    /// Reads every file under `dir`, skipping files and folders whose names start with `.`.
    pub fn read(dir: &Path) -> Result<Self> {
        let mut files = BTreeMap::new();
        let walk = walkdir::WalkDir::new(dir)
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
        for entry in walk {
            let entry = entry?;
            if entry.file_type().is_file() {
                let relative = entry.path().strip_prefix(dir)?.to_string_lossy().replace('\\', "/");
                files.insert(relative, std::fs::read(entry.path())?);
            }
        }
        if !files.contains_key(MANIFEST) {
            bail!("{} has no {MANIFEST}", dir.display());
        }
        Ok(Self { files })
    }

    /// Writes the tree into `dir`, which must not exist or be empty.
    pub fn write(&self, dir: &Path) -> Result<()> {
        if dir.read_dir().is_ok_and(|mut d| d.next().is_some()) {
            bail!("{} is not empty", dir.display());
        }
        for (path, data) in &self.files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(&path, data).with_context(|| format!("writing {}", path.display()))?;
        }
        Ok(())
    }
}

/// Where the names in `.sasm` files come from besides the tree's own resources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Names {
    /// Also the game's `objects.package`: global and semi-global trees, constants and objects.
    Game,
    /// Only the tree's own resources.
    Package,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Manifest {
    pub index: IndexFormat,
    pub names: Names,
    /// Leave out of the package the resources identical to the game's objects.package.
    pub omit_unchanged: bool,
}

impl Manifest {
    pub fn to_toml(self) -> String {
        let index = match self.index {
            IndexFormat::Short => "short",
            IndexFormat::Long => "long",
        };
        let names = match self.names {
            Names::Game => "game",
            Names::Package => "package",
        };
        let mut text = format!(
            "# A Plumb source tree: `plumb build` turns it into a package.\n\
             \n\
             # DBPF index format: \"long\" stores a resource word in every key, \"short\" doesn't.\n\
             index = \"{index}\"\n\
             # Names in .sasm resolve against this tree and, with \"game\", the game's objects.package.\n\
             names = \"{names}\"\n"
        );
        if self.omit_unchanged {
            text.push_str(
                "# Leave out resources identical to the game's objects.package, so the package overrides\n\
                 # only what was edited. Installed mods are never compared against. Remove to build all.\n\
                 omit_unchanged = \"game\"\n",
            );
        }
        text
    }

    pub fn of(tree: &SourceTree) -> Result<Self, Diagnostic> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            index: Spanned<String>,
            names: Spanned<String>,
            omit_unchanged: Option<Spanned<String>>,
        }
        let data = &tree.files[MANIFEST];
        let raw: Raw = read_toml(MANIFEST, data)?;
        let text = std::str::from_utf8(data).unwrap_or_default();
        let wrong =
            |value: &Spanned<String>, message: String| Diagnostic::in_toml(MANIFEST, text, value.span(), message);
        let index = match raw.index.get_ref().as_str() {
            "short" => IndexFormat::Short,
            "long" => IndexFormat::Long,
            other => return Err(wrong(&raw.index, format!("unknown index format {other:?}"))),
        };
        let names = match raw.names.get_ref().as_str() {
            "game" => Names::Game,
            "package" => Names::Package,
            other => return Err(wrong(&raw.names, format!("unknown names {other:?}"))),
        };
        let omit_unchanged = match &raw.omit_unchanged {
            None => false,
            Some(v) if v.get_ref() == "game" => true,
            Some(v) => {
                return Err(wrong(
                    v,
                    format!("omit_unchanged can only be \"game\", not {:?}", v.get_ref()),
                ));
            }
        };
        Ok(Self {
            index,
            names,
            omit_unchanged,
        })
    }
}
