//! The node IR: a BHAV's nodes with their operands decoded and their targets resolved. Unlike
//! `simantics_asm::operands::Form`, which keeps a raw form for operands that don't re-encode,
//! every node here is decoded the way the game reads it, so analyses and the interpreter see
//! one shape per opcode: older node versions are converted to the newest layout first, as the
//! game does when a BHAV loads.

use plumb_resources::bhav::{Bhav, Target};
use simantics_asm::operands::{CallArgs, EXPRESSION, Expr, Operands};
use simantics_asm::prim::Prim;
use simantics_asm::prims;
use simantics_asm::upgrade::upgrade;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Expr(Expr),
    /// A call of the tree with this ID, through the running tree table.
    Call {
        tree: u16,
        args: CallArgs,
    },
    Prim(Prim),
    /// A primitive without an operand description: Tutorial (`0x0A`), which is just true, and
    /// the obsolete opcodes, which raise error 5.
    Other(u8),
}

impl Op {
    /// Decodes a node's operands; `format` is the BHAV's, which call arguments depend on.
    pub fn decode(opcode: u16, version: u8, operands: &Operands, format: u16) -> Self {
        if opcode == EXPRESSION {
            Self::Expr(Expr::decode(operands))
        } else if opcode >= 0x100 {
            Self::Call {
                tree: opcode,
                args: CallArgs::decode(operands, format),
            }
        } else {
            match prims::spec(opcode as u8) {
                Some(spec) => Self::Prim(Prim::decode(spec, version, operands)),
                None => Self::Other(opcode as u8),
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub opcode: u16,
    pub version: u8,
    pub op: Op,
    pub on_true: Target,
    pub on_false: Target,
    /// The operand bytes the game holds after loading, for the bits no description covers.
    pub operands: Operands,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    pub format: u16,
    pub tree_type: u8,
    pub args: u8,
    pub locals: u8,
    pub nodes: Vec<Node>,
}

impl Tree {
    pub fn from_bhav(bhav: &Bhav) -> Self {
        let nodes = bhav
            .nodes
            .iter()
            .map(|n| {
                let mut operands = n.operands;
                let version = upgrade(n.opcode, n.node_version, bhav.format, &mut operands);
                Node {
                    opcode: n.opcode,
                    version,
                    op: Op::decode(n.opcode, version, &operands, bhav.format),
                    on_true: bhav.target(n.true_target),
                    on_false: bhav.target(n.false_target),
                    operands,
                }
            })
            .collect();
        Self {
            format: bhav.format,
            tree_type: bhav.tree_type,
            args: bhav.arg_count,
            locals: bhav.local_count,
            nodes,
        }
    }
}
