//! `plumb survey sasm`: disassembles every BHAV in the corpus, assembles the text again and
//! checks that the result is byte-identical. Also counts which operand forms the disassembler
//! printed, to show where decoders are still missing.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use plumb_core::{Package, TypeId};
use plumb_resources::Bhav;
use rayon::prelude::*;
use simantics_asm::operands::{CallArgs, Form};
use simantics_asm::{Context, assemble_with, disassemble};

use super::{Histogram, merge_hist};
use crate::config::Config;
use crate::corpus::{self, PackageFile};
use plumb_source::PackageSymbols;

const MAX_EXAMPLES: usize = 20;
const MAX_SAMPLES: usize = 8;

#[derive(Debug, Default, serde::Serialize)]
pub struct SasmStats {
    pub bhavs: usize,
    pub nodes: usize,
    pub assemble_errors: usize,
    pub mismatches: usize,
    /// Packages and resources that couldn't be read.
    pub skipped: Vec<String>,
    pub text_bytes: usize,
    pub resource_bytes: usize,
    pub examples: Vec<String>,
    /// "expr", "expr raw", "call temps", ..., "prim raw" → nodes.
    pub forms: BTreeMap<String, usize>,
    /// Primitive opcode → nodes printed in decoded form.
    pub prim_nodes: Histogram,
    /// Primitive opcode → nodes printed as raw bytes.
    pub raw_primitives: Histogram,
    /// Decoded primitive opcode → operand byte → nodes with unused bits set there. Positions
    /// that are set often are probably fields the decoder is missing.
    pub prim_unused: BTreeMap<u32, BTreeMap<usize, usize>>,
    /// The same for the unused bits the game may read: no description covers them, and the
    /// handler hasn't been checked or reads them.
    pub prim_unknown: BTreeMap<u32, BTreeMap<usize, usize>>,
    /// Operand bytes of raw Expression and call nodes, as examples for decoder work.
    pub raw_samples: BTreeMap<String, Vec<String>>,
}

impl SasmStats {
    fn merge(&mut self, other: Self) {
        self.bhavs += other.bhavs;
        self.nodes += other.nodes;
        self.assemble_errors += other.assemble_errors;
        self.mismatches += other.mismatches;
        self.skipped.extend(other.skipped);
        self.text_bytes += other.text_bytes;
        self.resource_bytes += other.resource_bytes;
        for e in other.examples {
            if self.examples.len() < MAX_EXAMPLES {
                self.examples.push(e);
            }
        }
        merge_hist(&mut self.forms, other.forms);
        merge_hist(&mut self.raw_primitives, other.raw_primitives);
        merge_hist(&mut self.prim_nodes, other.prim_nodes);
        for (op, positions) in other.prim_unused {
            merge_hist(self.prim_unused.entry(op).or_default(), positions);
        }
        for (op, positions) in other.prim_unknown {
            merge_hist(self.prim_unknown.entry(op).or_default(), positions);
        }
        for (k, v) in other.raw_samples {
            let mine = self.raw_samples.entry(k).or_default();
            mine.extend(v.into_iter().take(MAX_SAMPLES.saturating_sub(mine.len())));
        }
    }

