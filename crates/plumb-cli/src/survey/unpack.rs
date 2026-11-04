//! `plumb survey unpack`: unpacks every package with BHAVs (or, with `--all`, every package) into
//! a source tree in memory, with names from the game's objects.package, builds the tree's
//! resources again and checks that they are the package's keys with the same decompressed
//! contents. Packing (compression, DBPF layout) is `plumb survey packages`' job.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use rayon::prelude::*;
use plumb_core::{Package, TypeId};

use crate::config::Config;
use crate::corpus::{self, PackageFile};
use crate::source;
use crate::symbols::PackageSymbols;

const MAX_EXAMPLES: usize = 20;

#[derive(Debug, Default, serde::Serialize)]
pub struct UnpackStats {
    pub packages: usize,
    /// Packages without BHAVs, skipped without `--all`.
    pub skipped: usize,
    pub unreadable: usize,
    /// Packages unpack refused (duplicate keys).
    pub refused: usize,
    /// Packages whose tree fails to build or loses or changes a resource.
    pub mismatches: usize,
    pub resources: usize,
    pub files: usize,
    pub sasm: usize,
    pub toml: usize,
    /// Resources with a text form kept raw because their text doesn't read back to the same
    /// bytes, by type.
    pub kept_raw: BTreeMap<String, usize>,
    /// Files in `raw/`, by type: the resources with no text form yet.
    pub raw_files: BTreeMap<String, usize>,
    /// Name tables trimmed to US English.
    pub english_only: usize,
    pub examples: Vec<String>,
}

impl UnpackStats {
    fn merge(&mut self, other: Self) {
        self.packages += other.packages;
        self.skipped += other.skipped;
        self.unreadable += other.unreadable;
        self.refused += other.refused;
        self.mismatches += other.mismatches;
        self.resources += other.resources;
        self.files += other.files;
        self.sasm += other.sasm;
        self.toml += other.toml;
        super::merge_hist(&mut self.kept_raw, other.kept_raw);
        super::merge_hist(&mut self.raw_files, other.raw_files);
        self.english_only += other.english_only;
        for e in other.examples {
            if self.examples.len() < MAX_EXAMPLES {
                self.examples.push(e);
            }
        }
    }
}

pub fn run(config: &Config, out_dir: &Path, all: bool) -> Result<()> {
    let started = Instant::now();
    let game = Package::open(config.objects_package()?)?;
    let base = PackageSymbols::new(&game);
    let files = corpus::collect(config);
    let per_source: Vec<(String, UnpackStats)> = files
        .par_iter()
        .map(|f| (f.source.clone(), survey_package(f, &base, all)))
        .collect();

    let mut by_source: BTreeMap<String, UnpackStats> = BTreeMap::new();
    for (source, stats) in per_source {
        by_source.entry(source).or_default().merge(stats);
    }

    std::fs::create_dir_all(out_dir)?;
    std::fs::write(out_dir.join("unpack.json"), serde_json::to_string_pretty(&by_source)?)?;
    let md = report(&by_source, started.elapsed().as_secs_f64());
    std::fs::write(out_dir.join("unpack.md"), &md)?;
    println!("{md}");
    Ok(())
}

