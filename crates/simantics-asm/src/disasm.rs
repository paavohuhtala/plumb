//! BHAV → `.sasm` text.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use plumb_resources::bhav::{Bhav, Node, Target};

use crate::mnemonic;
use crate::operands::{Form, Unused};
use crate::owner::LITERAL;
use crate::prim::{Prim, Value};
use crate::symbols::{Context, Frame, Scope, Symbols, Table};

/// The scope keyword for a call opcode or BHAV instance, if it has one.
pub fn scope_name(instance: u32) -> Option<&'static str> {
    Scope::of_tree(instance).map(Scope::name)
}

/// Instructions are padded to this width so targets line up, unless one is longer.
const TARGET_COLUMN: usize = 44;

/// Strings quoted in notes are cut to this many characters.
const NOTE_LEN: usize = 60;

/// Disassembles `bhav` with the names `cx` gives. Parameters and locals beyond the header's
/// counts keep their numbers, since the header declares the names.
pub fn disassemble(instance: u32, bhav: &Bhav, cx: Context) -> String {
    disassemble_with(instance, bhav, cx, true).text
}

/// A disassembled tree with the line each node is on.
pub struct Disassembly {
    pub text: String,
    /// The 0-based line of each node's instruction, by node index.
    pub lines: Vec<u32>,
}

/// [`disassemble`], or with `exact` false only what the game reads: no `unused(…)` operand
/// bits, no fields the game stores but ignores, and no bytes after the name or the nodes. That
/// text is for reading and doesn't assemble back to the same bytes.
pub fn disassemble_with(instance: u32, bhav: &Bhav, cx: Context, exact: bool) -> Disassembly {
    disassemble_annotated(instance, bhav, cx, exact, &BTreeMap::new())
}

/// [`disassemble_with`], with each of `comments` as `//` lines above its node.
pub fn disassemble_annotated(
    instance: u32,
    bhav: &Bhav,
    cx: Context,
    exact: bool,
    comments: &BTreeMap<u16, String>,
) -> Disassembly {
    let frame = Frame {
        params: cx.frame.params.truncated(bhav.arg_count as u16),
        locals: cx.frame.locals.truncated(bhav.local_count as u16),
    };
    let cx = Context {
        symbols: cx.symbols,
        frame: &frame,
    };
    let own_scope = Scope::of_tree(instance);
    let mut out = String::new();
    let o = &mut out;
    let name_len = bhav
        .filename
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(bhav.filename.len());
    writeln!(o, "bhav 0x{instance:04X} {} {{", quote(&bhav.filename[..name_len])).unwrap();
    writeln!(o, "    format 0x{:04X}", bhav.format).unwrap();
    writeln!(o, "    args {}", declaration(&frame.params, bhav.arg_count)).unwrap();
    writeln!(o, "    locals {}", declaration(&frame.locals, bhav.local_count)).unwrap();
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
    if exact && tail.iter().any(|&b| b != 0) {
        writeln!(o, "    filename_tail {}", bytes(trim_zeros(tail))).unwrap();
    }
    if exact && !bhav.trailing.is_empty() {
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
    let lines: Vec<_> = bhav
        .nodes
        .iter()
        .map(|n| instruction(bhav, n, cx, own_scope, exact))
        .collect();
    let mut node_lines = Vec::with_capacity(lines.len());
    let width = lines
        .iter()
        .map(|line| line.text.len())
        .max()
        .unwrap_or(0)
        .min(TARGET_COLUMN);
    let mut line_no = o.bytes().filter(|&b| b == b'\n').count() as u32;
    for (i, (line, (true_target, false_target))) in lines.iter().zip(&branches).enumerate() {
        if labelled[i] {
            writeln!(o, "n{i}:").unwrap();
            line_no += 1;
        }
        if let Some(comment) = u16::try_from(i).ok().and_then(|n| comments.get(&n)) {
            for text in comment.lines() {
                writeln!(o, "    // {text}").unwrap();
                line_no += 1;
            }
        }
        node_lines.push(line_no);
        line_no += 1;
        let mut tail = Vec::new();
        if let Some(t) = true_target {
            tail.push(format!("-> {}", target(*t)));
        }
        if let Some(t) = false_target {
            tail.push(format!("else {}", target(*t)));
        }
        if exact && !line.unused.is_empty() {
            tail.push(format!(" {}", line.unused));
        }
        if !line.notes.is_empty() {
            tail.push(format!(" // {}", line.notes.join("; ")));
        }
        if tail.is_empty() {
            writeln!(o, "    {}", line.text).unwrap();
        } else {
            writeln!(o, "    {:<width$} {}", line.text, tail.join(" ")).unwrap();
        }
    }
    o.push_str("}\n");
    Disassembly {
        text: out,
        lines: node_lines,
    }
}

/// `2`, or `sim, _, target` when some of the values have names.
fn declaration(names: &Table, count: u8) -> String {
    if names.is_empty() {
        return count.to_string();
    }
    let items: Vec<_> = (0..count as u16).map(|i| names.name(i).unwrap_or("_")).collect();
    items.join(", ")
}

struct Line {
    text: String,
    unused: Unused,
    /// What numbers in the line stand for: tree names, strings, object names.
    notes: Vec<String>,
}

/// A node as an inspector shows it: what it runs, and its operands as named fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeView {
    /// The primitive's mnemonic, or for a call the tree it calls.
    pub runs: String,
    /// `(field, value)` pairs, as `.sasm` writes them.
    pub fields: Vec<(String, String)>,
}

