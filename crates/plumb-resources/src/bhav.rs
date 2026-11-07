//! BHAV: one compiled SimAntics function. See `docs/formats/bhav.md`.
//!
//! The model keeps every stored byte so that `parse` followed by `to_bytes` reproduces the
//! input exactly, including raw target values, the filename's bytes after the first NUL and
//! any bytes after the last node.

use thiserror::Error;

pub use crate::bin::FILENAME_LEN;
use crate::bin::{Filename, filename_text};

const BASE_HEADER_LEN: usize = 0x4C;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum BhavError {
    #[error("BHAV is {0} bytes, shorter than its header")]
    TruncatedHeader(usize),
    #[error("header declares {declared} nodes but only {available} fit in the resource")]
    TruncatedNodes { declared: usize, available: usize },
    #[error("{0} nodes; a BHAV holds at most 65535")]
    TooManyNodes(usize),
}

/// Layout parameters that depend on the format field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub wide_targets: bool,
    pub has_node_version: bool,
    pub operand_len: usize,
    pub has_cache_flags: bool,
}

impl Layout {
    /// Formats outside 0x8000–0x8009 are laid out by the nearest known rule.
    pub fn for_format(format: u16) -> Self {
        Self {
            wide_targets: format >= 0x8007,
            has_node_version: format >= 0x8005,
            operand_len: if format >= 0x8003 { 16 } else { 8 },
            has_cache_flags: format >= 0x8009,
        }
    }

    pub fn node_len(self) -> usize {
        2 + if self.wide_targets { 4 } else { 2 } + self.has_node_version as usize + self.operand_len
    }

    pub fn header_len(self) -> usize {
        BASE_HEADER_LEN + self.has_cache_flags as usize
    }
}

pub fn is_known_format(format: u16) -> bool {
    (0x8000..=0x8009).contains(&format)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bhav {
    /// Display name, NUL-padded; bytes after the first NUL are preserved.
    pub filename: Filename,
    pub format: u16,
    pub tree_type: u8,
    pub arg_count: u8,
    pub local_count: u8,
    /// Meaning unknown.
    pub header_flag: u8,
    /// Meaning unknown.
    pub tree_version: u32,
    /// Present only in format 0x8009 and later. Meaning unknown.
    pub cache_flags: Option<u8>,
    pub nodes: Vec<Node>,
    /// Bytes after the last node.
    pub trailing: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Node {
    /// Primitive number (< 0x100) or the instance of the called BHAV.
    pub opcode: u16,
    /// Raw stored target; 8-bit targets are zero-extended. Decode with [`Bhav::target`].
    pub true_target: u16,
    pub false_target: u16,
    /// Zero for formats without a node version byte.
    pub node_version: u8,
    /// Operand bytes; only the first 8 exist in formats below 0x8003 and the rest are zero.
    pub operands: [u8; 16],
}

/// A decoded branch target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Target {
    Node(u16),
    True,
    False,
    Error,
    /// A value that is neither a special exit nor a node in this tree (e.g. 8-bit `0xFC`,
    /// 16-bit `0xFFFF`, or an index past the last node).
    Invalid(u16),
}

/// Which BHAV scope a call opcode refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpcodeKind {
    Primitive(u8),
    Global(u16),
    Private(u16),
    SemiGlobal(u16),
    /// Above `0x2710`: the game resolves no tree for it, so executing the node raises error 17.
    OutOfRange(u16),
}

impl Node {
    pub fn kind(&self) -> OpcodeKind {
        match self.opcode {
            0x0000..=0x00FF => OpcodeKind::Primitive(self.opcode as u8),
            0x0100..=0x0FFF => OpcodeKind::Global(self.opcode),
            0x1000..=0x1FFF => OpcodeKind::Private(self.opcode),
            0x2000..=0x2710 => OpcodeKind::SemiGlobal(self.opcode),
            _ => OpcodeKind::OutOfRange(self.opcode),
        }
    }
}

