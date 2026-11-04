//! BCON constant tables as TOML, together with the TRCN that labels their values. The format is
//! specified in `docs/formats/source-tree.md#constant-tables`.
//!
//! ```toml
//! name = "Tuning"
//! labels = { version = 0x4E }
//! values = [
//!     { value = 10, label = "Max Uses" },   # 0
//!     { value = -5, label = "Fun Delta" },  # 1
//! ]
//! ```

use std::fmt::Write as _;

use toml::{Table, Value};
use plumb_resources::Bcon;
use plumb_resources::trcn::{Label, Labels, Trcn, TrcnBody};

use super::{
    FormError, Result, array, filename_fields, hex, integer, no_more_keys, parse_hex, string, take_filename, take_text,
    text_field,
};

/// The TRCN version PJSE writes, used when the source gives labels without one.
const DEFAULT_VERSION: u32 = 0x4E;
/// Label fields the editors fill in; the TOML names only the ones that differ.
const DEFAULT_USED: u32 = 1;
const DEFAULT_MIN: u16 = 0;
const DEFAULT_MAX: u16 = 100;

/// The TOML form of a BCON and, if it has one, its TRCN. The bool is whether the TOML holds the
/// TRCN; a TRCN in the legacy layout isn't decoded and stays a resource of its own. `None` if
/// the BCON doesn't parse or the form wouldn't read back to the same bytes.
pub fn to_toml(bcon: &[u8], trcn: Option<&[u8]>) -> Option<(String, bool)> {
    let b = Bcon::parse(bcon).ok()?;
    let labels = trcn.and_then(|d| Trcn::parse(d).ok()).and_then(|t| match t.body {
        TrcnBody::Labels(l) => Some((t.filename, l)),
        TrcnBody::Opaque(_) => None,
    });
    let mut o = String::new();
    for field in filename_fields(&b.filename) {
        writeln!(o, "{field}").unwrap();
    }
    if b.flag {
        o.push_str("flag = true\n");
    }
    if !b.trailing.is_empty() {
        writeln!(o, "trailing = \"{}\"", hex(&b.trailing)).unwrap();
    }
    let items: &[Label] = match &labels {
        Some((filename, l)) => {
            let mut fields = filename_fields(filename);
            fields.push(format!("version = 0x{:X}", l.version));
            if l.zero != 0 {
                fields.push(format!("zero = {}", l.zero));
            }
            if !l.trailing.is_empty() {
                fields.push(format!("trailing = \"{}\"", hex(&l.trailing)));
            }
            writeln!(o, "labels = {{ {} }}", fields.join(", ")).unwrap();
            &l.items
        }
        None => &[],
    };
    o.push_str("values = [\n");
    for i in 0..b.values.len().max(items.len()) {
        let value = b.values.get(i).copied();
        let item = match items.get(i) {
            None => format!("{}", value.unwrap()),
            Some(label) => {
                let mut fields = Vec::new();
                if let Some(v) = value {
                    fields.push(format!("value = {v}"));
                }
                fields.extend(label_fields(label, i));
                format!("{{ {} }}", fields.join(", "))
            }
        };
        writeln!(o, "    {item},  # {i}").unwrap();
    }
    o.push_str("]\n");

    let holds_trcn = labels.is_some();
    let (b2, t2) = from_toml(&o).ok()?;
    (b2 == bcon && (!holds_trcn || t2.as_deref() == trcn)).then_some((o, holds_trcn))
}

fn label_fields(l: &Label, index: usize) -> Vec<String> {
    let mut fields = vec![text_field("label", &l.name)];
    if !l.description.is_empty() {
        fields.push(text_field("description", &l.description));
    }
    if l.used != DEFAULT_USED {
        fields.push(format!("used = {}", l.used));
    }
    if l.const_id != index as u32 + 1 {
        fields.push(format!("id = {}", l.const_id));
    }
    if l.default != 0 {
        fields.push(format!("default = {}", l.default));
    }
    if l.min != DEFAULT_MIN {
        fields.push(format!("min = {}", l.min));
    }
    if l.max != DEFAULT_MAX {
        fields.push(format!("max = {}", l.max));
    }
    fields
}

