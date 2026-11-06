//! Generic Sims Call (`0x01`): what each numbered call reads and writes. Inputs and outputs
//! are in temps. The table starts from Maxis' call descriptions (PJSE's STR# `0x1F2`) and adds
//! what the UC handler's own code reads, writes and returns (`docs/research/primitives.md`,
//! "0x01 Generic Sims Call in the UC handler"); helpers it calls may read more. UC implements
//! calls 0x00–0x54 except [`UNIMPLEMENTED`]; the rest raise error 42. Calls whose description
//! says nothing and that the handler audit doesn't cover are opaque.

/// One call's temps, as bit masks (bit n = temp n).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Call {
    pub id: u8,
    pub reads: u8,
    /// Temps the description says the call returns values in; they are written only on some
    /// paths (a get, not a set), so they count as possible writes.
    pub writes: u8,
    /// Temps the handler writes whenever the call runs.
    pub always: u8,
    pub stack_object: bool,
    pub yields: bool,
    /// The false exit answers a question ("is there a wall?") rather than reporting failure.
    pub result: bool,
    /// The handler can return false.
    pub can_fail: bool,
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

const fn c(id: u8, reads: u8, writes: u8) -> Call {
    Call {
        id,
        reads,
        writes,
        always: 0,
        stack_object: false,
        yields: false,
        result: false,
        can_fail: false,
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
        self.can_fail = true;
        self
    }

    const fn fails(mut self) -> Self {
        self.can_fail = true;
        self
    }

    const fn always(mut self, temps: u8) -> Self {
        self.always |= temps;
        self
    }

    const fn reading(mut self, temps: u8) -> Self {
        self.reads |= temps;
        self
    }
}

pub fn call(id: u8) -> Option<&'static Call> {
    CALLS.iter().find(|c| c.id == id)
}

/// Calls below 0x55 that UC doesn't implement.
pub const UNIMPLEMENTED: [u8; 5] = [0x07, 0x08, 0x09, 0x0F, 0x10];

/// Whether UC implements a call; the others raise error 42.
pub fn implemented(id: u8) -> bool {
    id <= 0x54 && !UNIMPLEMENTED.contains(&id)
}

/// Calls that run a tree: 0x43 runs "CT - Handle Pause Along Route" with temps 1–3.
pub const RUNS_TREE: u8 = 0x43;

static CALLS: &[Call] = &[
    c(0x00, t(&[0, 1, 2, 3]), 0),
    // Centres the view as 0x03 does, without the stack object.
    c(0x01, 0, 0),
    c(0x02, 0, 0).stack(),
    c(0x03, 0, 0),
    c(0x04, t(&[0]), 0)
        .stack()
        .yields()
        .fails()
        .always(t(&[0]))
        .reading(t(&[1])),
    c(0x05, t(&[0]), 0).fails(),
    c(0x06, 0, 0).stack().fails(),
    c(0x0A, 0, 0),
    c(0x0B, 0, 0),
    c(0x0C, 0, t(&[0])).stack(),
    c(0x0D, 0, 0).stack(),
    c(0x0E, t(&[0]), 0),
    c(0x11, t(&[0]), 0).always(t(&[2])),
    c(0x12, t(&[0]), 0).yields(),
    c(0x13, t(&[0]), 0).always(t(&[2])),
    c(0x14, t(&[0]), 0).always(t(&[2])),
    c(0x15, t(&[0, 1]), 0),
    c(0x16, t(&[0, 1]), 0),
    c(0x17, t(&[0, 1]), 0),
    c(0x18, t(&[0]), 0),
    c(0x19, t(&[0]), 0),
    c(0x1A, 0, 0).always(t(&[2])).reading(t(&[0, 1])),
    c(0x1B, 0, t(&[0])),
    c(0x1C, t(&[0, 2]), 0).reading(t(&[1])),
    c(0x1D, t(&[0]), 0).yields().reading(t(&[1])),
    c(0x1E, t(&[0]), 0),
    c(0x1F, t(&[0, 1]), 0),
    c(0x20, t(&[0]), t(&[1])).reading(t(&[1, 2, 3])),
    c(0x21, 0, 0).stack(),
    c(0x22, t(&[0, 1]), t(&[2])),
    c(0x23, t(&[0]), t(&[1])),
    c(0x24, t(&[0]), t(&[1])),
    c(0x25, 0, 0),
    c(0x26, t(&[0]), 0),
    c(0x27, 0, 0).reading(t(&[0, 1, 2])),
    c(0x28, t(&[0]), 0),
    c(0x29, t(&[0]), 0).fails().stack(),
    c(0x2A, 0, 0).stack(),
    // "Is it ok to idle here", from the handler.
    c(0x2B, t(&[0]), 0).fails(),
    c(0x2C, t(&[0]), 0),
    c(0x2D, t(&[0]), 0).stack(),
    c(0x2E, t(&[0, 1, 3]), 0).fails().stack(),
    c(0x2F, 0, 0).fails(),
    c(0x30, t(&[0]), t(&[1])),
    c(0x31, t(&[0]), 0).result().stack(),
    c(0x32, t(&[0, 1, 2, 5]), t(&[3, 4])),
    c(0x33, t(&[0]), 0),
    c(0x34, t(&[0]), t(&[1])).result(),
    c(0x35, t(&[0, 1, 2, 3, 4]), 0).stack().fails(),
    c(0x36, 0, 0).reading(t(&[0])),
    c(0x37, 0, 0).reading(t(&[0])),
    c(0x38, 0, 0).reading(t(&[0])),
    // Want and fear slot counts, from the handler.
    c(0x39, t(&[0]), 0),
    c(0x3A, 0, 0).always(t(&[1, 2, 3])),
    c(0x3B, 0, 0).fails(),
    c(0x3C, t(&[0, 1]), 0).fails().reading(t(&[3])).stack(),
    c(0x3D, t(&[0, 1, 2]), 0).fails(),
    // Temp 4 scales the amount in percent (docs/research/r3-vm-runtime.md#values).
    c(0x3E, t(&[0, 1, 2, 3, 4]), t(&[2, 3])),
    c(0x3F, t(&[0]), 0),
    c(0x40, t(&[0, 1, 2, 3, 4, 5]), 0),
    c(0x41, 0, 0),
    c(0x42, 0, 0),
    c(0x43, t(&[0, 1, 2, 3]), 0).fails(),
    c(0x44, 0, 0).stack().result(),
    c(0x45, t(&[0]), 0).fails(),
    c(0x46, t(&[0, 1]), t(&[1, 2, 3])).fails().stack(),
    c(0x47, t(&[0, 1, 2]), 0).fails(),
    c(0x48, t(&[0, 1, 2]), 0),
    c(0x49, t(&[0]), 0),
    c(0x4A, t(&[0]), t(&[1])),
    c(0x4B, t(&[0]), t(&[1])),
    c(0x4C, t(&[0, 1]), 0).fails(),
    c(0x4D, t(&[0]), 0).fails(),
    c(0x4E, t(&[0, 1, 2]), 0).fails(),
    c(0x4F, t(&[0]), 0),
    c(0x50, 0, 0).always(t(&[2])).reading(t(&[0, 1])),
    c(0x51, 0, 0).fails().reading(t(&[0, 1, 2])),
    c(0x52, t(&[0, 1]), 0).fails().reading(t(&[1, 2, 3, 4, 5, 6, 7])),
    // "Display splash screen", from the handler.
    c(0x53, t(&[1, 2, 3, 4, 5, 6, 7]), 0).fails(),
    c(0x54, t(&[0]), 0).fails().reading(t(&[2, 3, 4, 5, 6, 7])),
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
