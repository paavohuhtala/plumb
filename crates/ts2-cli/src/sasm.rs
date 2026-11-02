//! `ts2 disasm` and `ts2 asm`: BHAVs between packages and `.sasm` text.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};
use simantics_asm::{Names, assemble, disassemble};
use ts2_core::dbpf::{Compression, IndexFormat, PackageWriter};
use ts2_core::{Package, ResourceKey, TypeId};
use ts2_resources::{Bhav, Glob};

/// Group of the global BHAVs in `objects.package`.
const GLOBAL_GROUP: u32 = 0x7FD4_6CD0;

/// Call names resolved within one package: private calls in the caller's group, semi-global
/// calls in the group its GLOB names (or its own group for a semi-global tree), globals in the
/// global group if the package has it. Calls whose target depends on the running object (a
/// semi-global or global tree calling a private one) are left unnamed.
struct PackageNames<'a> {
    names: &'a HashMap<(u32, u32), String>,
    group: u32,
    private: bool,
    semiglobal: Option<u32>,
}

impl Names for PackageNames<'_> {
    fn tree(&self, opcode: u16) -> Option<String> {
        let group = match opcode {
            0x0100..=0x0FFF => GLOBAL_GROUP,
            0x1000..=0x1FFF if self.private => self.group,
            0x2000..=0x2710 => self.semiglobal?,
            _ => return None,
        };
        self.names.get(&(group, opcode as u32)).cloned()
    }
}

pub fn disasm(package: &Path, group: Option<u32>, instance: Option<u32>, out: Option<&Path>) -> Result<()> {
    let package = Package::open(package)?;
    let mut bhavs = Vec::new();
    for entry in package.entries_of_type(TypeId::BHAV) {
        let bhav = Bhav::parse(&package.read(entry)?).with_context(|| format!("parsing {}", entry.key))?;
        bhavs.push((entry.key, bhav));
    }
    let mut globs = HashMap::new();
    for entry in package.entries_of_type(TypeId::GLOB) {
        if let Some(semi) = Glob::parse(&package.read(entry)?)
            .ok()
            .and_then(|g| g.semiglobal_group())
        {
            globs.insert(entry.key.group, semi);
        }
    }
    let names: HashMap<_, _> = bhavs
        .iter()
        .map(|(key, bhav)| ((key.group, key.instance), bhav.name()))
        .collect();

    let mut text = String::new();
    for (key, bhav) in &bhavs {
        if group.is_some_and(|g| g != key.group) || instance.is_some_and(|i| i != key.instance) {
            continue;
        }
        let context = PackageNames {
            names: &names,
            group: key.group,
            private: (0x1000..=0x1FFF).contains(&key.instance),
            semiglobal: globs
                .get(&key.group)
                .copied()
                .or(((0x2000..=0x2710).contains(&key.instance)).then_some(key.group)),
        };
        if !text.is_empty() {
            text.push('\n');
        }
        writeln!(text, "// {key}").unwrap();
        text.push_str(&disassemble(key.instance, bhav, &context));
    }
    match out {
        Some(path) => std::fs::write(path, text)?,
        None => print!("{text}"),
    }
    Ok(())
}

pub fn asm(source: &Path, group: u32, out: &Path) -> Result<()> {
    let text = std::fs::read_to_string(source)?;
    let assembled = assemble(&text).map_err(|e| anyhow::anyhow!("{}:{e}", source.display()))?;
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
