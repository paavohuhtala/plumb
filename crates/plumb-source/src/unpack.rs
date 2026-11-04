//! Package → source tree.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

use anyhow::{Result, bail};
use plumb_core::dbpf::{Anomaly, Entry};
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::bin::filename_text;
use plumb_resources::cpf::Value as CpfValue;
use plumb_resources::str::is_english_only_table;
use plumb_resources::{Bhav, Cpf, StrTable};
use simantics_asm::{Context, assemble_with, disassemble, forms};

use crate::naming::{group_folder, group_toml, instance_token, raw_name, text_file};
use crate::symbols::{PackageSymbols, tree_name};
use crate::tree::{GROUP_FILE, MANIFEST, Manifest, Names, SourceTree};
use crate::{NREF, TOML_FORMS};

/// What [`unpack`] wrote.
#[derive(Debug, Default)]
pub struct Unpacked {
    pub tree: SourceTree,
    /// BHAVs written as `.sasm`.
    pub sasm: usize,
    /// Resources written in a TOML form.
    pub toml: usize,
    /// Resources with a text form kept raw because their text didn't read back to the same
    /// bytes, with why.
    pub kept_raw: Vec<(ResourceKey, String)>,
    /// Name tables whose other languages were left out, since the game reads only US English.
    pub english_only: usize,
}

/// Unpacks `package`. With a `base`, names resolve against it too and the manifest says so.
pub fn unpack(package: &Package, base: Option<&PackageSymbols>) -> Result<Unpacked> {
    unpack_groups(package, base, None)
}

