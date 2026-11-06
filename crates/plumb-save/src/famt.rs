//! `FAMT`, the family ties of every sim in the neighbourhood, keyed by NID (**SimPE**
//! `FamilyTiesWrapper.cs`).

use plumb_resources::bin::{Error, Put, Reader, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Famt {
    /// 1.
    pub version: u32,
    pub sims: Vec<SimTies>,
    pub tail: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimTies {
    pub nid: u16,
    /// 1 in every resource seen; SimPE calls it the block delimiter.
    pub delimiter: i32,
    pub ties: Vec<Tie>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tie {
    /// What the other sim is to this one ([`tie_name`]).
    pub kind: u32,
    pub nid: u16,
}

/// The name of a tie kind: what the other sim is to this one (**SimPE** `FamilyTieTypes`).
/// SimPE calls 0 *my mother is* and 1 *my father is*, but in the base-game template 23 of 30
/// ties of kind 0 name a male sim (**Seen**), so both read as *parent*.
pub fn tie_name(kind: u32) -> Option<&'static str> {
    Some(match kind {
        0 | 1 => "parent",
        2 => "spouse",
        3 => "sibling",
        4 => "child",
        _ => return None,
    })
}

impl Famt {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let version = r.u32()?;
        if version != 1 {
            return Err(Error::Invalid("FAMT version other than 1"));
        }
        let count = r.count_i32()?;
        let mut sims = Vec::with_capacity(count.min(4096));
        for _ in 0..count {
            let nid = r.u16()?;
            let delimiter = r.i32()?;
            let n = r.count_i32()?;
            if n > r.remaining() / 6 {
                return Err(Error::Invalid("FAMT tie count past the end"));
            }
            let mut ties = Vec::with_capacity(n);
            for _ in 0..n {
                ties.push(Tie {
                    kind: r.u32()?,
                    nid: r.u16()?,
                });
            }
            sims.push(SimTies { nid, delimiter, ties });
        }
        Ok(Self {
            version,
            sims,
            tail: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.put_u32(self.version);
        out.put_i32(self.sims.len() as i32);
        for sim in &self.sims {
            out.put_u16(sim.nid);
            out.put_i32(sim.delimiter);
            out.put_i32(sim.ties.len() as i32);
            for tie in &sim.ties {
                out.put_u32(tie.kind);
                out.put_u16(tie.nid);
            }
        }
        out.extend_from_slice(&self.tail);
        out
    }

    /// The ties of `nid`.
    pub fn ties_of(&self, nid: u16) -> &[Tie] {
        self.sims.iter().find(|s| s.nid == nid).map_or(&[], |s| &s.ties)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let famt = Famt {
            version: 1,
            sims: vec![
                SimTies {
                    nid: 1,
                    delimiter: 1,
                    ties: vec![Tie { kind: 2, nid: 2 }, Tie { kind: 4, nid: 3 }],
                },
                SimTies {
                    nid: 3,
                    delimiter: 1,
                    ties: vec![Tie { kind: 1, nid: 1 }],
                },
            ],
            tail: vec![],
        };
        let bytes = famt.to_bytes();
        assert_eq!(Famt::parse(&bytes).unwrap(), famt);
        assert_eq!(famt.ties_of(3), [Tie { kind: 1, nid: 1 }]);
        assert!(famt.ties_of(9).is_empty());
    }
}
