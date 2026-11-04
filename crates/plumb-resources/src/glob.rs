//! GLOB: names the semi-global library of an object group. See `docs/formats/small-resources.md`.

use crate::bin::{Filename, Put, Reader, Result};

/// Filler byte Maxis' tools leave after the end of some resources.
pub const FILLER: u8 = 0xA3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glob {
    pub filename: Filename,
    pub name: GlobName,
}

/// The three stored forms of the semi-global name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GlobName {
    /// u8 length + bytes, followed by `filler_len` × [`FILLER`].
    Pascal { name: Vec<u8>, filler_len: usize },
    /// NUL-terminated, followed by `trailing`.
    CString { name: Vec<u8>, trailing: Vec<u8> },
    /// Bytes after the filename that fit neither form.
    Opaque(Vec<u8>),
}

impl Glob {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let filename = r.filename()?;
        let body = r.peek_rest();
        Ok(Self {
            filename,
            name: parse_name(body),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.filename.to_vec();
        match &self.name {
            GlobName::Pascal { name, filler_len } => {
                out.put_pstring(name);
                out.resize(out.len() + filler_len, FILLER);
            }
            GlobName::CString { name, trailing } => {
                out.put_cstring(name);
                out.extend_from_slice(trailing);
            }
            GlobName::Opaque(bytes) => out.extend_from_slice(bytes),
        }
        out
    }

    /// The semi-global's name, if it could be decoded.
    pub fn semiglobal_name(&self) -> Option<&[u8]> {
        match &self.name {
            GlobName::Pascal { name, .. } | GlobName::CString { name, .. } => Some(name),
            GlobName::Opaque(_) => None,
        }
    }

    /// The group holding the semi-global's resources.
    pub fn semiglobal_group(&self) -> Option<u32> {
        self.semiglobal_name().map(plumb_core::hash::group_hash)
    }
}

fn parse_name(body: &[u8]) -> GlobName {
    if let Some((&len, rest)) = body.split_first()
        && let Some((name, filler)) = rest.split_at_checked(len as usize)
        && !name.contains(&0)
        && filler.iter().all(|&b| b == FILLER)
    {
        return GlobName::Pascal {
            name: name.to_vec(),
            filler_len: filler.len(),
        };
    }
    if let Some(nul) = body.iter().position(|&b| b == 0) {
        return GlobName::CString {
            name: body[..nul].to_vec(),
            trailing: body[nul + 1..].to_vec(),
        };
    }
    GlobName::Opaque(body.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_body(body: &[u8]) -> Vec<u8> {
        let mut data = vec![0; 64];
        data.extend_from_slice(body);
        data
    }

    #[test]
    fn decodes_all_three_forms() {
        let cases = [
            (with_body(b"\x0dPersonGlobals"), Some(&b"PersonGlobals"[..])),
            (with_body(b"\x04Door\xA3\xA3\xA3"), Some(b"Door")),
            (with_body(b"CurtainGlobals\0"), Some(b"CurtainGlobals")),
            (with_body(b"\x05ab"), None),
        ];
        for (data, name) in cases {
            let glob = Glob::parse(&data).unwrap();
            assert_eq!(glob.semiglobal_name(), name);
            assert_eq!(glob.to_bytes(), data);
        }
    }
}
