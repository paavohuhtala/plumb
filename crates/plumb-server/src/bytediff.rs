// Two copies of a resource compared as bytes, for resources with no text form. Large differences are only measured:
// the hex window comes back only when the changed span is small enough to read.

use plumb_api as api;

/// The most changed bytes a side may have for the comparison to include a hex window.
pub const HEX_LIMIT: usize = 512;
/// Unchanged bytes shown before and after the changed span.
const CONTEXT: usize = 16;

/// How `a` and `b` differ: the span between their common start and end, the bytes that differ in it, and a hex
/// window around it when it is small.
pub fn compare(a: &[u8], b: &[u8]) -> api::BytesDiff {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let rest = a.len().min(b.len()) - prefix;
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(rest)
        .take_while(|(x, y)| x == y)
        .count();
    let (a_span, b_span) = (a.len() - prefix - suffix, b.len() - prefix - suffix);
    // Same-length spans differ where their bytes differ; otherwise the longer span is the measure.
    let differing = if a_span == b_span {
        a[prefix..prefix + a_span]
            .iter()
            .zip(&b[prefix..prefix + b_span])
            .filter(|(x, y)| x != y)
            .count()
    } else {
        a_span.max(b_span)
    };
    let window = (differing > 0 && a_span.max(b_span) <= HEX_LIMIT).then(|| {
        // Start on a 16-byte row so offsets line up with a hex dump.
        let offset = prefix.saturating_sub(CONTEXT) / 16 * 16;
        let hex = |data: &[u8], span: usize| hex(&data[offset..(prefix + span + CONTEXT).min(data.len())]);
        api::ByteWindow {
            offset: offset as u32,
            a: hex(a, a_span),
            b: hex(b, b_span),
        }
    });
    api::BytesDiff {
        a_size: a.len() as u32,
        b_size: b.len() as u32,
        from: prefix as u32,
        a_span: a_span as u32,
        b_span: b_span as u32,
        differing: differing as u32,
        window,
    }
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_copies_differ_nowhere() {
        let d = compare(b"same bytes", b"same bytes");
        assert_eq!((d.differing, d.a_span, d.b_span), (0, 0, 0));
        assert!(d.window.is_none());
    }

    #[test]
    fn a_small_change_comes_with_its_window() {
        let a: Vec<u8> = (0..64).collect();
        let mut b = a.clone();
        b[40] = 0xFF;
        b[41] = 0xFE;
        let d = compare(&a, &b);
        assert_eq!((d.from, d.a_span, d.b_span, d.differing), (40, 2, 2, 2));
        let w = d.window.unwrap();
        assert_eq!(w.offset, 16);
        assert_eq!(&w.b[(40 - 16) * 2..(42 - 16) * 2], "fffe");
    }

    #[test]
    fn an_insertion_measures_the_longer_span() {
        let d = compare(b"head-abc-tail", b"head-abcdefgh-tail");
        assert_eq!((d.from, d.a_span, d.b_span, d.differing), (8, 0, 5, 5));
        assert!(d.window.is_some());
    }

    #[test]
    fn a_large_change_has_no_window() {
        let a = vec![0u8; 10_000];
        let b = vec![1u8; 9_000];
        let d = compare(&a, &b);
        assert_eq!(d.differing, 10_000);
        assert!(d.window.is_none());
    }
}
