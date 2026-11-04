//! The GLOB of an object group as a value in its `group.toml`. The format is specified in
//! `docs/formats/source-tree.md#group-folders`; the layouts in
//! `docs/formats/small-resources.md#glob`.
//!
//! ```toml
//! semiglobal = "LampGlobals"
//! semiglobal = { name = "CurtainGlobals", instance = 0x80, filename = "", layout = "c-string" }
//! ```

use plumb_resources::Glob;
use plumb_resources::bin::FILENAME_LEN;
use plumb_resources::glob::GlobName;
use toml::Value;

use super::{FormError, Result, hex, hex_value, integer, quote, string, take_text, text_field};

/// The usual GLOB, which the plain-string form stands for: instance 1, this filename, and the
/// name as a length byte and characters.
const INSTANCE: u32 = 1;
const FILENAME: &str = "semi global file";

/// The TOML value of a GLOB with `instance` and these bytes, or `None` if it has a layout the
/// form doesn't cover or wouldn't read back to the same bytes.
pub fn to_value(instance: u32, data: &[u8]) -> Option<String> {
    let glob = Glob::parse(data).ok()?;
    let end = glob.filename.iter().position(|&b| b == 0).unwrap_or(FILENAME_LEN);
    if glob.filename[end..].iter().any(|&b| b != 0) {
        return None;
    }
    let filename = &glob.filename[..end];
    let (name, layout) = match &glob.name {
        GlobName::Pascal { name, filler_len: 0 } => (name, None),
        GlobName::Pascal { name, filler_len } => (name, Some(format!("padding = {filler_len}"))),
        GlobName::CString { name, trailing } if trailing.is_empty() => (name, Some("layout = \"c-string\"".to_owned())),
        GlobName::CString { name, trailing } => (
            name,
            Some(format!("layout = \"c-string\", trailing = \"{}\"", hex(trailing))),
        ),
        GlobName::Opaque(_) => return None,
    };
    let usual = instance == INSTANCE && filename == FILENAME.as_bytes() && layout.is_none();
    let value = match std::str::from_utf8(name) {
        Ok(text) if usual => quote(text),
        _ => {
            let mut fields = vec![text_field("name", name)];
            if instance != INSTANCE {
                fields.push(format!("instance = 0x{instance:X}"));
            }
            if filename != FILENAME.as_bytes() {
                fields.push(text_field("filename", filename));
            }
            fields.extend(layout);
            format!("{{ {} }}", fields.join(", "))
        }
    };
    let parsed: toml::Table = toml::from_str(&format!("v = {value}")).ok()?;
    (from_value(&parsed["v"]).ok()? == (instance, data.to_vec())).then_some(value)
}

/// Reads the value back into the GLOB's instance and bytes.
pub fn from_value(v: &Value) -> Result<(u32, Vec<u8>)> {
    let mut t = match v {
        Value::String(name) => {
            let mut t = toml::Table::new();
            t.insert("name".to_owned(), Value::String(name.clone()));
            t
        }
        Value::Table(t) => t.clone(),
        _ => return Err(FormError::new("semiglobal must be a name or a table")),
    };
    let name = take_text(&mut t, "name")?.ok_or_else(|| FormError::new("semiglobal needs a name"))?;
    let instance = match t.remove("instance") {
        Some(i) => integer(&i, "semiglobal.instance", 0, u32::MAX as i64)? as u32,
        None => INSTANCE,
    };
    let filename_text = take_text(&mut t, "filename")?.unwrap_or_else(|| FILENAME.as_bytes().to_vec());
    if filename_text.len() >= FILENAME_LEN || filename_text.contains(&0) {
        return Err(FormError::new(
            "semiglobal.filename must be under 64 bytes, without NUL",
        ));
    }
    let mut filename = [0; FILENAME_LEN];
    filename[..filename_text.len()].copy_from_slice(&filename_text);
    let c_string = match t.remove("layout") {
        None => false,
        Some(l) => match string(&l, "semiglobal.layout")? {
            "c-string" => true,
            other => {
                return Err(FormError::at(
                    "semiglobal.layout",
                    format!("unknown semiglobal layout {other:?}"),
                ));
            }
        },
    };
    let padding = t
        .remove("padding")
        .map(|p| integer(&p, "semiglobal.padding", 0, 0xFFFF).map(|p| p as usize))
        .transpose()?;
    let trailing = match t.remove("trailing") {
        Some(h) => hex_value(&h, "semiglobal.trailing")?,
        None => Vec::new(),
    };
    if let Some(key) = t.keys().next() {
        return Err(FormError::at(
            &format!("semiglobal.{key}"),
            format!("semiglobal: unknown key `{key}`"),
        ));
    }
    let name = if c_string {
        if padding.is_some() || name.contains(&0) {
            return Err(FormError::new("a c-string semiglobal has no padding or NUL"));
        }
        GlobName::CString { name, trailing }
    } else {
        if !trailing.is_empty() || name.len() > 255 {
            return Err(FormError::new(
                "semiglobal: trailing needs layout = \"c-string\"; names are at most 255 bytes",
            ));
        }
        GlobName::Pascal {
            name,
            filler_len: padding.unwrap_or(0),
        }
    };
    Ok((instance, Glob { filename, name }.to_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plumb_resources::glob::FILLER;

    fn glob(filename: &str, name: GlobName) -> Vec<u8> {
        let mut f = [0; FILENAME_LEN];
        f[..filename.len()].copy_from_slice(filename.as_bytes());
        Glob { filename: f, name }.to_bytes()
    }

    #[test]
    fn the_three_layouts() {
        let usual = glob(
            FILENAME,
            GlobName::Pascal {
                name: b"LampGlobals".to_vec(),
                filler_len: 0,
            },
        );
        assert_eq!(to_value(1, &usual).unwrap(), "\"LampGlobals\"");

        let padded = glob(
            "Semi-global file",
            GlobName::Pascal {
                name: b"DoorGlobals".to_vec(),
                filler_len: 244,
            },
        );
        assert_eq!(padded.last(), Some(&FILLER));
        assert_eq!(
            to_value(0x80, &padded).unwrap(),
            "{ name = \"DoorGlobals\", instance = 0x80, filename = \"Semi-global file\", padding = 244 }"
        );

        let c = glob(
            "",
            GlobName::CString {
                name: b"CurtainGlobals".to_vec(),
                trailing: vec![],
            },
        );
        assert_eq!(
            to_value(0x80, &c).unwrap(),
            "{ name = \"CurtainGlobals\", instance = 0x80, filename = \"\", layout = \"c-string\" }"
        );
    }

    #[test]
    fn rejects_bad_values() {
        assert!(from_value(&Value::Integer(1)).is_err());
        let t: toml::Table = toml::from_str("v = { name = \"X\", layout = \"pascal\" }").unwrap();
        assert!(from_value(&t["v"]).is_err());
    }
}
