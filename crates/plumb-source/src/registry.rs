//! The resource types a source tree holds as text, and how each is written: the one table that
//! unpack, build, [`check_file`](crate::check_file), [`fields`](crate::fields) and the names of
//! types in `[inherit]` read.

use plumb_core::{ResourceKey, TypeId};
use plumb_resources::Cpf;
use plumb_resources::bin::filename_text;
use plumb_resources::cpf::Value as CpfValue;
use simantics_asm::forms::{self, FormError, ttab::Notes};
use toml::Table;

use crate::symbols::Resources;

/// A resource's TOML form, given the resource folded into it if any and names for comments; with
/// whether the form holds the folded resource.
pub(crate) type ToToml = fn(&[u8], Option<&[u8]>, &Notes) -> Option<(String, bool)>;

/// A TOML form's table read back into the resource's bytes and those of the resource folded
/// into it, if it holds one.
pub(crate) type FromTable = fn(Table) -> Result<(Vec<u8>, Option<Vec<u8>>), FormError>;

/// What a file of a form is named after, besides its key.
pub(crate) type Name = fn(&dyn Resources, ResourceKey, &[u8]) -> String;

pub(crate) enum Kind {
    /// Trees in `.sasm` or `.sima` files, which the build assembles or compiles.
    Trees,
    /// A TOML form: `instance`, then `resource` if `keyed` and not zero, then the form's keys. A
    /// form that isn't keyed holds only resources whose resource ID is zero.
    Toml {
        keyed: bool,
        to_toml: ToToml,
        from_table: FromTable,
        name: Name,
    },
    /// Text kept as it is but for line endings, in a file named by its key.
    Text {
        to_text: fn(&[u8]) -> Option<String>,
        from_text: fn(&str) -> Vec<u8>,
    },
    /// The `semiglobal` value of a `group.toml`.
    Group,
}

pub(crate) struct FormSpec {
    pub type_id: TypeId,
    /// The folder of a group folder its files are in; empty for a form `group.toml` holds.
    pub folder: &'static str,
    /// The extensions its files have. A TOML form's `xml` files hold XML verbatim, named by
    /// their instance.
    pub extensions: &'static [&'static str],
    /// The type of the resource with the same key that a file of this form can hold too.
    pub folds: Option<TypeId>,
    /// Whether the form names trees, which it is built with once every tree has its instance.
    pub names_trees: bool,
    pub kind: Kind,
}

/// A TOML form of only its own resource.
const fn toml(type_id: TypeId, folder: &'static str, to_toml: ToToml, from_table: FromTable, name: Name) -> FormSpec {
    FormSpec {
        type_id,
        folder,
        extensions: &["toml"],
        folds: None,
        names_trees: false,
        kind: Kind::Toml {
            keyed: false,
            to_toml,
            from_table,
            name,
        },
    }
}

/// Every form, in the order the error for an unknown file lists their folders.
pub(crate) const FORMS: &[FormSpec] = &[
    FormSpec {
        type_id: TypeId::BHAV,
        folder: "bhav",
        extensions: &["sasm", "sima"],
        folds: None,
        names_trees: false,
        kind: Kind::Trees,
    },
    FormSpec {
        folds: Some(TypeId::TRCN),
        ..toml(
            TypeId::BCON,
            "bcon",
            |d, trcn, _| forms::bcon::to_toml(d, trcn),
            forms::bcon::from_table,
            filename,
        )
    },
    toml(
        TypeId::FWAV,
        "fwav",
        |d, _, _| own(forms::fwav::to_toml(d)),
        |t| only(forms::fwav::from_table(t)),
        sound_name,
    ),
    FormSpec {
        folds: Some(TypeId::NREF),
        ..toml(
            TypeId::OBJD,
            "objd",
            |d, nref, _| forms::objd::to_toml(d, nref).map(|text| (text, nref.is_some())),
            forms::objd::from_table,
            filename,
        )
    },
    FormSpec {
        names_trees: true,
        ..toml(
            TypeId::OBJF,
            "objf",
            |d, _, notes| own(forms::objf::to_toml(d, notes.tree)),
            |t| only(forms::objf::from_table(t)),
            filename,
        )
    },
    toml(
        TypeId::SLOT,
        "slot",
        |d, _, _| own(forms::slot::to_toml(d)),
        |t| only(forms::slot::from_table(t)),
        filename,
    ),
    toml(
        TypeId::TPRP,
        "tprp",
        |d, _, _| own(forms::tprp::to_toml(d)),
        |t| only(forms::tprp::from_table(t)),
        label_name,
    ),
    FormSpec {
        names_trees: true,
        ..toml(
            TypeId::TTAB,
            "ttab",
            |d, _, notes| own(forms::ttab::to_toml(d, notes)),
            |t| only(forms::ttab::from_table(t)),
            filename,
        )
    },
    toml(TypeId::STR, "str", str_toml, str_table, filename),
    toml(TypeId::TTAS, "ttas", str_toml, str_table, filename),
    toml(TypeId::CTSS, "ctss", str_toml, str_table, filename),
    FormSpec {
        extensions: &["toml", "xml"],
        ..toml(
            TypeId::MMAT,
            "mmat",
            |d, _, _| own(forms::cpf::to_toml(d)),
            |t| only(forms::cpf::from_table(t)),
            cpf_name,
        )
    },
    FormSpec {
        type_id: TypeId::TXMT,
        folder: "txmt",
        extensions: &["toml"],
        folds: None,
        names_trees: false,
        kind: Kind::Toml {
            keyed: true,
            to_toml: |d, _, _| own(forms::txmt::to_toml(d)),
            from_table: |t| only(forms::txmt::from_table(t)),
            name: material_name,
        },
    },
    FormSpec {
        type_id: TypeId::LIGHTING_SCRIPT,
        folder: "lighting",
        extensions: &["txt"],
        folds: None,
        names_trees: false,
        kind: Kind::Text {
            to_text: forms::lighting::to_text,
            from_text: forms::lighting::from_text,
        },
    },
    FormSpec {
        type_id: TypeId::GLOB,
        folder: "",
        extensions: &[],
        folds: None,
        names_trees: false,
        kind: Kind::Group,
    },
];

