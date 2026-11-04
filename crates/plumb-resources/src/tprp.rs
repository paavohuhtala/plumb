//! TPRP: parameter and local names for the BHAV with the same group and instance. See
//! `docs/formats/small-resources.md`.

use crate::bin::{Filename, Put, Reader, Result};

/// `PRPT` on disk.
pub const MAGIC: u32 = u32::from_be_bytes(*b"TPRP");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tprp {
    pub filename: Filename,
    pub body: TprpBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TprpBody {
    Labels(Labels),
    /// The legacy layout (header words 0, version, magic) or any other body without the magic
    /// up front. Not decoded.
    Opaque(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Labels {
    /// Version of the editor that saved the resource; doesn't change the layout.
    pub version: u32,
    /// Always zero.
    pub zero: u32,
    pub params: Vec<Vec<u8>>,
    pub locals: Vec<Vec<u8>>,
    /// Usually zero.
    pub reserved: u32,
    /// One byte per parameter, usually 1. Meaning unknown.
    pub param_data: Vec<u8>,
    /// First word usually 5 ("display code" in PJSE), second 0.
    pub trailer: [u32; 2],
    pub trailing: Vec<u8>,
}

impl Tprp {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let filename = r.filename()?;
        if r.peek_rest().first_chunk() != Some(&MAGIC.to_le_bytes()) {
            return Ok(Self {
                filename,
                body: TprpBody::Opaque(r.rest()),
            });
        }
        r.u32()?;
        let version = r.u32()?;
        let zero = r.u32()?;
        let param_count = r.count_i32()?;
        let local_count = r.count_i32()?;
        let params = (0..param_count).map(|_| r.pstring()).collect::<Result<_>>()?;
        let locals = (0..local_count).map(|_| r.pstring()).collect::<Result<_>>()?;
        let reserved = r.u32()?;
        let param_data = r.bytes(param_count)?.to_vec();
        let trailer = [r.u32()?, r.u32()?];
        Ok(Self {
            filename,
            body: TprpBody::Labels(Labels {
                version,
                zero,
                params,
                locals,
                reserved,
                param_data,
                trailer,
                trailing: r.rest(),
            }),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.filename.to_vec();
        match &self.body {
            TprpBody::Opaque(bytes) => out.extend_from_slice(bytes),
            TprpBody::Labels(l) => {
                assert_eq!(l.params.len(), l.param_data.len(), "one data byte per parameter");
                out.put_u32(MAGIC);
                out.put_u32(l.version);
                out.put_u32(l.zero);
                out.put_i32(l.params.len() as i32);
                out.put_i32(l.locals.len() as i32);
                for label in l.params.iter().chain(&l.locals) {
                    out.put_pstring(label);
                }
                out.put_u32(l.reserved);
                out.extend_from_slice(&l.param_data);
                out.put_u32(l.trailer[0]);
                out.put_u32(l.trailer[1]);
                out.extend_from_slice(&l.trailing);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let tprp = Tprp {
            filename: [0; 64],
            body: TprpBody::Labels(Labels {
                version: 0x54,
                zero: 0,
                params: vec![b"object".to_vec(), b"count".to_vec()],
                locals: vec![b"i".to_vec()],
                reserved: 0,
                param_data: vec![1, 1],
                trailer: [5, 0],
                trailing: vec![],
            }),
        };
        let bytes = tprp.to_bytes();
        assert_eq!(&bytes[64..68], b"PRPT");
        assert_eq!(Tprp::parse(&bytes).unwrap(), tprp);
    }

    #[test]
    fn keeps_legacy_layout_opaque() {
        let mut bytes = vec![0; 64];
        bytes.extend_from_slice(&[0, 0, 0, 0, 4, 0, 0, 0]);
        bytes.extend_from_slice(b"PRPT");
        let tprp = Tprp::parse(&bytes).unwrap();
        assert!(matches!(tprp.body, TprpBody::Opaque(_)));
        assert_eq!(tprp.to_bytes(), bytes);
    }
}
