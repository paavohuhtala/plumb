//! A clone of the game's RefPack decoder (`0xEC7728`) with faster copies, for the RefPack patch
//! ([`crate::patches::refpack`]). Plain Rust with no dependencies; its tests check it against
//! plumb-core's decoder on the host.
//!
//! It behaves as the game's does on every input:
//!
//! - The header is two flag bytes, three more if bit 0 of the first is set, then the decompressed
//!   size in three big-endian bytes. The flag for four-byte sizes is ignored.
//! - Before each command's copies, the bytes it writes are taken from `capacity`; if that goes
//!   negative the result is -1 and the command writes nothing.
//! - A stop command returns the size from the header, whatever was written, and stores the bytes
//!   consumed in `*consumed` when that isn't null. Nothing else checks the input bounds or the
//!   back-reference distances; the game's caller catches the faults that can cause.
//!
//! The faster copies write up to seven bytes past a match, but only below both the capacity and
//! the size from the header, so a well-formed stream leaves exactly the game's output.

use std::ptr;

/// Decodes `src` into `dst`. Returns the size from the header, or -1 when the output would
/// exceed `capacity`.
///
/// # Safety
/// The same as the game's: `src` must hold a RefPack stream and `dst` `capacity` bytes.
pub unsafe fn decode(src: *const u8, consumed: *mut u32, dst: *mut u8, capacity: i32) -> i32 {
    unsafe {
        let mut s = src;
        let flags = *s;
        s = s.add(2);
        if flags & 1 != 0 {
            s = s.add(3);
        }
        let size = ((*s as u32) << 16 | (*s.add(1) as u32) << 8 | *s.add(2) as u32) as i32;
        s = s.add(3);
        let mut d = dst;
        let mut left = capacity;
        // Wide copies may write up to here.
        let end = dst.wrapping_add(capacity.min(size).max(0) as usize);
        loop {
            let command = *s as u32;
            s = s.add(1);
            let (literal, length, distance) = if command < 0x80 {
                let b1 = *s as u32;
                s = s.add(1);
                (command & 3, ((command >> 2) & 7) + 3, ((command & 0x60) << 3) + b1 + 1)
            } else if command & 0x40 == 0 {
                let b1 = *s as u32;
                let b2 = *s.add(1) as u32;
                s = s.add(2);
                (b1 >> 6, (command & 0x3f) + 4, ((b1 & 0x3f) << 8) + b2 + 1)
            } else if command & 0x20 == 0 {
                let b1 = *s as u32;
                let b2 = *s.add(1) as u32;
                let b3 = *s.add(2) as u32;
                s = s.add(3);
                (
                    command & 3,
                    ((command & 0x0c) << 6) + b3 + 5,
                    ((command & 0x10) << 12) + (b1 << 8) + b2 + 1,
                )
            } else {
                let run = ((command & 0x1f) << 2) + 4;
                if run > 0x70 {
                    let tail = command & 3;
                    if left.wrapping_sub(tail as i32) < 0 {
                        return -1;
                    }
                    copy_short(s, d, tail as usize);
                    s = s.add(tail as usize);
                    if !consumed.is_null() {
                        *consumed = s.offset_from(src) as u32;
                    }
                    return size;
                }
                left = left.wrapping_sub(run as i32);
                if left < 0 {
                    return -1;
                }
                ptr::copy_nonoverlapping(s, d, run as usize);
                s = s.add(run as usize);
                d = d.add(run as usize);
                continue;
            };
            left = left.wrapping_sub((literal + length) as i32);
            if left < 0 {
                return -1;
            }
            copy_short(s, d, literal as usize);
            s = s.add(literal as usize);
            d = d.add(literal as usize);
            copy_match(d, distance as usize, length as usize, end);
            d = d.add(length as usize);
        }
    }
}

/// Copies up to three literal bytes.
#[inline(always)]
unsafe fn copy_short(s: *const u8, d: *mut u8, n: usize) {
    unsafe {
        for i in 0..n {
            *d.add(i) = *s.add(i);
        }
    }
}