fn own(text: Option<String>) -> Option<(String, bool)> {
    text.map(|t| (t, false))
}

fn only(data: Result<Vec<u8>, FormError>) -> Result<(Vec<u8>, Option<Vec<u8>>), FormError> {
    data.map(|d| (d, None))
}

fn str_toml(data: &[u8], _: Option<&[u8]>, _: &Notes) -> Option<(String, bool)> {
    own(forms::str::to_toml(data))
}

fn str_table(table: Table) -> Result<(Vec<u8>, Option<Vec<u8>>), FormError> {
    only(forms::str::from_table(table))
}

/// The name the 64-byte filename most coding resources start with gives.
fn filename(_: &dyn Resources, _: ResourceKey, data: &[u8]) -> String {
    data.first_chunk().map(filename_text).unwrap_or_default()
}

/// Sound references are named by the sound they name when their filename is empty.
fn sound_name(resources: &dyn Resources, key: ResourceKey, data: &[u8]) -> String {
    match filename(resources, key, data) {
        name if name.is_empty() => {
            let sound = data.get(64..).unwrap_or_default();
            String::from_utf8_lossy(sound.split(|&b| b == 0).next().unwrap_or_default()).into_owned()
        }
        name => name,
    }
}

/// Labels are usually unnamed; their tree's name says which they are.
fn label_name(resources: &dyn Resources, key: ResourceKey, data: &[u8]) -> String {
    match filename(resources, key, data) {
        name if name.is_empty() => resources
            .prefix(&ResourceKey::new(TypeId::BHAV, key.group, key.instance, 0), 64)
            .and_then(|d| d.first_chunk().map(filename_text))
            .unwrap_or_default(),
        name => name,
    }
}

/// A property set's `name` property.
fn cpf_name(_: &dyn Resources, _: ResourceKey, data: &[u8]) -> String {
    match Cpf::parse(data).ok().as_ref().and_then(|c| c.get("name")) {
        Some(CpfValue::String(s)) => String::from_utf8_lossy(s).into_owned(),
        _ => String::new(),
    }
}

/// A material's name without its group prefix and `_txmt` suffix: `chair_base_txmt` and
/// `##0x1c050000!chair_base_txmt` are both `chair_base`.
fn material_name(_: &dyn Resources, _: ResourceKey, data: &[u8]) -> String {
    let Ok(material) = plumb_resources::txmt::Material::parse(data) else {
        return String::new();
    };
    let name = String::from_utf8_lossy(&material.name);
    let name = name.rsplit('!').next().unwrap_or_default();
    name.strip_suffix("_txmt").unwrap_or(name).to_owned()
}

/// The form of resources of `type_id`.
pub(crate) fn spec(type_id: TypeId) -> Option<&'static FormSpec> {
    FORMS.iter().find(|s| s.type_id == type_id)
}

/// The form whose files are in `folder` of a group folder.
pub(crate) fn by_folder(folder: &str) -> Option<&'static FormSpec> {
    FORMS.iter().find(|s| !s.folder.is_empty() && s.folder == folder)
}

/// The type whose files hold resources of `type_id` folded in.
pub(crate) fn holder(type_id: TypeId) -> Option<TypeId> {
    FORMS.iter().find(|s| s.folds == Some(type_id)).map(|s| s.type_id)
}

/// Every type a form describes or holds folded in.
pub(crate) fn types() -> impl Iterator<Item = TypeId> {
    FORMS.iter().flat_map(|s| [Some(s.type_id), s.folds]).flatten()
}

/// The files a folder holds, as `.toml and .xml files`.
pub(crate) fn file_kinds(spec: &FormSpec) -> String {
    let list: Vec<String> = spec.extensions.iter().map(|e| format!(".{e}")).collect();
    format!("{} files", list.join(" and "))
}

/// What group folders hold, for the error about a file that isn't one of them.
pub(crate) fn group_folder_contents() -> String {
    let mut parts: Vec<String> = FORMS
        .iter()
        .filter(|s| !s.folder.is_empty())
        .map(|s| {
            let files: Vec<String> = s.extensions.iter().map(|e| format!("*.{e}")).collect();
            format!("{}/{}", s.folder, files.join(" and "))
        })
        .collect();
    parts.push("and raw/*.bin".to_owned());
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms_are_unique() {
        let mut types: Vec<TypeId> = types().collect();
        let all = types.len();
        types.sort();
        types.dedup();
        assert_eq!(types.len(), all, "a type has two forms or is folded twice");
        let mut folders: Vec<&str> = FORMS.iter().map(|s| s.folder).filter(|f| !f.is_empty()).collect();
        let all = folders.len();
        folders.sort();
        folders.dedup();
        assert_eq!(folders.len(), all, "two forms share a folder");
    }

    #[test]
    fn lists_group_folder_contents() {
        let text = group_folder_contents();
        assert!(text.starts_with("bhav/*.sasm and *.sima, bcon/*.toml"), "{text}");
        assert!(
            text.contains("mmat/*.toml and *.xml, txmt/*.toml, lighting/*.txt, and raw/*.bin"),
            "{text}"
        );
    }
}
