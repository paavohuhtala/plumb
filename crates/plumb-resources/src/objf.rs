//! OBJf: an object's event-hook table. See `docs/formats/small-resources.md`.

use crate::bin::{Filename, Put, Reader, Result};

/// `fJBO` on disk.
pub const MAGIC: u32 = u32::from_be_bytes(*b"OBJf");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Objf {
    pub filename: Filename,
    /// Always zero in Maxis data.
    pub unknown: [u32; 2],
    /// [`MAGIC`], or zero in the all-zero variant.
    pub magic: u32,
    /// Indexed by event number (init, main, load, ...).
    pub hooks: Vec<Hook>,
    pub trailing: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Hook {
    /// BHAV instance; 0 = none. Stored before the action, unlike in TTAB items.
    pub guard: u16,
    pub action: u16,
}

impl Objf {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let filename = r.filename()?;
        let unknown = [r.u32()?, r.u32()?];
        let magic = r.u32()?;
        let count = r.u32()?;
        let hooks = (0..count)
            .map(|_| {
                Ok(Hook {
                    guard: r.u16()?,
                    action: r.u16()?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            filename,
            unknown,
            magic,
            hooks,
            trailing: r.rest(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.filename.to_vec();
        out.put_u32(self.unknown[0]);
        out.put_u32(self.unknown[1]);
        out.put_u32(self.magic);
        out.put_u32(self.hooks.len() as u32);
        for hook in &self.hooks {
            out.put_u16(hook.guard);
            out.put_u16(hook.action);
        }
        out.extend_from_slice(&self.trailing);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_reads_backwards_on_disk() {
        assert_eq!(&MAGIC.to_le_bytes(), b"fJBO");
    }

    #[test]
    fn round_trips() {
        let objf = Objf {
            filename: [0; 64],
            unknown: [0, 0],
            magic: MAGIC,
            hooks: vec![
                Hook {
                    guard: 0,
                    action: 0x1001,
                },
                Hook::default(),
            ],
            trailing: vec![],
        };
        assert_eq!(Objf::parse(&objf.to_bytes()).unwrap(), objf);
    }
}
