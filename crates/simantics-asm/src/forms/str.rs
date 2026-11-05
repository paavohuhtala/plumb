//! STR#, TTAs and CTSS string tables as TOML. The format is specified in
//! `docs/formats/source-tree.md#string-tables`.
//!
//! ```toml
//! name = "Dialog strings"
//!
//! en-us = [
//!     "Sit",                                  # 0
//!     { value = "Eat", description = "x" },   # 1
//! ]
//! fr = [
//!     "S'asseoir",                            # 0
//! ]
//! ```

use std::collections::BTreeMap;
use std::fmt::Write as _;

use encoding_rs::Encoding;
use plumb_resources::str::{DEFAULT_LANGUAGE, StrEntry, StrFormat, StrTable};
use toml::{Table, Value};

use super::{FormError, Result, array, filename_fields, hex, hex_value, quote, string, take_filename};

/// Language codes by ID; IDs PJSE only guesses at are written `lang-N`.
const LANGUAGES: &[(u8, &str)] = &[
    (1, "en-us"),
    (2, "en-gb"),
    (3, "fr"),
    (4, "de"),
    (5, "it"),
    (6, "es"),
    (7, "nl"),
    (8, "da"),
    (9, "sv"),
    (10, "no"),
    (11, "fi"),
    (12, "he"),
    (13, "ru"),
    (14, "pt"),
    (15, "ja"),
    (16, "pl"),
    (17, "zh-hans"),
    (18, "zh-hant"),
    (19, "th"),
    (20, "ko"),
    (21, "hi"),
    (22, "ar"),
    (23, "bg"),
    (25, "uk"),
    (26, "cs"),
    (27, "el"),
    (28, "hu"),
    (29, "is"),
    (30, "ro"),
    (35, "pt-br"),
];

/// A language's code (`en-us`, `fi`, …), or `lang-N` for IDs without one.
pub fn language_code(id: u8) -> String {
    match LANGUAGES.iter().find(|(i, _)| *i == id) {
        Some((_, code)) => (*code).to_owned(),
        None => format!("lang-{id}"),
    }
}

/// The language ID of a code from [`language_code`].
pub fn language_id(code: &str) -> Option<u8> {
    LANGUAGES
        .iter()
        .find(|(_, c)| *c == code)
        .map(|(i, _)| *i)
        .or_else(|| code.strip_prefix("lang-")?.parse().ok())
}

/// The legacy code page a language's non-UTF-8 strings are in.
fn legacy_encoding(language: u8) -> &'static Encoding {
    use encoding_rs::*;
    match language {
        12 => WINDOWS_1255,
        13 | 23 | 24 | 25 => WINDOWS_1251,
        15 => SHIFT_JIS,
        16 | 26 | 28 | 30 | 32 => WINDOWS_1250,
        17 => GBK,
        18 => BIG5,
        19 => WINDOWS_874,
        20 => EUC_KR,
        22 => WINDOWS_1256,
        27 => WINDOWS_1253,
        34 => WINDOWS_1254,
        _ => WINDOWS_1252,
    }
}

/// A string's text: UTF-8, or else the language's legacy code page; cut at the first NUL.
pub fn decode(bytes: &[u8], language: u8) -> String {
    let bytes = &bytes[..bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len())];
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => legacy_encoding(language)
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
    }
}

/// `bytes` as text in `encoding`, if it encodes back to the same bytes.
fn decode_exact(bytes: &[u8], encoding: &'static Encoding) -> Option<String> {
    let text = encoding
        .decode_without_bom_handling_and_without_replacement(bytes)?
        .into_owned();
    let (encoded, _, unmappable) = encoding.encode(&text);
    (!unmappable && *encoded == *bytes).then_some(text)
}

fn format_name(format: StrFormat) -> Option<&'static str> {
    match format {
        StrFormat::LanguageCoded => Some("language"),
        StrFormat::ValueComment => Some("value-comment"),
        StrFormat::Plain => Some("plain"),
        StrFormat::Pascal => Some("pascal"),
        StrFormat::Opaque(_) => None,
    }
}

