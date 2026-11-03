//! TOML text forms for the supporting resources. Each form turns a resource into TOML and back
//! into the identical bytes; a resource a form can't represent exactly stays raw.

pub mod str;

use std::fmt::Write as _;

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct FormError(pub String);

impl FormError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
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
    if digits.len() % 2 != 0 {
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
