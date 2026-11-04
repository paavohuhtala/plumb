//! FWAV sound references as TOML: the name of the sound an object's trees play by instance. The
//! format is specified in `docs/formats/source-tree.md#sounds`.
//!
//! ```toml
//! sound = "lamp_turnon_click"
//! ```

use std::fmt::Write as _;

use toml::Table;
use plumb_resources::bin::FILENAME_LEN;

use super::{
    FormError, Result, filename_fields, hex, no_more_keys, parse_hex, string, take_filename, take_text, text_field,
};

/// The TOML form of an FWAV's bytes: a filename, then the sound's name up to a NUL. `None` if the
/// resource has no NUL after the filename.
pub fn to_toml(data: &[u8]) -> Option<String> {
    let (filename, body) = data.split_at_checked(FILENAME_LEN)?;
    let nul = body.iter().position(|&b| b == 0)?;
    let mut o = String::new();
    for field in filename_fields(filename.try_into().ok()?) {
        writeln!(o, "{field}").unwrap();
    }
    writeln!(o, "{}", text_field("sound", &body[..nul])).unwrap();
    if nul + 1 < body.len() {
        writeln!(o, "trailing = \"{}\"", hex(&body[nul + 1..])).unwrap();
    }
    (from_toml(&o).ok()? == data).then_some(o)
}

/// Reads the TOML form back into the FWAV's bytes.
pub fn from_toml(text: &str) -> Result<Vec<u8>> {
    let table: Table = toml::from_str(&super::normalize_newlines(text)).map_err(|e| FormError::new(e.to_string()))?;
    from_table(table)
}

/// Like [`from_toml`], from parsed TOML.
pub fn from_table(mut t: Table) -> Result<Vec<u8>> {
    let filename = take_filename(&mut t)?;
    let sound = take_text(&mut t, "sound")?.ok_or_else(|| FormError::new("needs `sound`"))?;
    if sound.contains(&0) {
        return Err(FormError::new("sound can't contain NUL"));
    }
    let trailing = match t.remove("trailing") {
        Some(h) => parse_hex(string(&h, "trailing")?)?,
        None => Vec::new(),
    };
    no_more_keys(&t, "")?;
    let mut out = filename.to_vec();
    out.extend_from_slice(&sound);
    out.push(0);
    out.extend_from_slice(&trailing);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_name() {
        let mut data = vec![0; FILENAME_LEN];
        data.extend_from_slice(b"lamp_turnon_click\0");
        assert_eq!(to_toml(&data).unwrap(), "sound = \"lamp_turnon_click\"\n");
        assert!(to_toml(&data[..FILENAME_LEN + 4]).is_none());
    }
}