/// The TOML form of a string table's bytes, or `None` if the table doesn't parse, has a format
/// the form doesn't cover, or wouldn't read back to the same bytes.
pub fn to_toml(data: &[u8]) -> Option<String> {
    let table = StrTable::parse(data).ok()?;
    let format = format_name(table.format)?;
    let mut o = String::new();

    for field in filename_fields(&table.filename) {
        writeln!(o, "{field}").unwrap();
    }
    if table.format != StrFormat::LanguageCoded {
        writeln!(o, "format = \"{format}\"").unwrap();
    }
    if !table.trailing.is_empty() {
        writeln!(o, "trailing = \"{}\"", hex(&table.trailing)).unwrap();
    }

    // One array per language when the entries are grouped by ascending language, which is
    // nearly always; otherwise one array in stored order.
    let runs: Vec<_> = table.entries.chunk_by(|a, b| a.language == b.language).collect();
    let ascending = runs.iter().map(|r| r[0].language).is_sorted_by(|a, b| a < b);
    if ascending {
        // The list most languages share, written once as `all`.
        let same = |a: &[StrEntry], b: &[StrEntry]| {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(x, y)| x.value == y.value && x.description == y.description)
        };
        let shared = runs
            .iter()
            .map(|r| (runs.iter().filter(|o| same(o, r)).count(), *r))
            .rev()
            .max_by_key(|(n, _)| *n)
            .filter(|(n, _)| *n >= 2)
            .map(|(_, r)| r);
        if let Some(shared) = shared {
            let languages: Vec<u8> = runs.iter().map(|r| r[0].language).collect();
            if languages != EVERY_LANGUAGE.collect::<Vec<_>>() {
                let codes: Vec<_> = languages.iter().map(|&l| quote(&language_code(l))).collect();
                writeln!(o, "languages = [{}]", codes.join(", ")).unwrap();
            }
            write_list(&mut o, "all", shared);
        }
        for run in runs.iter().filter(|r| shared.is_none_or(|s| !same(r, s))) {
            write_list(&mut o, &language_code(run[0].language), run);
        }
    } else {
        o.push_str("\nentries = [\n");
        for e in &table.entries {
            writeln!(o, "    {},", entry(e, true)).unwrap();
        }
        o.push_str("]\n");
    }

    (from_toml(&o).ok()? == data).then_some(o)
}

/// The languages a table with `all` has when it doesn't say: IDs 1–44, every language Maxis
/// tables commonly carry.
const EVERY_LANGUAGE: std::ops::RangeInclusive<u8> = 1..=44;

fn write_list(o: &mut String, key: &str, entries: &[StrEntry]) {
    writeln!(o, "\n{key} = [").unwrap();
    for (i, e) in entries.iter().enumerate() {
        writeln!(o, "    {},  # {i}", entry(e, false)).unwrap();
    }
    o.push_str("]\n");
}

fn entry(e: &StrEntry, with_language: bool) -> String {
    let mut fields = Vec::new();
    if with_language {
        fields.push(format!("language = \"{}\"", language_code(e.language)));
    }
    let utf8 = |b: &[u8]| std::str::from_utf8(b).ok().map(str::to_owned);
    let both = |enc: &'static Encoding| Some((decode_exact(&e.value, enc)?, decode_exact(&e.description, enc)?));
    let legacy = legacy_encoding(e.language);
    let (value, description, encoding) = match (utf8(&e.value), utf8(&e.description)) {
        (Some(v), Some(d)) => (Some(v), Some(d), None),
        _ => match both(legacy) {
            Some((v, d)) => (Some(v), Some(d), Some(legacy)),
            None => (utf8(&e.value), utf8(&e.description), None),
        },
    };
    let simple = !with_language && encoding.is_none() && e.description.is_empty();
    match (value, simple) {
        (Some(v), true) => return quote(&v),
        (Some(v), false) => fields.push(format!("value = {}", quote(&v))),
        (None, _) => fields.push(format!("value_hex = \"{}\"", hex(&e.value))),
    }
    if !e.description.is_empty() {
        match description {
            Some(d) => fields.push(format!("description = {}", quote(&d))),
            None => fields.push(format!("description_hex = \"{}\"", hex(&e.description))),
        }
    }
    if let Some(enc) = encoding {
        fields.push(format!("encoding = \"{}\"", enc.name().to_ascii_lowercase()));
    }
    format!("{{ {} }}", fields.join(", "))
}

