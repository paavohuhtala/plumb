//! `plumb package`: package files on disk, read and written without the install or the
//! indexes. `disasm` and `asm` move BHAVs between packages and `.sasm` text.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use clap::Subcommand;
use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::Bhav;
use simantics_asm::{Context, assemble_with, disassemble};

use plumb_source::PackageSymbols;

use crate::commands::parse_hex;
use crate::context;

#[derive(Subcommand)]
pub enum Command {
    /// List the resources in a package.
    Ls { package: PathBuf },
    /// Disassemble the BHAVs in a package to `.sasm` text.
    Disasm {
        package: PathBuf,
        /// Only BHAVs in this group (hex).
        #[arg(long, value_parser = parse_hex)]
        group: Option<u32>,
        /// Only BHAVs with this instance (hex).
        #[arg(long, value_parser = parse_hex)]
        instance: Option<u32>,
        /// Write to this file instead of standard output.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Assemble a `.sasm` file into a package of BHAVs.
    Asm {
        source: PathBuf,
        /// Group of the BHAVs (hex).
        #[arg(long, value_parser = parse_hex)]
        group: u32,
        /// Package that names resolve against (attributes, constants, trees), e.g. the game's
        /// objects.package.
        #[arg(long)]
        context: Option<PathBuf>,
        /// Package to write.
        #[arg(short, long)]
        out: PathBuf,
    },
}

impl Command {
    pub fn run(self, cx: &context::Context) -> Result<()> {
        match self {
            Self::Ls { package } => ls(&package),
            Self::Disasm {
                package,
                group,
                instance,
                out,
            } => {
                if let Some(out) = &out {
                    cx.check_output(out)?;
                }
                disasm(&package, group, instance, out.as_deref())
            }
            Self::Asm {
                source,
                group,
                context,
                out,
            } => {
                cx.check_output(&out)?;
                asm(&source, group, context.as_deref(), &out)
            }
        }
    }
}

fn ls(path: &Path) -> Result<()> {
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

fn disasm(package: &Path, group: Option<u32>, instance: Option<u32>, out: Option<&Path>) -> Result<()> {
    let package = Package::open(package)?;
    let symbols = PackageSymbols::new(&package);
    let mut text = String::new();
    for entry in package.entries_of_type(TypeId::BHAV) {
        let key = entry.key;
        if group.is_some_and(|g| g != key.group) || instance.is_some_and(|i| i != key.instance) {
            continue;
        }
        let bhav = Bhav::parse(&package.read(entry)?).with_context(|| format!("parsing {key}"))?;
        let names = symbols.for_tree(key.group, key.instance);
        let frame = symbols.frame(key.group, key.instance);
        if !text.is_empty() {
            text.push('\n');
        }
        writeln!(text, "// {key}").unwrap();
        let cx = Context {
            symbols: &names,
            frame: &frame,
        };
        text.push_str(&disassemble(key.instance, &bhav, cx));
    }
    match out {
        Some(path) => std::fs::write(path, text)?,
        None => print!("{text}"),
    }
    Ok(())
}

/// Assembles `source` into a package of BHAVs in `group`. Names other than the engine's fixed
/// ones resolve against `context`, a package holding the object's group (and its semi-global
/// and the global trees, as `objects.package` does).
fn asm(source: &Path, group: u32, context: Option<&Path>, out: &Path) -> Result<()> {
    let text = std::fs::read_to_string(source)?;
    let context = context.map(Package::open).transpose()?;
    let symbols = context.as_ref().map(|p| PackageSymbols::new(p));
    let assembled = assemble_with(&text, |instance| {
        symbols
            .as_ref()
            .map(|s| s.for_tree(group, instance))
            .unwrap_or_default()
    })
    .map_err(|e| anyhow::anyhow!("{}:{e}", source.display()))?;
    if assembled.is_empty() {
        bail!("{} has no bhav blocks", source.display());
    }
    let mut writer = PackageWriter::new(IndexFormat::Short);
    for a in &assembled {
        let key = ResourceKey::new(TypeId::BHAV, group, a.instance, 0);
        writer.add(key, &a.bhav.to_bytes(), Compression::None)?;
    }
    std::fs::write(out, writer.write()?)?;
    println!("wrote {} BHAVs to {}", assembled.len(), out.display());
    Ok(())
}