/// [`NodeView`] of `node` in `bhav`, with the names `cx` gives.
pub fn node_view(bhav: &Bhav, node: &Node, cx: Context) -> NodeView {
    let operand_len = bhav.layout().operand_len;
    let raw = |ops: &[u8; 16]| vec![("bytes".to_owned(), bytes(trim_zeros(&ops[..operand_len])))];
    let callee = || match cx.symbols.unique_tree(node.opcode) {
        Some(name) => name.to_owned(),
        None => match scope_name(node.opcode as u32) {
            Some(scope) => format!("{scope} 0x{:04X}", node.opcode),
            None => format!("0x{:04X}", node.opcode),
        },
    };
    let mnemonic = || {
        mnemonic::name(node.opcode as u8)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("prim 0x{:02X}", node.opcode))
    };
    let (runs, fields) = match Form::decode(node, bhav.format) {
        Form::Expr(e, _) => (mnemonic(), vec![("expression".to_owned(), e.show(cx))]),
        Form::Call(args, _) => (callee(), vec![("arguments".to_owned(), args.show(cx))]),
        Form::Prim(p, _) => (
            mnemonic(),
            p.shown_fields(cx)
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
        ),
        Form::Raw(ops) if node.opcode >= 0x100 => (callee(), raw(&ops)),
        Form::Raw(ops) => (mnemonic(), raw(&ops)),
    };
    NodeView { runs, fields }
}

fn instruction(bhav: &Bhav, node: &Node, cx: Context, own_scope: Option<Scope>, exact: bool) -> Line {
    let version = match node.node_version {
        0 => String::new(),
        v => format!(".v{v}"),
    };
    let operand_len = bhav.layout().operand_len;
    let raw = |ops: &[u8; 16]| bytes(trim_zeros(&ops[..operand_len]));
    let mut notes = Vec::new();
    let callee = |notes: &mut Vec<String>| match cx.symbols.unique_tree(node.opcode) {
        Some(name) => format!(
            "{} {}",
            scope_name(node.opcode as u32).unwrap_or_default(),
            quote(name.as_bytes())
        ),
        None => {
            notes.extend(cx.symbols.tree(node.opcode).map(str::to_owned));
            match scope_name(node.opcode as u32) {
                Some(scope) => format!("{scope} 0x{:04X}", node.opcode),
                None => format!("0x{:04X}", node.opcode),
            }
        }
    };
    let (text, unused) = match Form::decode(node, bhav.format) {
        Form::Expr(e, unused) if version.is_empty() => (e.show(cx), unused),
        Form::Expr(e, unused) => (format!("expr{version} {}", e.show(cx)), unused),
        Form::Call(args, unused) => (
            format!("call{version} {} {}", callee(&mut notes), args.show(cx)),
            unused,
        ),
        Form::Prim(p, unused) => {
            notes = prim_notes(&p, cx.symbols, own_scope);
            let m = mnemonic::name(node.opcode as u8).unwrap_or("prim");
            let args = if exact { p.args(cx) } else { p.args_read(cx) };
            (format!("{m}{version}{args}"), unused)
        }
        Form::Raw(ops) if node.opcode >= 0x100 => (
            format!("call{version} {} {}", callee(&mut notes), raw(&ops)),
            Unused::default(),
        ),
        Form::Raw(ops) => match mnemonic::name(node.opcode as u8) {
            Some(m) => (format!("{m}{version} {}", raw(&ops)), Unused::default()),
            None => (
                format!("prim{version} 0x{:02X} {}", node.opcode, raw(&ops)),
                Unused::default(),
            ),
        },
    };
    Line { text, unused, notes }
}

