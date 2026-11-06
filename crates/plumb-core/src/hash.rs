//! Name hashes the game uses to derive groups and instances (see
//! `docs/formats/resource-types.md#group-hash`), and the hex spelling of content hashes.

/// Lower-case hex digits, two per byte.
pub fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(2 * bytes.len());
    for &b in bytes {
        out.push(DIGITS[usize::from(b >> 4)] as char);
        out.push(DIGITS[usize::from(b & 0xF)] as char);
    }
    out
}

/// The `N` bytes that exactly `2 * N` hex digits of either case spell.
pub fn parse_hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let digits = s.as_bytes();
    if digits.len() != 2 * N {
        return None;
    }
    let nibble = |d: u8| char::from(d).to_digit(16).map(|v| v as u8);
    let mut out = [0; N];
    for (b, pair) in out.iter_mut().zip(digits.as_chunks::<2>().0) {
        *b = nibble(pair[0])? << 4 | nibble(pair[1])?;
    }
    Some(out)
}

/// OpenPGP CRC-24: polynomial 0x864CFB, initial value 0xB704CE, no reflection, no final XOR.
pub fn crc24(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xB7_04CE;
    for &b in bytes {
        crc ^= (b as u32) << 16;
        for _ in 0..8 {
            crc <<= 1;
            if crc & 0x100_0000 != 0 {
                crc ^= 0x186_4CFB;
            }
        }
    }
    crc & 0xFF_FFFF
}

fn normalize(name: &[u8]) -> Vec<u8> {
    name.trim_ascii().to_ascii_lowercase()
}

/// The group of a named resource set, e.g. a semi-global library.
pub fn group_hash(name: &[u8]) -> u32 {
    crc24(&normalize(name)) | 0x7F00_0000
}

pub fn instance_hash(name: &[u8]) -> u32 {
    crc24(&normalize(name)) | 0xFF00_0000
}

/// CRC-32/MPEG-2: polynomial 0x04C11DB7, initial value 0xFFFFFFFF, no reflection, no final
/// XOR. Scenegraph resource words and thumbnail instances use it.
pub fn crc32_mpeg2(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                crc << 1 ^ 0x04C1_1DB7
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// The resource word of a named resource: the CRC-32/MPEG-2 of the lower-cased name.
pub fn subtype_hash(name: &[u8]) -> u32 {
    crc32_mpeg2(&normalize(name))
}

/// The group a scenegraph name gives, before its `!` if it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameGroup {
    Group(u32),
    /// `*!name`: the group of the context the name is read in, such as a package's local group.
    Context,
}

/// The key the game gives a scenegraph resource name (`sgres_NameToKey`): the group from a
/// `group!` prefix (`0x1C0532FA` without one), the instance and resource word from the rest of
/// the lower-cased name, and the type from its suffix. See
/// `docs/formats/resource-types.md#scenegraph-names-to-keys`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameKey {
    /// `None` for a suffix the function doesn't know, which callers that know the type supply.
    pub type_id: Option<crate::TypeId>,
    pub group: NameGroup,
    pub instance: u32,
    pub resource: u32,
}

/// Names whose instance keeps only the low 24 bits, without the `0xFF` high byte.
const SHORT_INSTANCE: [&str; 14] = [
    "paintinghorizontallandscape_canvasback_txmt",
    "afhairmeg_black_txmt",
    "afhairmeg_blond_txmt",
    "ambodysuperchef_japanblack_reflected_txmt",
    "afhairhatfirefighter_kinky_red_txmt",
    "amhairpgskater_black_alpha3_txmt",
    "wall-wallpaperwcoffer-bump_txtr",
    "wall-wallpaperwcoffer-bump0_lifo",
    "wall-wallpaperwcoffer-bump1_lifo",
    "aftophalter-dots0_lifo",
    "aftophalter-dots1_lifo",
    "a-teach-see_anim",
    "o2a-counter-sandwich2tray-door-counter-animation_anim",
    "o-accessorytoolswrench-maintain-stop-lhand_anim",
];

/// The type a scenegraph name's suffix gives.
fn suffix_type(name: &str) -> Option<crate::TypeId> {
    use crate::TypeId;
    let (_, suffix) = name.rsplit_once('_')?;
    Some(match suffix {
        "scen" => TypeId(0x2523_2B11),
        "cres" => TypeId::CRES,
        "shpe" => TypeId::SHPE,
        "view" => TypeId(0xBCA7_6DDC),
        "gmnd" => TypeId::GMND,
        "gmdc" => TypeId::GMDC,
        "txmt" => TypeId::TXMT,
        "txtr" => TypeId::TXTR,
        "anim" => TypeId::ANIM,
        "ansc" => TypeId(0x4997_43E5),
        "lifo" => TypeId::LIFO,
        _ => return None,
    })
}

