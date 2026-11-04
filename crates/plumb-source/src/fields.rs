//! Fields of a resource and the differences between two copies of one. A field is a path in the
//! resource's TOML form (`price`, `interaction[2].flags`), the paths diagnostics point at and
//! [`set_field`](crate::set_field) writes; a BHAV's fields are its header and `node[i]`. Design:
//! `docs/ide-design.md#fields-and-diffs`.

use plumb_core::TypeId;
use plumb_resources::Bhav;
use plumb_resources::bin::filename_text;
use simantics_asm::forms;
use toml::{Table, Value};

/// The fields of a resource of type `type_id`: its TOML form's table without comments, or for a
/// BHAV its header and nodes. `None` for types without fields and resources no form reads.
/// A resource is read on its own: a BCON's TRCN labels and an OBJD's name reference are fields
/// of the TRCN and NREF, which have no forms of their own.
pub fn fields(type_id: TypeId, data: &[u8]) -> Option<Table> {
    let text = match type_id {
        TypeId::BHAV => return bhav_fields(data),
        TypeId::STR | TypeId::TTAS | TypeId::CTSS => forms::str::to_toml(data),
        TypeId::BCON => forms::bcon::to_toml(data, None).map(|(text, _)| text),
        TypeId::OBJD => forms::objd::to_toml(data, None),
        TypeId::OBJF => forms::objf::to_toml(data, &|_| None),
        TypeId::TTAB => forms::ttab::to_toml(
            data,
            &forms::ttab::Notes {
                menu: &|_| None,
                tree: &|_| None,
            },
        ),
        TypeId::TPRP => forms::tprp::to_toml(data),
        TypeId::SLOT => forms::slot::to_toml(data),
        TypeId::FWAV => forms::fwav::to_toml(data),
        TypeId::MMAT => forms::cpf::to_toml(data),
        TypeId::GLOB => forms::glob::to_value(0, data).map(|v| format!("semiglobal = {v}")),
        _ => None,
    }?;
    toml::from_str(&text).ok()
}

/// Whether resources of `type_id` can have [`fields`].
pub fn has_fields(type_id: TypeId) -> bool {
    [
        TypeId::BHAV,
        TypeId::STR,
        TypeId::TTAS,
        TypeId::CTSS,
        TypeId::BCON,
        TypeId::OBJD,
        TypeId::OBJF,
        TypeId::TTAB,
        TypeId::TPRP,
        TypeId::SLOT,
        TypeId::FWAV,
        TypeId::MMAT,
        TypeId::GLOB,
    ]
    .contains(&type_id)
}

fn bhav_fields(data: &[u8]) -> Option<Table> {
    let bhav = Bhav::parse(data).ok()?;
    let mut t = Table::new();
    let int = |v: i64| Value::Integer(v);
    t.insert("name".into(), Value::String(filename_text(&bhav.filename)));
    t.insert("format".into(), int(bhav.format.into()));
    t.insert("type".into(), int(bhav.tree_type.into()));
    t.insert("args".into(), int(bhav.arg_count.into()));
    t.insert("locals".into(), int(bhav.local_count.into()));
    t.insert("header_flag".into(), int(bhav.header_flag.into()));
    t.insert("tree_version".into(), int(bhav.tree_version.into()));
    if let Some(flags) = bhav.cache_flags {
        t.insert("cache_flags".into(), int(flags.into()));
    }
    if !bhav.trailing.is_empty() {
        t.insert("trailing".into(), Value::String(forms::hex(&bhav.trailing)));
    }
    let nodes = bhav
        .nodes
        .iter()
        .map(|n| {
            let mut node = Table::new();
            node.insert("opcode".into(), int(n.opcode.into()));
            node.insert("true".into(), int(n.true_target.into()));
            node.insert("false".into(), int(n.false_target.into()));
            node.insert("version".into(), int(n.node_version.into()));
            node.insert("operands".into(), Value::String(forms::hex(&n.operands)));
            Value::Table(node)
        })
        .collect();
    t.insert("node".into(), Value::Array(nodes));
    Some(t)
}

/// One field that differs between two copies; `None` where a copy doesn't have it.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldChange {
    pub path: String,
    pub old: Option<Value>,
    pub new: Option<Value>,
}

/// The fields that differ between `old` and `new`, in `old`'s key order with keys only `new` has
/// after. Tables are compared key by key and arrays item by item, since SimAntics refers to
/// strings, constants, interactions and nodes by index; flag lists (`flags`, `flags2`) are sets
/// and compared whole.
pub fn diff_fields(old: &Table, new: &Table) -> Vec<FieldChange> {
    let mut out = Vec::new();
    diff_tables("", old, new, &mut out);
    out
}

fn diff_tables(at: &str, old: &Table, new: &Table, out: &mut Vec<FieldChange>) {
    let keys = old.keys().chain(new.keys().filter(|k| !old.contains_key(*k)));
    for key in keys {
        let path = if at.is_empty() {
            key.clone()
        } else {
            format!("{at}.{key}")
        };
        match (old.get(key), new.get(key)) {
            (Some(a), Some(b)) if key.starts_with("flags") => {
                if a != b {
                    out.push(change(path, Some(a), Some(b)));
                }
            }
            (Some(a), Some(b)) => diff_values(&path, a, b, out),
            (a, b) => out.push(change(path, a, b)),
        }
    }
}

fn diff_values(path: &str, old: &Value, new: &Value, out: &mut Vec<FieldChange>) {
    match (old, new) {
        (Value::Table(a), Value::Table(b)) => diff_tables(path, a, b, out),
        (Value::Array(a), Value::Array(b)) => {
            for i in 0..a.len().max(b.len()) {
                let path = format!("{path}[{i}]");
                match (a.get(i), b.get(i)) {
                    (Some(x), Some(y)) => diff_values(&path, x, y, out),
                    (x, y) => out.push(change(path, x, y)),
                }
            }
        }
        (a, b) if a != b => out.push(change(path.to_owned(), Some(a), Some(b))),
        _ => {}
    }
}

fn change(path: String, old: Option<&Value>, new: Option<&Value>) -> FieldChange {
    FieldChange {
        path,
        old: old.cloned(),
        new: new.cloned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> Table {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn diffs_by_path() {
        let old = table("price = 350\nname = \"Lamp\"\n[[interaction]]\naction = 1\nflags = [\"adults\"]\n");
        let new = table(
            "price = 299\nsale = 1\nname = \"Lamp\"\n[[interaction]]\naction = 2\nflags = [\"adults\", \"teens\"]\n[[interaction]]\naction = 3\n",
        );
        let paths: Vec<_> = diff_fields(&old, &new).into_iter().map(|c| c.path).collect();
        assert_eq!(
            paths,
            [
                "price",
                "interaction[0].action",
                "interaction[0].flags",
                "interaction[1]",
                "sale"
            ]
        );
        assert!(diff_fields(&old, &old).is_empty());
    }

    #[test]
    fn bhav_fields_are_header_and_nodes() {
        let tree = simantics_asm::assemble("bhav 0x1000 \"A\" { local[0] = 1 -> true else false }").unwrap();
        let data = tree[0].bhav.to_bytes();
        let t = fields(TypeId::BHAV, &data).unwrap();
        assert_eq!(t["name"].as_str(), Some("A"));
        assert_eq!(t["node"].as_array().unwrap().len(), 1);
        assert!(fields(TypeId(0x1234_5678), &data).is_none());
    }
}
