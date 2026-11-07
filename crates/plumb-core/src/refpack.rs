//! RefPack (a.k.a. QFS) compression as used inside Sims 2 packages.
//!
//! A compressed resource starts with a 9-byte header:
//!
//! | offset | size | meaning                                              |
//! |--------|------|------------------------------------------------------|
//! | 0      | 4    | total compressed size including this header (LE)     |
//! | 4      | 2    | signature bytes `10 FB`                              |
//! | 6      | 3    | uncompressed size (big-endian, 24-bit)               |
//!
//! followed by the RefPack command stream. See `docs/formats/refpack.md`.

use thiserror::Error;

pub const HEADER_LEN: usize = 9;
pub const SIGNATURE: [u8; 2] = [0x10, 0xFB];
/// Largest size the 24-bit uncompressed size field can hold.
pub const MAX_UNCOMPRESSED_LEN: usize = 0xFF_FFFF;

const MAX_OFFSET: usize = 0x2_0000;
const MAX_COPY_LEN: usize = 1028;
const MIN_COPY_LEN: usize = 3;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum RefPackError {
    #[error("data is shorter than the RefPack header")]
    TruncatedHeader,
    #[error("missing RefPack signature 10 FB (found {0:02X} {1:02X})")]
    BadSignature(u8, u8),
    #[error("command stream ends in the middle of a command at offset {0}")]
    TruncatedStream(usize),
    #[error("back-reference at offset {offset} reaches {distance} bytes back but only {available} are decoded")]
    BadBackReference {
        offset: usize,
        distance: usize,
        available: usize,
    },
    #[error("output exceeds the declared uncompressed size {0}")]
    Overflow(usize),
    #[error("decoded {actual} bytes but the header declares {declared}")]
    SizeMismatch { declared: usize, actual: usize },
}

/// The fields of a RefPack resource header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub compressed_len: u32,
    pub uncompressed_len: u32,
}

impl Header {
    pub fn parse(data: &[u8]) -> Result<Self, RefPackError> {
        if data.len() < HEADER_LEN {
            return Err(RefPackError::TruncatedHeader);
        }
        if data[4..6] != SIGNATURE {
            return Err(RefPackError::BadSignature(data[4], data[5]));
        }
        Ok(Self {
            compressed_len: u32::from_le_bytes(data[0..4].try_into().unwrap()),
            uncompressed_len: u32::from_be_bytes([0, data[6], data[7], data[8]]),
        })
    }
}

/// True if `data` starts with a RefPack header.
pub fn has_header(data: &[u8]) -> bool {
    Header::parse(data).is_ok()
}

/// Decompresses a resource including its 9-byte header.
pub fn decompress(data: &[u8]) -> Result<Vec<u8>, RefPackError> {
    let header = Header::parse(data)?;
    decompress_stream(&data[HEADER_LEN..], header.uncompressed_len as usize)
}

/// The first `len` bytes a resource including its 9-byte header decompresses to, or all of them
/// if it has fewer. Decoding stops there, so only the commands that far are checked.
pub fn decompress_prefix(data: &[u8], len: usize) -> Result<Vec<u8>, RefPackError> {
    let header = Header::parse(data)?;
    decode(&data[HEADER_LEN..], header.uncompressed_len as usize, len)
}

/// Decompresses a bare command stream into exactly `uncompressed_len` bytes.
pub fn decompress_stream(stream: &[u8], uncompressed_len: usize) -> Result<Vec<u8>, RefPackError> {
    decode(stream, uncompressed_len, usize::MAX)
}