/// Copies a back-reference forwards, byte by byte where it overlaps by less than a word.
#[inline(always)]
unsafe fn copy_match(d: *mut u8, distance: usize, length: usize, end: *mut u8) {
    unsafe {
        let s = d.wrapping_sub(distance);
        if distance >= 8 && (end as usize).saturating_sub(d as usize) >= length + 8 {
            let mut i = 0;
            while i < length {
                ptr::write_unaligned(d.add(i) as *mut u64, ptr::read_unaligned(s.add(i) as *const u64));
                i += 8;
            }
        } else {
            for i in 0..length {
                *d.add(i) = *s.add(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::decode;

    /// Bytes past the capacity, which the decoder must never write.
    const GUARD: usize = 16;

    /// Decodes a stream (from its flag bytes) into a buffer of `capacity` bytes followed by a guard.
    fn run(stream: &[u8], capacity: usize) -> (i32, u32, Vec<u8>) {
        let mut out = vec![0xAAu8; capacity + GUARD];
        let mut consumed = u32::MAX;
        // Extra input past the stream, as the game's buffers have.
        let mut input = stream.to_vec();
        input.extend_from_slice(&[0; 8]);
        let result = unsafe { decode(input.as_ptr(), &mut consumed, out.as_mut_ptr(), capacity as i32) };
        assert!(out[capacity..].iter().all(|&b| b == 0xAA), "wrote past the capacity");
        out.truncate(capacity);
        (result, consumed, out)
    }

    /// Compresses with plumb-core and returns the stream without its 4-byte size prefix.
    fn compressed(data: &[u8]) -> Vec<u8> {
        plumb_core::refpack::compress(data).unwrap()[4..].to_vec()
    }

    fn sample(len: usize, seed: u32) -> Vec<u8> {
        // Text-like data with repeats at many distances, so every command form comes up.
        let words: [&[u8]; 6] = [
            b"Sims ",
            b"object ",
            b"tree ",
            b"0x7FD46CD0 ",
            b"\x00\x00\x01\x00",
            b"aaaaaaaaaaaa",
        ];
        let mut state = seed;
        let mut data = Vec::with_capacity(len);
        while data.len() < len {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            match state >> 28 {
                0..=9 => data.extend_from_slice(words[(state >> 16) as usize % words.len()]),
                10..=12 => data.push((state >> 8) as u8),
                _ => {
                    let back = ((state >> 8) as usize % 70_000).min(data.len());
                    let start = data.len() - back;
                    let copy: Vec<u8> = data[start..(start + 40).min(data.len())].to_vec();
                    data.extend_from_slice(&copy);
                }
            }
        }
        data.truncate(len);
        data
    }

    #[test]
    fn matches_plumb_core() {
        for (len, seed) in [(0, 1), (1, 2), (7, 3), (100, 4), (5_000, 5), (200_000, 6), (300_000, 7)] {
            let data = sample(len, seed);
            let stream = compressed(&data);
            let expected = plumb_core::refpack::decompress(&plumb_core::refpack::compress(&data).unwrap()).unwrap();
            assert_eq!(expected, data);
            let (result, consumed, out) = run(&stream, len);
            assert_eq!(result, len as i32, "length {len}");
            assert_eq!(consumed as usize, stream.len(), "length {len}");
            assert_eq!(out, data, "length {len}");
        }
    }

    #[test]
    fn larger_capacity_leaves_the_rest() {
        let data = sample(10_000, 9);
        let (result, _, out) = run(&compressed(&data), 12_000);
        assert_eq!(result, 10_000);
        assert_eq!(&out[..10_000], &data[..]);
        assert!(out[10_000..].iter().all(|&b| b == 0xAA));
    }

    #[test]
    fn too_small_capacity_fails() {
        let data = sample(10_000, 10);
        let (result, consumed, _) = run(&compressed(&data), 9_000);
        assert_eq!(result, -1);
        assert_eq!(consumed, u32::MAX, "a failed decode leaves the count");
    }

    #[test]
    fn overlapping_short_match() {
        // Literal "ab" then a 2-byte command: 3 literals... built by hand: flags 0x10 0xFB, size 10,
        // a short command with 2 literals "ab", length 8, distance 2, then a stop.
        let stream = [0x10, 0xFB, 0, 0, 10, 0x16, 0x01, b'a', b'b', 0xFC];
        let (result, consumed, out) = run(&stream, 10);
        assert_eq!(result, 10);
        assert_eq!(consumed as usize, stream.len());
        assert_eq!(&out, b"ababababab");
    }

    #[test]
    fn four_byte_size_header_flag() {
        // Bit 0 of the first flag byte skips three more bytes before the size.
        let stream = [0x11, 0xFB, 9, 9, 9, 0, 0, 3, 0xFF, b'x', b'y', b'z'];
        let (result, consumed, out) = run(&stream, 3);
        assert_eq!(result, 3);
        assert_eq!(consumed as usize, stream.len());
        assert_eq!(&out, b"xyz");
    }
}
