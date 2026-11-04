//! Builds packages for in-game tests of package loading (docs/research/r3-resource-loading.md).
//!
//! Each test renames one base-game object in the Buy catalog by overriding its catalog strings
//! (CTSS) with text that names the copy that won.
//!
//! Usage: cargo run --example ingame_tests -- <newest objects.package> <output dir>

use std::path::Path;

use anyhow::{Context, Result};
use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::objd::{Objd, field};
use plumb_resources::str::StrTable;

/// OBJD groups of the objects the tests rename.
const WALL_PHONE: u32 = 0x7F94_EBE8;
const TABLE_PHONE: u32 = 0x7FEF_95DF;
const COMPACTOR: u32 = 0x7F02_27A1;
const TOILET: u32 = 0x7FCE_BB6A;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let objects = Package::open(&args[1]).context("reading objects.package")?;
    let out = Path::new(&args[2]);

    // A: order inside a folder. The folder holds subfolder `m` and file `n.package`; in name
    // order `m/` comes first, so `n.package` registers last and should win.
    let wall = catalog_strings(&objects, WALL_PHONE)?;
    write(&out.join("Downloads/ts2mt_A/m/x.package"), &wall, "A: subfolder m won")?;
    write(&out.join("Downloads/ts2mt_A/n.package"), &wall, "A: file n won")?;

    // D: the whole user data folder is scanned, so a root folder sorting after Downloads loads
    // later and should win over Downloads.
    let toilet = catalog_strings(&objects, TOILET)?;
    write(&out.join("Downloads/ts2mt_D.package"), &toilet, "D: Downloads won")?;
    write(&out.join("zz_ts2mt_D/ts2mt_D.package"), &toilet, "D: root folder won")?;

    // E: the same key twice in one package. Which index entry wins is unknown.
    let table = catalog_strings(&objects, TABLE_PHONE)?;
    write_duplicate(&out.join("Downloads/ts2mt_E.package"), &table)?;

    // G: no depth limit, so a package eight folders deep should load.
    let compactor = catalog_strings(&objects, COMPACTOR)?;
    let deep = "Downloads/ts2mt_G/1/2/3/4/5/6/7/8/ts2mt_G.package";
    write(&out.join(deep), &compactor, "G: depth 8 loaded")?;
    Ok(())
}

/// The object's catalog strings and their key.
fn catalog_strings(objects: &Package, group: u32) -> Result<(ResourceKey, StrTable)> {
    let objd_entry = objects
        .entries_of_type(TypeId::OBJD)
        .find(|e| e.key.group == group)
        .context("OBJD not found")?;
    let objd = Objd::parse(&objects.read(objd_entry)?)?;
    let key = ResourceKey::new(TypeId::CTSS, group, objd.field_u32(field::CATALOG_STRINGS_ID), 0);
    let entry = objects.find(&key).context("CTSS not found")?;
    Ok((key, StrTable::parse(&objects.read(entry)?)?))
}

/// The table with the name (string 0) of every language replaced by `name`.
fn renamed(table: &StrTable, name: &str) -> Vec<u8> {
    let mut table = table.clone();
    let mut seen = std::collections::HashSet::new();
    for entry in &mut table.entries {
        if seen.insert(entry.language) {
            entry.value = name.as_bytes().to_vec();
        }
    }
    table.to_bytes()
}

fn write(path: &Path, (key, table): &(ResourceKey, StrTable), name: &str) -> Result<()> {
    let mut writer = PackageWriter::new(IndexFormat::Long);
    writer.add(*key, &renamed(table, name), Compression::None)?;
    save(path, writer.write()?)
}

/// A package whose index lists the key twice: first "first entry won", then "second entry won".
/// The writer refuses duplicate keys, so the second entry is written under a placeholder key
/// and patched in the index afterwards.
fn write_duplicate(path: &Path, (key, table): &(ResourceKey, StrTable)) -> Result<()> {
    let placeholder = ResourceKey::new(key.type_id, key.group, key.instance ^ 0xFFFF_0000, key.resource);
    let mut writer = PackageWriter::new(IndexFormat::Long);
    writer.add(*key, &renamed(table, "E: first entry won"), Compression::None)?;
    writer.add(placeholder, &renamed(table, "E: second entry won"), Compression::None)?;
    let mut bytes = writer.write()?;
    let index_offset = u32::from_le_bytes(bytes[40..44].try_into()?) as usize;
    // Second long index entry: type, group, instance, resource, offset, size.
    let instance_at = index_offset + 24 + 8;
    bytes[instance_at..instance_at + 4].copy_from_slice(&key.instance.to_le_bytes());
    let package = Package::parse(bytes.clone())?;
    anyhow::ensure!(package.entries.iter().filter(|e| e.key == *key).count() == 2);
    save(path, bytes)
}

fn save(path: &Path, bytes: Vec<u8>) -> Result<()> {
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, bytes)?;
    println!("{}", path.display());
    Ok(())
}
