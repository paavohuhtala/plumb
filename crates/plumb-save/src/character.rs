//! Character files: one package per sim under `Characters/`, holding the sim's object (`OBJD`
//! `0x80`, or `0x81` in some files, whose GUID is the sim ID) and its names (`CTSS` `0x7D0`: first name, description and
//! last name, per language). A sim's `SDSC` finds its file by that GUID; the file number isn't
//! the NID.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use plumb_core::{Package, TypeId};
use plumb_resources::{Objd, StrTable};
use rayon::prelude::*;

use crate::read;

/// The instance of a character file's `OBJD`.
pub const OBJD_INSTANCE: u32 = 0x80;
/// The instance of a character file's `CTSS`.
pub const NAMES_INSTANCE: u32 = 0x7D0;

#[derive(Debug, Clone)]
pub struct Character {
    pub path: PathBuf,
    /// The `OBJD` GUID: the sim ID.
    pub guid: u32,
    pub names: Option<StrTable>,
}

impl Character {
    /// The character in `package`: the GUID of its `OBJD` `0x80`, else of its first `OBJD`
    /// (some sims' objects have instance `0x81`).
    pub fn from_package(path: &Path, package: &Package) -> Option<Self> {
        let objd = package
            .entries_of_type(TypeId::OBJD)
            .find(|e| e.key.instance == OBJD_INSTANCE)
            .or_else(|| package.entries_of_type(TypeId::OBJD).next())?;
        let objd = Objd::parse(&package.read(objd).ok()?).ok()?;
        let names = package
            .entries_of_type(TypeId::CTSS)
            .find(|e| e.key.instance == NAMES_INSTANCE)
            .and_then(|e| StrTable::parse(&package.read(e).ok()?).ok());
        Some(Self {
            path: path.to_owned(),
            guid: objd.guid(),
            names,
        })
    }

    /// The file name: `N001_User00000.package`.
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub fn first_name(&self, language: u8) -> Option<String> {
        pick(self.names.as_ref()?, 0, language)
    }

    pub fn description(&self, language: u8) -> Option<String> {
        pick(self.names.as_ref()?, 1, language)
    }

    pub fn last_name(&self, language: u8) -> Option<String> {
        pick(self.names.as_ref()?, 2, language)
    }

    /// First and last name.
    pub fn full_name(&self, language: u8) -> Option<String> {
        let first = self.first_name(language).unwrap_or_default();
        let last = self.last_name(language).unwrap_or_default();
        let name = format!("{first} {last}").trim().to_owned();
        (!name.is_empty()).then_some(name)
    }
}

/// String `index` of `table` in `language`, else US English, else the first language that has
/// it; `None` when every copy is empty.
pub fn pick(table: &StrTable, index: usize, language: u8) -> Option<String> {
    let text = |l: u8| {
        table
            .get(l, index)
            .map(|e| String::from_utf8_lossy(&e.value).into_owned())
            .filter(|s| !s.is_empty())
    };
    text(language)
        .or_else(|| text(plumb_resources::str::DEFAULT_LANGUAGE))
        .or_else(|| {
            let mut languages: Vec<u8> = table.entries.iter().map(|e| e.language).collect();
            languages.dedup();
            languages.into_iter().find_map(text)
        })
}

/// A neighbourhood's character files, by sim ID.
#[derive(Debug, Clone, Default)]
pub struct Characters {
    pub by_guid: HashMap<u32, Character>,
    /// Files that couldn't be read, with why.
    pub unreadable: Vec<(PathBuf, String)>,
}

impl Characters {
    /// Reads every file in `files`, in parallel.
    pub fn read(files: &[PathBuf]) -> Self {
        let read: Vec<Result<Character, (PathBuf, String)>> = files
            .par_iter()
            .map(|path| match read::package(path) {
                Ok((_, package)) => {
                    Character::from_package(path, &package).ok_or_else(|| (path.clone(), "no readable OBJD".to_owned()))
                }
                Err(e) => Err((path.clone(), format!("{e:#}"))),
            })
            .collect();
        let mut out = Self::default();
        for r in read {
            match r {
                Ok(c) => {
                    out.by_guid.entry(c.guid).or_insert(c);
                }
                Err(e) => out.unreadable.push(e),
            }
        }
        out
    }

    pub fn get(&self, sim_id: u32) -> Option<&Character> {
        self.by_guid.get(&sim_id)
    }
}