    fn count_forms(&mut self, bhav: &Bhav) {
        for node in &bhav.nodes {
            let form = Form::decode(node, bhav.format);
            let key = match &form {
                Form::Expr(..) => "expr",
                Form::Call(CallArgs::Temps, _) => "call temps",
                Form::Call(CallArgs::Params, _) => "call params",
                Form::Call(CallArgs::Values(_), _) => "call values",
                Form::Call(CallArgs::Literals(_), _) => "call literals",
                Form::Prim(..) => {
                    *self.prim_nodes.entry(node.opcode as u32).or_default() += 1;
                    "prim"
                }
                Form::Raw(_) if node.opcode == 0x02 => "expr raw",
                Form::Raw(_) if node.opcode >= 0x100 => "call raw",
                Form::Raw(_) => {
                    *self.raw_primitives.entry(node.opcode as u32).or_default() += 1;
                    "prim raw"
                }
            };
            *self.forms.entry(key.to_owned()).or_default() += 1;
            if let Form::Prim(prim, _) = &form {
                let mask = form.unused_mask();
                let positions = self.prim_unused.entry(node.opcode as u32).or_default();
                for p in (0..16).filter(|&p| node.operands[p] & mask[p] != 0) {
                    *positions.entry(p).or_default() += 1;
                }
                let unknown = prim.unknown_mask(node.node_version, &node.operands);
                let set: Vec<_> = (0..16).filter(|&p| node.operands[p] & unknown[p] != 0).collect();
                if !set.is_empty() {
                    let positions = self.prim_unknown.entry(node.opcode as u32).or_default();
                    for p in set {
                        *positions.entry(p).or_default() += 1;
                    }
                }
            }
            if let Form::Expr(_, unused) | Form::Call(_, unused) | Form::Prim(_, unused) = &form
                && !unused.is_empty()
            {
                *self.forms.entry(format!("{key} (with unused bytes)")).or_default() += 1;
                if node.opcode == 0x02 && unused.0[4] != 0 {
                    *self.forms.entry("expr (byte 4 set)".to_owned()).or_default() += 1;
                }
            }
            if key.ends_with(" raw") && key != "prim raw" {
                let samples = self.raw_samples.entry(key.to_owned()).or_default();
                if samples.len() < MAX_SAMPLES {
                    let hex: Vec<_> = node.operands.iter().map(|b| format!("{b:02X}")).collect();
                    samples.push(format!(
                        "format {:#X} v{}: {}",
                        bhav.format,
                        node.node_version,
                        hex.join(" ")
                    ));
                }
            }
        }
    }
}

pub fn run(config: &Config, out_dir: &Path) -> Result<()> {
    let started = Instant::now();
    let files = corpus::collect(config);
    let per_source: Vec<(String, SasmStats)> = files
        .par_iter()
        .map(|f| (f.source.clone(), survey_package(f)))
        .collect();
    let mut install = SasmStats::default();
    let mut downloads = SasmStats::default();
    for (source, stats) in per_source {
        if source == "Downloads" {
            &mut downloads
        } else {
            &mut install
        }
        .merge(stats);
    }
    let elapsed = started.elapsed();

    std::fs::create_dir_all(out_dir)?;
    let json = serde_json::json!({ "install": install, "downloads": downloads });
    std::fs::write(out_dir.join("sasm.json"), serde_json::to_string_pretty(&json)?)?;
    let skipped = [install.skipped.as_slice(), &downloads.skipped].concat();
    let md = report(&install, &downloads, elapsed.as_secs_f64()) + &super::skipped_section(&skipped);
    std::fs::write(out_dir.join("sasm.md"), &md)?;
    println!("{md}");
    // Text that doesn't assemble again fails the round trip as much as different bytes do.
    let failed = install.mismatches + downloads.mismatches + install.assemble_errors + downloads.assemble_errors;
    super::verdict(&skipped, failed)
}

fn survey_package(file: &PackageFile) -> SasmStats {
    let mut stats = SasmStats::default();
    let package = match Package::open(&file.path) {
        Ok(package) => package,
        Err(e) => {
            stats.skipped.push(super::unreadable(file, None, e));
            return stats;
        }
    };
    let symbols = PackageSymbols::new(&package);
    for entry in package.entries_of_type(TypeId::BHAV) {
        let data = match package.read(entry) {
            Ok(data) => data,
            Err(e) => {
                stats.skipped.push(super::unreadable(file, Some(&entry.key), e));
                continue;
            }
        };
        let Ok(bhav) = Bhav::parse(&data) else { continue };
        let context = || format!("{} {} {}", file.source, file.relative_path(), entry.key);
        stats.bhavs += 1;
        stats.nodes += bhav.nodes.len();
        stats.resource_bytes += data.len();
        stats.count_forms(&bhav);
        let (group, instance) = (entry.key.group, entry.key.instance);
        let names = symbols.for_tree(group, instance);
        let frame = symbols.frame(group, instance);
        let cx = Context {
            symbols: &names,
            frame: &frame,
        };
        let text = disassemble(instance, &bhav, cx);
        stats.text_bytes += text.len();
        match assemble_with(&text, |i| symbols.for_tree(group, i)) {
            Ok(out) if out.len() == 1 && out[0].instance == entry.key.instance && out[0].bhav.to_bytes() == *data => {}
            Ok(_) => {
                stats.mismatches += 1;
                stats.examples.push(format!("mismatch: {}", context()));
            }
            Err(e) => {
                stats.assemble_errors += 1;
                stats.examples.push(format!("{e}: {}", context()));
            }
        }
    }
    stats
}

