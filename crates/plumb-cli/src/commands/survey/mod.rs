//! `plumb survey`: corpus-wide checks and statistics over every package of the install and the
//! Downloads folder, for toolchain development.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, Subcommand};

use crate::context::Context;

pub mod bhav;
pub mod clone;
pub mod decompile;
pub mod flow;
mod flow_cfg;
pub mod inventory;
pub mod packages;
pub mod resources;
pub mod sasm;
pub mod saves;
pub mod unpack;

/// Corpus-wide checks and statistics, written as Markdown and JSON.
#[derive(Args)]
pub struct Survey {
    #[command(subcommand)]
    kind: Kind,
    /// Output folder (default: docs/local/survey next to the config file).
    #[arg(long, global = true)]
    out: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Kind {
    /// Read every package, check that every compressed resource decompresses, and count
    /// resources per pack and type.
    Inventory {
        /// Also recompress every compressed resource and verify the result.
        #[arg(long)]
        recompress: bool,
    },
    /// Parse and round-trip every BHAV; histogram header fields, opcodes and targets.
    Bhav,
    /// Parse and round-trip every other coding resource (TTAB, STR#, OBJD, BCON, ...).
    Resources,
    /// Disassemble and reassemble every BHAV as `.sasm`; count operand forms.
    Sasm,
    /// Control flow, data flow and call-graph measurements over unique trees.
    Flow,
    /// Decompile every BHAV to Sima; count gotos, anchors and unsupported trees.
    Decompile {
        /// Decompile with annotations made for the test: `synthetic` declares every tree of a
        /// package with a new name, parameter names and its results.
        #[arg(long)]
        annotations: Option<decompile::Annotations>,
    },
    /// Repack every package with the DBPF writer and check that every resource survives.
    Packages,
    /// Parse and round-trip every save resource in the templates and the user's
    /// neighbourhoods, read in place; histogram versions.
    Saves,
    /// Unpack every package with BHAVs into a source tree in memory, build it again and compare.
    Unpack {
        /// Also packages without BHAVs (meshes, textures, neighbourhoods): much slower.
        #[arg(long)]
        all: bool,
        /// Unpack BHAVs as `.sima` where they build back to equivalent trees.
        #[arg(long)]
        sima: bool,
    },
    /// Clone every object of objects.package in memory, shallow and deep, build each and check
    /// the clone against its base.
    Clone,
}

impl Survey {
    pub fn run(self, cx: &Context) -> Result<()> {
        let config = cx.config()?;
        let out = self.out.unwrap_or_else(|| config.local_dir("survey"));
        cx.check_output(&out)?;
        match self.kind {
            Kind::Inventory { recompress } => inventory::run(config, &out, recompress),
            Kind::Bhav => bhav::run(config, &out),
            Kind::Resources => resources::run(config, &out),
            Kind::Sasm => sasm::run(config, &out),
            Kind::Flow => flow::run(config, &out),
            Kind::Decompile { annotations } => decompile::run(config, &out, annotations),
            Kind::Packages => packages::run(config, &out),
            Kind::Saves => saves::run(config, &out),
            Kind::Unpack { all, sima } => unpack::run(config, &out, all, sima),
            Kind::Clone => clone::run(config, &out),
        }
    }
}

pub type Histogram = BTreeMap<u32, usize>;

pub fn merge_hist<K: Ord>(mine: &mut BTreeMap<K, usize>, theirs: BTreeMap<K, usize>) {
    for (k, v) in theirs {
        *mine.entry(k).or_default() += v;
    }
}

pub fn hist(h: &Histogram) -> String {
    h.iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn hex_hist(h: &Histogram) -> String {
    h.iter()
        .map(|(k, v)| format!("{k:#X}: {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn top_hex(h: &Histogram, n: usize) -> String {
    let mut items: Vec<_> = h.iter().collect();
    items.sort_by_key(|(_, v)| std::cmp::Reverse(**v));
    let mut s = items
        .iter()
        .take(n)
        .map(|(k, v)| format!("{k:#X}: {v}"))
        .collect::<Vec<_>>()
        .join(", ");
    if items.len() > n {
        write!(s, " (+{} more values)", items.len() - n).unwrap();
    }
    s
}

pub fn fmt_map(m: &BTreeMap<String, usize>) -> String {
    m.iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Count-weighted min / median / p99 / max of a histogram.
pub fn summary(h: &Histogram) -> String {
    let total: usize = h.values().sum();
    if total == 0 {
        return "none".to_owned();
    }
    let quantile = |q: f64| {
        let target = ((total as f64) * q).ceil().max(1.0) as usize;
        let mut seen = 0;
        for (k, v) in h {
            seen += v;
            if seen >= target {
                return *k;
            }
        }
        *h.keys().last().unwrap()
    };
    format!(
        "min {}, median {}, p90 {}, p99 {}, max {}",
        h.keys().next().unwrap(),
        quantile(0.5),
        quantile(0.9),
        quantile(0.99),
        h.keys().last().unwrap()
    )
}