/// The key of the scenegraph resource named `name`.
pub fn scenegraph_key(name: &str) -> NameKey {
    let name = name.trim();
    let (group, rest) = match name.split_once('!') {
        None => (NameGroup::Group(crate::SCENEGRAPH_GROUP), name),
        Some((prefix, rest)) => {
            let group = if prefix.is_empty() {
                NameGroup::Group(crate::SCENEGRAPH_GROUP)
            } else if prefix == "*" {
                NameGroup::Context
            } else if let Some(number) = prefix.strip_prefix("##").or_else(|| prefix.strip_prefix('#')) {
                let digits = number.trim_start_matches("0x").trim_start_matches("0X");
                NameGroup::Group(u32::from_str_radix(digits, 16).unwrap_or(0))
            } else {
                NameGroup::Group(group_hash(prefix.as_bytes()))
            };
            (group, rest)
        }
    };
    let lower = rest.to_ascii_lowercase();
    let (instance, resource) = if lower.is_empty() {
        (0, 0)
    } else if SHORT_INSTANCE.contains(&lower.as_str()) {
        (crc24(lower.as_bytes()), crc32_mpeg2(lower.as_bytes()))
    } else {
        (crc24(lower.as_bytes()) | 0xFF00_0000, crc32_mpeg2(lower.as_bytes()))
    };
    NameKey {
        type_id: suffix_type(&lower),
        group,
        instance,
        resource,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_groups() {
        assert_eq!(group_hash(b"Global"), 0x7FD4_6CD0);
        assert_eq!(group_hash(b"Behavior"), 0x7FE5_9FD0);
        assert_eq!(group_hash(b" behavior "), 0x7FE5_9FD0);
        assert_eq!(subtype_hash(b"123456789"), 0x0376_E6E7);
        assert_eq!(crc32_mpeg2(b"123456789"), 0x0376_E6E7);
    }

    #[test]
    fn scenegraph_names() {
        let k = scenegraph_key("Floor-CarpetLeaves_TXTR");
        assert_eq!(k.type_id, Some(crate::TypeId::TXTR));
        assert_eq!(k.group, NameGroup::Group(crate::SCENEGRAPH_GROUP));
        assert_eq!(k.instance, crc24(b"floor-carpetleaves_txtr") | 0xFF00_0000);
        assert_eq!(k.resource, crc32_mpeg2(b"floor-carpetleaves_txtr"));
        assert_eq!(scenegraph_key("aftophalter-dots0_lifo").instance >> 24, 0);
        assert_eq!(scenegraph_key("*!foo_txmt").group, NameGroup::Context);
        assert_eq!(
            scenegraph_key("##0x7F123456!foo_txmt").group,
            NameGroup::Group(0x7F12_3456)
        );
        assert_eq!(scenegraph_key("Global!foo_txmt").group, NameGroup::Group(0x7FD4_6CD0));
        assert_eq!(scenegraph_key("!foo_lght").type_id, None);
        assert_eq!(scenegraph_key("x!").instance, 0);
    }

    #[test]
    fn hex_round_trips() {
        let bytes = [0x00, 0x0F, 0xA0, 0xFF];
        assert_eq!(to_hex(&bytes), "000fa0ff");
        assert_eq!(to_hex(&[]), "");
        assert_eq!(parse_hex::<4>("000fa0ff"), Some(bytes));
        assert_eq!(parse_hex::<4>("000FA0FF"), Some(bytes));
        assert_eq!(parse_hex::<0>(""), Some([]));
        let hash: [u8; 16] = std::array::from_fn(|i| (i * 17) as u8);
        assert_eq!(parse_hex::<16>(&to_hex(&hash)), Some(hash));
    }

    #[test]
    fn hex_rejects_bad_digits_and_lengths() {
        assert_eq!(parse_hex::<2>("abc"), None);
        assert_eq!(parse_hex::<2>("abcdef"), None);
        assert_eq!(parse_hex::<2>("abcg"), None);
        assert_eq!(parse_hex::<2>("+abc"), None);
        assert_eq!(parse_hex::<2>("ab c"), None);
        assert_eq!(parse_hex::<2>("äbc"), None); // four bytes
    }
}
