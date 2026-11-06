//! Save strings: length-prefixed bytes, UTF-8 in the game's writes.

/// `bytes` as text, invalid UTF-8 replaced and trailing NULs dropped.
pub fn decode(bytes: &[u8]) -> String {
    let end = bytes.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}
