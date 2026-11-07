//! Scenegraph materials (TXMT) as TOML. The format is specified in
//! `docs/formats/source-tree.md#materials`; the layout in
//! `docs/formats/scenegraph.md#txmt-cmaterialdefinition`.
//!
//! ```toml
//! name = "chairdiningloftfork_seat_tan_txmt"
//! description = "chairdiningloftfork_seat_tan"
//! type = "StandardMaterial"
//! textures = ["chairdiningloft-seat-tan"]
//!
//! [properties]
//! stdMatBaseTextureName = "chairdiningloft-seat-tan"
//! stdMatDiffCoef = "0.8,0.8,0.8"
//! ```
//!
//! The container's fields are written only where they differ from every Maxis material's.

use std::fmt::Write as _;

use plumb_resources::txmt::{BLOCK_TYPE, CLASS, Material};
use toml::{Table, Value};

use super::{FormError, Result, array, hex, hex_value, integer, parse_hex, quote, string, take_text, text_field};

const VERSION: u32 = 11;
const RESOURCE_CLASS: &[u8] = b"cSGResource";
const RESOURCE_VERSION: u32 = 2;

/// The TOML form of a material's bytes, or `None` if it isn't a material or the form wouldn't
/// read back to the same bytes.
pub fn to_toml(data: &[u8]) -> Option<String> {
    let m = Material::parse(data).ok()?;
    let mut o = String::new();
    let mut line = |s: String| {
        o.push_str(&s);
        o.push('\n');
    };
    line(text_field("name", &m.name));
    if let Some(d) = &m.description {
        line(text_field("description", d));
    }
    if let Some(k) = &m.kind {
        line(text_field("type", k));
    }
    if let Some(textures) = &m.textures {
        let items: Vec<String> = textures.iter().map(|t| text_value(t)).collect();
        line(format!("textures = [{}]", items.join(", ")));
    }
    if m.version != VERSION {
        line(format!("version = {}", m.version));
    }
    if !m.extended_links {
        line("extended_links = false".into());
    }
    if !m.links.is_empty() {
        let links: Vec<String> = m
            .links
            .iter()
            .map(|l| {
                let words: Vec<String> = l.iter().map(|w| format!("0x{w:08X}")).collect();
                format!("[{}]", words.join(", "))
            })
            .collect();
        line(format!("links = [{}]", links.join(", ")));
    }
    if m.block_type != BLOCK_TYPE {
        line(format!("block_type = 0x{:08X}", m.block_type));
    }
    if m.block_id != BLOCK_TYPE {
        line(format!("block_id = 0x{:08X}", m.block_id));
    }
    if m.resource_class != RESOURCE_CLASS {
        line(text_field("resource_class", &m.resource_class));
    }
    if m.resource_id != 0 {
        line(format!("resource_id = 0x{:08X}", m.resource_id));
    }
    if m.resource_version != RESOURCE_VERSION {
        line(format!("resource_version = {}", m.resource_version));
    }
    if !m.trailing.is_empty() {
        line(format!("trailing = \"{}\"", hex(&m.trailing)));
    }
    if let Some(props) = &m.properties {
        o.push_str("\n[properties]\n");
        for (name, value) in props {
            let name = std::str::from_utf8(name).ok()?;
            writeln!(o, "{} = {}", key(name), text_value(value)).unwrap();
        }
    }
    (from_toml(&o).ok()? == data).then_some(o)
}

/// A string as a TOML value: the text, or `{ hex = "…" }` for bytes that aren't UTF-8.
fn text_value(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => quote(text),
        Err(_) => format!("{{ hex = \"{}\" }}", hex(bytes)),
    }
}

fn value_bytes(v: &Value, at: &str) -> Result<Vec<u8>> {
    match v {
        Value::String(s) => Ok(s.as_bytes().to_vec()),
        Value::Table(t) if t.len() == 1 && t.contains_key("hex") => parse_hex(string(&t["hex"], at)?),
        _ => Err(FormError::at(at, format!("{at} must be a string or {{ hex = \"…\" }}"))),
    }
}

/// A property name as a TOML key.
fn key(name: &str) -> String {
    let bare = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if bare { name.to_owned() } else { quote(name) }
}

/// Reads the TOML form back into the material's bytes.
pub fn from_toml(text: &str) -> Result<Vec<u8>> {
    let table: Table = toml::from_str(&super::normalize_newlines(text)).map_err(|e| FormError::new(e.to_string()))?;
    from_table(table)
}