/// Reads the TOML form back into the table's bytes.
pub fn from_toml(text: &str) -> Result<Vec<u8>> {
    let table: Table = toml::from_str(&super::normalize_newlines(text)).map_err(|e| FormError::new(e.to_string()))?;
    from_table(table)
}

/// Like [`from_toml`], from parsed TOML.
pub fn from_table(mut t: Table) -> Result<Vec<u8>> {
    let filename = take_filename(&mut t)?;

    let format = match t.remove("format") {
        None => StrFormat::LanguageCoded,
        Some(f) => match string(&f, "format")? {
            "language" => StrFormat::LanguageCoded,
            "value-comment" => StrFormat::ValueComment,
            "plain" => StrFormat::Plain,
            "pascal" => StrFormat::Pascal,
            other => return Err(FormError::at("format", format!("unknown format {other:?}"))),
        },
    };
    let trailing = match t.remove("trailing") {
        Some(h) => hex_value(&h, "trailing")?,
        None => Vec::new(),
    };

    let mut entries = Vec::new();
    if let Some(list) = t.remove("entries") {
        if !t.is_empty() {
            return Err(FormError::at(
                "entries",
                "`entries` can't be combined with per-language arrays",
            ));
        }
        for (i, item) in array(&list, "entries")?.iter().enumerate() {
            entries.push(parse_entry(item, None, &format!("entries[{i}]"))?);
        }
    } else {
        let all = t.remove("all");
        let listed = match t.remove("languages") {
            Some(_) if all.is_none() => return Err(FormError::at("languages", "`languages` needs `all`")),
            Some(list) => array(&list, "languages")?
                .iter()
                .map(|v| {
                    let code = string(v, "languages")?;
                    language_id(code).ok_or_else(|| FormError::at("languages", format!("unknown language {code:?}")))
                })
                .collect::<Result<Vec<_>>>()?,
            None => EVERY_LANGUAGE.collect(),
        };
        let mut languages = BTreeMap::new();
        for (key, value) in t {
            let id =
                language_id(&key).ok_or_else(|| FormError::at(&key, format!("unknown key or language `{key}`")))?;
            languages.insert(id, (key, value));
        }
        if let Some(all) = &all {
            for id in listed {
                languages.entry(id).or_insert_with(|| ("all".to_owned(), all.clone()));
            }
        }
        for (id, (key, list)) in languages {
            for (i, item) in array(&list, &key)?.iter().enumerate() {
                entries.push(parse_entry(item, Some(id), &format!("{key}[{i}]"))?);
            }
        }
    }

    check(format, &entries)?;
    Ok(StrTable {
        filename,
        format,
        entries,
        trailing,
    }
    .to_bytes())
}

