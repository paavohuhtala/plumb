//! Thumbnails: JPEGs whose alpha mask rides in an `APP0` segment tagged `ALFA`. See
//! `docs/research/r5-previews.md#thumbnails`. A read-only view.

/// The alpha mask of the thumbnail `jpeg`, `width × height` bytes with rows top to bottom and 255
/// opaque, if it has one that decodes to that size.
pub fn alpha_mask(jpeg: &[u8], width: usize, height: usize) -> Option<Vec<u8>> {
    let data = alfa_segment(jpeg)?;
    let mask = unpack(data, width.checked_mul(height)?)?;
    Some(mask)
}

/// The data of the `ALFA` segment after its tag.
fn alfa_segment(jpeg: &[u8]) -> Option<&[u8]> {
    if jpeg.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut at = 2;
    loop {
        let marker = *jpeg.get(at..at + 2)?.get(1)?;
        if jpeg[at] != 0xFF {
            return None;
        }
        // Start of scan: the segments that can carry the mask are behind.
        if marker == 0xDA {
            return None;
        }
        let len = usize::from(u16::from_be_bytes([*jpeg.get(at + 2)?, *jpeg.get(at + 3)?]));
        let data = jpeg.get(at + 4..(at + 2).checked_add(len)?)?;
        if marker == 0xE0
            && let Some(mask) = data.strip_prefix(b"ALFA")
        {
            return Some(mask);
        }
        at += 2 + len;
    }
}

/// Run-length coding like PackBits: a control byte `n` below `0x80` is followed by `n + 1`
/// literal bytes, one of `0x80` or more by a byte repeated `257 − n` times.
fn unpack(mut data: &[u8], len: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        let (&n, rest) = data.split_first()?;
        if n < 0x80 {
            let count = usize::from(n) + 1;
            out.extend_from_slice(rest.get(..count)?);
            data = &rest[count..];
        } else {
            let (&b, rest) = rest.split_first()?;
            out.extend(std::iter::repeat_n(b, 257 - usize::from(n)));
            data = rest;
        }
    }
    (out.len() == len).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg_with(segment: &[u8]) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        let jfif = b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0";
        out.extend([0xFF, 0xE0]);
        out.extend(((jfif.len() + 2) as u16).to_be_bytes());
        out.extend(jfif);
        out.extend([0xFF, 0xE0]);
        out.extend(((segment.len() + 2) as u16).to_be_bytes());
        out.extend(segment);
        out.extend([0xFF, 0xDA, 0, 2]);
        out
    }

    #[test]
    fn unpacks_literals_and_runs() {
        // 2 literals, then 0xFF × 129 (0x80), then 0x00 × 2 (0xFF).
        let mut seg = b"ALFA".to_vec();
        seg.extend([0x01, 7, 8, 0x80, 0xFF, 0xFF, 0x00]);
        let mask = alpha_mask(&jpeg_with(&seg), 133, 1).unwrap();
        assert_eq!(&mask[..2], &[7, 8]);
        assert!(mask[2..131].iter().all(|&b| b == 0xFF));
        assert_eq!(&mask[131..], &[0, 0]);
    }

    #[test]
    fn rejects_a_short_or_missing_mask() {
        let mut seg = b"ALFA".to_vec();
        seg.extend([0x01, 7, 8]);
        assert_eq!(alpha_mask(&jpeg_with(&seg), 3, 1), None);
        assert_eq!(alpha_mask(&jpeg_with(b"XXXX"), 1, 1), None);
        assert_eq!(alpha_mask(b"not a jpeg", 1, 1), None);
    }
}
