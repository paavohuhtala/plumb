//! BCON: a table of 16-bit constants. See `docs/formats/small-resources.md`.

use crate::bin::{Filename, Put, Reader, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bcon {
    pub filename: Filename,
    /// Bit 15 of the count word. Meaning unknown.
    pub flag: bool,
    pub values: Vec<i16>,
    pub trailing: Vec<u8>,
}

impl Bcon {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let filename = r.filename()?;
        let word = r.u16()?;
        let values = (0..word & 0x7FFF).map(|_| r.i16()).collect::<Result<_>>()?;
        Ok(Self {
            filename,
            flag: word & 0x8000 != 0,
            values,
            trailing: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.filename.to_vec();
        assert!(self.values.len() < 0x8000, "BCON holds at most 0x7FFF values");
        out.put_u16(self.values.len() as u16 | (self.flag as u16) << 15);
        for &v in &self.values {
            out.put_i16(v);
        }
        out.extend_from_slice(&self.trailing);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_with_flag() {
        let bcon = Bcon {
            filename: [0; 64],
            flag: true,
            values: vec![1, -2, 0x7FFF],
            trailing: vec![],
        };
        let bytes = bcon.to_bytes();
        assert_eq!(&bytes[64..66], &[0x03, 0x80]);
        assert_eq!(Bcon::parse(&bytes).unwrap(), bcon);
    }
}
