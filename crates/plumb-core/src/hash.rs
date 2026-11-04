//! Name hashes the game uses to derive groups and instances. See
//! `docs/formats/resource-types.md#group-hash`.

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_groups() {
        assert_eq!(group_hash(b"Global"), 0x7FD4_6CD0);
        assert_eq!(group_hash(b"Behavior"), 0x7FE5_9FD0);
        assert_eq!(group_hash(b" behavior "), 0x7FE5_9FD0);
    }
}
