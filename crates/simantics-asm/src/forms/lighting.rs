//! Lighting scripts as text files. The format is specified in
//! `docs/formats/source-tree.md#lighting-scripts`; the resource in
//! `docs/formats/small-resources.md#lighting-scripts`.
//!
//! The game's scripts are UTF-8 text with CRLF line endings. The file holds the text with LF
//! line endings, so git's line-ending conversion leaves it alone, and the build writes CRLF
//! again.

/// The text file of a lighting script's bytes, or `None` if it isn't UTF-8 text whose every
/// line ends in CRLF, which is the only kind the file can give back.
pub fn to_text(data: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(data).ok()?;
    let lf = text.replace("\r\n", "\n");
    let clean = !lf.contains(['\r', '\0']) && !text.starts_with('\u{FEFF}');
    (clean && from_text(&lf) == data).then_some(lf)
}

/// The script's bytes: the text with CRLF line endings, whichever endings the file has.
pub fn from_text(text: &str) -> Vec<u8> {
    text.replace("\r\n", "\n").replace('\n', "\r\n").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_keep_their_bytes() {
        let script = b"# lights\r\ncreate Five(objectlight_five)\r\ncreate Six(objectlight_six)";
        let text = to_text(script).unwrap();
        assert_eq!(
            text,
            "# lights\ncreate Five(objectlight_five)\ncreate Six(objectlight_six)"
        );
        assert_eq!(from_text(&text), script);
        assert_eq!(from_text(&text.replace('\n', "\r\n")), script);
        for other in [
            &b"lf only\n"[..],
            b"mixed\r\nends\n",
            b"nul\r\n\0",
            b"\xFF\r\n",
            b"lone\rcr",
        ] {
            assert_eq!(to_text(other), None, "{other:?}");
        }
    }
}
