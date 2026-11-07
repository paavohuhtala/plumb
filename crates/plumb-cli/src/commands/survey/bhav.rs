//! `plumb survey bhav`: parses every BHAV in the corpus, checks that it re-serializes to the
//! identical bytes, and collects histograms of header fields and node contents.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::Result;
use plumb_core::{Package, TypeId};
use plumb_resources::bhav::{Bhav, OpcodeKind, Target, is_known_format};
use rayon::prelude::*;

use super::{Histogram, fmt_map, hex_hist, hist, merge_hist, summary, top_hex};
use crate::config::Config;
use crate::corpus::{self, PackageFile};

#[derive(Debug, Default, serde::Serialize)]
pub struct BhavStats {
    pub bhavs: usize,
    pub parse_errors: usize,
    pub round_trip_mismatches: usize,
    /// Packages and resources that couldn't be read.
    pub skipped: Vec<String>,
    pub examples: Vec<String>,
    pub format: Histogram,
    pub tree_type: Histogram,
    pub header_flag: Histogram,
    pub tree_version: Histogram,
    pub cache_flags: Histogram,
    pub node_count: Histogram,
    pub arg_count: Histogram,
    pub local_count: Histogram,
    pub with_trailing_bytes: usize,
    pub nodes: usize,
    /// Primitive opcode → node count.
    pub primitives: Histogram,
    /// Primitive opcode → node versions seen.
    pub node_versions: BTreeMap<u32, Histogram>,
    pub calls_global: usize,
    pub calls_private: usize,
    pub calls_semiglobal: usize,
    /// Opcode → calls, for opcodes above `0x2710`, which never resolve.
    pub calls_out_of_range: Histogram,
    /// Calls to private trees from semi-global trees; the game resolves them in the running
    /// object's private group.
    pub semiglobal_to_private: usize,
    /// "True", "False", "Error", "Node", "Invalid:<value>" / "Invalid:past-end".
    pub targets: BTreeMap<String, usize>,
}

impl BhavStats {
    fn merge(&mut self, other: Self) {
        self.bhavs += other.bhavs;
        self.parse_errors += other.parse_errors;
        self.round_trip_mismatches += other.round_trip_mismatches;
        self.skipped.extend(other.skipped);
        for e in other.examples {
            if self.examples.len() < 20 {
                self.examples.push(e);
            }
        }
        for (mine, theirs) in [
            (&mut self.format, other.format),
            (&mut self.tree_type, other.tree_type),
            (&mut self.header_flag, other.header_flag),
            (&mut self.tree_version, other.tree_version),
            (&mut self.cache_flags, other.cache_flags),
            (&mut self.node_count, other.node_count),
            (&mut self.arg_count, other.arg_count),
            (&mut self.local_count, other.local_count),
            (&mut self.primitives, other.primitives),
            (&mut self.calls_out_of_range, other.calls_out_of_range),
        ] {
            merge_hist(mine, theirs);
        }
        for (op, h) in other.node_versions {
            merge_hist(self.node_versions.entry(op).or_default(), h);
        }
        self.with_trailing_bytes += other.with_trailing_bytes;
        self.nodes += other.nodes;
        self.calls_global += other.calls_global;
        self.calls_private += other.calls_private;
        self.calls_semiglobal += other.calls_semiglobal;
        self.semiglobal_to_private += other.semiglobal_to_private;
        for (k, v) in other.targets {
            *self.targets.entry(k).or_default() += v;
        }
    }

    fn add(&mut self, bhav: &Bhav, instance: u32) {
        self.bhavs += 1;
        *self.format.entry(bhav.format as u32).or_default() += 1;
        *self.tree_type.entry(bhav.tree_type as u32).or_default() += 1;
        *self.header_flag.entry(bhav.header_flag as u32).or_default() += 1;
        *self.tree_version.entry(bhav.tree_version).or_default() += 1;
        if let Some(c) = bhav.cache_flags {
            *self.cache_flags.entry(c as u32).or_default() += 1;
        }
        *self.node_count.entry(bhav.nodes.len() as u32).or_default() += 1;
        *self.arg_count.entry(bhav.arg_count as u32).or_default() += 1;
        *self.local_count.entry(bhav.local_count as u32).or_default() += 1;
        self.with_trailing_bytes += !bhav.trailing.is_empty() as usize;
        self.nodes += bhav.nodes.len();
        for node in &bhav.nodes {
            match node.kind() {
                OpcodeKind::Primitive(op) => {
                    *self.primitives.entry(op as u32).or_default() += 1;
                    *self
                        .node_versions
                        .entry(op as u32)
                        .or_default()
                        .entry(node.node_version as u32)
                        .or_default() += 1;
                }
                OpcodeKind::Global(_) => self.calls_global += 1,
                OpcodeKind::Private(_) => {
                    self.calls_private += 1;
                    self.semiglobal_to_private += (instance >= 0x2000) as usize;
                }
                OpcodeKind::SemiGlobal(_) => self.calls_semiglobal += 1,
                OpcodeKind::OutOfRange(op) => *self.calls_out_of_range.entry(op as u32).or_default() += 1,
            }
            for raw in [node.true_target, node.false_target] {
                let key = match bhav.target(raw) {
                    Target::True => "True".to_owned(),
                    Target::False => "False".to_owned(),
                    Target::Error => "Error".to_owned(),
                    Target::Node(_) => "Node".to_owned(),
                    Target::Invalid(v) if matches!(v, 0xFC | 0xFFFF | 0xFFFB) => format!("Invalid:{v:#X}"),
                    Target::Invalid(_) => "Invalid:past-end".to_owned(),
                };
                *self.targets.entry(key).or_default() += 1;
            }
        }
    }
}

