//! TOML text forms for the supporting resources. Each form turns a resource into TOML and back
//! into the identical bytes; a resource a form can't represent exactly stays raw.

pub mod bcon;
pub mod cpf;
pub mod fwav;
pub mod glob;
pub mod lighting;
pub mod objd;
pub mod objf;
pub mod slot;
pub mod str;
pub mod tprp;
pub mod ttab;
pub mod txmt;

use std::fmt::Write as _;

use plumb_resources::bin::{FILENAME_LEN, Filename};
use thiserror::Error;
use toml::{Table, Value};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct FormError {
    pub message: String,
    /// The key the problem is at, as a TOML path such as `interaction[2].flags`, when it has
    /// one.
    pub key: Option<String>,
}

impl FormError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            key: None,
        }
    }

    /// A problem at `key`, a TOML path; the `interaction[2]: ` prefixes forms put before
    /// messages are accepted too.
    pub fn at(key: &str, message: impl Into<String>) -> Self {
        let key = key.trim_end_matches([':', ' ', '.']).replace(": ", ".");
        Self {
            message: message.into(),
            key: (!key.is_empty()).then_some(key),
        }
    }
}

pub type Result<T> = std::result::Result<T, FormError>;

/// A TOML string literal: a basic string, or a multi-line one if the text has line breaks.
/// Every control character but the line feed is escaped, so a file whose line endings were
/// converted to CRLF reads back the same after [`normalize_newlines`].
pub fn quote(text: &str) -> String {
    let multiline = text.contains('\n');
    let mut s = String::from(if multiline { "\"\"\"\n" } else { "\"" });
    for c in text.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' if multiline => s.push('\n'),
            '\n' => s.push_str("\\n"),
            '\t' => s.push_str("\\t"),
            '\r' => s.push_str("\\r"),
            c if c.is_control() => write!(s, "\\u{:04X}", c as u32).unwrap(),
            c => s.push(c),
        }
    }
    s.push_str(if multiline { "\"\"\"" } else { "\"" });
    s
}

/// The forms write no raw carriage returns, so any in the file came from a line-ending
/// conversion.
pub fn normalize_newlines(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains('\r') {
        text.replace("\r\n", "\n").into()
    } else {
        text.into()
    }
}

/// Bytes as space-separated hex pairs.
pub fn hex(bytes: &[u8]) -> String {
    let pairs: Vec<_> = bytes.iter().map(|b| format!("{b:02X}")).collect();
    pairs.join(" ")
}

pub fn parse_hex(text: &str) -> Result<Vec<u8>> {
    let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !digits.len().is_multiple_of(2) {
        return Err(FormError::new(format!("odd number of hex digits in {text:?}")));
    }
    digits
        .chunks(2)
        .map(|pair| {
            std::str::from_utf8(pair)
                .ok()
                .and_then(|p| u8::from_str_radix(p, 16).ok())
                .ok_or_else(|| FormError::new(format!("not hex: {text:?}")))
        })
        .collect()
}

pub fn string<'v>(v: &'v Value, what: &str) -> Result<&'v str> {
    v.as_str()
        .ok_or_else(|| FormError::at(what, format!("{what} must be a string")))
}

pub fn array<'v>(v: &'v Value, what: &str) -> Result<&'v Vec<Value>> {
    v.as_array()
        .ok_or_else(|| FormError::at(what, format!("{what} must be an array")))
}

pub fn integer(v: &Value, what: &str, min: i64, max: i64) -> Result<i64> {
    v.as_integer()
        .filter(|i| (min..=max).contains(i))
        .ok_or_else(|| FormError::at(what, format!("{what} must be a number from {min} to {max}")))
}

/// The bytes a hex string `v` holds.
pub fn hex_value(v: &Value, what: &str) -> Result<Vec<u8>> {
    parse_hex(string(v, what)?).map_err(|e| FormError::at(what, e.message))
}

fn trim_zeros(b: &[u8]) -> &[u8] {
    &b[..b.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1)]
}

/// `key = "text"` if the bytes are UTF-8, else `key_hex = "…"`.
pub fn text_field(key: &str, bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => format!("{key} = {}", quote(text)),
        Err(_) => format!("{key}_hex = \"{}\"", hex(bytes)),
    }
}

/// Removes `key` or `key_hex` from `t`: the bytes, or `None` if neither is there.
pub fn take_text(t: &mut Table, key: &str) -> Result<Option<Vec<u8>>> {
    let hex_key = format!("{key}_hex");
    match (t.remove(key), t.remove(&hex_key)) {
        (Some(v), None) => Ok(Some(string(&v, key)?.as_bytes().to_vec())),
        (None, Some(h)) => Ok(Some(hex_value(&h, &hex_key)?)),
        (None, None) => Ok(None),
        (Some(_), Some(_)) => Err(FormError::at(&hex_key, format!("both {key} and {hex_key}"))),
    }
}

/// The fields of a 64-byte filename: `name` up to the first NUL (omitted when empty) and
/// `name_tail`, any non-zero bytes after it.
pub fn filename_fields(filename: &Filename) -> Vec<String> {
    let len = filename.iter().position(|&b| b == 0).unwrap_or(FILENAME_LEN);
    let (name, tail) = filename.split_at(len);
    let mut fields = Vec::new();
    if !name.is_empty() {
        fields.push(text_field("name", name));
    }
    let tail = trim_zeros(tail.get(1..).unwrap_or_default());
    if !tail.is_empty() {
        fields.push(format!("name_tail = \"{}\"", hex(tail)));
    }
    fields
}

/// Removes the [`filename_fields`] from `t` and rebuilds the filename.
pub fn take_filename(t: &mut Table) -> Result<Filename> {
    let name = take_text(t, "name")?.unwrap_or_default();
    let tail = match t.remove("name_tail") {
        Some(h) => hex_value(&h, "name_tail")?,
        None => Vec::new(),
    };
    let stored = if tail.is_empty() {
        name.len()
    } else {
        name.len() + 1 + tail.len()
    };
    if name.contains(&0) || stored > FILENAME_LEN {
        return Err(FormError::new(format!(
            "name and name_tail must fit {FILENAME_LEN} bytes without NUL"
        )));
    }
    let mut filename = [0; FILENAME_LEN];
    filename[..name.len()].copy_from_slice(&name);
    if !tail.is_empty() {
        filename[name.len() + 1..stored].copy_from_slice(&tail);
    }
    Ok(filename)
}

/// Fails on the first key left in `t`.
pub fn no_more_keys(t: &Table, at: &str) -> Result<()> {
    match t.keys().next() {
        Some(key) => Err(FormError::at(&format!("{at}{key}"), format!("{at}unknown key `{key}`"))),
        None => Ok(()),
    }
}