/// Reads the TOML form back into the BCON's bytes and the TRCN's, if the form has labels.
pub fn from_toml(text: &str) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    let table: Table = toml::from_str(&super::normalize_newlines(text)).map_err(|e| FormError::new(e.to_string()))?;
    from_table(table)
}

/// Like [`from_toml`], from parsed TOML.
pub fn from_table(mut t: Table) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    let filename = take_filename(&mut t)?;
    let flag = match t.remove("flag") {
        Some(f) => f
            .as_bool()
            .ok_or_else(|| FormError::new("flag must be true or false"))?,
        None => false,
    };
    let trailing = match t.remove("trailing") {
        Some(h) => parse_hex(string(&h, "trailing")?)?,
        None => Vec::new(),
    };
    let mut labels = match t.remove("labels") {
        Some(Value::Table(mut l)) => {
            let filename = take_filename(&mut l)?;
            let version = match l.remove("version") {
                Some(v) => integer(&v, "labels.version", 0, u32::MAX as i64)? as u32,
                None => DEFAULT_VERSION,
            };
            let zero = match l.remove("zero") {
                Some(v) => integer(&v, "labels.zero", 0, u32::MAX as i64)? as u32,
                None => 0,
            };
            let trailing = match l.remove("trailing") {
                Some(h) => parse_hex(string(&h, "labels.trailing")?)?,
                None => Vec::new(),
            };
            no_more_keys(&l, "labels: ")?;
            Some((
                filename,
                Labels {
                    version,
                    zero,
                    items: Vec::new(),
                    trailing,
                },
            ))
        }
        Some(_) => return Err(FormError::new("labels must be a table")),
        None => None,
    };
    let list = t.remove("values").unwrap_or(Value::Array(Vec::new()));
    no_more_keys(&t, "")?;

    let mut values = Vec::new();
    let mut items = Vec::new();
    for (i, item) in array(&list, "values")?.iter().enumerate() {
        let at = format!("values[{i}]: ");
        let err = |m: &str| FormError::new(format!("{at}{m}"));
        let (value, label) = match item {
            Value::Integer(_) => (Some(item.clone()), None),
            Value::Table(e) => {
                let mut e = e.clone();
                let value = e.remove("value");
                let label = parse_label(&mut e, i, &at)?;
                no_more_keys(&e, &at)?;
                (value, label)
            }
            _ => return Err(err("must be a number or a table")),
        };
        match value {
            Some(v) if values.len() == i => values.push(integer(&v, &at, i16::MIN as i64, i16::MAX as i64)? as i16),
            Some(_) => return Err(err("a value can't follow entries without one")),
            None if label.is_none() => return Err(err("needs a value or a label")),
            None => {}
        }
        match label {
            Some(l) if items.len() == i => items.push(l),
            Some(_) => return Err(err("a label can't follow values without one")),
            None => {}
        }
    }
    if values.len() >= 0x8000 {
        return Err(FormError::new("a BCON holds at most 32767 values"));
    }
    if !items.is_empty() && labels.is_none() {
        labels = Some((
            [0; plumb_resources::bin::FILENAME_LEN],
            Labels {
                version: DEFAULT_VERSION,
                zero: 0,
                items: Vec::new(),
                trailing: Vec::new(),
            },
        ));
    }
    let bcon = Bcon {
        filename,
        flag,
        values,
        trailing,
    }
    .to_bytes();
    let trcn = match labels {
        Some((filename, mut l)) => {
            if l.version > 0x53 {
                if let Some(i) = items.iter().position(|it| it.default > 0xFF) {
                    return Err(FormError::new(format!(
                        "values[{i}]: default must fit a byte in label version 0x{:X}",
                        l.version
                    )));
                }
            } else if let Some(i) = items.iter().position(|it| !it.description.is_empty()) {
                return Err(FormError::new(format!(
                    "values[{i}]: label version 0x{:X} has no descriptions",
                    l.version
                )));
            }
            l.items = items;
            Some(
                Trcn {
                    filename,
                    body: TrcnBody::Labels(l),
                }
                .to_bytes(),
            )
        }
        None => None,
    };
    Ok((bcon, trcn))
}