fn survey_package(file: &PackageFile, base: &PackageSymbols, all: bool) -> UnpackStats {
    let mut stats = UnpackStats {
        packages: 1,
        ..Default::default()
    };
    let context = format!("{} {}", file.source, file.relative_path());
    let Ok(original) = Package::open(&file.path) else {
        stats.unreadable = 1;
        return stats;
    };
    if !all && original.entries_of_type(TypeId::BHAV).next().is_none() {
        stats.skipped = 1;
        return stats;
    }
    let unpacked = match source::unpack(&original, Some(base)) {
        Ok(u) => u,
        Err(e) => {
            stats.refused = 1;
            stats.examples.push(format!("refused: {e}: {context}"));
            return stats;
        }
    };
    stats.resources = original.entries.len();
    stats.files = unpacked.tree.files.len();
    stats.sasm = unpacked.sasm;
    stats.toml = unpacked.toml;
    stats.english_only = unpacked.english_only;
    for path in unpacked.tree.files.keys() {
        if let Some((_, file)) = path.rsplit_once("/raw/") {
            let type_name = file.split(['-', '.']).next().unwrap_or_default();
            *stats.raw_files.entry(type_name.to_owned()).or_default() += 1;
        }
    }
    for (key, _) in &unpacked.kept_raw {
        *stats.kept_raw.entry(key.type_id.name()).or_default() += 1;
    }
    for (key, why) in unpacked.kept_raw.iter().take(MAX_EXAMPLES) {
        stats.examples.push(format!("raw {key}: {why}: {context}"));
    }
    if let Err(problem) = rebuild_matches(&original, &unpacked.tree, base) {
        stats.mismatches = 1;
        stats.examples.push(format!("{problem}: {context}"));
    }
    stats
}

fn rebuild_matches(original: &Package, tree: &source::SourceTree, base: &PackageSymbols) -> Result<(), String> {
    let rebuilt = source::build_resources(tree, Some(base))
        .map_err(|e| format!("build failed: {e:#}"))?
        .resources;
    let content: Vec<_> = original
        .entries
        .iter()
        .filter(|e| e.key.type_id != TypeId::DIR)
        .collect();
    if content.len() != rebuilt.len() {
        return Err(format!("{} resources became {}", content.len(), rebuilt.len()));
    }
    // Name tables the game reads only in US English come back with just those strings.
    let object_groups: HashSet<u32> = original.entries_of_type(TypeId::OBJD).map(|e| e.key.group).collect();
    for entry in content {
        let copy = rebuilt.get(&entry.key).ok_or_else(|| format!("{} lost", entry.key))?;
        let expected = original.read(entry).map(|a| {
            source::english_only(&entry.key, &a, object_groups.contains(&entry.key.group)).map_or(a, Cow::Owned)
        });
        if !expected.is_ok_and(|a| *a == **copy) {
            return Err(format!("{} differs", entry.key));
        }
    }
    Ok(())
}

fn report(by_source: &BTreeMap<String, UnpackStats>, seconds: f64) -> String {
    let mut md = String::new();
    let w = &mut md;
    writeln!(w, "# Unpack survey\n").unwrap();
    writeln!(
        w,
        "Unpack → build of the packages' resources, names from the game's objects.package; {seconds:.0} s.\n"
    )
    .unwrap();
    writeln!(
        w,
        "| Source | Packages | Skipped | Resources | Files | .sasm | TOML | English only | Unreadable | Refused | Mismatches | Kept raw |\n|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|"
    )
    .unwrap();
    let mut total = UnpackStats::default();
    let row = |w: &mut String, source: &str, s: &UnpackStats| {
        writeln!(
            w,
            "| {source} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            s.packages,
            s.skipped,
            s.resources,
            s.files,
            s.sasm,
            s.toml,
            s.english_only,
            s.unreadable,
            s.refused,
            s.mismatches,
            s.kept_raw
                .iter()
                .map(|(t, n)| format!("{t}: {n}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
        .unwrap();
    };
    for (source, s) in by_source {
        row(w, source, s);
        total.merge(UnpackStats {
            examples: Vec::new(),
            kept_raw: s.kept_raw.clone(),
            raw_files: s.raw_files.clone(),
            ..*s
        });
    }
    row(w, "**Total**", &total);
    let mut raw: Vec<_> = total.raw_files.iter().collect();
    raw.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
    let raw: Vec<_> = raw.iter().map(|(t, n)| format!("{t}: {n}")).collect();
    writeln!(w, "\nRaw files by type: {}.", raw.join(", ")).unwrap();
    for (source, s) in by_source {
        if !s.examples.is_empty() {
            writeln!(w, "\n## {source}\n").unwrap();
            for e in &s.examples {
                writeln!(w, "- {e}").unwrap();
            }
        }
    }
    md
}
