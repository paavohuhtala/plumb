//! Binary CPF property sets as TOML: material overrides (MMAT) so far. The format is specified
//! in `docs/formats/source-tree.md#material-overrides`; the layout in
//! `docs/formats/small-resources.md#cpf`.
//!
//! ```toml
//! [properties]
//! name = "lightingtableartnouveau_glassshade_pink"
//! objectGUID = 0x2C7B39C6
//! objectStateIndex = -1
//! defaultMaterial = false
//! ```

use std::fmt::Write as _;

use plumb_resources::Cpf;
use plumb_resources::cpf::{Property, PropertySet, Value as CpfValue};
use toml::{Table, Value};

use super::{FormError, Result, hex, hex_value, integer, parse_hex, quote, string};

/// The binary layout version every Maxis property set uses.
const VERSION: u16 = 2;

/// Properties whose plain integers are signed; every other plain integer is unsigned.
const SIGNED: [&str; 1] = ["objectStateIndex"];

/// Properties written in hex.
const HEX: [&str; 1] = ["objectGUID"];

/// The TOML form of a binary property set's bytes, or `None` if it isn't binary or the form
/// wouldn't read back to the same bytes.
pub fn to_toml(data: &[u8]) -> Option<String> {
    let Cpf::Binary(set) = Cpf::parse(data).ok()? else {
        return None;
    };
    let mut o = String::new();
    if set.version != VERSION {
        writeln!(o, "version = {}", set.version).unwrap();
    }
    if !set.trailing.is_empty() {
        writeln!(o, "trailing = \"{}\"", hex(&set.trailing)).unwrap();
    }
    o.push_str("\n[properties]\n");
    for p in &set.items {
        let name = std::str::from_utf8(&p.name).ok()?;
        let signed = SIGNED.contains(&name);
        let value = match &p.value {
            CpfValue::String(s) => match std::str::from_utf8(s) {
                Ok(text) => quote(text),
                Err(_) => format!("{{ hex = \"{}\" }}", hex(s)),
            },
            CpfValue::U32(v) if signed => format!("{{ u32 = {v} }}"),
            CpfValue::U32(v) if HEX.contains(&name) => format!("0x{v:08X}"),
            CpfValue::U32(v) => format!("{v}"),
            CpfValue::I32(v) if signed => format!("{v}"),
            CpfValue::I32(v) => format!("{{ i32 = {v} }}"),
            CpfValue::F32(bits) => {
                let f = f32::from_bits(*bits);
                match f.is_finite() && format!("{f:?}").parse::<f64>().ok().map(|d| d as f32) == Some(f) {
                    true => format!("{f:?}"),
                    false => format!("{{ f32_bits = 0x{bits:08X} }}"),
                }
            }
            CpfValue::Bool(0) => "false".to_owned(),
            CpfValue::Bool(1) => "true".to_owned(),
            CpfValue::Bool(b) => format!("{{ bool = {b} }}"),
            CpfValue::Other { type_code, bytes } => {
                format!("{{ type = 0x{type_code:08X}, bytes = \"{}\" }}", hex(bytes))
            }
        };
        writeln!(o, "{} = {value}", key(name)).unwrap();
    }
    (from_toml(&o).ok()? == data).then_some(o)
}

/// A property name as a TOML key.
fn key(name: &str) -> String {
    let bare = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if bare { name.to_owned() } else { quote(name) }
}

/// Reads the TOML form back into the property set's bytes.
pub fn from_toml(text: &str) -> Result<Vec<u8>> {
    let table: Table = toml::from_str(&super::normalize_newlines(text)).map_err(|e| FormError::new(e.to_string()))?;
    from_table(table)
}

/// Like [`from_toml`], from parsed TOML.
pub fn from_table(mut t: Table) -> Result<Vec<u8>> {
    let version = match t.remove("version") {
        Some(v) => integer(&v, "version", 0, u16::MAX as i64)? as u16,
        None => VERSION,
    };
    let trailing = match t.remove("trailing") {
        Some(h) => hex_value(&h, "trailing")?,
        None => Vec::new(),
    };
    let properties = match t.remove("properties") {
        Some(Value::Table(p)) => p,
        Some(_) => return Err(FormError::at("properties", "properties must be a table")),
        None => Table::new(),
    };
    super::no_more_keys(&t, "")?;
    let mut items = Vec::new();
    for (name, v) in properties {
        let at = format!("properties.{name}");
        let word = |v: &Value, min: i64, max: i64| integer(v, &at, min, max);
        let value = match &v {
            Value::String(s) => CpfValue::String(s.as_bytes().to_vec()),
            Value::Boolean(b) => CpfValue::Bool(*b as u8),
            Value::Float(f) => CpfValue::F32((*f as f32).to_bits()),
            Value::Integer(_) if SIGNED.contains(&name.as_str()) => {
                CpfValue::I32(word(&v, i32::MIN as i64, i32::MAX as i64)? as i32)
            }
            Value::Integer(_) => CpfValue::U32(word(&v, 0, u32::MAX as i64)? as u32),
            Value::Table(typed) => typed_value(typed, &at)?,
            _ => {
                return Err(FormError::new(format!(
                    "{at} must be a string, number, boolean or typed table"
                )));
            }
        };
        items.push(Property {
            name: name.into_bytes(),
            value,
        });
    }
    Ok(Cpf::Binary(PropertySet {
        version,
        items,
        trailing,
    })
    .to_bytes())
}