/// Like [`unpack`], only the resources of `groups` if given.
pub fn unpack_groups(package: &Package, base: Option<&PackageSymbols>, only: Option<&[u32]>) -> Result<Unpacked> {
    if let Some(Anomaly::DuplicateKey(key)) = package.anomalies.iter().find(|a| matches!(a, Anomaly::DuplicateKey(_))) {
        bail!("{key} occurs twice; a source tree holds one resource per key");
    }
    let symbols = PackageSymbols::layered(package, base);
    let mut groups: BTreeMap<u32, Vec<_>> = BTreeMap::new();
    let wanted = |g: u32| only.is_none_or(|o| o.contains(&g));
    for e in package
        .entries
        .iter()
        .filter(|e| e.key.type_id != TypeId::DIR && wanted(e.key.group))
    {
        groups.entry(e.key.group).or_default().push(e);
    }

    let mut out = Unpacked::default();
    let manifest = Manifest {
        index: package.header.index_format(),
        names: if base.is_some() { Names::Game } else { Names::Package },
        omit_unchanged: false,
    };
    out.tree
        .files
        .insert(MANIFEST.to_owned(), manifest.to_toml().into_bytes());
    let mut folders = HashSet::new();
    for (&group, entries) in &groups {
        let (folder, name) = group_folder(package, &symbols, group, entries);
        let folder = if folders.insert(folder.clone()) {
            folder
        } else {
            let unique = format!("{folder}-{group:08x}");
            folders.insert(unique.clone());
            unique
        };
        // The group's GLOB goes in its group.toml.
        let mut absorbed = HashSet::new();
        let globs: Vec<_> = entries.iter().filter(|e| e.key.type_id == TypeId::GLOB).collect();
        let semiglobal = match globs.as_slice() {
            [glob] if glob.key.resource == 0 => {
                let value = forms::glob::to_value(glob.key.instance, &package.read(glob)?);
                if value.is_some() {
                    absorbed.insert(glob.key);
                }
                value
            }
            _ => None,
        };
        out.tree.files.insert(
            format!("{folder}/{GROUP_FILE}"),
            group_toml(group, name.as_deref(), semiglobal.as_deref()).into_bytes(),
        );

        let mut raw_names = HashSet::new();
        let object_group = entries.iter().any(|e| e.key.type_id == TypeId::OBJD);
        // TRCNs and NREFs last, so the BCON and OBJD forms that hold them are known.
        let held = |e: &&&Entry| e.key.type_id == TypeId::TRCN || e.key.type_id == NREF;
        let ordered = entries.iter().filter(|e| !held(e)).chain(entries.iter().filter(held));
        for entry in ordered {
            let key = entry.key;
            if absorbed.contains(&key) {
                continue;
            }
            let mut data = package.read(entry)?;
            if let Some(english) = english_only(&key, &data, object_group)
                && english != *data
            {
                data = Cow::Owned(english);
                out.english_only += 1;
            }
            if key.type_id == TypeId::BHAV && key.resource == 0 {
                match bhav_text(&symbols, key, &data) {
                    Ok((name, text)) => {
                        let file = text_file(&folder, "bhav", key.instance, &name.unwrap_or_default(), "sasm");
                        out.tree.files.insert(file, text.into_bytes());
                        out.sasm += 1;
                        continue;
                    }
                    Err(why) => out.kept_raw.push((key, why)),
                }
            }
            if key.type_id == TypeId::MMAT
                && let Some((file, text)) = mmat_file(&folder, key, &data)
            {
                out.tree.files.insert(file, text);
                out.toml += 1;
                continue;
            }
            if let Some((_, dir)) = TOML_FORMS.iter().find(|(t, _)| *t == key.type_id)
                && key.resource == 0
            {
                let form = if key.type_id == TypeId::BCON {
                    let trcn_key = ResourceKey::new(TypeId::TRCN, key.group, key.instance, 0);
                    let trcn = package.find(&trcn_key).map(|e| package.read(e)).transpose()?;
                    forms::bcon::to_toml(&data, trcn.as_deref()).map(|(text, holds_trcn)| {
                        if holds_trcn {
                            absorbed.insert(trcn_key);
                        }
                        text
                    })
                } else if key.type_id == TypeId::OBJD {
                    let nref_key = ResourceKey::new(NREF, key.group, key.instance, 0);
                    let nref = package.find(&nref_key).map(|e| package.read(e)).transpose()?;
                    forms::objd::to_toml(&data, nref.as_deref()).inspect(|_| {
                        if nref.is_some() {
                            absorbed.insert(nref_key);
                        }
                    })
                } else if key.type_id == TypeId::OBJF {
                    let names = symbols.for_object(group);
                    forms::objf::to_toml(&data, &|i| names.tree(i).map(str::to_owned))
                } else if key.type_id == TypeId::TPRP {
                    forms::tprp::to_toml(&data)
                } else if key.type_id == TypeId::SLOT {
                    forms::slot::to_toml(&data)
                } else if key.type_id == TypeId::FWAV {
                    forms::fwav::to_toml(&data)
                } else if key.type_id == TypeId::TTAB {
                    let names = symbols.for_object(group);
                    let menu = menu_strings(package, ResourceKey::new(TypeId::TTAS, group, key.instance, 0));
                    let notes = forms::ttab::Notes {
                        menu: &|i| menu.get(i as usize).cloned(),
                        tree: &|i| names.tree(i).map(str::to_owned),
                    };
                    forms::ttab::to_toml(&data, &notes)
                } else {
                    forms::str::to_toml(&data)
                };
                match form {
                    Some(text) => {
                        let mut name = data.first_chunk().map(filename_text).unwrap_or_default();
                        // Sound references are named by the sound they name.
                        if key.type_id == TypeId::FWAV && name.is_empty() {
                            let sound = data.get(64..).unwrap_or_default();
                            name = String::from_utf8_lossy(sound.split(|&b| b == 0).next().unwrap_or_default())
                                .into_owned();
                        }
                        // Labels are usually unnamed; their tree's name says which they are.
                        if key.type_id == TypeId::TPRP && name.is_empty() {
                            let bhav = ResourceKey::new(TypeId::BHAV, group, key.instance, 0);
                            name = package
                                .find(&bhav)
                                .and_then(|e| package.read(e).ok())
                                .and_then(|d| d.first_chunk().map(filename_text))
                                .unwrap_or_default();
                        }
                        let file = text_file(&folder, dir, key.instance, &name, "toml");
                        let text = format!(
                            "instance = 0x{}
{text}",
                            instance_token(key.instance)
                        );
                        out.tree.files.insert(file, text.into_bytes());
                        out.toml += 1;
                        continue;
                    }
                    None => out.kept_raw.push((key, "no exact TOML form".to_owned())),
                }
            }
            let mut file = raw_name(key, false);
            if !raw_names.insert(file.to_ascii_lowercase()) {
                // Two FourCCs that differ only in case would share a file on Windows.
                file = raw_name(key, true);
                raw_names.insert(file.to_ascii_lowercase());
            }
            out.tree.files.insert(format!("{folder}/raw/{file}"), data.into_owned());
        }
    }
    Ok(out)
}

