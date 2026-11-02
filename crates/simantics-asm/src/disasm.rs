//! BHAV → `.sasm` text.

use std::fmt::Write as _;

use ts2_resources::bhav::{Bhav, Node, Target};

use crate::mnemonic;
use crate::operands::{Form, Unused};

/// Names the disassembler adds as comments. Resolving them needs context outside the BHAV
/// (the package, the object's group and its semi-global), so callers supply it.
pub trait Names {
    /// The name of the tree a call opcode (≥ 0x100) reaches.
    fn tree(&self, opcode: u16) -> Option<String> {
        let _ = opcode;
        None
    }
}

pub struct NoNames;

impl Names for NoNames {}

/// The scope keyword for a call opcode or BHAV instance, if it has one.
pub fn scope_name(instance: u32) -> Option<&'static str> {
    match instance {
        0x0100..=0x0FFF => Some("global"),
        0x1000..=0x1FFF => Some("private"),
        0x2000..=0x2710 => Some("semiglobal"),
        _ => None,
    }
}

/// Instructions are padded to this width so targets line up, unless one is longer.
const TARGET_COLUMN: usize = 44;

pub fn disassemble(instance: u32, bhav: &Bhav, names: &dyn Names) -> String {
    let mut out = String::new();
    let o = &mut out;
    let name_len = bhav
        .filename
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(bhav.filename.len());
    writeln!(o, "bhav 0x{instance:04X} {} {{", quote(&bhav.filename[..name_len])).unwrap();
    writeln!(o, "    format 0x{:04X}", bhav.format).unwrap();
    writeln!(o, "    args {}", bhav.arg_count).unwrap();
    writeln!(o, "    locals {}", bhav.local_count).unwrap();
    writeln!(o, "    tree_version 0x{:08X}", bhav.tree_version).unwrap();
    if bhav.tree_type != 0 {
        writeln!(o, "    tree_type {}", bhav.tree_type).unwrap();
    }
    if bhav.header_flag != 0 {
        writeln!(o, "    header_flag 0x{:02X}", bhav.header_flag).unwrap();
    }
    if let Some(flags) = bhav.cache_flags.filter(|&f| f != 0) {
        writeln!(o, "    cache_flags 0x{flags:02X}").unwrap();
    }
    let tail = bhav.filename.get(name_len + 1..).unwrap_or_default();
    if tail.iter().any(|&b| b != 0) {
        writeln!(o, "    filename_tail {}", bytes(trim_zeros(tail))).unwrap();
    }
    if !bhav.trailing.is_empty() {
        writeln!(o, "    trailing {}", bytes(&bhav.trailing)).unwrap();
    }

    if !bhav.nodes.is_empty() {
        o.push('\n');
    }
    // A true target that is the next node is left out (fall-through), so only nodes that
    // something jumps to need a label.
    let mut labelled = vec![false; bhav.nodes.len()];
    let branches: Vec<_> = bhav
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let true_target = match bhav.target(node.true_target) {
                Target::Node(j) if j as usize == i + 1 => None,
                t => Some(t),
            };
            let false_target = Some(bhav.target(node.false_target)).filter(|&t| t != Target::Error);
            for t in [true_target, false_target].into_iter().flatten() {
                if let Target::Node(j) = t {
                    labelled[j as usize] = true;
                }
            }
            (true_target, false_target)
        })
        .collect();
    let lines: Vec<_> = bhav.nodes.iter().map(|n| instruction(bhav, n)).collect();
    let width = lines
        .iter()
        .map(|(text, _)| text.len())
        .max()
        .unwrap_or(0)
        .min(TARGET_COLUMN);
    for (i, ((node, (text, unused)), (true_target, false_target))) in
        bhav.nodes.iter().zip(&lines).zip(&branches).enumerate()
    {
        if labelled[i] {
            writeln!(o, "n{i}:").unwrap();
        }
        let mut tail = Vec::new();
        if let Some(t) = true_target {
            tail.push(format!("-> {}", target(*t)));
        }
        if let Some(t) = false_target {
            tail.push(format!("else {}", target(*t)));
        }
        if !unused.is_empty() {
            tail.push(format!(" {unused}"));
        }
        if node.opcode >= 0x100
            && let Some(name) = names.tree(node.opcode)
        {
            tail.push(format!(" // {name}"));
        }
        if tail.is_empty() {
            writeln!(o, "    {text}").unwrap();
        } else {
            writeln!(o, "    {text:<width$} {}", tail.join(" ")).unwrap();
        }
    }
    o.push_str("}\n");
    out
}

/// The instruction text and its unused operand bytes.
fn instruction(bhav: &Bhav, node: &Node) -> (String, Unused) {
    let version = match node.node_version {
        0 => String::new(),
        v => format!(".v{v}"),
    };
    let operand_len = bhav.layout().operand_len;
    let raw = |ops: &[u8; 16]| bytes(trim_zeros(&ops[..operand_len]));
    match Form::decode(node, bhav.format) {
        Form::Expr(e, unused) if version.is_empty() => (e.to_string(), unused),
        Form::Expr(e, unused) => (format!("expr{version} {e}"), unused),
        Form::Call(args, unused) => (format!("call{version} {} {args}", callee(node.opcode)), unused),
        Form::Prim(p, unused) => {
            let m = mnemonic::name(node.opcode as u8).unwrap_or("prim");
            (format!("{m}{version}{}", p.args()), unused)
        }
        Form::Raw(ops) if node.opcode >= 0x100 => (
            format!("call{version} {} {}", callee(node.opcode), raw(&ops)),
            Unused::default(),
        ),
        Form::Raw(ops) => match mnemonic::name(node.opcode as u8) {
            Some(m) => (format!("{m}{version} {}", raw(&ops)), Unused::default()),
            None => (
                format!("prim{version} 0x{:02X} {}", node.opcode, raw(&ops)),
                Unused::default(),
            ),
        },
    }
}

fn callee(opcode: u16) -> String {
    match scope_name(opcode as u32) {
        Some(scope) => format!("{scope} 0x{opcode:04X}"),
        None => format!("0x{opcode:04X}"),
    }
}

fn target(t: Target) -> String {
    match t {
        Target::Node(i) => format!("n{i}"),
        Target::True => "true".to_owned(),
        Target::False => "false".to_owned(),
        Target::Error => "error".to_owned(),
        Target::Invalid(v) => format!("invalid(0x{v:X})"),
    }
}

fn trim_zeros(b: &[u8]) -> &[u8] {
    &b[..b.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1)]
}

fn bytes(b: &[u8]) -> String {
    let hex: Vec<_> = b.iter().map(|x| format!("{x:02X}")).collect();
    format!("[{}]", hex.join(" "))
}

fn quote(name: &[u8]) -> String {
    let mut s = String::from("\"");
    for &b in name {
        match b {
            b'"' => s.push_str("\\\""),
            b'\\' => s.push_str("\\\\"),
            0x20..=0x7E => s.push(b as char),
            _ => write!(s, "\\x{b:02X}").unwrap(),
        }
    }
    s.push('"');
    s
}