/// Decodes a command stream of `uncompressed_len` bytes, stopping once `limit` are decoded.
fn decode(stream: &[u8], uncompressed_len: usize, limit: usize) -> Result<Vec<u8>, RefPackError> {
    let mut out = Vec::with_capacity(uncompressed_len.min(limit));
    let mut pos = 0;

    let byte = |pos: usize| stream.get(pos).copied().ok_or(RefPackError::TruncatedStream(pos));

    loop {
        if out.len() >= limit {
            out.truncate(limit);
            return Ok(out);
        }
        let start = pos;
        let cc = byte(pos)? as usize;
        let (literal_len, copy_len, distance, command_len) = if cc & 0x80 == 0 {
            let b1 = byte(pos + 1)? as usize;
            (cc & 0x03, ((cc & 0x1C) >> 2) + 3, ((cc & 0x60) << 3) + b1 + 1, 2)
        } else if cc & 0x40 == 0 {
            let b1 = byte(pos + 1)? as usize;
            let b2 = byte(pos + 2)? as usize;
            ((b1 & 0xC0) >> 6, (cc & 0x3F) + 4, ((b1 & 0x3F) << 8) + b2 + 1, 3)
        } else if cc & 0x20 == 0 {
            let b1 = byte(pos + 1)? as usize;
            let b2 = byte(pos + 2)? as usize;
            let b3 = byte(pos + 3)? as usize;
            (
                cc & 0x03,
                ((cc & 0x0C) << 6) + b3 + 5,
                ((cc & 0x10) << 12) + (b1 << 8) + b2 + 1,
                4,
            )
        } else if cc < 0xFC {
            (((cc & 0x1F) + 1) << 2, 0, 0, 1)
        } else {
            (cc & 0x03, 0, 0, 1)
        };
        pos += command_len;

        let literals = stream
            .get(pos..pos + literal_len)
            .ok_or(RefPackError::TruncatedStream(pos))?;
        if out.len() + literal_len + copy_len > uncompressed_len {
            return Err(RefPackError::Overflow(uncompressed_len));
        }
        out.extend_from_slice(literals);
        pos += literal_len;

        if copy_len > 0 {
            if distance > out.len() {
                return Err(RefPackError::BadBackReference {
                    offset: start,
                    distance,
                    available: out.len(),
                });
            }
            let from = out.len() - distance;
            // Overlapping copies are valid and repeat the pattern, so copy byte by byte.
            for i in 0..copy_len {
                out.push(out[from + i]);
            }
        }

        if cc >= 0xFC {
            break;
        }
    }

    if out.len() != uncompressed_len {
        return Err(RefPackError::SizeMismatch {
            declared: uncompressed_len,
            actual: out.len(),
        });
    }
    out.truncate(limit);
    Ok(out)
}

/// Compresses `data` into a resource with a 9-byte header.
///
/// Returns `None` when `data` is too large for the 24-bit size field. The output is
/// deterministic for a given input.
pub fn compress(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() > MAX_UNCOMPRESSED_LEN {
        return None;
    }
    let mut out = Vec::with_capacity(HEADER_LEN + data.len() / 2);
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&SIGNATURE);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes()[1..]);

    Encoder::new(data, &mut out).run();

    let total = out.len() as u32;
    out[0..4].copy_from_slice(&total.to_le_bytes());
    Some(out)
}

const HASH_BITS: u32 = 16;
const MAX_CHAIN: usize = 128;
const NO_POS: u32 = u32::MAX;

struct Encoder<'a> {
    data: &'a [u8],
    out: &'a mut Vec<u8>,
    head: Vec<u32>,
    prev: Vec<u32>,
    /// Start of literals not yet written.
    literal_start: usize,
}

impl<'a> Encoder<'a> {
    fn new(data: &'a [u8], out: &'a mut Vec<u8>) -> Self {
        Self {
            data,
            out,
            head: vec![NO_POS; 1 << HASH_BITS],
            prev: vec![NO_POS; data.len()],
            literal_start: 0,
        }
    }

    fn hash(&self, pos: usize) -> usize {
        let d = self.data;
        let v = (d[pos] as u32) << 16 | (d[pos + 1] as u32) << 8 | d[pos + 2] as u32;
        (v.wrapping_mul(2_654_435_761) >> (32 - HASH_BITS)) as usize
    }

    fn insert(&mut self, pos: usize) {
        if pos + MIN_COPY_LEN <= self.data.len() {
            let h = self.hash(pos);
            self.prev[pos] = self.head[h];
            self.head[h] = pos as u32;
        }
    }

    /// Longest encodable match for `pos` among previously inserted positions.
    fn find_match(&self, pos: usize) -> Option<(usize, usize)> {
        if pos + MIN_COPY_LEN > self.data.len() {
            return None;
        }
        let max_len = MAX_COPY_LEN.min(self.data.len() - pos);
        let mut best: Option<(usize, usize)> = None;
        let mut candidate = self.head[self.hash(pos)];
        let mut chain = 0;
        while candidate != NO_POS && chain < MAX_CHAIN {
            let cand = candidate as usize;
            let distance = pos - cand;
            if distance > MAX_OFFSET {
                break;
            }
            let len = self.data[cand..]
                .iter()
                .zip(&self.data[pos..pos + max_len])
                .take_while(|(a, b)| a == b)
                .count();
            if encodable(len, distance) && best.is_none_or(|(best_len, _)| len > best_len) {
                best = Some((len, distance));
                if len == max_len {
                    break;
                }
            }
            candidate = self.prev[cand];
            chain += 1;
        }
        best
    }