impl Bhav {
    pub fn parse(data: &[u8]) -> Result<Self, BhavError> {
        if data.len() < BASE_HEADER_LEN {
            return Err(BhavError::TruncatedHeader(data.len()));
        }
        let u16_at = |o: usize| u16::from_le_bytes([data[o], data[o + 1]]);
        let format = u16_at(0x40);
        let layout = Layout::for_format(format);
        if data.len() < layout.header_len() {
            return Err(BhavError::TruncatedHeader(data.len()));
        }
        let node_count = u16_at(0x42) as usize;
        let node_len = layout.node_len();
        let body = &data[layout.header_len()..];
        if body.len() < node_count * node_len {
            return Err(BhavError::TruncatedNodes {
                declared: node_count,
                available: body.len() / node_len,
            });
        }

        let nodes = body[..node_count * node_len]
            .chunks_exact(node_len)
            .map(|n| {
                let opcode = u16::from_le_bytes([n[0], n[1]]);
                let (true_target, false_target, rest) = if layout.wide_targets {
                    (
                        u16::from_le_bytes([n[2], n[3]]),
                        u16::from_le_bytes([n[4], n[5]]),
                        &n[6..],
                    )
                } else {
                    (n[2] as u16, n[3] as u16, &n[4..])
                };
                let (node_version, ops) = if layout.has_node_version {
                    (rest[0], &rest[1..])
                } else {
                    (0, rest)
                };
                let mut operands = [0; 16];
                operands[..ops.len()].copy_from_slice(ops);
                Node {
                    opcode,
                    true_target,
                    false_target,
                    node_version,
                    operands,
                }
            })
            .collect();

        Ok(Self {
            filename: data[..FILENAME_LEN].try_into().unwrap(),
            format,
            tree_type: data[0x44],
            arg_count: data[0x45],
            local_count: data[0x46],
            header_flag: data[0x47],
            tree_version: u32::from_le_bytes(data[0x48..0x4C].try_into().unwrap()),
            cache_flags: layout.has_cache_flags.then(|| data[0x4C]),
            nodes,
            trailing: body[node_count * node_len..].to_vec(),
        })
    }

    pub fn layout(&self) -> Layout {
        Layout::for_format(self.format)
    }

    /// The resource's bytes, or an error if the node count doesn't fit its u16 field.
    pub fn try_to_bytes(&self) -> Result<Vec<u8>, BhavError> {
        if self.nodes.len() > u16::MAX as usize {
            return Err(BhavError::TooManyNodes(self.nodes.len()));
        }
        Ok(self.to_bytes())
    }

    /// The resource's bytes. Panics if there are more nodes than the u16 count holds, which
    /// would write a header that disagrees with the body; [`Bhav::try_to_bytes`] returns an error
    /// instead.
    pub fn to_bytes(&self) -> Vec<u8> {
        assert!(
            self.nodes.len() <= u16::MAX as usize,
            "a BHAV holds at most 65535 nodes, not {}",
            self.nodes.len()
        );
        let layout = self.layout();
        let mut out = Vec::with_capacity(layout.header_len() + self.nodes.len() * layout.node_len());
        out.extend_from_slice(&self.filename);
        out.extend_from_slice(&self.format.to_le_bytes());
        out.extend_from_slice(&(self.nodes.len() as u16).to_le_bytes());
        out.extend_from_slice(&[self.tree_type, self.arg_count, self.local_count, self.header_flag]);
        out.extend_from_slice(&self.tree_version.to_le_bytes());
        if layout.has_cache_flags {
            out.push(self.cache_flags.unwrap_or(0));
        }
        for node in &self.nodes {
            out.extend_from_slice(&node.opcode.to_le_bytes());
            if layout.wide_targets {
                out.extend_from_slice(&node.true_target.to_le_bytes());
                out.extend_from_slice(&node.false_target.to_le_bytes());
            } else {
                out.push(node.true_target as u8);
                out.push(node.false_target as u8);
            }
            if layout.has_node_version {
                out.push(node.node_version);
            }
            out.extend_from_slice(&node.operands[..layout.operand_len]);
        }
        out.extend_from_slice(&self.trailing);
        out
    }

