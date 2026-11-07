//! Little-endian reading and writing shared by the resource parsers.

use thiserror::Error;

/// Every coding resource except VERS starts with a 64-byte NUL-padded display name. Bytes after
/// the first NUL are kept so that names round-trip exactly.
pub type Filename = [u8; FILENAME_LEN];
pub const FILENAME_LEN: usize = 64;

/// The filename up to the first NUL, decoded as Latin-1.
pub fn filename_text(filename: &Filename) -> String {
    filename.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect()
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error("needs {wanted} bytes at offset {offset:#X}, resource has {len}")]
    Truncated { offset: usize, wanted: usize, len: usize },
    #[error("unterminated string at offset {0:#X}")]
    Unterminated(usize),
    #[error("{0}")]
    Invalid(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    /// Moves to the absolute offset `pos`, which must lie within the data.
    pub fn seek(&mut self, pos: usize) {
        assert!(pos <= self.data.len(), "seek past the end");
        self.pos = pos;
    }

    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    /// The unread bytes, without consuming them.
    pub fn peek_rest(&self) -> &'a [u8] {
        &self.data[self.pos..]
    }

    pub fn rest(&mut self) -> Vec<u8> {
        let rest = self.peek_rest().to_vec();
        self.pos = self.data.len();
        rest
    }

    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.remaining() {
            return Err(Error::Truncated {
                offset: self.pos,
                wanted: n,
                len: self.data.len(),
            });
        }
        let bytes = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(bytes)
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.bytes(N)?.try_into().unwrap())
    }

    pub fn filename(&mut self) -> Result<Filename> {
        self.array()
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16> {
        self.array().map(u16::from_le_bytes)
    }

    pub fn i16(&mut self) -> Result<i16> {
        self.array().map(i16::from_le_bytes)
    }

    pub fn u32(&mut self) -> Result<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn i32(&mut self) -> Result<i32> {
        self.array().map(i32::from_le_bytes)
    }

    pub fn f32(&mut self) -> Result<f32> {
        self.u32().map(f32::from_bits)
    }

    /// A count that sizes a following list; negative counts are invalid.
    pub fn count_i32(&mut self) -> Result<usize> {
        usize::try_from(self.i32()?).map_err(|_| Error::Invalid("negative count"))
    }

    /// Bytes up to a NUL terminator; the terminator is consumed but not returned.
    pub fn cstring(&mut self) -> Result<Vec<u8>> {
        let len = self
            .peek_rest()
            .iter()
            .position(|&b| b == 0)
            .ok_or(Error::Unterminated(self.pos))?;
        let s = self.bytes(len)?.to_vec();
        self.pos += 1;
        Ok(s)
    }

    /// A string with a one-byte length prefix.
    pub fn pstring(&mut self) -> Result<Vec<u8>> {
        let len = self.u8()? as usize;
        Ok(self.bytes(len)?.to_vec())
    }
}

/// Little-endian appends to an output buffer.
pub trait Put {
    fn put_u8(&mut self, v: u8);
    fn put_u16(&mut self, v: u16);
    fn put_i16(&mut self, v: i16);
    fn put_u32(&mut self, v: u32);
    fn put_i32(&mut self, v: i32);
    fn put_f32(&mut self, v: f32);
    fn put_cstring(&mut self, s: &[u8]);
    /// Panics if `s` is longer than 255 bytes.
    fn put_pstring(&mut self, s: &[u8]);
}

impl Put for Vec<u8> {
    fn put_u8(&mut self, v: u8) {
        self.push(v);
    }
    fn put_u16(&mut self, v: u16) {
        self.extend_from_slice(&v.to_le_bytes());
    }
    fn put_i16(&mut self, v: i16) {
        self.extend_from_slice(&v.to_le_bytes());
    }
    fn put_u32(&mut self, v: u32) {
        self.extend_from_slice(&v.to_le_bytes());
    }
    fn put_i32(&mut self, v: i32) {
        self.extend_from_slice(&v.to_le_bytes());
    }
    fn put_f32(&mut self, v: f32) {
        self.put_u32(v.to_bits());
    }
    fn put_cstring(&mut self, s: &[u8]) {
        self.extend_from_slice(s);
        self.push(0);
    }
    fn put_pstring(&mut self, s: &[u8]) {
        self.push(u8::try_from(s.len()).expect("string longer than 255 bytes"));
        self.extend_from_slice(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_reports_truncation() {
        let mut r = Reader::new(&[1, 0, 2, b'a', b'b', 0, 3]);
        assert_eq!(r.u16(), Ok(1));
        assert_eq!(r.pstring(), Ok(b"ab".to_vec()));
        assert_eq!(r.cstring(), Ok(vec![]));
        assert_eq!(r.cstring(), Err(Error::Unterminated(6)));
        assert_eq!(
            r.u16(),
            Err(Error::Truncated {
                offset: 6,
                wanted: 2,
                len: 7
            })
        );
    }
}