    fn run(mut self) {
        let mut pos = 0;
        while pos < self.data.len() {
            let found = self.find_match(pos);
            self.insert(pos);
            let Some((mut len, mut distance)) = found else {
                pos += 1;
                continue;
            };
            // One step of lazy matching: prefer a longer match starting at the next byte.
            if let Some((next_len, next_distance)) = self.find_match(pos + 1)
                && next_len > len + 1
            {
                pos += 1;
                self.insert(pos);
                (len, distance) = (next_len, next_distance);
            }
            self.emit_copy(pos, len, distance);
            for p in pos + 1..pos + len {
                self.insert(p);
            }
            pos += len;
            self.literal_start = pos;
        }
        self.emit_end();
    }

    /// Writes pending literals as 4-byte-multiple runs until at most 3 remain.
    fn flush_literal_runs(&mut self, end: usize) {
        while end - self.literal_start >= 4 {
            let run = ((end - self.literal_start) & !3).min(112);
            self.out.push(0xE0 + (run / 4 - 1) as u8);
            self.out
                .extend_from_slice(&self.data[self.literal_start..self.literal_start + run]);
            self.literal_start += run;
        }
    }

    fn emit_copy(&mut self, pos: usize, len: usize, distance: usize) {
        self.flush_literal_runs(pos);
        let lit = pos - self.literal_start;
        let off = distance - 1;
        if len <= 10 && distance <= 1024 {
            self.out.push((((off >> 3) & 0x60) | ((len - 3) << 2) | lit) as u8);
            self.out.push(off as u8);
        } else if len <= 67 && distance <= 16384 {
            self.out.push(0x80 | (len - 4) as u8);
            self.out.push(((lit << 6) | (off >> 8)) as u8);
            self.out.push(off as u8);
        } else {
            self.out
                .push((0xC0 | ((off >> 16) << 4) | (((len - 5) >> 8) << 2) | lit) as u8);
            self.out.push((off >> 8) as u8);
            self.out.push(off as u8);
            self.out.push((len - 5) as u8);
        }
        self.out.extend_from_slice(&self.data[self.literal_start..pos]);
    }

    fn emit_end(&mut self) {
        let end = self.data.len();
        self.flush_literal_runs(end);
        let lit = end - self.literal_start;
        self.out.push(0xFC | lit as u8);
        self.out.extend_from_slice(&self.data[self.literal_start..end]);
    }
}

fn encodable(len: usize, distance: usize) -> bool {
    match len {
        0..3 => false,
        3 => distance <= 1024,
        4 => distance <= 16384,
        _ => distance <= MAX_OFFSET,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(data: &[u8]) {
        let packed = compress(data).unwrap();
        let header = Header::parse(&packed).unwrap();
        assert_eq!(header.compressed_len as usize, packed.len());
        assert_eq!(header.uncompressed_len as usize, data.len());
        assert_eq!(decompress(&packed).unwrap(), data);
        for len in [0, 1, 64, data.len(), data.len() + 1] {
            assert_eq!(decompress_prefix(&packed, len).unwrap(), &data[..len.min(data.len())]);
        }
    }

    #[test]
    fn prefixes_stop_decoding() {
        // A corrupt back-reference after the first 64 bytes is past the prefix.
        let data: Vec<u8> = (0..200u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut packed = compress(&data).unwrap();
        let last = packed.len() - 1;
        packed[last] = 0xFF;
        assert!(decompress(&packed).is_err());
        assert_eq!(decompress_prefix(&packed, 64).unwrap(), &data[..64]);
    }

    #[test]
    fn round_trips() {
        round_trip(b"");
        round_trip(b"a");
        round_trip(b"abc");
        round_trip(b"abcabcabcabcabcabcabcabcabc");
        round_trip(&[0u8; 5000]);
        let mut noise = Vec::new();
        let mut x: u32 = 1;
        for i in 0..300_000 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            // Mix noise with repeated structure at varying distances.
            noise.push(if i % 7 < 3 { (x >> 24) as u8 } else { (i % 251) as u8 });
        }
        round_trip(&noise);
    }

    #[test]
    fn compresses_repetitive_data() {
        let packed = compress(&[7u8; 100_000]).unwrap();
        assert!(packed.len() < 1000, "got {}", packed.len());
    }

    #[test]
    fn rejects_bad_streams() {
        assert_eq!(decompress(&[0; 4]), Err(RefPackError::TruncatedHeader));
        assert!(matches!(
            decompress(&[0, 0, 0, 0, 0x11, 0xFB, 0, 0, 0]),
            Err(RefPackError::BadSignature(..))
        ));
        // Short copy reaching back before the start of output.
        let bad = [11, 0, 0, 0, 0x10, 0xFB, 0, 0, 3, 0x00, 0x05];
        assert!(matches!(decompress(&bad), Err(RefPackError::BadBackReference { .. })));
    }
}
