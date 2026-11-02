mod config;
mod corpus;
mod inventory;
mod survey;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};
use ts2_core::{Package, TypeId};
use ts2_resources::StrTable;

use crate::config::Config;

#[derive(Parser)]
#[command(name = "ts2", about = "The Sims 2 modding toolchain")]
struct Cli {
    /// Config file with machine-specific paths (default: $TS2_CONFIG or ./ts2.local.toml).
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List the resources in a package.
    Ls { package: PathBuf },
    /// Print a string table (STR#, TTAs or CTSS) from a package.
    Str {
        package: PathBuf,
        /// Group, in hex.
        #[arg(value_parser = parse_hex)]
        group: u32,
        /// Instance, in hex.
        #[arg(value_parser = parse_hex)]
        instance: u32,
        /// Language to print; 0 prints every entry.
        #[arg(long, default_value_t = 1)]
        language: u8,
    },
    /// Read every package in the install and Downloads and report statistics.
    Inventory {
        /// Output folder for inventory.json and inventory.md.
        #[arg(long, default_value = "docs/local/inventory")]
        out: PathBuf,
        /// Also recompress every compressed resource and verify the result.
        #[arg(long)]
        recompress: bool,
    },
    /// Corpus-wide statistics for one resource kind.
    Survey {
        #[command(subcommand)]
        kind: SurveyKind,
        /// Output folder.
        #[arg(long, default_value = "docs/local/survey", global = true)]
        out: PathBuf,
    },
}

#[derive(Subcommand)]
enum SurveyKind {
    /// Parse and round-trip every BHAV; histogram header fields, opcodes and targets.
    Bhav,
    /// Parse and round-trip every other coding resource (TTAB, STR#, OBJD, BCON, ...).
    Resources,
    /// Repack every package with the DBPF writer and check that every resource survives.
    Packages,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Ls { package } => ls(&package),
        Command::Str {
            package,
            group,
            instance,
            language,
        } => str_table(&package, group, instance, language),
        Command::Inventory { out, recompress } => {
            let config = Config::load(cli.config.as_deref())?;
            inventory::run(&config, &out, recompress)
        }
        Command::Survey { kind, out } => {
            let config = Config::load(cli.config.as_deref())?;
            match kind {
                SurveyKind::Bhav => survey::bhav::run(&config, &out),
                SurveyKind::Resources => survey::resources::run(&config, &out),
                SurveyKind::Packages => survey::packages::run(&config, &out),
            }
        }
    }
}

fn ls(path: &std::path::Path) -> Result<()> {
    let package = Package::open(path)?;
    let h = &package.header;
    println!(
        "DBPF {}.{}, index {}.{} ({:?}), {} entries, {} holes",
        h.major_version,
        h.minor_version,
        h.index_major_version,
        h.index_minor_version,
        h.index_format(),
        package.entries.len(),
        package.holes.len()
    );
    for anomaly in &package.anomalies {
        println!("anomaly: {anomaly:?}");
    }
    for entry in &package.entries {
        let size = match entry.dir_size {
            Some(unc) if package.is_compressed(entry) => format!("{:>9} (packed {})", unc, entry.size),
            _ => format!("{:>9}", entry.size),
        };
        println!("{:<34} {size}", entry.key.to_string());
    }
    Ok(())
}

fn parse_hex(s: &str) -> Result<u32, std::num::ParseIntError> {
    u32::from_str_radix(s.trim_start_matches("0x"), 16)
}

fn str_table(path: &std::path::Path, group: u32, instance: u32, language: u8) -> Result<()> {
    let package = Package::open(path)?;
    let entry = package
        .entries
        .iter()
        .find(|e| {
            [TypeId::STR, TypeId::TTAS, TypeId::CTSS].contains(&e.key.type_id)
                && e.key.group == group
                && e.key.instance == instance
        })
        .ok_or_else(|| anyhow::anyhow!("no string table {group:08X} {instance:08X}"))?;
    let table = StrTable::parse(&package.read(entry)?)?;
    println!("{} {:?}", entry.key, table.format);
    let mut index = std::collections::HashMap::<u8, usize>::new();
    for e in &table.entries {
        let i = index.entry(e.language).or_default();
        if language == 0 || e.language == language {
            let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
            print!("[{}] {:#04X} {}", e.language, *i, text(&e.value));
            if !e.description.is_empty() {
                print!("  -- {}", text(&e.description));
            }
            println!();
        }
        *i += 1;
    }
    Ok(())
}
