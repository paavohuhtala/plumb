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

/// The resource word of a named resource: the standard CRC-32 of the lower-cased name.
pub fn subtype_hash(name: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in &normalize(name) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { crc >> 1 ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_groups() {
        assert_eq!(group_hash(b"Global"), 0x7FD4_6CD0);
        assert_eq!(group_hash(b"Behavior"), 0x7FE5_9FD0);
        assert_eq!(group_hash(b" behavior "), 0x7FE5_9FD0);
        assert_eq!(subtype_hash(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32_mpeg2(b"123456789"), 0x0376_E6E7);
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
