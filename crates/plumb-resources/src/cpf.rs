//! CPF property sets: the container of MMAT, GZPS, VERS and other catalog resources. See
//! `docs/formats/small-resources.md#cpf`.
//!
//! Only the binary layout is decoded; an XML property set (`<?xml …`) is kept as bytes.

use std::ops::Range;

use crate::bin::{Put, Reader, Result};

/// `E0 50 E7 CB` on disk.
pub const MAGIC: u32 = 0xCBE7_50E0;

pub const TYPE_STRING: u32 = 0x0B8B_EA18;
pub const TYPE_U32: u32 = 0xEB61_E4F7;
pub const TYPE_I32: u32 = 0x0C26_4712;
pub const TYPE_F32: u32 = 0xABC7_8708;
pub const TYPE_BOOL: u32 = 0xCBA9_08E1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cpf {
    Binary(PropertySet),
    /// An XML property set or anything else without the magic.
    Opaque(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertySet {
    pub version: u16,
    pub items: Vec<Property>,
    pub trailing: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    pub name: Vec<u8>,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    String(Vec<u8>),
    U32(u32),
    I32(i32),
    /// The bits, so every value round-trips.
    F32(u32),
    Bool(u8),
    /// Any other type code; SimPE reads four bytes for these.
    Other {
        type_code: u32,
        bytes: [u8; 4],
    },
}

impl Value {
    pub fn type_code(&self) -> u32 {
        match self {
            Self::String(_) => TYPE_STRING,
            Self::U32(_) => TYPE_U32,
            Self::I32(_) => TYPE_I32,
            Self::F32(_) => TYPE_F32,
            Self::Bool(_) => TYPE_BOOL,
            Self::Other { type_code, .. } => *type_code,
        }
    }
}

impl Cpf {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        if r.peek_rest().first_chunk() != Some(&MAGIC.to_le_bytes()) {
            return Ok(Self::Opaque(data.to_vec()));
        }
        r.u32()?;
        let version = r.u16()?;
        let count = r.u32()?;
        let mut items = Vec::with_capacity((count as usize).min(256));
        for _ in 0..count {
            let type_code = r.u32()?;
            let name_len = r.u32()? as usize;
            let name = r.bytes(name_len)?.to_vec();
            let value = match type_code {
                TYPE_STRING => {
                    let len = r.u32()? as usize;
                    Value::String(r.bytes(len)?.to_vec())
                }
                TYPE_U32 => Value::U32(r.u32()?),
                TYPE_I32 => Value::I32(r.i32()?),
                TYPE_F32 => Value::F32(r.u32()?),
                TYPE_BOOL => Value::Bool(r.u8()?),
                _ => Value::Other {
                    type_code,
                    bytes: r.array()?,
                },
            };
            items.push(Property { name, value });
        }
        Ok(Self::Binary(PropertySet {
            version,
            items,
            trailing: r.rest(),
        }))
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let set = match self {
            Self::Opaque(bytes) => return bytes.clone(),
            Self::Binary(set) => set,
        };
        let mut out = Vec::new();
        out.put_u32(MAGIC);
        out.put_u16(set.version);
        out.put_u32(set.items.len() as u32);
        for p in &set.items {
            out.put_u32(p.value.type_code());
            out.put_u32(p.name.len() as u32);
            out.extend_from_slice(&p.name);
            match &p.value {
                Value::String(s) => {
                    out.put_u32(s.len() as u32);
                    out.extend_from_slice(s);
                }
                Value::U32(v) | Value::F32(v) => out.put_u32(*v),
                Value::I32(v) => out.put_i32(*v),
                Value::Bool(b) => out.put_u8(*b),
                Value::Other { bytes, .. } => out.extend_from_slice(bytes),
            }
        }
        out.extend_from_slice(&set.trailing);
        out
    }

    /// Every property as text, in file order, from the binary or the XML form: its name, its type
    /// (`string`, `uint32`, `int32`, `float32`, `bool`, or the type code in hex) and its value.
    pub fn properties(&self) -> Vec<(String, &'static str, String)> {
        match self {
            Self::Binary(set) => set
                .items
                .iter()
                .map(|p| {
                    let (kind, value) = match &p.value {
                        Value::String(s) => ("string", String::from_utf8_lossy(s).into_owned()),
                        Value::U32(v) => ("uint32", v.to_string()),
                        Value::I32(v) => ("int32", v.to_string()),
                        Value::F32(v) => ("float32", f32::from_bits(*v).to_string()),
                        Value::Bool(b) => ("bool", (*b != 0).to_string()),
                        Value::Other { bytes, .. } => ("other", format!("{bytes:02X?}")),
                    };
                    (String::from_utf8_lossy(&p.name).into_owned(), kind, value)
                })
                .collect(),
            Self::Opaque(bytes) => xml_properties(bytes),
        }
    }

    /// The first property with this name.
    pub fn get(&self, name: &str) -> Option<&Value> {
        match self {
            Self::Binary(set) => set.items.iter().find(|p| p.name == name.as_bytes()).map(|p| &p.value),
            Self::Opaque(_) => None,
        }
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut Value> {
        match self {
            Self::Binary(set) => set
                .items
                .iter_mut()
                .find(|p| p.name == name.as_bytes())
                .map(|p| &mut p.value),
            Self::Opaque(_) => None,
        }
    }

    /// A 32-bit property, from the binary or the XML form.
    pub fn get_u32(&self, name: &str) -> Option<u32> {
        if let Self::Opaque(bytes) = self {
            let text = xml_value(bytes, name)?;
            return parse_xml_u32(std::str::from_utf8(text.get(bytes)).ok()?);
        }
        match self.get(name)? {
            Value::U32(v) => Some(*v),
            Value::I32(v) => Some(*v as u32),
            _ => None,
        }
    }

    /// A string property, from the binary or the XML form.
    pub fn get_text(&self, name: &str) -> Option<String> {
        if let Self::Opaque(bytes) = self {
            let text = xml_value(bytes, name)?;
            return Some(xml_unescape(&String::from_utf8_lossy(text.get(bytes))));
        }
        match self.get(name)? {
            Value::String(s) => Some(String::from_utf8_lossy(s).into_owned()),
            _ => None,
        }
    }

    /// A boolean property, from the binary or the XML form.
    pub fn get_bool(&self, name: &str) -> Option<bool> {
        if let Self::Opaque(bytes) = self {
            let text = xml_value(bytes, name)?;
            return match String::from_utf8_lossy(text.get(bytes)).trim() {
                "true" | "1" => Some(true),
                "false" | "0" => Some(false),
                _ => None,
            };
        }
        match self.get(name)? {
            Value::Bool(b) => Some(*b != 0),
            _ => None,
        }
    }

    /// Sets an existing 32-bit property; false if there is none. In the XML form the value is
    /// rewritten in decimal, as Maxis writes it.
    pub fn set_u32(&mut self, name: &str, value: u32) -> bool {
        if let Self::Opaque(bytes) = self {
            let Some(text) = xml_value(bytes, name) else {
                return false;
            };
            text.set(bytes, value.to_string().as_bytes());
            return true;
        }
        match self.get_mut(name) {
            Some(Value::U32(v)) => *v = value,
            Some(Value::I32(v)) => *v = value as i32,
            _ => return false,
        }
        true
    }
}

impl Cpf {
    /// Sets an existing string property; false if there is none. In the XML form the text is
    /// escaped.
    pub fn set_text(&mut self, name: &str, value: &str) -> bool {
        if let Self::Opaque(bytes) = self {
            let Some(text) = xml_value(bytes, name) else {
                return false;
            };
            let escaped = value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            text.set(bytes, escaped.as_bytes());
            return true;
        }
        match self.get_mut(name) {
            Some(Value::String(s)) => *s = value.as_bytes().to_vec(),
            _ => return false,
        }
        true
    }
}

/// Where the text of an XML property is.
enum XmlText {
    /// The byte range of the element's text.
    Content(Range<usize>),
    /// A self-closing element (`<AnyString key="name" … />`), whose text is empty: the range of
    /// its `/>` and of its element name.
    Empty { close: Range<usize>, element: Range<usize> },
}

impl XmlText {
    fn get<'a>(&self, bytes: &'a [u8]) -> &'a [u8] {
        match self {
            Self::Content(range) => &bytes[range.clone()],
            Self::Empty { .. } => &[],
        }
    }

    /// Replaces the element's text, giving a self-closing element a closing tag.
    fn set(&self, bytes: &mut Vec<u8>, text: &[u8]) {
        match self {
            Self::Content(range) => {
                bytes.splice(range.clone(), text.iter().copied());
            }
            Self::Empty { close, element } => {
                let mut replacement = vec![b'>'];
                replacement.extend_from_slice(text);
                replacement.extend_from_slice(b"</");
                replacement.extend_from_slice(&bytes[element.clone()]);
                replacement.push(b'>');
                bytes.splice(close.clone(), replacement);
            }
        }
    }
}