fn parse_entry(item: &Value, language: Option<u8>, at: &str) -> Result<StrEntry> {
    let err = |m: &str| FormError::at(at, format!("{at}: {m}"));
    if let (Value::String(s), Some(language)) = (item, language) {
        return Ok(StrEntry {
            language,
            value: s.as_bytes().to_vec(),
            description: Vec::new(),
        });
    }
    let mut t = item
        .as_table()
        .ok_or_else(|| err("must be a string or a table"))?
        .clone();
    let language = match (t.remove("language"), language) {
        (Some(l), None) => {
            let code = string(&l, at)?;
            language_id(code).ok_or_else(|| err(&format!("unknown language {code:?}")))?
        }
        (None, Some(l)) => l,
        (Some(_), Some(_)) => return Err(err("`language` is given by the array")),
        (None, None) => return Err(err("needs `language`")),
    };
    let encoding = match t.remove("encoding") {
        Some(e) => {
            let label = string(&e, at)?;
            Some(Encoding::for_label(label.as_bytes()).ok_or_else(|| err(&format!("unknown encoding {label:?}")))?)
        }
        None => None,
    };
    let mut text = |field: &str| -> Result<Vec<u8>> {
        let hex_field = format!("{field}_hex");
        match (t.remove(field), t.remove(&hex_field)) {
            (Some(v), None) => {
                let s = string(&v, at)?;
                Ok(match encoding {
                    Some(enc) => {
                        let (bytes, _, unmappable) = enc.encode(s);
                        if unmappable {
                            return Err(err(&format!("{field} has characters {} can't encode", enc.name())));
                        }
                        bytes.into_owned()
                    }
                    None => s.as_bytes().to_vec(),
                })
            }
            (None, Some(h)) => hex_value(&h, at),
            (None, None) => Ok(Vec::new()),
            (Some(_), Some(_)) => Err(err(&format!("both {field} and {hex_field}"))),
        }
    };
    let value = text("value")?;
    let description = text("description")?;
    if let Some(key) = t.keys().next() {
        return Err(err(&format!("unknown key `{key}`")));
    }
    Ok(StrEntry {
        language,
        value,
        description,
    })
}