fn report(install: &SasmStats, downloads: &SasmStats, seconds: f64) -> String {
    let mut md = String::new();
    let w = &mut md;
    writeln!(w, "# .sasm round-trip survey\n").unwrap();
    writeln!(
        w,
        "Disassemble → assemble → compare bytes, for every BHAV. Took {seconds:.1} s.\n"
    )
    .unwrap();
    writeln!(w, "| | Install | Downloads |\n|---|---:|---:|").unwrap();
    for (label, a, b) in [
        ("BHAVs", install.bhavs, downloads.bhavs),
        ("Nodes", install.nodes, downloads.nodes),
        ("Assemble errors", install.assemble_errors, downloads.assemble_errors),
        ("Byte mismatches", install.mismatches, downloads.mismatches),
        ("Resource bytes", install.resource_bytes, downloads.resource_bytes),
        ("Text bytes", install.text_bytes, downloads.text_bytes),
    ] {
        writeln!(w, "| {label} | {a} | {b} |").unwrap();
    }
    for (title, stats) in [("Install", install), ("Downloads", downloads)] {
        writeln!(w, "\n## {title}\n").unwrap();
        writeln!(w, "| Form | Nodes | Share |\n|---|---:|---:|").unwrap();
        for (form, n) in &stats.forms {
            let share = 100.0 * *n as f64 / stats.nodes.max(1) as f64;
            writeln!(w, "| {form} | {n} | {share:.1}% |").unwrap();
        }
        let mut raw: Vec<_> = stats.raw_primitives.iter().collect();
        raw.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
        let top: Vec<_> = raw.iter().take(20).map(|(op, n)| format!("0x{op:02X}: {n}")).collect();
        writeln!(w, "\nRaw primitives, most common first: {}", top.join(", ")).unwrap();
        if !stats.prim_unused.is_empty() {
            writeln!(
                w,
                "
Unused bits in decoded primitives (operand byte: nodes):
"
            )
            .unwrap();
            for (op, positions) in &stats.prim_unused {
                let total = stats.prim_nodes.get(op).copied().unwrap_or(0);
                let items: Vec<_> = positions.iter().map(|(p, n)| format!("b{p}: {n}")).collect();
                writeln!(w, "- 0x{op:02X} ({total} nodes): {}", items.join(", ")).unwrap();
            }
        }
        writeln!(
            w,
            "
Unused bits the game may read, which a decompiler keeps (operand byte: nodes):
"
        )
        .unwrap();
        for (op, positions) in &stats.prim_unknown {
            let total = stats.prim_nodes.get(op).copied().unwrap_or(0);
            let items: Vec<_> = positions.iter().map(|(p, n)| format!("b{p}: {n}")).collect();
            writeln!(w, "- 0x{op:02X} ({total} nodes): {}", items.join(", ")).unwrap();
        }
        for (form, samples) in &stats.raw_samples {
            writeln!(w, "\n{form} samples:\n").unwrap();
            for s in samples {
                writeln!(w, "- `{s}`").unwrap();
            }
        }
        if !stats.examples.is_empty() {
            writeln!(w, "\nProblems:\n").unwrap();
            for e in &stats.examples {
                writeln!(w, "- {e}").unwrap();
            }
        }
    }
    md
}
