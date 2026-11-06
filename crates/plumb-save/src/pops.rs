//! `POPS`, the genetics table: the NIDs whose `SDNA` the game reads on load
//! ([r6](../../../docs/research/r6-saves.md#pops-and-sdna)).

use plumb_resources::bin::{Error, Put, Reader, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pops {
    /// 1.
    pub version: u32,
    pub nids: Vec<u32>,
    pub tail: Vec<u8>,
}

impl Pops {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let version = r.u32()?;
        let n = r.u32()? as usize;
        if n > r.remaining() / 4 {
            return Err(Error::Invalid("POPS count past the end"));
        }
        let nids = (0..n).map(|_| r.u32()).collect::<Result<Vec<_>>>()?;
        Ok(Self {
            version,
            nids,
            tail: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + 4 * self.nids.len() + self.tail.len());
        out.put_u32(self.version);
        out.put_u32(self.nids.len() as u32);
        for &n in &self.nids {
            out.put_u32(n);
        }
        out.extend_from_slice(&self.tail);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let pops = Pops {
            version: 1,
            nids: vec![1, 2, 0x12],
            tail: vec![],
        };
        assert_eq!(Pops::parse(&pops.to_bytes()).unwrap(), pops);
    }
}