    /// The filename up to the first NUL, decoded as Latin-1.
    pub fn name(&self) -> String {
        filename_text(&self.filename)
    }

    pub fn target(&self, raw: u16) -> Target {
        let (error, true_, false_) = if self.layout().wide_targets {
            (0xFFFC, 0xFFFD, 0xFFFE)
        } else {
            (0xFD, 0xFE, 0xFF)
        };
        match raw {
            r if r == error => Target::Error,
            r if r == true_ => Target::True,
            r if r == false_ => Target::False,
            r if (r as usize) < self.nodes.len() => Target::Node(r),
            r => Target::Invalid(r),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(format: u16) -> Bhav {
        let mut filename = [0; FILENAME_LEN];
        filename[..4].copy_from_slice(b"Test");
        filename[10] = 0x55; // garbage after the NUL must survive
        let wide = format >= 0x8007;
        Bhav {
            filename,
            format,
            tree_type: 0,
            arg_count: 2,
            local_count: 1,
            header_flag: 0,
            tree_version: 0x1234,
            cache_flags: (format >= 0x8009).then_some(7),
            nodes: vec![
                Node {
                    opcode: 0x0002,
                    true_target: 1,
                    false_target: if wide { 0xFFFE } else { 0xFF },
                    node_version: if format >= 0x8005 { 1 } else { 0 },
                    operands: if format >= 0x8003 {
                        [9; 16]
                    } else {
                        [9, 9, 9, 9, 9, 9, 9, 9, 0, 0, 0, 0, 0, 0, 0, 0]
                    },
                },
                Node {
                    opcode: 0x2001,
                    true_target: if wide { 0xFFFD } else { 0xFE },
                    false_target: if wide { 0xFFFC } else { 0xFD },
                    node_version: 0,
                    operands: [0xFF; 8]
                        .into_iter()
                        .chain([0; 8])
                        .collect::<Vec<_>>()
                        .try_into()
                        .unwrap(),
                },
            ],
            trailing: vec![],
        }
    }

    #[test]
    fn round_trips_every_format() {
        for format in [0x8000, 0x8002, 0x8003, 0x8005, 0x8007, 0x8009] {
            let bhav = sample(format);
            let bytes = bhav.to_bytes();
            assert_eq!(bytes.len(), bhav.layout().header_len() + 2 * bhav.layout().node_len());
            let parsed = Bhav::parse(&bytes).unwrap();
            assert_eq!(parsed, bhav, "format {format:#X}");
            assert_eq!(parsed.to_bytes(), bytes);
            assert_eq!(parsed.name(), "Test");
        }
    }

    #[test]
    fn decodes_targets() {
        let narrow = sample(0x8005);
        assert_eq!(narrow.target(1), Target::Node(1));
        assert_eq!(narrow.target(0xFD), Target::Error);
        assert_eq!(narrow.target(0xFC), Target::Invalid(0xFC));
        assert_eq!(narrow.target(5), Target::Invalid(5));
        let wide = sample(0x8009);
        assert_eq!(wide.target(0xFFFD), Target::True);
        assert_eq!(wide.target(0xFFFF), Target::Invalid(0xFFFF));
    }

    #[test]
    fn rejects_truncated() {
        let bytes = sample(0x8007).to_bytes();
        assert!(matches!(
            Bhav::parse(&bytes[..bytes.len() - 1]),
            Err(BhavError::TruncatedNodes { .. })
        ));
        assert_eq!(Bhav::parse(&bytes[..10]), Err(BhavError::TruncatedHeader(10)));
    }

    #[test]
    fn more_nodes_than_the_count_holds_are_refused() {
        let mut bhav = sample(0x8009);
        let node = bhav.nodes[0];
        bhav.nodes = vec![node; 0x1_0000];
        assert_eq!(bhav.try_to_bytes(), Err(BhavError::TooManyNodes(0x1_0000)));
        bhav.nodes.pop();
        assert!(bhav.try_to_bytes().is_ok());
    }
}
