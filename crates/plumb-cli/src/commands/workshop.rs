//! `plumb extract`: a game object's group as a source tree that overrides it. See
//! `docs/formats/source-tree.md#extract-and-clone`; cloning is in `clone.rs`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::bin::filename_text;
use plumb_resources::objd::field;
use plumb_resources::{Objd, StrTable};

use clap::Args;

use crate::commands::parse_hex;
use crate::config::Config;
use crate::context::Context;
use plumb_source::{self as source, MANIFEST, PackageSymbols};

/// Extract a game object's group from objects.package into a source tree that overrides it.
#[derive(Args)]
pub struct Extract {
    /// Text to find in object names (OBJD filename or catalog name).
    query: String,
    /// Folder to create (must not exist or be empty).
    #[arg(short, long)]
    out: PathBuf,
    /// The object's group (hex), when several objects match.
    #[arg(long, value_parser = parse_hex)]
    group: Option<u32>,
    /// Also extract the object's semi-global group. Building it overrides that semi-global for
    /// every object that uses it.
    #[arg(long)]
    semiglobal: bool,
}

impl Extract {
    pub fn run(self, cx: &Context) -> Result<()> {
        cx.check_output(&self.out)?;
        extract(cx.config()?, &self.query, self.group, self.semiglobal, &self.out)
    }
}

/// Objects of a package by group: the OBJD filenames and catalog names.
fn object_titles(package: &Package) -> BTreeMap<u32, Vec<String>> {
    let mut titles: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for e in package.entries_of_type(TypeId::OBJD) {
        let Some(objd) = package.read(e).ok().and_then(|d| Objd::parse(&d).ok()) else {
            continue;
        };
        let list = titles.entry(e.key.group).or_default();
        let filename = filename_text(&objd.filename);
        let ctss = ResourceKey::new(
            TypeId::CTSS,
            e.key.group,
            objd.fields[field::CATALOG_STRINGS_ID] as u32,
            0,
        );
        let catalog = package
            .find(&ctss)
            .and_then(|c| package.read(c).ok())
            .and_then(|d| StrTable::parse(&d).ok())
            .and_then(|t| {
                t.get_or_default(1, 0)
                    .map(|s| String::from_utf8_lossy(&s.value).into_owned())
            });
        // The lead tile's names first, each name once.
        for t in [Some(filename), catalog.filter(|c| !c.is_empty())]
            .into_iter()
            .flatten()
        {
            if !list.contains(&t) {
                list.push(t);
            }
        }
    }
    titles
}

pub fn extract(config: &Config, query: &str, group: Option<u32>, semiglobal: bool, out: &Path) -> Result<()> {
    let game = Package::open(config.objects_package()?)?;
    let symbols = PackageSymbols::new(&game);
    let titles = object_titles(&game);
    let group = match group {
        Some(g) if titles.contains_key(&g) => g,
        Some(g) => bail!("group 0x{g:08X} holds no object"),
        None => pick(&titles, query)?,
    };
    let mut groups = vec![group];
    if semiglobal {
        groups.extend(symbols.semiglobal_of(group));
    }
    let mut unpacked = source::unpack(
        &game,
        &source::UnpackOptions {
            base: Some(&symbols),
            groups: Some(&groups),
            sima: None,
        },
    )?;
    let mut manifest = source::Manifest::of(&unpacked.tree)?;
    manifest.omit_unchanged = true;
    unpacked
        .tree
        .files
        .insert(MANIFEST.to_owned(), manifest.to_toml().into_bytes());
    unpacked.tree.write(out)?;
    println!(
        "extracted {} (group 0x{group:08X}{}) to {}: {} files",
        titles[&group][0],
        if groups.len() > 1 { " and its semi-global" } else { "" },
        out.display(),
        unpacked.tree.files.len()
    );
    Ok(())
}

/// The one group whose object matches `query`: an exact title match, else the only partial one.
fn pick(titles: &BTreeMap<u32, Vec<String>>, query: &str) -> Result<u32> {
    let needle = query.to_lowercase();
    let exact: Vec<_> = titles
        .iter()
        .filter(|(_, t)| t.iter().any(|t| t.to_lowercase() == needle))
        .collect();
    let partial: Vec<_> = titles
        .iter()
        .filter(|(_, t)| t.iter().any(|t| t.to_lowercase().contains(&needle)))
        .collect();
    let found = if exact.len() == 1 { &exact } else { &partial };
    match found.as_slice() {
        [(g, _)] => Ok(**g),
        [] => bail!("no object matches {query:?}"),
        many => {
            for (g, t) in many.iter().take(30) {
                eprintln!(
                    "  0x{g:08X}  {}",
                    t.iter().take(2).cloned().collect::<Vec<_>>().join(" / ")
                );
            }
            if many.len() > 30 {
                eprintln!("  … and {} more", many.len() - 30);
            }
            bail!(
                "{} objects match {query:?}; be more specific or pass --group",
                many.len()
            )
        }
    }
}
