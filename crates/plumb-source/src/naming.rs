//! File and folder names in a source tree.

use plumb_core::{ResourceKey, TypeId};
use plumb_resources::Objd;
use plumb_resources::bin::filename_text;

use crate::symbols::{GLOBAL_GROUP, PackageSymbols, Resources};
use crate::tree::LOCAL_GROUP;

const SLUG_LEN: usize = 48;

/// Instances below 0x10000 as 4 hex digits, others as 8.
pub fn instance_token(instance: u32) -> String {
    if instance <= 0xFFFF {
        format!("{instance:04X}")
    } else {
        format!("{instance:08X}")
    }
}

/// `<folder>/<dir>/<instance> <name>.<ext>`, without the name if it gives no slug.
pub fn text_file(folder: &str, dir: &str, instance: u32, name: &str, ext: &str) -> String {
    let instance = instance_token(instance);
    match slug(name) {
        s if s.is_empty() => format!("{folder}/{dir}/{instance}.{ext}"),
        s => format!("{folder}/{dir}/{instance} {s}.{ext}"),
    }
}

/// A resource's token in a file name: its instance, and its resource ID after a `-` when it
/// has one.
pub fn key_token(instance: u32, resource: u32) -> String {
    match resource {
        0 => instance_token(instance),
        r => format!("{instance:08X}-{r:08X}"),
    }
}

/// The instance and resource ID a file name starting with [`key_token`] gives.
pub fn parse_key_token(file: &str) -> Option<(u32, u32)> {
    let token = file.split([' ', '.']).next()?;
    let hex = |s: &str| {
        (matches!(s.len(), 4 | 8))
            .then(|| u32::from_str_radix(s, 16).ok())
            .flatten()
    };
    match token.split_once('-') {
        Some((i, r)) if r.len() == 8 => Some((hex(i)?, hex(r)?)),
        Some(_) => None,
        None => Some((hex(token)?, 0)),
    }
}

/// `<folder>/<dir>/<key token> <name>.<ext>`, without the name if it gives no slug.
pub fn keyed_file(folder: &str, dir: &str, key: ResourceKey, name: &str, ext: &str) -> String {
    let token = key_token(key.instance, key.resource);
    match slug(name) {
        s if s.is_empty() => format!("{folder}/{dir}/{token}.{ext}"),
        s => format!("{folder}/{dir}/{token} {s}.{ext}"),
    }
}

/// The folder a group unpacks into, and the name it was given for.
pub(crate) fn group_folder(
    resources: &dyn Resources,
    symbols: &PackageSymbols,
    group: u32,
    keys: &[ResourceKey],
) -> (String, Option<String>) {
    let mut objds: Vec<_> = keys.iter().filter(|k| k.type_id == TypeId::OBJD).collect();
    objds.sort_by_key(|k| (k.instance, k.resource));
    let named = |role: &str, name: Option<String>| {
        let folder = match name.as_deref().map(slug).filter(|s| !s.is_empty()) {
            Some(s) => format!("{role}/{s}"),
            None => format!("{role}/{}", group_token(group)),
        };
        (folder, name)
    };
    if let Some(first) = objds.first() {
        let name = resources
            .get(first)
            .and_then(|d| Objd::parse(&d).ok())
            .map(|o| filename_text(&o.filename));
        named("objects", name)
    } else if group == GLOBAL_GROUP {
        ("global".to_owned(), Some("Global".to_owned()))
    } else if let Some(name) = symbols.semiglobal_name(group) {
        named("semiglobals", Some(name.to_owned()))
    } else {
        (format!("other/{}", group_token(group)), None)
    }
}

pub(crate) fn group_token(group: u32) -> String {
    if group == LOCAL_GROUP {
        "local".to_owned()
    } else {
        format!("{group:08x}")
    }
}

pub fn group_toml(group: u32, name: Option<&str>, semiglobal: Option<&str>) -> String {
    let comment = match (group, name) {
        (LOCAL_GROUP, _) => "  # the package's own group".to_owned(),
        (_, Some(name)) => format!("  # {name}"),
        _ => String::new(),
    };
    let mut text = format!("group = 0x{group:08X}{comment}\n");
    if let Some(semiglobal) = semiglobal {
        text.push_str(&format!("semiglobal = {semiglobal}\n"));
    }
    text
}

/// `TYPE-INSTANCE[-RESOURCE].bin`, TYPE being the FourCC or, if that isn't a safe file name
/// (or `hex` is set), 8 hex digits.
pub fn raw_name(key: ResourceKey, hex: bool) -> String {
    let type_token = match key.type_id.as_fourcc() {
        Some(s) if !hex && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '#' || c == '_') => s,
        _ => format!("{:08X}", key.type_id.0),
    };
    let mut name = format!("{type_token}-{:08X}", key.instance);
    if key.resource != 0 {
        name += &format!("-{:08X}", key.resource);
    }
    name + ".bin"
}