/// Like [`from_toml`], from parsed TOML.
pub fn from_table(mut t: Table) -> Result<Vec<u8>> {
    let word = |t: &mut Table, k: &str, default: u32| match t.remove(k) {
        Some(v) => integer(&v, k, 0, u32::MAX as i64).map(|w| w as u32),
        None => Ok(default),
    };
    let name = take_text(&mut t, "name")?.ok_or_else(|| FormError::new("a material needs a name"))?;
    let description = take_text(&mut t, "description")?;
    let kind = take_text(&mut t, "type")?;
    let textures = match t.remove("textures") {
        Some(v) => Some(
            array(&v, "textures")?
                .iter()
                .map(|t| value_bytes(t, "textures"))
                .collect::<Result<Vec<_>>>()?,
        ),
        None => None,
    };
    let version = word(&mut t, "version", VERSION)?;
    let extended_links = match t.remove("extended_links") {
        Some(Value::Boolean(b)) => b,
        Some(_) => return Err(FormError::at("extended_links", "extended_links must be true or false")),
        None => true,
    };
    let links = match t.remove("links") {
        Some(v) => array(&v, "links")?
            .iter()
            .map(|l| {
                let words = array(l, "links")?
                    .iter()
                    .map(|w| integer(w, "links", 0, u32::MAX as i64).map(|w| w as u32))
                    .collect::<Result<Vec<_>>>()?;
                let want = if extended_links { 4 } else { 3 };
                if words.len() != want {
                    return Err(FormError::at("links", format!("each link must have {want} words")));
                }
                Ok(words)
            })
            .collect::<Result<Vec<_>>>()?,
        None => Vec::new(),
    };
    let block_type = word(&mut t, "block_type", BLOCK_TYPE)?;
    let block_id = word(&mut t, "block_id", BLOCK_TYPE)?;
    let resource_class = take_text(&mut t, "resource_class")?.unwrap_or_else(|| RESOURCE_CLASS.to_vec());
    let resource_id = word(&mut t, "resource_id", 0)?;
    let resource_version = word(&mut t, "resource_version", RESOURCE_VERSION)?;
    let trailing = match t.remove("trailing") {
        Some(h) => hex_value(&h, "trailing")?,
        None => Vec::new(),
    };
    let properties = match t.remove("properties") {
        Some(Value::Table(p)) => Some(
            p.into_iter()
                .map(|(k, v)| {
                    let at = format!("properties.{k}");
                    Ok((k.into_bytes(), value_bytes(&v, &at)?))
                })
                .collect::<Result<Vec<_>>>()?,
        ),
        Some(_) => return Err(FormError::at("properties", "properties must be a table")),
        None => None,
    };
    super::no_more_keys(&t, "")?;
    // A later field needs every earlier one: the layout has no way to skip one.
    let missing = |later: bool, earlier: bool, what: &str| {
        if later && !earlier {
            Err(FormError::new(format!("a material with {what}")))
        } else {
            Ok(())
        }
    };
    missing(kind.is_some(), description.is_some(), "a type needs a description")?;
    missing(properties.is_some(), kind.is_some(), "properties needs a type")?;
    missing(textures.is_some(), properties.is_some(), "textures needs properties")?;
    Ok(Material {
        extended_links,
        links,
        block_type,
        class: CLASS.to_vec(),
        block_id,
        version,
        resource_class,
        resource_id,
        resource_version,
        name,
        description,
        kind,
        properties,
        textures,
        trailing,
    }
    .to_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(out: &mut Vec<u8>, s: &[u8]) {
        out.push(s.len() as u8);
        out.extend_from_slice(s);
    }

    fn material(stub: bool) -> Vec<u8> {
        let mut b = Vec::new();
        for w in [0xFFFF_0001u32, 0, 1, BLOCK_TYPE] {
            b.extend_from_slice(&w.to_le_bytes());
        }
        net(&mut b, CLASS);
        b.extend_from_slice(&BLOCK_TYPE.to_le_bytes());
        b.extend_from_slice(&VERSION.to_le_bytes());
        net(&mut b, RESOURCE_CLASS);
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&RESOURCE_VERSION.to_le_bytes());
        net(&mut b, b"##0x1c050000!chair_base_txmt");
        if stub {
            return b;
        }
        net(&mut b, b"chair_base");
        net(&mut b, b"StandardMaterial");
        b.extend_from_slice(&2u32.to_le_bytes());
        net(&mut b, b"stdMatDiffCoef");
        net(&mut b, b"0.8,0.8,0.8,1");
        net(&mut b, b"odd key");
        net(&mut b, b"\xFFnot utf-8");
        b.extend_from_slice(&1u32.to_le_bytes());
        net(&mut b, b"chair_base");
        b
    }

    #[test]
    fn materials_read_back_the_same() {
        let data = material(false);
        let text = to_toml(&data).unwrap();
        assert_eq!(
            text,
            "name = \"##0x1c050000!chair_base_txmt\"\ndescription = \"chair_base\"\ntype = \"StandardMaterial\"\n\
             textures = [\"chair_base\"]\n\n[properties]\nstdMatDiffCoef = \"0.8,0.8,0.8,1\"\n\
             \"odd key\" = { hex = \"FF 6E 6F 74 20 75 74 66 2D 38\" }\n"
        );
        assert_eq!(from_toml(&text).unwrap(), data);
        let stub = material(true);
        let text = to_toml(&stub).unwrap();
        assert_eq!(text, "name = \"##0x1c050000!chair_base_txmt\"\n");
        assert_eq!(from_toml(&text).unwrap(), stub);
    }

    #[test]
    fn a_later_field_needs_the_earlier_ones() {
        let e = from_toml("name = \"a\"\ntype = \"StandardMaterial\"\n").unwrap_err();
        assert!(e.message.contains("needs a description"), "{}", e.message);
    }
}
