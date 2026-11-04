//! SLOT tables as TOML. The format is specified in `docs/formats/source-tree.md#slots`; the
//! layout and the field names in `docs/formats/small-resources.md#slot`.
//!
//! ```toml
//! version = 0x47
//!
//! [[slot]]  # 0
//! type = "routing"
//! offset = [0.0, -0.7, 0.0]
//! standing = 1
//! flags = ["snap_to_direction"]
//! ```

use std::fmt::Write as _;

use plumb_resources::Slot;
use plumb_resources::slot::{Item, Items, SlotBody, word_count};
use toml::{Table, Value};

use super::{FormError, Result, array, filename_fields, hex, hex_value, integer, no_more_keys, string, take_filename};

const TYPES: [(u16, &str); 4] = [(0, "container"), (1, "location"), (3, "routing"), (4, "target")];

const FLAGS: [&str; 17] = [
    "north",
    "north_east",
    "east",
    "south_east",
    "south",
    "south_west",
    "west",
    "north_west",
    "allow_any_rotation",
    "absolute",
    "facing_away_from_object",
    "ignore_rooms",
    "snap_to_direction",
    "random_scoring",
    "allow_failure_trees",
    "allow_different_alts",
    "use_average_object_location",
];

const FACINGS: [(i32, &str); 3] = [(-3, "anywhere"), (-2, "towards_object"), (-1, "away_from_object")];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Int,
    Hex,
    Float,
    Flags,
    Facing,
}

/// The words after the offset (words 0–2), by word index: name, how it's written, and the value
/// nearly every TS2 slot has, which the TOML leaves out.
const FIELDS: [(usize, &str, Kind, u32); 16] = [
    (3, "standing", Kind::Int, 0),
    (4, "sitting", Kind::Int, 0),
    (5, "ground", Kind::Int, 0),
    (6, "flags", Kind::Flags, 0),
    (7, "snap_target", Kind::Int, u32::MAX),
    (8, "min_proximity", Kind::Float, 0x3F80_0000),
    (9, "max_proximity", Kind::Float, 0x3F80_0000),
    (10, "optimal_proximity", Kind::Float, 0x3F80_0000),
    (11, "max_size", Kind::Int, 0),
    (12, "unknown_1", Kind::Hex, 0x0002_0000),
    (13, "gradient", Kind::Float, 0x3E40_0000),
    (14, "height", Kind::Int, 0),
    (15, "facing", Kind::Facing, (-2i32) as u32),
    (16, "resolution", Kind::Float, 0x3F80_0000),
    (17, "unknown_2", Kind::Int, 0),
    (18, "unknown_3", Kind::Int, u32::MAX),
];

/// A word as a float literal when its bits are a float TOML holds exactly, else as an integer
/// literal: TS2 stores some fields in either type.
fn float_word(w: u32) -> String {
    let f = f32::from_bits(w);
    let exact = (f.is_normal() || f == 0.0) && format!("{f:?}").parse::<f64>().ok().map(|d| d as f32) == Some(f);
    match exact {
        true => format!("{f:?}"),
        false => format!("{}", w as i32),
    }
}

fn word(v: &Value, what: &str) -> Result<u32> {
    match v {
        Value::Float(f) => Ok((*f as f32).to_bits()),
        _ => Ok(integer(v, what, i32::MIN as i64, u32::MAX as i64)? as u32),
    }
}