/// What the format can store.
fn check(format: StrFormat, entries: &[StrEntry]) -> Result<()> {
    let (max_entries, max_len, nul_ok) = match format {
        StrFormat::Pascal => (255, 255, true),
        _ => (65535, usize::MAX, false),
    };
    if entries.len() > max_entries {
        return Err(FormError::new(format!(
            "the format holds at most {max_entries} strings"
        )));
    }
    for e in entries {
        if format != StrFormat::LanguageCoded && e.language != DEFAULT_LANGUAGE {
            return Err(FormError::new(format!(
                "format {:?} holds only en-us strings",
                format_name(format).unwrap()
            )));
        }
        if matches!(format, StrFormat::Plain | StrFormat::Pascal) && !e.description.is_empty() {
            return Err(FormError::new(format!(
                "format {:?} has no descriptions",
                format_name(format).unwrap()
            )));
        }
        if e.value.len() > max_len {
            return Err(FormError::new(format!("strings are at most {max_len} bytes")));
        }
        if !nul_ok && (e.value.contains(&0) || e.description.contains(&0)) {
            return Err(FormError::new("strings can't contain NUL"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(format: StrFormat, entries: &[(u8, &[u8], &[u8])], trailing: &[u8]) -> Vec<u8> {
        let mut filename = [0; plumb_resources::bin::FILENAME_LEN];
        filename[..7].copy_from_slice(b"Dialogs");
        StrTable {
            filename,
            format,
            entries: entries
                .iter()
                .map(|&(language, value, description)| StrEntry {
                    language,
                    value: value.to_vec(),
                    description: description.to_vec(),
                })
                .collect(),
            trailing: trailing.to_vec(),
        }
        .to_bytes()
    }

    #[test]
    fn grouped_languages() {
        let data = bytes(
            StrFormat::LanguageCoded,
            &[
                (1, b"Sit", b""),
                (1, b"Eat", b"note \"quoted\""),
                (1, b"line one\nline two", b""),
                (9, b"G\xe5 hit", b""),
                (44, b"x", b""),
            ],
            &[0xA3; 3],
        );
        let text = to_toml(&data).unwrap();
        assert_eq!(
            text,
            "name = \"Dialogs\"\ntrailing = \"A3 A3 A3\"\n\n\
             en-us = [\n    \"Sit\",  # 0\n    { value = \"Eat\", description = \"note \\\"quoted\\\"\" },  # 1\n    \"\"\"\nline one\nline two\"\"\",  # 2\n]\n\n\
             sv = [\n    { value = \"Gå hit\", encoding = \"windows-1252\" },  # 0\n]\n\n\
             lang-44 = [\n    \"x\",  # 0\n]\n"
        );
        assert_eq!(from_toml(&text.replace('\n', "\r\n")).unwrap(), data);
    }

    #[test]
    fn shared_list_written_once() {
        let mut entries: Vec<(u8, &[u8], &[u8])> = Vec::new();
        for language in 1..=44 {
            match language {
                1 => entries.extend([(1, b"lamp_lit".as_slice(), b"".as_slice()), (1, b"lamp_unlit", b"")]),
                _ => entries.push((language, b"Flamingo", b"")),
            }
        }
        let data = bytes(StrFormat::LanguageCoded, &entries, &[]);
        let text = to_toml(&data).unwrap();
        assert_eq!(
            text,
            "name = \"Dialogs\"\n\n\
             all = [\n    \"Flamingo\",  # 0\n]\n\n\
             en-us = [\n    \"lamp_lit\",  # 0\n    \"lamp_unlit\",  # 1\n]\n"
        );

        // Fewer languages than every one: they are listed.
        let data = bytes(
            StrFormat::LanguageCoded,
            &[(1, b"a", b""), (3, b"a", b""), (4, b"b", b""), (9, b"a", b"")],
            &[],
        );
        let text = to_toml(&data).unwrap();
        assert!(
            text.starts_with("name = \"Dialogs\"\nlanguages = [\"en-us\", \"fr\", \"de\", \"sv\"]\n\nall = ["),
            "{text}"
        );
        assert!(text.contains("\nde = [") && !text.contains("\nen-us = ["), "{text}");

        // A language with its own list needn't be in `languages`.
        assert_eq!(
            from_toml("name = \"Dialogs\"\nlanguages = [\"en-us\", \"sv\"]\nall = [\"a\"]\nde = [\"b\"]").unwrap(),
            data_without_fr()
        );
        assert!(from_toml("languages = [\"en-us\"]\nen-us = [\"a\"]").is_err());
    }

    fn data_without_fr() -> Vec<u8> {
        bytes(
            StrFormat::LanguageCoded,
            &[(1, b"a", b""), (4, b"b", b""), (9, b"a", b"")],
            &[],
        )
    }

    #[test]
    fn interleaved_languages_keep_their_order() {
        let data = bytes(
            StrFormat::LanguageCoded,
            &[(1, b"a", b""), (3, b"b", b""), (1, b"c", b"")],
            &[],
        );
        let text = to_toml(&data).unwrap();
        assert!(text.contains("entries = ["), "{text}");
        assert!(text.contains("{ language = \"fr\", value = \"b\" }"), "{text}");
    }

    #[test]
    fn other_formats_and_raw_bytes() {
        for data in [
            bytes(StrFormat::ValueComment, &[(1, b"a", b"\x85 note")], &[]),
            bytes(StrFormat::Plain, &[(1, b"a", b""), (1, b"", b"")], &[]),
            bytes(StrFormat::Pascal, &[(1, b"one", b"")], &[]),
            bytes(StrFormat::LanguageCoded, &[(15, b"\x82\xa0", b"\xff")], &[]),
        ] {
            let text = to_toml(&data).unwrap();
            assert_eq!(from_toml(&text).unwrap(), data, "{text}");
        }
    }

    #[test]
    fn rejects_what_the_format_cant_store() {
        assert!(from_toml("format = \"plain\"\nfr = [\"x\"]").is_err());
        assert!(from_toml("en-us = [{ value = \"x\", colour = 1 }]").is_err());
        assert!(from_toml("klingon = [\"x\"]").is_err());
    }
}
