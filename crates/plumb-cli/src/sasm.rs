//! `plumb disasm` and `plumb asm`: BHAVs between packages and `.sasm` text.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use simantics_asm::{Context, assemble_with, disassemble};
use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::Bhav;

use crate::symbols::PackageSymbols;

pub fn disasm(package: &Path, group: Option<u32>, instance: Option<u32>, out: Option<&Path>) -> Result<()> {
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
pub fn asm(source: &Path, group: u32, context: Option<&Path>, out: &Path) -> Result<()> {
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