/// The TOML form of a SLOT's bytes, or `None` if it has neither header layout or the form
/// wouldn't read back to the same bytes.
pub fn to_toml(data: &[u8]) -> Option<String> {
    let slot = Slot::parse(data).ok()?;
    let SlotBody::Items(s) = &slot.body else {
        return None;
    };
    let mut o = String::new();
    for field in filename_fields(&slot.filename) {
        writeln!(o, "{field}").unwrap();
    }
    writeln!(o, "version = 0x{:X}", s.version).unwrap();
    if s.legacy != (s.version < 0x40) {
        writeln!(o, "legacy_header = {}", s.legacy).unwrap();
    }
    if !s.trailing.is_empty() {
        writeln!(o, "trailing = \"{}\"", hex(&s.trailing)).unwrap();
    }
    for (i, item) in s.items.iter().enumerate() {
        writeln!(o, "\n[[slot]]  # {i}").unwrap();
        match TYPES.iter().find(|(k, _)| *k == item.kind) {
            Some((_, name)) => writeln!(o, "type = \"{name}\"").unwrap(),
            None => writeln!(o, "type = {}", item.kind).unwrap(),
        }
        let w = &item.words;
        if w[..3] != [0, 0, 0] {
            writeln!(
                o,
                "offset = [{}, {}, {}]",
                float_word(w[0]),
                float_word(w[1]),
                float_word(w[2])
            )
            .unwrap();
        }
        for &(index, name, kind, default) in FIELDS.iter().filter(|f| f.0 < w.len()) {
            let v = w[index];
            if v == default {
                continue;
            }
            let text = match kind {
                Kind::Int => format!("{}", v as i32),
                Kind::Hex => format!("0x{v:X}"),
                Kind::Float => float_word(v),
                Kind::Flags => {
                    let names: Vec<String> = (0..32)
                        .filter(|b| v & (1 << b) != 0)
                        .map(|b| {
                            format!(
                                "\"{}\"",
                                FLAGS.get(b).map_or_else(|| format!("bit_{b}"), |n| (*n).to_owned())
                            )
                        })
                        .collect();
                    format!("[{}]", names.join(", "))
                }
                Kind::Facing => match FACINGS.iter().find(|(f, _)| *f == v as i32) {
                    Some((_, name)) => format!("\"{name}\""),
                    None => format!("{}", v as i32),
                },
            };
            writeln!(o, "{name} = {text}").unwrap();
        }
    }
    (from_toml(&o).ok()? == data).then_some(o)
}

/// Reads the TOML form back into the SLOT's bytes.
pub fn from_toml(text: &str) -> Result<Vec<u8>> {
    let table: Table = toml::from_str(&super::normalize_newlines(text)).map_err(|e| FormError::new(e.to_string()))?;
    from_table(table)
}

/// Like [`from_toml`], from parsed TOML.
pub fn from_table(mut t: Table) -> Result<Vec<u8>> {
    let filename = take_filename(&mut t)?;
    let version = match t.remove("version") {
        Some(v) => integer(&v, "version", 0, u32::MAX as i64)? as u32,
        None => return Err(FormError::new("needs `version`")),
    };
    let legacy = match t.remove("legacy_header") {
        Some(v) => v
            .as_bool()
            .ok_or_else(|| FormError::at("legacy_header", "legacy_header must be true or false"))?,
        None => version < 0x40,
    };
    let trailing = match t.remove("trailing") {
        Some(h) => hex_value(&h, "trailing")?,
        None => Vec::new(),
    };
    let slots = match t.remove("slot") {
        Some(v) => array(&v, "slot")?.clone(),
        None => Vec::new(),
    };
    no_more_keys(&t, "")?;
    let count = word_count(version);
    let mut items = Vec::new();
    for (i, s) in slots.iter().enumerate() {
        let at = format!("slot[{i}]");
        let mut s = s
            .as_table()
            .ok_or_else(|| FormError::at(&at, format!("{at} must be a table")))?
            .clone();
        let kind = match s.remove("type") {
            Some(Value::String(name)) => TYPES
                .iter()
                .find(|(_, n)| *n == name)
                .map(|(k, _)| *k)
                .ok_or_else(|| FormError::at(&format!("{at}.type"), format!("{at}: unknown slot type {name:?}")))?,
            Some(v) => integer(&v, &format!("{at}.type"), 0, u16::MAX as i64)? as u16,
            None => return Err(FormError::at(&at, format!("{at} needs a type"))),
        };
        let mut words = vec![0; count];
        if let Some(v) = s.remove("offset") {
            match array(&v, &format!("{at}.offset"))?.as_slice() {
                [x, y, z] => {
                    for (j, c) in [x, y, z].into_iter().enumerate() {
                        words[j] = word(c, &format!("{at}.offset"))?;
                    }
                }
                _ => {
                    return Err(FormError::at(
                        &format!("{at}.offset"),
                        format!("{at}.offset must be [x, y, z]"),
                    ));
                }
            }
        }
        for &(index, name, kind, default) in &FIELDS {
            let what = format!("{at}.{name}");
            let given = s.remove(name);
            if index >= count {
                if given.is_some() {
                    return Err(FormError::new(format!(
                        "{what}: version 0x{version:X} has no such field"
                    )));
                }
                continue;
            }
            words[index] = match (given, kind) {
                (None, _) => default,
                (Some(v), Kind::Flags) => flags(&v, &what)?,
                (Some(Value::String(name)), Kind::Facing) => FACINGS
                    .iter()
                    .find(|(_, n)| *n == name)
                    .map(|(f, _)| *f as u32)
                    .ok_or_else(|| FormError::at(&what, format!("{what}: unknown facing {name:?}")))?,
                (Some(v), _) => word(&v, &what)?,
            };
        }
        no_more_keys(&s, &format!("{at}: "))?;
        items.push(Item { kind, words });
    }
    Ok(Slot {
        filename,
        body: SlotBody::Items(Items {
            legacy,
            version,
            items,
            trailing,
        }),
    }
    .to_bytes())
}