/// `data` with only its US English strings, if it is a name table the game reads only in US
/// English ([`is_english_only_table`]) and `object_group` says its group has an OBJD.
pub fn english_only(key: &ResourceKey, data: &[u8], object_group: bool) -> Option<Vec<u8>> {
    let applies = key.type_id == TypeId::STR && key.resource == 0 && is_english_only_table(key.instance);
    if !applies || !object_group {
        return None;
    }
    Some(StrTable::parse(data).ok()?.english_only()?.to_bytes())
}

/// The US English strings of a TTAs, for comments.
fn menu_strings(package: &Package, key: ResourceKey) -> Vec<String> {
    package
        .find(&key)
        .and_then(|e| package.read(e).ok())
        .and_then(|d| StrTable::parse(&d).ok())
        .map(|t| {
            t.language(plumb_resources::str::DEFAULT_LANGUAGE)
                .map(|e| String::from_utf8_lossy(&e.value).into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The `mmat/` file of a material override: its TOML form, named after its `name` property, or
/// the XML of an XML property set verbatim. `None` for anything else, which stays raw.
pub fn mmat_file(folder: &str, key: ResourceKey, data: &[u8]) -> Option<(String, Vec<u8>)> {
    if key.resource != 0 {
        return None;
    }
    if let Some(text) = forms::cpf::to_toml(data) {
        let name = match Cpf::parse(data).ok()?.get("name") {
            Some(CpfValue::String(s)) => String::from_utf8_lossy(s).into_owned(),
            _ => String::new(),
        };
        let text = format!("instance = 0x{}\n{text}", instance_token(key.instance));
        return Some((
            text_file(folder, "mmat", key.instance, &name, "toml"),
            text.into_bytes(),
        ));
    }
    let xml = data.starts_with(b"<?xml") && matches!(Cpf::parse(data), Ok(Cpf::Opaque(_)));
    xml.then(|| (text_file(folder, "mmat", key.instance, "", "xml"), data.to_vec()))
}

/// A BHAV's name and `.sasm` text, if the text assembles back to the same bytes.
fn bhav_text(symbols: &PackageSymbols, key: ResourceKey, data: &[u8]) -> Result<(Option<String>, String), String> {
    let bhav = Bhav::parse(data).map_err(|e| format!("doesn't parse: {e}"))?;
    let names = symbols.for_tree(key.group, key.instance);
    let frame = symbols.frame(key.group, key.instance);
    let text = disassemble(
        key.instance,
        &bhav,
        Context {
            symbols: &names,
            frame: &frame,
        },
    );
    let assembled =
        assemble_with(&text, |i| symbols.for_tree(key.group, i)).map_err(|e| format!("doesn't assemble: {e}"))?;
    match assembled.as_slice() {
        [a] if a.instance == key.instance && a.bhav.to_bytes() == data => {
            Ok((data.get(..64).and_then(tree_name), text))
        }
        _ => Err("assembles to different bytes".to_owned()),
    }
}
