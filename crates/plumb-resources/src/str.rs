//! STR#, TTAs and CTSS string tables. See `docs/formats/str.md`.
//!
//! Strings are raw bytes: Maxis data mixes UTF-8 with legacy code pages, so decoding is left to
//! the caller and unedited strings are written back unchanged.

use crate::bin::{Error, Filename, Put, Reader, Result};

/// US English; formats without a language byte implicitly hold this language.
pub const DEFAULT_LANGUAGE: u8 = 1;

/// The languages Maxis data has real translations in. The other IDs hold filler copies
/// ([format notes](../../../docs/formats/str.md#language-codes)).
pub const TRANSLATED: [u8; 23] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 26, 28, 35,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StrFormat {
    /// `0xFFFD`: language byte, value and description per entry.
    LanguageCoded,
    /// `0xFFFE`: value and comment per entry.
    ValueComment,
    /// `0xFFFF`: value per entry.
    Plain,
    /// Byte `0x00` then a one-byte count: u8-length-prefixed values.
    Pascal,
    /// A format code this parser doesn't decode (e.g. `0xFFF6`). The body, starting with the
    /// format code, is kept in `trailing`.
    Opaque(u16),
}

impl StrFormat {
    pub fn code(self) -> u16 {
        match self {
            Self::LanguageCoded => 0xFFFD,
            Self::ValueComment => 0xFFFE,
            Self::Plain => 0xFFFF,
            Self::Pascal => 0x0000,
            Self::Opaque(code) => code,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrTable {
    pub filename: Filename,
    pub format: StrFormat,
    pub entries: Vec<StrEntry>,
    /// Bytes after the last entry (usually `0xA3` filler), or the whole body for
    /// [`StrFormat::Opaque`].
    pub trailing: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrEntry {
    pub language: u8,
    /// What the game shows.
    pub value: Vec<u8>,
    /// Usually a comment; some tables keep data here.
    pub description: Vec<u8>,
}

impl StrEntry {
    fn new(value: Vec<u8>, description: Vec<u8>) -> Self {
        Self {
            language: DEFAULT_LANGUAGE,
            value,
            description,
        }
    }
}

impl StrTable {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let filename = r.filename()?;
        let format = match r.peek_rest().first() {
            Some(0) => StrFormat::Pascal,
            _ => match r.peek_rest().first_chunk::<2>().map(|c| u16::from_le_bytes(*c)) {
                Some(0xFFFD) => StrFormat::LanguageCoded,
                Some(0xFFFE) => StrFormat::ValueComment,
                Some(0xFFFF) => StrFormat::Plain,
                Some(code) => StrFormat::Opaque(code),
                None => return Err(Error::Invalid("no format code")),
            },
        };
        let entries = match format {
            StrFormat::Opaque(_) => vec![],
            StrFormat::Pascal => {
                r.u8()?;
                let count = r.u8()?;
                (0..count)
                    .map(|_| Ok(StrEntry::new(r.pstring()?, vec![])))
                    .collect::<Result<_>>()?
            }
            _ => {
                r.u16()?;
                let count = r.u16()?;
                (0..count)
                    .map(|_| match format {
                        StrFormat::LanguageCoded => Ok(StrEntry {
                            language: r.u8()?,
                            value: r.cstring()?,
                            description: r.cstring()?,
                        }),
                        StrFormat::ValueComment => Ok(StrEntry::new(r.cstring()?, r.cstring()?)),
                        _ => Ok(StrEntry::new(r.cstring()?, vec![])),
                    })
                    .collect::<Result<_>>()?
            }
        };
        Ok(Self {
            filename,
            format,
            entries,
            trailing: r.rest(),
        })
    }

    /// Writes the fields the format stores; languages and descriptions it has no room for are
    /// dropped.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.filename.to_vec();
        match self.format {
            StrFormat::Opaque(_) => {}
            StrFormat::Pascal => {
                out.put_u8(0);
                out.put_u8(u8::try_from(self.entries.len()).expect("Pascal string table holds at most 255 entries"));
                for e in &self.entries {
                    out.put_pstring(&e.value);
                }
            }
            format => {
                out.put_u16(format.code());
                out.put_u16(u16::try_from(self.entries.len()).expect("string table holds at most 65535 entries"));
                for e in &self.entries {
                    if format == StrFormat::LanguageCoded {
                        out.put_u8(e.language);
                    }
                    out.put_cstring(&e.value);
                    if format != StrFormat::Plain {
                        out.put_cstring(&e.description);
                    }
                }
            }
        }
        out.extend_from_slice(&self.trailing);
        out
    }

    /// The entries of one language, in order; the position within this sequence is the string
    /// index the game uses.
    pub fn language(&self, language: u8) -> impl Iterator<Item = &StrEntry> {
        self.entries.iter().filter(move |e| e.language == language)
    }

    pub fn get(&self, language: u8, index: usize) -> Option<&StrEntry> {
        self.language(language).nth(index)
    }

    /// Like [`get`](Self::get), falling back to [`DEFAULT_LANGUAGE`] when the entry is missing
    /// or its value is blank, as SimPE and PJSE do.
    pub fn get_or_default(&self, language: u8, index: usize) -> Option<&StrEntry> {
        self.get(language, index)
            .filter(|e| !e.value.is_empty())
            .or_else(|| self.get(DEFAULT_LANGUAGE, index))
    }

    /// The table with only its US English strings, if it is language-coded and has some or no
    /// strings at all: the form of the [English-only tables](is_english_only_table).
    pub fn english_only(&self) -> Option<Self> {
        let has_english = self.entries.is_empty() || self.entries.iter().any(|e| e.language == DEFAULT_LANGUAGE);
        (self.format == StrFormat::LanguageCoded && has_english).then(|| Self {
            entries: self.language(DEFAULT_LANGUAGE).cloned().collect(),
            ..self.clone()
        })
    }
}

/// Whether the game reads this STR# instance only in US English when it's in an object's group:
/// the model, animation, effect, light and sound name tables, which name other resources. Their
/// other languages are often stale copies from the object they were cloned from. Career levels
/// (`0x93`) and "cannot place" messages (`0x98`) are text. See
/// `docs/formats/str.md#english-only-tables`.
pub fn is_english_only_table(instance: u32) -> bool {
    matches!(instance, 0x81..=0x92 | 0x94..=0x97 | 0x99..=0x9E | 0x190..=0x199)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(format: StrFormat, entries: Vec<StrEntry>) -> StrTable {
        StrTable {
            filename: [0; 64],
            format,
            entries,
            trailing: vec![0xA3; 3],
        }
    }

    fn entry(language: u8, value: &[u8], description: &[u8]) -> StrEntry {
        StrEntry {
            language,
            value: value.to_vec(),
            description: description.to_vec(),
        }
    }

    #[test]
    fn round_trips_each_format() {
        let cases = [
            table(
                StrFormat::LanguageCoded,
                vec![
                    entry(1, b"Sit", b""),
                    entry(1, b"Eat", b"x"),
                    entry(9, b"G\xe5 hit", b""),
                ],
            ),
            table(
                StrFormat::ValueComment,
                vec![entry(1, b"a", b"note"), entry(1, b"", b"")],
            ),
            table(StrFormat::Plain, vec![entry(1, b"a", b""), entry(1, b"b", b"")]),
            table(StrFormat::Pascal, vec![entry(1, b"one", b""), entry(1, b"", b"")]),
            table(StrFormat::Opaque(0xFFF6), vec![]),
        ];
        for t in cases {
            let mut t = t;
            if let StrFormat::Opaque(code) = t.format {
                t.trailing = code.to_le_bytes().into_iter().chain([1, 2, 3]).collect();
            }
            let bytes = t.to_bytes();
            assert_eq!(StrTable::parse(&bytes).unwrap(), t, "{:?}", t.format);
        }
    }

    #[test]
    fn indexes_per_language() {
        let t = table(
            StrFormat::LanguageCoded,
            vec![
                entry(1, b"a", b""),
                entry(1, b"b", b""),
                entry(3, b"", b""),
                entry(3, b"B", b""),
            ],
        );
        assert_eq!(t.get(3, 1).unwrap().value, b"B");
        assert_eq!(t.get_or_default(3, 0).unwrap().value, b"a");
        assert!(t.get(3, 2).is_none());
    }
}