pub(crate) fn parse_raw_name(file: &str, group: u32) -> Option<ResourceKey> {
    let stem = file.strip_suffix(".bin")?;
    let mut parts = stem.split('-');
    let type_token = parts.next()?;
    let type_id = match type_token.len() {
        4 => TypeId::fourcc(type_token.as_bytes().try_into().ok()?),
        8 => TypeId(u32::from_str_radix(type_token, 16).ok()?),
        _ => return None,
    };
    let hex8 = |s: &str| (s.len() == 8).then(|| u32::from_str_radix(s, 16).ok()).flatten();
    let instance = hex8(parts.next()?)?;
    let resource = match parts.next() {
        Some(r) => hex8(r)?,
        None => 0,
    };
    parts
        .next()
        .is_none()
        .then_some(ResourceKey::new(type_id, group, instance, resource))
}

/// Lowercase ASCII letters and digits, other runs replaced by `-`, at most [`SLUG_LEN`] long,
/// with `_` after a name Windows reserves ([`is_device_name`]).
pub fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
    }
    s.truncate(SLUG_LEN);
    let mut s = s.trim_end_matches('-').to_owned();
    // `_` can't occur in a slug otherwise, so the suffixed name is free.
    if is_device_name(&s) {
        s.push('_');
    }
    s
}

/// True if Windows reserves `name` for a device (`con`, `prn`, `aux`, `nul`, `com0`–`com9`,
/// `lpt0`–`lpt9`), in any case, with or without an extension.
pub fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(' ');
    let stem = stem.to_ascii_lowercase();
    match stem.as_bytes() {
        b"con" | b"prn" | b"aux" | b"nul" => true,
        [a, b, c, d] => matches!(&[*a, *b, *c], b"com" | b"lpt") && d.is_ascii_digit(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_names_round_trip() {
        let keys = [
            ResourceKey::new(TypeId::STR, 0xFFFF_FFFF, 0x12E, 0),
            ResourceKey::new(TypeId(0x7B1A_CFCD), 0x7F00_0001, 0xFF00_1234, 0x1C05_0000),
            ResourceKey::new(TypeId::fourcc(b"Li~Z"), 1, 2, 0),
        ];
        for key in keys {
            for hex in [false, true] {
                let name = raw_name(key, hex);
                assert_eq!(parse_raw_name(&name, key.group), Some(key), "{name}");
            }
        }
        assert_eq!(raw_name(keys[0], false), "STR#-0000012E.bin");
        assert_eq!(raw_name(keys[2], false), "4C697E5A-00000002.bin");
        assert_eq!(parse_raw_name("STR#-12E.bin", 0), None);
    }

    #[test]
    fn key_tokens_round_trip() {
        for (i, r) in [(0x12E, 0), (0x8000_0001, 0), (0x12E, 0x1C05_0000)] {
            let file = format!("{} name.txt", key_token(i, r));
            assert_eq!(parse_key_token(&file), Some((i, r)), "{file}");
        }
        assert_eq!(key_token(0x12E, 0x1C05_0000), "0000012E-1C050000");
        assert_eq!(parse_key_token("12E.txt"), None);
    }

    #[test]
    fn slugs() {
        assert_eq!(
            slug("Interaction - Gender Pref - Adjust Bi %"),
            "interaction-gender-pref-adjust-bi"
        );
        assert_eq!(slug("  --  "), "");
        assert!(slug(&"word ".repeat(20)).len() <= SLUG_LEN);
    }

    #[test]
    fn device_names_get_a_suffix() {
        for name in [
            "CON", "prn", "Aux", "nul", "COM1", "com9", "LPT1", "lpt9", "NUL.", " con ",
        ] {
            let s = slug(name);
            assert!(!is_device_name(&s), "{name} → {s}");
            assert!(s.ends_with('_'), "{name} → {s}");
        }
        assert_eq!(slug("Nul"), "nul_");
        assert_eq!(slug("com1"), "com1_");
        for name in ["nul", "NUL", "nul.txt", "Con.tar.gz", "com1.toml", "LPT9", "aux "] {
            assert!(is_device_name(name), "{name}");
        }
        for name in [
            "null",
            "console",
            "com",
            "com10",
            "lpt",
            "nul-lamp",
            "0001 nul.toml",
            "comx",
        ] {
            assert!(!is_device_name(name), "{name}");
            assert_eq!(slug(name), slug(name).trim_end_matches('_'), "{name}");
        }
        assert_eq!(
            text_file("objects/x", "bhav", 1, "aux", "sasm"),
            "objects/x/bhav/0001 aux_.sasm"
        );
    }
}