fn parse_label(e: &mut Table, index: usize, at: &str) -> Result<Option<Label>> {
    let Some(name) = take_text(e, "label")? else {
        return Ok(None);
    };
    let description = take_text(e, "description")?.unwrap_or_default();
    if name.len() > 255 || description.len() > 255 {
        return Err(FormError::new(format!(
            "{at}labels and descriptions are at most 255 bytes"
        )));
    }
    let mut number = |key: &str, max: i64, default: i64| -> Result<i64> {
        match e.remove(key) {
            Some(v) => integer(&v, &format!("{at}{key}"), 0, max),
            None => Ok(default),
        }
    };
    Ok(Some(Label {
        used: number("used", u32::MAX as i64, DEFAULT_USED as i64)? as u32,
        const_id: number("id", u32::MAX as i64, index as i64 + 1)? as u32,
        default: number("default", u16::MAX as i64, 0)? as u16,
        min: number("min", u16::MAX as i64, DEFAULT_MIN as i64)? as u16,
        max: number("max", u16::MAX as i64, DEFAULT_MAX as i64)? as u16,
        name,
        description,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bcon(values: &[i16], flag: bool) -> Vec<u8> {
        let mut filename = [0; 64];
        filename[..6].copy_from_slice(b"Tuning");
        Bcon {
            filename,
            flag,
            values: values.to_vec(),
            trailing: Vec::new(),
        }
        .to_bytes()
    }

    fn trcn(version: u32, items: Vec<Label>) -> Vec<u8> {
        Trcn {
            filename: [0; 64],
            body: TrcnBody::Labels(Labels {
                version,
                zero: 0,
                items,
                trailing: Vec::new(),
            }),
        }
        .to_bytes()
    }

    fn label(name: &str, const_id: u32, max: u16) -> Label {
        Label {
            used: 1,
            const_id,
            name: name.as_bytes().to_vec(),
            description: Vec::new(),
            default: 0,
            min: 0,
            max,
        }
    }

    #[test]
    fn values_with_labels() {
        let b = bcon(&[10, -5, 7], true);
        let t = trcn(0x4E, vec![label("Max Uses", 1, 100), label("Fun Delta", 7, 0)]);
        let (text, holds_trcn) = to_toml(&b, Some(&t)).unwrap();
        assert!(holds_trcn);
        assert_eq!(
            text,
            "name = \"Tuning\"\nflag = true\nlabels = { version = 0x4E }\nvalues = [\n    \
             { value = 10, label = \"Max Uses\" },  # 0\n    \
             { value = -5, label = \"Fun Delta\", id = 7, max = 0 },  # 1\n    \
             7,  # 2\n]\n"
        );
    }

    #[test]
    fn more_labels_than_values_and_no_labels() {
        let b = bcon(&[1], false);
        let t = trcn(0x54, vec![label("a", 1, 100), label("b", 2, 100)]);
        let (text, _) = to_toml(&b, Some(&t)).unwrap();
        assert!(text.contains("{ label = \"b\" },  # 1"), "{text}");
        let (text, holds_trcn) = to_toml(&b, None).unwrap();
        assert!(!holds_trcn);
        assert_eq!(text, "name = \"Tuning\"\nvalues = [\n    1,  # 0\n]\n");
    }

    #[test]
    fn new_labels_get_a_trcn() {
        let (b, t) = from_toml("values = [{ value = 3, label = \"Uses\" }]").unwrap();
        assert_eq!(Bcon::parse(&b).unwrap().values, [3]);
        let Trcn {
            body: TrcnBody::Labels(l),
            ..
        } = Trcn::parse(&t.unwrap()).unwrap()
        else {
            panic!()
        };
        assert_eq!((l.version, l.items[0].const_id, l.items[0].max), (0x4E, 1, 100));
    }

    #[test]
    fn rejects_gaps() {
        assert!(from_toml("values = [{ label = \"a\" }, 3]").is_err());
        assert!(from_toml("values = [3, { value = 4, label = \"b\" }]").is_err());
        assert!(from_toml("values = [70000]").is_err());
    }
}