/// The text of the XML element `key="name"`.
fn xml_value(bytes: &[u8], name: &str) -> Option<XmlText> {
    let attr = format!("key=\"{name}\"");
    let at = bytes.windows(attr.len()).position(|w| w == attr.as_bytes())?;
    let tag_end = at + bytes[at..].iter().position(|&b| b == b'>')?;
    if bytes[tag_end - 1] == b'/' {
        let open = bytes[..at].iter().rposition(|&b| b == b'<')? + 1;
        let len = bytes[open..at]
            .iter()
            .position(|b| b.is_ascii_whitespace())
            .unwrap_or(at - open);
        return Some(XmlText::Empty {
            close: tag_end - 1..tag_end + 1,
            element: open..open + len,
        });
    }
    let start = tag_end + 1;
    let end = start + bytes[start..].iter().position(|&b| b == b'<')?;
    Some(XmlText::Content(start..end))
}

/// The `<AnyString key="…">` style elements of an XML property set.
fn xml_properties(bytes: &[u8]) -> Vec<(String, &'static str, String)> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    let mut rest = &*text;
    while let Some(at) = rest.find("<Any") {
        rest = &rest[at + 1..];
        let Some(tag_end) = rest.find('>') else { break };
        let tag = &rest[..tag_end];
        let element = tag
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default();
        let key = tag
            .split_once("key=\"")
            .and_then(|(_, r)| r.split_once('"'))
            .map(|(k, _)| xml_unescape(k));
        let kind = match element {
            "AnyString" => "string",
            "AnyUint32" => "uint32",
            "AnyInt32" => "int32",
            "AnyFloat32" => "float32",
            "AnyBoolean" => "bool",
            _ => "other",
        };
        let after = &rest[tag_end + 1..];
        let value = if tag.ends_with('/') {
            String::new()
        } else {
            xml_unescape(after.split('<').next().unwrap_or_default())
        };
        if let Some(key) = key {
            out.push((key, kind, value));
        }
        rest = after;
    }
    out
}

fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn parse_xml_u32(text: &str) -> Option<u32> {
    let t = text.trim();
    match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => t
            .parse::<u32>()
            .ok()
            .or_else(|| t.parse::<i32>().ok().map(|v| v as u32)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_value_type() {
        let cpf = Cpf::Binary(PropertySet {
            version: 2,
            items: vec![
                Property {
                    name: b"name".to_vec(),
                    value: Value::String(b"lamp_shade".to_vec()),
                },
                Property {
                    name: b"objectGUID".to_vec(),
                    value: Value::U32(0x2C7B_39C6),
                },
                Property {
                    name: b"i".to_vec(),
                    value: Value::I32(-1),
                },
                Property {
                    name: b"f".to_vec(),
                    value: Value::F32(0.5f32.to_bits()),
                },
                Property {
                    name: b"b".to_vec(),
                    value: Value::Bool(1),
                },
                Property {
                    name: b"x".to_vec(),
                    value: Value::Other {
                        type_code: 0x1234,
                        bytes: [1, 2, 3, 4],
                    },
                },
            ],
            trailing: vec![],
        });
        let bytes = cpf.to_bytes();
        assert_eq!(&bytes[..6], &[0xE0, 0x50, 0xE7, 0xCB, 0x02, 0x00]);
        let parsed = Cpf::parse(&bytes).unwrap();
        assert_eq!(parsed, cpf);
        assert_eq!(parsed.get_u32("objectGUID"), Some(0x2C7B_39C6));
    }

    #[test]
    fn reads_xml_strings_and_booleans() {
        let xml = b"<cGZPropertySetString>
  <AnyString key=\"name\" type=\"0x0b8bea18\">lamp &amp; shade</AnyString>
  <AnyBoolean key=\"defaultMaterial\" type=\"0xcba908e1\">true</AnyBoolean>
</cGZPropertySetString>";
        let cpf = Cpf::parse(xml).unwrap();
        assert_eq!(cpf.get_text("name").as_deref(), Some("lamp & shade"));
        assert_eq!(cpf.get_bool("defaultMaterial"), Some(true));
        assert_eq!(cpf.get_text("missing"), None);
    }

    #[test]
    fn reads_self_closing_xml_elements_as_empty() {
        let xml = b"<cGZPropertySetString>
  <AnyString key=\"name\" type=\"0x0b8bea18\" />
  <AnyBoolean key=\"flag\" type=\"0xcba908e1\"/>
  <AnyString key=\"after\" type=\"0x0b8bea18\">text</AnyString>
  <AnyUint32 key=\"empty\" type=\"0xeb61e4f7\"></AnyUint32>
</cGZPropertySetString>";
        let cpf = Cpf::parse(xml).unwrap();
        assert_eq!(cpf.get_text("name").as_deref(), Some(""));
        assert_eq!(cpf.get_bool("flag"), None);
        assert_eq!(cpf.get_u32("name"), None);
        assert_eq!(cpf.get_text("after").as_deref(), Some("text"));
        assert_eq!(cpf.get_text("empty").as_deref(), Some(""));
        assert_eq!(cpf.get_u32("empty"), None);
    }

    #[test]
    fn sets_self_closing_xml_elements() {
        let xml =
            b"<cGZPropertySetString>\n  <AnyUint32 key=\"objectGUID\" type=\"0xeb61e4f7\" />\n</cGZPropertySetString>";
        let mut cpf = Cpf::parse(xml).unwrap();
        assert!(cpf.set_u32("objectGUID", 7));
        assert_eq!(cpf.get_u32("objectGUID"), Some(7));
        assert_eq!(
            String::from_utf8(cpf.to_bytes()).unwrap(),
            "<cGZPropertySetString>\n  <AnyUint32 key=\"objectGUID\" type=\"0xeb61e4f7\" >7</AnyUint32>\n</cGZPropertySetString>"
        );
    }

    #[test]
    fn reads_xml_numbers_and_booleans_in_every_spelling() {
        let xml = b"<cGZPropertySetString>
  <AnyUint32 key=\"hex\" type=\"0xeb61e4f7\">0x1A</AnyUint32>
  <AnySint32 key=\"negative\" type=\"0x0c264712\"> -1 </AnySint32>
  <AnyBoolean key=\"one\" type=\"0xcba908e1\">1</AnyBoolean>
  <AnyBoolean key=\"no\" type=\"0xcba908e1\">false</AnyBoolean>
  <AnyBoolean key=\"odd\" type=\"0xcba908e1\">maybe</AnyBoolean>
</cGZPropertySetString>";
        let cpf = Cpf::parse(xml).unwrap();
        assert_eq!(cpf.get_u32("hex"), Some(0x1A));
        assert_eq!(cpf.get_u32("negative"), Some(u32::MAX));
        assert_eq!(cpf.get_bool("one"), Some(true));
        assert_eq!(cpf.get_bool("no"), Some(false));
        assert_eq!(cpf.get_bool("odd"), None);
        assert_eq!(cpf.get_bool("missing"), None);
    }

    #[test]
    fn keeps_xml_opaque() {
        let xml = b"<?xml version=\"1.0\"?><cGZPropertySetString/>".to_vec();
        let cpf = Cpf::parse(&xml).unwrap();
        assert!(matches!(cpf, Cpf::Opaque(_)));
        assert_eq!(cpf.to_bytes(), xml);
    }

    #[test]
    fn edits_guids_in_both_forms() {
        let xml = b"<cGZPropertySetString>\n  <AnyUint32 key=\"objectGUID\" type=\"0xeb61e4f7\">1311824700</AnyUint32>\n</cGZPropertySetString>";
        let mut cpf = Cpf::parse(xml).unwrap();
        assert_eq!(cpf.get_u32("objectGUID"), Some(1_311_824_700));
        assert!(cpf.set_u32("objectGUID", 0xB894_5590));
        assert_eq!(cpf.get_u32("objectGUID"), Some(0xB894_5590));
        assert!(
            String::from_utf8(cpf.to_bytes())
                .unwrap()
                .contains(">3096728976</AnyUint32>")
        );
        assert!(!cpf.set_u32("missing", 1));

        let xml = b"<cGZPropertySetString>\n  <AnyString key=\"family\" type=\"0x0b8bea18\">a</AnyString>\n  <AnyString key=\"name\" type=\"0x0b8bea18\" />\n</cGZPropertySetString>";
        let mut cpf = Cpf::parse(xml).unwrap();
        assert_eq!(
            cpf.properties(),
            [
                ("family".to_owned(), "string", "a".to_owned()),
                ("name".to_owned(), "string", String::new()),
            ]
        );
        assert!(cpf.set_text("family", "b<c"));
        assert!(cpf.set_text("name", "n"));
        assert_eq!(cpf.get_text("family").as_deref(), Some("b<c"));
        assert_eq!(cpf.get_text("name").as_deref(), Some("n"));

        let mut bin = Cpf::Binary(PropertySet {
            version: 2,
            items: vec![Property {
                name: b"objectGUID".to_vec(),
                value: Value::U32(1),
            }],
            trailing: vec![],
        });
        assert!(bin.set_u32("objectGUID", 2));
        assert!(!bin.set_text("objectGUID", "x"));
        assert_eq!(bin.get_u32("objectGUID"), Some(2));
    }
}
