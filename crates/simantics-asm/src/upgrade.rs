//! The game's conversion of older node versions. When a BHAV loads, the primitives with their
//! own operand class rewrite an older node's operands into the newest layout, in place; their
//! handlers never read the node version. Tables in `docs/research/primitives.md`
//! (node-version-dependent primitives).

use crate::operands::Operands;

/// Formats whose loader reads 8 operand bytes and skips the conversions done while reading
/// (those of 0x19, 0x24 and 0x32).
fn legacy(format: u16) -> bool {
    format < 0x8003
}

fn word(ops: &Operands, at: usize) -> u16 {
    u16::from_le_bytes([ops[at], ops[at + 1]])
}

fn set_word(ops: &mut Operands, at: usize, value: u16) {
    ops[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn owner(ops: &mut Operands, at: usize, owner: u8, value: u16) {
    ops[at] = owner;
    set_word(ops, at + 1, value);
}

/// Converts a primitive node's operands as the game does when loading, and returns the node
/// version the game then holds. Other opcodes are returned unchanged.
pub fn upgrade(opcode: u16, version: u8, format: u16, ops: &mut Operands) -> u8 {
    let v = version;
    match opcode {
        0x10 if v < 1 => {
            ops[12..16].fill(0);
            1
        }
        0x16 if v < 1 => {
            ops[10] = ops[8];
            ops[6..10].fill(0);
            1
        }
        0x19 if v < 1 && !legacy(format) => {
            ops[4] &= !0x08;
            1
        }
        0x1A if v < 1 => {
            relationship(ops);
            1
        }
        0x1F if v < 1 => {
            ops[8] &= !0x03;
            ops[9..13].fill(0);
            1
        }
        0x24 if v < 1 && !legacy(format) => {
            set_word(ops, 13, ops[2] as u16);
            ops[2] = 0;
            1
        }
        0x2D if v < 1 => {
            let (a, b, c) = (word(ops, 7), word(ops, 9), ops[11]);
            set_word(ops, 9, a);
            set_word(ops, 11, b);
            ops[13] = c;
            ops[5..9].fill(0);
            1
        }
        0x2E if v < 1 => {
            let slot = word(ops, 8);
            ops[6..10].fill(0);
            set_word(ops, 10, slot);
            1
        }
        0x32 if v < 4 && !legacy(format) => {
            if v < 1 {
                ops[3] &= !0x01;
            }
            if v < 2 {
                set_word(ops, 14, ops[4] as u16);
                ops[4] = 0;
            }
            if v < 3 {
                ops[3] &= !0x10;
            }
            ops[3] &= !0x20;
            4
        }
        0x33 if v < 2 => {
            if v < 1 {
                ops[0] = (ops[0] & 0x83) | ((ops[0] & 0x3C) << 1);
            }
            if ops[0] & 0x08 == 0 {
                ops[9] = 0x0C;
            }
            2
        }
        0x6B if v < 1 => {
            ops[11] = ops[12];
            ops[12] = 0;
            ops[13] = 0;
            1
        }
        0x6D if v < 3 => {
            if v < 1 {
                ops[13] &= !0x04;
            }
            if v < 2 {
                ops[13] &= !0x08;
            }
            ops[13] &= !0x10;
            3
        }
        0x6E if v < 1 => {
            // Halved toward zero, into both speeds.
            let speed = (word(ops, 4) as i16 / 2) as u8;
            ops[4] = speed;
            ops[5] = speed;
            if ops[0] & 0x08 != 0 {
                ops[15] |= 0x02;
            }
            1
        }
        0x71 if v < 1 => {
            ops[11] = ops[9];
            ops[7..11].fill(0);
            1
        }
        _ => version,
    }
}

/// The node version the game converts a primitive to, which is the one to write: 0 for
/// primitives without versioned layouts.
pub fn newest(opcode: u16) -> u8 {
    upgrade(opcode, 0, 0x8009, &mut [0; 16])
}

/// Relationship version 0 names a pair of objects; version 1 has explicit owners.
fn relationship(ops: &mut Operands) {
    const ME: (u8, u16) = (0x03, 0x0B);
    const MY_NEIGHBOR: (u8, u16) = (0x12, 0x1F);
    const STACK: (u8, u16) = (0x0A, 0);
    let old = *ops;
    let (flags, pair, local) = (old[2], old[1], old[3] as u16);
    // Bits 0–2 come from the old flags; the old pair byte's other bits stay.
    ops[1] = (pair & !0x07) | (flags & 0x07);
    let me = if ops[1] & 0x02 != 0 { MY_NEIGHBOR } else { ME };
    let (from, to) = match pair {
        0 => (me, STACK),
        1 => (STACK, me),
        2 => (STACK, (0x19, local)),
        3 => ((0x19, local), STACK),
        _ => {
            ops[1] &= !0x02;
            (ME, STACK)
        }
    };
    owner(ops, 2, from.0, from.1);
    owner(ops, 5, to.0, to.1);
    owner(ops, 8, old[4], word(&old, 6));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relationship_pairs_become_owners() {
        // var 3, stack object to the object in local 2, write, neighbor IDs.
        let mut ops = [0u8; 16];
        ops[..8].copy_from_slice(&[3, 2, 0x06, 2, 0x08, 0, 5, 0]);
        assert_eq!(upgrade(0x1A, 0, 0x8007, &mut ops), 1);
        assert_eq!(&ops[..11], &[3, 0x06, 0x0A, 0, 0, 0x19, 2, 0, 0x08, 5, 0]);
    }

    #[test]
    fn current_versions_and_other_opcodes_are_unchanged() {
        let ops = [0xA5u8; 16];
        for (opcode, version) in [(0x1F, 1), (0x32, 4), (0x6D, 3), (0x08, 0), (0x100, 0)] {
            let mut copy = ops;
            assert_eq!(upgrade(opcode, version, 0x8009, &mut copy), version);
            assert_eq!(copy, ops);
        }
    }

    #[test]
    fn legacy_formats_skip_the_conversions_made_while_reading() {
        let mut ops = [0u8; 16];
        ops[2] = 7;
        assert_eq!(upgrade(0x24, 0, 0x8002, &mut ops), 0);
        assert_eq!(ops[2], 7);
    }
}