/// A value whose type the plain TOML value doesn't say: `{ u32 = … }`, `{ i32 = … }`,
/// `{ bool = … }`, `{ f32_bits = … }`, `{ hex = "…" }` (a string's bytes) or
/// `{ type = …, bytes = "…" }`.
fn typed_value(t: &Table, at: &str) -> Result<CpfValue> {
    let keys: Vec<&str> = t.keys().map(String::as_str).collect();
    let get = |k: &str| &t[k];
    Ok(match keys.as_slice() {
        ["u32"] => CpfValue::U32(integer(get("u32"), at, 0, u32::MAX as i64)? as u32),
        ["i32"] => CpfValue::I32(integer(get("i32"), at, i32::MIN as i64, i32::MAX as i64)? as i32),
        ["bool"] => CpfValue::Bool(integer(get("bool"), at, 0, 255)? as u8),
        ["f32_bits"] => CpfValue::F32(integer(get("f32_bits"), at, 0, u32::MAX as i64)? as u32),
        ["hex"] => CpfValue::String(parse_hex(string(get("hex"), at)?)?),
        ["type", "bytes"] | ["bytes", "type"] => {
            let bytes = parse_hex(string(get("bytes"), at)?)?;
            CpfValue::Other {
                type_code: integer(get("type"), at, 0, u32::MAX as i64)? as u32,
                bytes: bytes
                    .try_into()
                    .map_err(|_| FormError::at(at, format!("{at}: bytes must be 4 bytes")))?,
            }
        }
        _ => return Err(FormError::at(at, format!("{at}: not a typed value"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: Vec<(&str, CpfValue)>) -> Vec<u8> {
        Cpf::Binary(PropertySet {
            version: VERSION,
            items: items
                .into_iter()
                .map(|(n, value)| Property {
                    name: n.as_bytes().to_vec(),
                    value,
                })
                .collect(),
            trailing: vec![],
        })
        .to_bytes()
    }

    #[test]
    fn material_override() {
        let data = set(vec![
            ("flags", CpfValue::U32(0)),
            ("name", CpfValue::String(b"lamp_pink".to_vec())),
            ("objectGUID", CpfValue::U32(0x2C7B_39C6)),
            ("objectStateIndex", CpfValue::I32(-1)),
            ("defaultMaterial", CpfValue::Bool(0)),
        ]);
        let text = to_toml(&data).unwrap();
        assert_eq!(
            text,
            "\n[properties]\nflags = 0\nname = \"lamp_pink\"\nobjectGUID = 0x2C7B39C6\nobjectStateIndex = -1\ndefaultMaterial = false\n"
        );
    }

    #[test]
    fn types_the_plain_value_cant_say() {
        let data = set(vec![
            ("objectStateIndex", CpfValue::U32(3)),
            ("count", CpfValue::I32(5)),
            ("odd", CpfValue::Bool(2)),
            ("scale", CpfValue::F32(1.5f32.to_bits())),
            ("nan", CpfValue::F32(f32::NAN.to_bits())),
            ("raw", CpfValue::String(vec![0xFF])),
            (
                "x",
                CpfValue::Other {
                    type_code: 7,
                    bytes: [1, 2, 3, 4],
                },
            ),
            ("has space", CpfValue::U32(1)),
        ]);
        let text = to_toml(&data).unwrap();
        assert!(
            text.contains("objectStateIndex = { u32 = 3 }") && text.contains("count = { i32 = 5 }"),
            "{text}"
        );
        assert!(
            text.contains("scale = 1.5") && text.contains("raw = { hex = \"FF\" }"),
            "{text}"
        );
        assert!(text.contains("\"has space\" = 1"), "{text}");
    }

    #[test]
    fn xml_has_no_toml_form() {
        assert!(to_toml(b"<?xml version=\"1.0\"?><cGZPropertySetString/>").is_none());
    }
}