fn flags(v: &Value, what: &str) -> Result<u32> {
    let mut bits = 0;
    for f in array(v, what)? {
        let name = string(f, what)?;
        let bit = FLAGS
            .iter()
            .position(|n| *n == name)
            .or_else(|| {
                name.strip_prefix("bit_")?
                    .parse()
                    .ok()
                    .filter(|&b: &usize| (FLAGS.len()..32).contains(&b))
            })
            .ok_or_else(|| FormError::at(what, format!("{what}: unknown flag {name:?}")))?;
        bits |= 1 << bit;
    }
    Ok(bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(legacy: bool, version: u32, items: Vec<Item>) -> Vec<u8> {
        Slot {
            filename: [0; 64],
            body: SlotBody::Items(Items {
                legacy,
                version,
                items,
                trailing: vec![],
            }),
        }
        .to_bytes()
    }

    fn defaults() -> Vec<u32> {
        let mut w = vec![0; 19];
        for &(i, _, _, d) in &FIELDS {
            w[i] = d;
        }
        w
    }

    #[test]
    fn a_routing_slot() {
        let mut w = defaults();
        w[1] = (-0.7f32).to_bits();
        w[3] = 1;
        w[6] = 1 << 12;
        w[16] = 16;
        let data = bytes(false, 0x47, vec![Item { kind: 3, words: w }]);
        assert_eq!(
            to_toml(&data).unwrap(),
            "version = 0x47\n\n[[slot]]  # 0\ntype = \"routing\"\noffset = [0.0, -0.7, 0.0]\nstanding = 1\nflags = [\"snap_to_direction\"]\nresolution = 16\n"
        );
    }

    #[test]
    fn legacy_versions_have_fewer_fields() {
        let mut w = defaults();
        w.truncate(word_count(6));
        w[8] = 2;
        let data = bytes(true, 6, vec![Item { kind: 0, words: w }]);
        let text = to_toml(&data).unwrap();
        assert!(
            text.contains("min_proximity = 2") && !text.contains("legacy_header"),
            "{text}"
        );
        assert!(from_toml("version = 6\n[[slot]]\ntype = 0\ngradient = 1.0").is_err());
    }

    #[test]
    fn odd_bits_and_names() {
        let mut w = defaults();
        w[6] = 1 << 19 | 1;
        w[15] = 4;
        w[13] = f32::NAN.to_bits();
        let data = bytes(false, 0x47, vec![Item { kind: 2, words: w }]);
        let text = to_toml(&data).unwrap();
        assert!(
            text.contains("type = 2") && text.contains("flags = [\"north\", \"bit_19\"]"),
            "{text}"
        );
        assert!(
            text.contains("facing = 4") && text.contains("gradient = 2143289344"),
            "{text}"
        );
    }
}