pub fn run(config: &Config, out_dir: &Path) -> Result<()> {
    let files = corpus::collect(config);
    let per_source: Vec<(String, BhavStats)> = files
        .par_iter()
        .map(|f| (f.source.clone(), survey_package(f)))
        .collect();

    let mut maxis = BhavStats::default();
    let mut downloads = BhavStats::default();
    let mut by_source: BTreeMap<String, Histogram> = BTreeMap::new();
    for (source, stats) in per_source {
        let formats = by_source.entry(source.clone()).or_default();
        merge_hist(formats, stats.format.clone());
        if source == "Downloads" {
            &mut downloads
        } else {
            &mut maxis
        }
        .merge(stats);
    }

    std::fs::create_dir_all(out_dir)?;
    let json = serde_json::json!({ "install": maxis, "downloads": downloads, "formats_by_source": by_source });
    std::fs::write(out_dir.join("bhav.json"), serde_json::to_string_pretty(&json)?)?;
    let skipped = [maxis.skipped.as_slice(), &downloads.skipped].concat();
    let md = report(&maxis, &downloads, &by_source) + &super::skipped_section(&skipped);
    std::fs::write(out_dir.join("bhav.md"), &md)?;
    println!("{md}");
    super::verdict(&skipped, maxis.round_trip_mismatches + downloads.round_trip_mismatches)
}

fn survey_package(file: &PackageFile) -> BhavStats {
    let mut stats = BhavStats::default();
    let package = match Package::open(&file.path) {
        Ok(package) => package,
        Err(e) => {
            stats.skipped.push(super::unreadable(file, None, e));
            return stats;
        }
    };
    for entry in package.entries_of_type(TypeId::BHAV) {
        let data = match package.read(entry) {
            Ok(data) => data,
            Err(e) => {
                stats.skipped.push(super::unreadable(file, Some(&entry.key), e));
                continue;
            }
        };
        let context = || format!("{} {} {}", file.source, file.relative_path(), entry.key);
        match Bhav::parse(&data) {
            Ok(bhav) => {
                if bhav.to_bytes() != *data {
                    stats.round_trip_mismatches += 1;
                    stats.examples.push(format!("round trip: {}", context()));
                }
                if !is_known_format(bhav.format) {
                    stats.examples.push(format!("format {:#X}: {}", bhav.format, context()));
                }
                stats.add(&bhav, entry.key.instance);
            }
            Err(e) => {
                stats.parse_errors += 1;
                stats.examples.push(format!("{e}: {}", context()));
            }
        }
    }
    stats
}

fn report(maxis: &BhavStats, downloads: &BhavStats, by_source: &BTreeMap<String, Histogram>) -> String {
    let mut md = String::new();
    let w = &mut md;
    writeln!(w, "# BHAV survey\n").unwrap();
    writeln!(w, "| | Install | Downloads |\n|---|---:|---:|").unwrap();
    for (label, a, b) in [
        ("BHAVs", maxis.bhavs, downloads.bhavs),
        ("Parse errors", maxis.parse_errors, downloads.parse_errors),
        (
            "Round-trip mismatches",
            maxis.round_trip_mismatches,
            downloads.round_trip_mismatches,
        ),
        (
            "With trailing bytes",
            maxis.with_trailing_bytes,
            downloads.with_trailing_bytes,
        ),
        ("Nodes", maxis.nodes, downloads.nodes),
        ("Global calls", maxis.calls_global, downloads.calls_global),
        ("Private calls", maxis.calls_private, downloads.calls_private),
        ("Semi-global calls", maxis.calls_semiglobal, downloads.calls_semiglobal),
        (
            "Private calls from semi-globals",
            maxis.semiglobal_to_private,
            downloads.semiglobal_to_private,
        ),
    ] {
        writeln!(w, "| {label} | {a} | {b} |").unwrap();
    }

    writeln!(w, "\n## Formats by source\n").unwrap();
    for (source, h) in by_source {
        writeln!(w, "- {source}: {}", hex_hist(h)).unwrap();
    }

    for (title, stats) in [("Install", maxis), ("Downloads", downloads)] {
        writeln!(w, "\n## {title}\n").unwrap();
        writeln!(w, "- format: {}", hex_hist(&stats.format)).unwrap();
        writeln!(w, "- tree type: {}", hist(&stats.tree_type)).unwrap();
        writeln!(w, "- header flag: {}", hex_hist(&stats.header_flag)).unwrap();
        writeln!(w, "- cache flags: {}", hex_hist(&stats.cache_flags)).unwrap();
        writeln!(w, "- tree version (top 10): {}", top_hex(&stats.tree_version, 10)).unwrap();
        writeln!(w, "- arg count: {}", hist(&stats.arg_count)).unwrap();
        writeln!(w, "- local count: {}", hist(&stats.local_count)).unwrap();
        writeln!(w, "- node count: {}", summary(&stats.node_count)).unwrap();
        writeln!(w, "- targets: {}", fmt_map(&stats.targets)).unwrap();
        writeln!(w, "- calls above 0x2710: {}", hex_hist(&stats.calls_out_of_range)).unwrap();
        writeln!(w, "\n| Primitive | Nodes | Node versions |\n|---|---:|---|").unwrap();
        for (op, n) in &stats.primitives {
            let versions = stats.node_versions.get(op).map(hist).unwrap_or_default();
            writeln!(w, "| 0x{op:02X} | {n} | {versions} |").unwrap();
        }
        if !stats.examples.is_empty() {
            writeln!(w, "\nExamples of problems:\n").unwrap();
            for e in &stats.examples {
                writeln!(w, "- {e}").unwrap();
            }
        }
    }
    md
}
