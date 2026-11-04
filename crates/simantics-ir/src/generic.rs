//! Generic Sims Call (`0x01`): what each numbered call reads and writes. Inputs and outputs
//! are in temps; the table comes from Maxis' call descriptions (PJSE's STR# `0x1F2`), not
//! from the handlers, except the yields, which are read from the handler
//! (`docs/research/primitives.md`). Calls missing from the table, and the few whose
//! description says nothing, are opaque: they may read and write every temp.

/// One call's temps, as bit masks (bit n = temp n).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Call {
    pub id: u8,
    pub reads: u8,
    /// Temps the description says the call returns values in; they are written only on some
    /// paths (a get, not a set), so they count as possible writes.
    pub writes: u8,
    pub stack_object: bool,
    pub yields: bool,
    /// The false exit answers a question ("is there a wall?") rather than reporting failure.
    pub result: bool,
}

const fn t(temps: &[u8]) -> u8 {
    let mut mask = 0;
    let mut i = 0;
    while i < temps.len() {
        mask |= 1 << temps[i];
        i += 1;
    }
    mask
}

const ALL: u8 = 0xFF;

const fn c(id: u8, reads: u8, writes: u8) -> Call {
    Call {
        id,
        reads,
        writes,
        stack_object: false,
        yields: false,
        result: false,
    }
}

impl Call {
    const fn stack(mut self) -> Self {
        self.stack_object = true;
        self
    }

    const fn yields(mut self) -> Self {
        self.yields = true;
        self
    }

    const fn result(mut self) -> Self {
        self.result = true;
        self
    }
}

pub fn call(id: u8) -> Option<&'static Call> {
    CALLS.iter().find(|c| c.id == id)
}

/// Calls that read locals 0–5 instead of temps: 0x67 (story mode missions).
pub const READS_LOCALS: u8 = 0x67;
/// Calls that run a tree: 0x43 runs "CT - Handle Pause Along Route" with temps 1–3.
pub const RUNS_TREE: u8 = 0x43;
/// 0x07 returned a new neighbour ID in the stack object; it is no longer implemented.
pub const WRITES_STACK_OBJECT: u8 = 0x07;

