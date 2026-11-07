//! A clone of the game's RefPack decoder (`0xEC7728`) with faster copies. Plain Rust with no
//! dependencies, so an offline check can include it next to plumb-core's decoder.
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
