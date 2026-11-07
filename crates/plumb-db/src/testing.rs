//! What the tests build indexes from: scratch folders, packages and the scan results naming them.

use std::path::{Path, PathBuf};

use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
use plumb_core::{ResourceKey, TypeId};
use plumb_resources::StrTable;
use plumb_resources::str::{StrEntry, StrFormat};

use crate::scan::{Found, Role};

/// An empty folder for one test.
pub fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plumb-db-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes a package holding `resources` at `path`.
pub fn package(path: &Path, resources: &[(ResourceKey, Vec<u8>)]) {
    let mut writer = PackageWriter::new(IndexFormat::Long);
    for (key, data) in resources {
        writer.add(*key, data, Compression::None).unwrap();
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, writer.write().unwrap()).unwrap();
}

/// The package at `path` as a live package of `pack` at `position`.
pub fn live(path: &Path, pack: &'static str, position: usize) -> Found {
    Found {
        path: path.to_owned(),
        pack,
        pack_order: if pack == crate::scan::USER_PACK { 1000 } else { 0 },
        rel: format!("Res/Objects/{}", path.file_name().unwrap().to_string_lossy()),
        role: Role::Live,
        position: Some(position),
    }
}

/// A tree named `name` that does nothing.
pub fn tree(instance: u32, name: &str) -> Vec<u8> {
    let src = format!("bhav 0x{instance:04X} \"{name}\" {{\n    temp[0] = 1 -> true\n}}");
    simantics_asm::assemble(&src).unwrap().remove(0).bhav.to_bytes()
}

/// A string table holding `strings`, (language, text) each.
pub fn strings(strings: &[(u8, &str)]) -> Vec<u8> {
    StrTable {
        filename: [0; 64],
        format: StrFormat::LanguageCoded,
        entries: strings
            .iter()
            .map(|&(language, text)| StrEntry {
                language,
                value: text.as_bytes().to_vec(),
                description: Vec::new(),
            })
            .collect(),
        trailing: Vec::new(),
    }
    .to_bytes()
}

pub fn key(type_id: TypeId, group: u32, instance: u32) -> ResourceKey {
    ResourceKey::new(type_id, group, instance, 0)
}