static CALLS: &[Call] = &[
    c(0x00, t(&[0, 1, 2, 3]), 0),
    c(0x01, 0, 0).stack(),
    c(0x02, 0, 0).stack(),
    c(0x03, 0, 0),
    c(0x04, t(&[0]), 0).stack().yields(),
    c(0x05, t(&[0]), 0),
    c(0x06, 0, 0).stack(),
    c(0x07, 0, 0).stack(),
    c(0x08, 0, 0),
    c(0x09, 0, 0),
    c(0x0A, 0, 0),
    c(0x0B, 0, 0),
    c(0x0C, 0, t(&[0])).stack(),
    c(0x0D, 0, 0).stack(),
    c(0x0E, t(&[0]), 0),
    c(0x0F, t(&[0]), 0),
    c(0x10, 0, 0),
    c(0x11, t(&[0]), 0),
    c(0x12, t(&[0]), 0).yields(),
    c(0x13, t(&[0]), 0),
    c(0x14, t(&[0]), 0),
    c(0x15, t(&[0, 1]), 0),
    c(0x16, t(&[0, 1]), 0),
    c(0x17, t(&[0, 1]), 0),
    c(0x18, t(&[0]), 0),
    c(0x19, t(&[0]), 0),
    c(0x1A, 0, 0),
    c(0x1B, 0, t(&[0])),
    c(0x1C, t(&[0, 2]), 0),
    c(0x1D, t(&[0]), 0).yields(),
    c(0x1E, t(&[0]), 0),
    c(0x1F, t(&[0, 1]), 0),
    c(0x20, t(&[0]), t(&[1])),
    c(0x21, 0, 0),
    c(0x22, t(&[0, 1]), t(&[2])),
    c(0x23, t(&[0]), t(&[1])),
    c(0x24, t(&[0]), t(&[1])),
    c(0x25, 0, 0),
    c(0x26, t(&[0]), 0),
    c(0x27, 0, 0),
    c(0x28, t(&[0]), 0),
    c(0x29, t(&[0]), 0),
    c(0x2A, 0, 0),
    // 0x2B "is it ok to idle here": no description.
    c(0x2C, t(&[0]), 0),
    c(0x2D, t(&[0]), 0).stack(),
    c(0x2E, t(&[0, 1, 3]), 0),
    c(0x2F, 0, 0),
    c(0x30, t(&[0]), t(&[1])),
    c(0x31, t(&[0]), 0).result(),
    c(0x32, t(&[0, 1, 2, 5]), t(&[3, 4])),
    c(0x33, t(&[0]), 0),
    c(0x34, t(&[0]), t(&[1])).result(),
    c(0x35, t(&[0, 1, 2, 3, 4]), 0).stack(),
    c(0x36, 0, 0),
    c(0x37, 0, 0),
    c(0x38, 0, 0),
    // 0x39, 0x3A (want and fear slot counts): no description.
    c(0x3B, 0, 0),
    c(0x3C, t(&[0, 1]), 0),
    c(0x3D, t(&[0, 1, 2]), 0),
    // Temp 4 scales the amount in percent (docs/research/r3-vm-runtime.md#values).
    c(0x3E, t(&[0, 1, 2, 3, 4]), t(&[2, 3])),
    c(0x3F, t(&[0]), 0),
    c(0x40, t(&[0, 1, 2, 3, 4, 5]), 0),
    c(0x41, 0, 0),
    c(0x42, 0, 0),
    c(0x43, t(&[0, 1, 2, 3]), 0),
    c(0x44, 0, 0).stack().result(),
    c(0x45, t(&[0]), 0),
    c(0x46, t(&[0, 1]), t(&[1, 2, 3])),
    c(0x47, t(&[0, 1, 2]), 0),
    c(0x48, t(&[0, 1, 2]), 0),
    c(0x49, t(&[0]), 0),
    c(0x4A, t(&[0]), t(&[1])),
    c(0x4B, t(&[0]), t(&[1])),
    c(0x4C, t(&[0, 1]), 0),
    c(0x4D, t(&[0]), 0),
    c(0x4E, t(&[0, 1, 2]), 0),
    c(0x4F, t(&[0]), 0),
    c(0x50, 0, 0),
    c(0x51, 0, 0),
    c(0x52, t(&[0, 1]), 0),
    // 0x53 "display splash screen": no description.
    c(0x54, t(&[0]), 0),
    c(0x55, 0, 0),
    c(0x56, t(&[0]), 0),
    c(0x57, t(&[0, 1]), 0),
    c(0x58, t(&[0, 1, 2, 3]), 0),
    c(0x59, t(&[0, 1, 2]), 0),
    c(0x5A, t(&[0, 1, 2]), 0),
    // Cheat-string calls: string, spacing and a parameter count, the parameters presumably
    // in the temps after.
    c(0x5B, ALL, 0),
    c(0x5C, t(&[0, 1]), t(&[2])),
    c(0x5D, t(&[0, 1, 2, 3]), 0),
    c(0x5E, 0, 0),
    c(0x5F, ALL, 0),
    c(0x60, t(&[0, 1]), 0),
    c(0x61, t(&[0, 1, 2]), 0),
    c(0x62, t(&[0]), 0),
    c(0x63, 0, t(&[0])),
    c(0x64, t(&[0]), 0),
    c(0x65, t(&[0, 1]), 0),
    c(0x66, t(&[0, 1]), 0),
    // Operation and arguments in locals 0–5; operation 8 answers through the false exit.
    c(0x67, 0, t(&[0])).result(),
    c(0x68, t(&[0, 1, 2]), 0),
    c(0x69, t(&[0, 1, 2, 3, 4, 5, 6]), 0),
    c(0x6A, t(&[0, 1]), 0),
    c(0x6B, t(&[0, 1, 2]), t(&[0, 1, 2, 3, 4])),
    c(0x6C, t(&[0, 1, 2]), t(&[1, 2])),
    c(0x6D, t(&[0]), t(&[1])),
    c(0x6E, t(&[0, 1]), 0),
    c(0x6F, t(&[0]), 0),
    c(0x70, t(&[0]), 0),
    c(0x71, t(&[0]), 0),
    c(0x72, t(&[0]), 0),
    c(0x73, t(&[0, 1, 2, 3]), 0),
    c(0x74, t(&[0, 1]), 0),
    c(0x75, t(&[0]), 0),
    c(0x76, t(&[0, 1, 2, 3, 4]), 0),
    c(0x77, t(&[0]), 0),
    c(0x78, t(&[0]), 0),
    c(0x79, ALL, 0),
    c(0x7A, ALL, 0),
    c(0x7B, ALL, 0),
    c(0x7C, ALL, 0),
    c(0x7D, ALL, 0),
    c(0x7E, t(&[0, 1]), 0),
    c(0x7F, t(&[0]), 0),
    c(0x80, 0, 0),
    c(0x81, 0, 0),
    c(0x82, t(&[0]), 0),
    c(0x83, t(&[0, 1, 2]), 0),
    c(0x84, t(&[0, 1, 2]), 0),
    c(0x85, t(&[0, 1]), 0),
    c(0x86, t(&[0]), t(&[1, 2])),
    c(0x87, 0, 0).result(),
    c(0x88, t(&[0]), 0),
    c(0x89, t(&[0]), 0),
    c(0x8A, t(&[0, 1, 2, 3, 4]), 0),
    c(0x8B, 0, 0).result(),
    c(0x8C, 0, 0).result(),
    c(0x8D, t(&[0, 1, 2]), t(&[1, 2])),
    c(0x8E, 0, t(&[0])),
    c(0x8F, t(&[0]), 0).result(),
    c(0x90, t(&[0]), 0),
    c(0x91, 0, 0),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_sorted_and_unique() {
        assert!(CALLS.windows(2).all(|w| w[0].id < w[1].id));
    }

    #[test]
    fn yields_match_the_handler() {
        let yielding: Vec<_> = CALLS.iter().filter(|c| c.yields).map(|c| c.id).collect();
        assert_eq!(yielding, [0x04, 0x12, 0x1D]);
    }
}
