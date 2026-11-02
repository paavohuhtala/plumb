mod config;
mod inventory;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};
use ts2_core::Package;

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
    /// Read every package in the install and Downloads and report statistics.
    Inventory {
        /// Output folder for inventory.json and inventory.md.
        #[arg(long, default_value = "docs/local/inventory")]
        out: PathBuf,
        /// Also recompress every compressed resource and verify the result.
        #[arg(long)]
        recompress: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Ls { package } => ls(&package),
        Command::Inventory { out, recompress } => {
            let config = Config::load(cli.config.as_deref())?;
            inventory::run(&config, &out, recompress)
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
