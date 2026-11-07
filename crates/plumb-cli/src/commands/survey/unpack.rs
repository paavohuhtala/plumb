//! `plumb survey unpack`: unpacks every package with BHAVs (or, with `--all`, every package) into
//! a source tree in memory, with names from the game's objects.package, builds the tree's
//! resources again and checks that they are the package's keys with the same decompressed
//! contents. Packing (compression, DBPF layout) is `plumb survey packages`' job. With `--sima`,
//! BHAVs unpack as `.sima` where they build back to equivalent trees, and those are checked for
//! equivalence instead.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use plumb_core::{Package, TypeId};
use rayon::prelude::*;

use crate::config::Config;
use crate::corpus::{self, PackageFile};
use plumb_source::sima::Sima;
use plumb_source::{self as source, PackageSymbols};

const MAX_EXAMPLES: usize = 20;

#[derive(Debug, Default, serde::Serialize)]
pub struct UnpackStats {
    pub packages: usize,
    /// Packages without BHAVs, skipped without `--all`.
    pub skipped: usize,
    pub unreadable: usize,
    /// The unreadable packages, and why.
    pub unreadable_packages: Vec<String>,
    /// Packages unpack refused (duplicate keys).
    pub refused: usize,
    /// Packages whose tree fails to build or loses or changes a resource.
    pub mismatches: usize,
    pub resources: usize,
    pub files: usize,
    pub sasm: usize,
    pub sima: usize,
    /// Trees built from `.sima` that are also byte for byte the original.
    pub sima_identical: usize,
    /// With `--sima`, trees kept as `.sasm`.
    pub kept_sasm: usize,
    /// Guards that reach a yielding node through their package's own trees (error 1105).
    pub yielding_guards: usize,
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
        self.unreadable_packages.extend(other.unreadable_packages);
        self.refused += other.refused;
        self.mismatches += other.mismatches;
        self.resources += other.resources;
        self.files += other.files;
        self.sasm += other.sasm;
        self.sima += other.sima;
        self.sima_identical += other.sima_identical;
        self.kept_sasm += other.kept_sasm;
        self.yielding_guards += other.yielding_guards;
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

pub fn run(config: &Config, out_dir: &Path, all: bool, sima: bool) -> Result<()> {
    let started = Instant::now();
    let game = Package::open(config.objects_package()?)?;
    let base = PackageSymbols::new(&game);
    let files = corpus::collect(config);
    let per_source: Vec<(String, UnpackStats)> = files
        .par_iter()
        .map(|f| (f.source.clone(), survey_package(f, &base, all, sima)))
        .collect();

    let mut by_source: BTreeMap<String, UnpackStats> = BTreeMap::new();
    for (source, stats) in per_source {
        by_source.entry(source).or_default().merge(stats);
    }

    std::fs::create_dir_all(out_dir)?;
    std::fs::write(out_dir.join("unpack.json"), serde_json::to_string_pretty(&by_source)?)?;
    let skipped: Vec<String> = by_source
        .values()
        .flat_map(|s| s.unreadable_packages.iter().cloned())
        .collect();
    let md = report(&by_source, started.elapsed().as_secs_f64(), sima) + &super::skipped_section(&skipped);
    std::fs::write(out_dir.join("unpack.md"), &md)?;
    println!("{md}");
    super::verdict(&skipped, by_source.values().map(|s| s.mismatches).sum())
}

fn survey_package(file: &PackageFile, base: &PackageSymbols, all: bool, sima: bool) -> UnpackStats {
    let mut stats = UnpackStats {
        packages: 1,
        ..Default::default()
    };
    let context = format!("{} {}", file.source, file.relative_path());
    let original = match Package::open(&file.path) {
        Ok(original) => original,
        Err(e) => {
            stats.unreadable = 1;
            stats.unreadable_packages.push(super::unreadable(file, None, e));
            return stats;
        }
    };
    if !all && original.entries_of_type(TypeId::BHAV).next().is_none() {
        stats.skipped = 1;
        return stats;
    }
    let compiler = sima.then_some(&sima_source::Compiler as &dyn Sima);
    let unpacked = match source::unpack(
        &original,
        &source::UnpackOptions {
            base: Some(base),
            groups: None,
            sima: compiler,
        },
    ) {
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
    stats.sima = unpacked.sima;
    stats.kept_sasm = unpacked.kept_sasm.len();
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
    let symbols = PackageSymbols::layered(&original, Some(base));
    let guards = sima_source::yielding_guards(&original, &symbols);
    stats.yielding_guards = guards.len();
    for g in guards.iter().take(MAX_EXAMPLES) {
        stats.examples.push(format!(
            "guard {} interaction {} tree 0x{:04X} may yield: {context}",
            g.ttab, g.interaction, g.guard
        ));
    }
    for (key, why) in unpacked.kept_sasm.iter().take(MAX_EXAMPLES) {
        stats.examples.push(format!("sasm {key}: {why}: {context}"));
    }
    match rebuild_matches(&original, &unpacked.tree, base, compiler) {
        Ok(identical) => stats.sima_identical = identical,
        Err(problem) => {
            stats.mismatches = 1;
            stats.examples.push(format!("{problem}: {context}"));
        }
    }
    stats
}

/// Whether the tree builds to the package's resources: the same decompressed contents, or for
/// trees built from `.sima`, equivalent trees. Returns how many of those are the same bytes.
fn rebuild_matches(
    original: &Package,
    tree: &source::SourceTree,
    base: &PackageSymbols,
    compiler: Option<&dyn Sima>,
) -> Result<usize, String> {
    let built = source::build(
        tree,
        &source::BuildOptions {
            base: Some(base),
            sima: compiler,
            colours: None,
        },
    )
    .map_err(|e| format!("build failed: {e:#}"))?;
    let symbols = PackageSymbols::layered(original, Some(base));
    let mut identical = 0;
    let rebuilt = built.resources;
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
        let same = expected.as_ref().is_ok_and(|a| **a == **copy);
        if let (Some(compiler), true) = (
            compiler,
            built.origin.get(&entry.key).is_some_and(|p| p.ends_with(".sima")),
        ) {
            compiler
                .equivalent(original, &symbols, entry.key, copy)
                .map_err(|e| format!("{} isn't equivalent: {e}", entry.key))?;
            identical += usize::from(same);
        } else if !same {
            return Err(format!("{} differs", entry.key));
        }
    }
    Ok(identical)
}

fn report(by_source: &BTreeMap<String, UnpackStats>, seconds: f64, sima: bool) -> String {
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
    let sima_row = |w: &mut String, source: &str, s: &UnpackStats| {
        writeln!(
            w,
            "| {source} | {} | {} | {} | {} |",
            s.sima, s.sima_identical, s.kept_sasm, s.mismatches
        )
        .unwrap();
    };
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
            unreadable_packages: Vec::new(),
            kept_raw: s.kept_raw.clone(),
            raw_files: s.raw_files.clone(),
            ..*s
        });
    }
    row(w, "**Total**", &total);
    writeln!(
        w,
        "\nGuards that reach a yielding node through their package's own trees (error 1105): {}.",
        total.yielding_guards
    )
    .unwrap();
    if sima {
        writeln!(
            w,
            "\nTrees as Sima: built from `.sima` to equivalent trees, how many of those are also the same bytes, and the trees kept as `.sasm`.\n\n| Source | .sima | Same bytes | Kept .sasm | Mismatches |\n|---|---:|---:|---:|---:|"
        )
        .unwrap();
        for (source, s) in by_source {
            sima_row(w, source, s);
        }
        sima_row(w, "**Total**", &total);
    }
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