/// What a primitive's number refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimRef {
    /// A STR# entry, 0-based.
    String { scope: Scope, table: u16, index: u16 },
    /// An object, by GUID.
    Guid(u32),
}

/// The fields of `p` that name a string or an object, by field name; a string's scope is the
/// first that has it, of those the game looks in. `own_scope` is the scope of the tree `p` is
/// in.
pub fn prim_refs(p: &Prim, symbols: &Symbols, own_scope: Option<Scope>) -> Vec<(&'static str, PrimRef)> {
    let num = |name| match p.value(name) {
        Some(Value::Num(n)) => Some(*n),
        Some(Value::Ref(r)) if r.owner == LITERAL => Some(r.value as u32),
        _ => None,
    };
    let flag = |name| matches!(p.value(name), Some(Value::Flag(true)));
    // The first scope with the entry, else the first one.
    let string = |scopes: &[Option<Scope>], table: u32, index: u32| {
        let (table, index) = (u16::try_from(table).ok()?, u16::try_from(index).ok()?);
        let scopes: Vec<Scope> = scopes.iter().flatten().copied().collect();
        let scope = scopes
            .iter()
            .copied()
            .find(|&s| symbols.string(s, table, index as usize).is_some())
            .or(scopes.first().copied())?;
        Some(PrimRef::String { scope, table, index })
    };
    let mut refs = Vec::new();
    let mut push = |field, r: Option<PrimRef>| refs.extend(r.map(|r| (field, r)));
    match p.opcode {
        // Animations: STR# `table` in the tree's group; 0x80 is the global adult table.
        0x6A..=0x6C => {
            if let (Some(anim), Some(table)) = (num("anim"), num("table")) {
                push(
                    "anim",
                    match table {
                        0x80 => string(&[Some(Scope::Global)], 0x81, anim),
                        t => string(&[own_scope, Some(Scope::Private)], t, anim),
                    },
                );
            }
        }
        // Object animations: STR# 0x86 in the object's group.
        0x69 => push(
            "anim",
            num("anim").and_then(|a| string(&[own_scope, Some(Scope::Private)], 0x86, a)),
        ),
        // Run Tree by Name: STR# 0x12F, entry `name`.
        0x1C => {
            let scope = match num("strings") {
                Some(1) => Scope::Global,
                Some(2) => Scope::Semiglobal,
                _ => Scope::Private,
            };
            push(
                "name",
                num("name")
                    .filter(|&n| n > 0)
                    .and_then(|n| string(&[Some(scope)], 0x12F, n - 1)),
            );
        }
        // Dialog: the message, STR# 0x12D.
        0x24 if !flag("message_from_temp") => {
            let scope = if flag("global_strings") {
                Scope::Global
            } else if flag("semiglobal_strings") {
                Scope::Semiglobal
            } else {
                Scope::Private
            };
            push(
                "message",
                num("message")
                    .filter(|&n| n > 0)
                    .and_then(|n| string(&[Some(scope)], 0x12D, n - 1)),
            );
        }
        _ => {}
    }
    push("guid", num("guid").map(PrimRef::Guid));
    refs
}

/// Notes on what `p`'s numbers refer to: strings quoted, objects by name.
pub fn prim_notes(p: &Prim, symbols: &Symbols, own_scope: Option<Scope>) -> Vec<String> {
    prim_refs(p, symbols, own_scope)
        .into_iter()
        .filter_map(|(_, r)| match r {
            PrimRef::String { scope, table, index } => symbols.string(scope, table, index as usize).map(quote_note),
            PrimRef::Guid(guid) => symbols.object(guid).map(str::to_owned),
        })
        .collect()
}

fn quote_note(text: &str) -> String {
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut cut: String = text.chars().take(NOTE_LEN).collect();
    if cut.len() < text.len() {
        cut.push('…');
    }
    format!("\"{cut}\"")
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
