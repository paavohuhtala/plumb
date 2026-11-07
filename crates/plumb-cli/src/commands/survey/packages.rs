//! `plumb survey packages`: repacks every package with the DBPF writer and checks that every
//! resource reads back with the same stored bytes and compression.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::Result;
use plumb_core::{Package, TypeId};
use rayon::prelude::*;

use crate::config::Config;
use crate::corpus::{self, PackageFile};

#[derive(Debug, Default, serde::Serialize)]
pub struct RepackStats {
    pub packages: usize,
    pub unreadable: usize,
    /// The writer refused the package (duplicate keys).
    pub refused: usize,
    /// Repacked output that doesn't parse cleanly or loses or changes a resource.
    pub mismatches: usize,
    /// The unreadable packages, and why.
    pub skipped: Vec<String>,
    /// Repacked output identical to the input file.
    pub byte_identical: usize,
    pub resources: usize,
    pub examples: Vec<String>,
}

impl RepackStats {
    fn merge(&mut self, other: Self) {
        self.packages += other.packages;
        self.unreadable += other.unreadable;
        self.refused += other.refused;
        self.mismatches += other.mismatches;
        self.skipped.extend(other.skipped);
        self.byte_identical += other.byte_identical;
        self.resources += other.resources;
        for e in other.examples {
            if self.examples.len() < 20 {
                self.examples.push(e);
            }
        }
    }
}

pub fn run(config: &Config, out_dir: &Path) -> Result<()> {
    let files = corpus::collect(config);
    let per_source: Vec<(String, RepackStats)> = files
        .par_iter()
        .map(|f| (f.source.clone(), survey_package(f)))
        .collect();

    let mut by_source: BTreeMap<String, RepackStats> = BTreeMap::new();
    for (source, stats) in per_source {
        by_source.entry(source).or_default().merge(stats);
    }

    std::fs::create_dir_all(out_dir)?;
    std::fs::write(out_dir.join("packages.json"), serde_json::to_string_pretty(&by_source)?)?;
    let skipped: Vec<String> = by_source.values().flat_map(|s| s.skipped.iter().cloned()).collect();
    let md = report(&by_source) + &super::skipped_section(&skipped);
    std::fs::write(out_dir.join("packages.md"), &md)?;
    println!("{md}");
    super::verdict(&skipped, by_source.values().map(|s| s.mismatches).sum())
}

fn survey_package(file: &PackageFile) -> RepackStats {
    let mut stats = RepackStats {
        packages: 1,
        ..Default::default()
    };
    let context = file.relative_path();
    let read = std::fs::read(&file.path)
        .map_err(anyhow::Error::from)
        .and_then(|input| Ok((Package::parse(input.clone())?, input)));
    let (original, input) = match read {
        Ok(read) => read,
        Err(e) => {
            stats.unreadable = 1;
            stats.skipped.push(super::unreadable(file, None, e));
            return stats;
        }
    };
    let output = match original.repack().and_then(|w| w.write()) {
        Ok(bytes) => bytes,
        Err(e) => {
            stats.refused = 1;
            stats.examples.push(format!("{e}: {} {context}", file.source));
            return stats;
        }
    };
    stats.byte_identical = (output == input) as usize;
    if let Err(problem) = compare(&original, output) {
        stats.mismatches = 1;
        stats.examples.push(format!("{problem}: {} {context}", file.source));
    }
    stats.resources = original.entries.len();
    stats
}

fn compare(original: &Package, output: Vec<u8>) -> Result<(), String> {
    let repacked = Package::parse(output).map_err(|e| format!("output doesn't parse: {e}"))?;
    // An irregularity the input already had (e.g. uncompressed data that looks like RefPack)
    // is carried over, not introduced.
    if let Some(a) = repacked.anomalies.iter().find(|a| !original.anomalies.contains(a)) {
        return Err(format!("output anomaly {a:?}"));
    }
    let content: Vec<_> = original
        .entries
        .iter()
        .filter(|e| e.key.type_id != TypeId::DIR)
        .collect();
    let repacked_content = repacked.entries.iter().filter(|e| e.key.type_id != TypeId::DIR).count();
    if content.len() != repacked_content {
        return Err(format!("{} resources became {repacked_content}", content.len()));
    }
    for entry in content {
        let copy = repacked.find(&entry.key).ok_or_else(|| format!("{} lost", entry.key))?;
        if repacked.raw(copy) != original.raw(entry) {
            return Err(format!("{} stored bytes differ", entry.key));
        }
        if repacked.is_compressed(copy) != original.is_compressed(entry) {
            return Err(format!("{} compression flag differs", entry.key));
        }
    }
    Ok(())
}

fn report(by_source: &BTreeMap<String, RepackStats>) -> String {
    let mut md = String::new();
    let w = &mut md;
    writeln!(w, "# Package repack survey\n").unwrap();
    writeln!(
        w,
        "| Source | Packages | Resources | Unreadable | Refused | Mismatches | Byte-identical |\n|---|---:|---:|---:|---:|---:|---:|"
    )
    .unwrap();
    for (source, s) in by_source {
        writeln!(
            w,
            "| {source} | {} | {} | {} | {} | {} | {} |",
            s.packages, s.resources, s.unreadable, s.refused, s.mismatches, s.byte_identical
        )
        .unwrap();
    }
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
