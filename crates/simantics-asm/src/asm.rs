//! `.sasm` text → BHAV.

use std::collections::HashMap;

use plumb_resources::bhav::{Bhav, FILENAME_LEN, Layout, Node};
use thiserror::Error;

use crate::cursor::Cursor;
use crate::disasm::scope_name;
use crate::mnemonic;
use crate::operands::{CallArgs, CallMode, EXPRESSION, Expr, Form, Operands, Unused, parse_unused};
use crate::prim::Prim;
use crate::prims;
use crate::symbols::{Frame, Scope, Symbols, Table, is_symbol};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{line}:{column}: {message}")]
pub struct AsmError {
    /// Byte offset in the source.
    pub offset: usize,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// One assembled `bhav` block: the BHAV and the instance its header names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assembled {
    pub instance: u32,
    pub bhav: Bhav,
    /// Where each node's instruction starts in the source.
    pub nodes_at: Vec<usize>,
}

/// Assembles source that uses only the engine's fixed names.
pub fn assemble(src: &str) -> Result<Vec<Assembled>, AsmError> {
    assemble_with(src, |_| Symbols::new())
}

/// Assembles source that may use names: `symbols` gives them for each block's instance.
pub fn assemble_with(src: &str, symbols: impl Fn(u32) -> Symbols) -> Result<Vec<Assembled>, AsmError> {
    assemble_allocated(src, |_| None, symbols)
}

/// Like [`assemble_with`], for source with blocks that leave out their instance:
/// `allocated` gives those by tree name.
pub fn assemble_allocated(
    src: &str,
    allocated: impl Fn(&[u8]) -> Option<u32>,
    symbols: impl Fn(u32) -> Symbols,
) -> Result<Vec<Assembled>, AsmError> {
    let mut c = Cursor::new(src);
    let mut out = Vec::new();
    while !c.at_end() {
        out.push(block(&mut c, &allocated, &symbols)?);
    }
    Ok(out)
}

/// A `bhav` block's instance (`None` when left out) and name.
pub type Declared = (Option<u32>, Vec<u8>);

/// Every `bhav` block's instance and name, read without assembling the bodies: what other trees
/// need in order to call these by name before they are assembled.
pub fn declared_trees(src: &str) -> Result<Vec<Declared>, AsmError> {
    let mut c = Cursor::new(src);
    let mut out = Vec::new();
    while !c.at_end() {
        c.expect_keyword("bhav")?;
        let instance = instance(&mut c)?;
        out.push((instance, c.string()?));
        c.expect("{")?;
        let mut depth = 1;
        while depth > 0 {
            match c.peek() {
                None => return Err(c.error("unclosed `{`")),
                Some('"') => drop(c.string()?),
                Some(ch) => {
                    depth += (ch == '{') as i32 - (ch == '}') as i32;
                    c.set_pos(c.pos() + ch.len_utf8());
                }
            }
        }
    }
    Ok(out)
}

/// A block's instance, unless the name follows `bhav` directly.
fn instance(c: &mut Cursor) -> Result<Option<u32>, AsmError> {
    match c.peek() {
        Some('"') => Ok(None),
        _ => Ok(Some(c.u32()?)),
    }
}

const DEFAULT_FORMAT: u16 = 0x8009;

/// Exit names and the keywords that can follow an instruction, which can't be labels.
const RESERVED: &[&str] = &["true", "false", "error", "invalid", "else", "unused"];

enum TargetRef<'a> {
    /// No `->`: the next node. The position is where the target would have been written.
    Next(usize),
    Label(&'a str, usize),
    True,
    False,
    Error,
    Invalid(u16, usize),
}

struct PendingNode<'a> {
    opcode: u16,
    node_version: u8,
    operands: Operands,
    true_target: TargetRef<'a>,
    false_target: TargetRef<'a>,
}

fn block<'a>(
    c: &mut Cursor<'a>,
    allocated: &impl Fn(&[u8]) -> Option<u32>,
    symbols: &impl Fn(u32) -> Symbols,
) -> Result<Assembled, AsmError> {
    c.expect_keyword("bhav")?;
    let given = instance(c)?;
    c.skip_ws();
    let name_at = c.pos();
    let name = c.string()?;
    if name.contains(&0) {
        return Err(c.error_at(name_at, "the name can't contain NUL"));
    }
    let instance = given.or_else(|| allocated(&name)).ok_or_else(|| {
        c.error_at(
            name_at,
            "no instance: write one after `bhav`, or build in a source tree, which allocates one",
        )
    })?;
    c.symbols = symbols(instance);
    c.expect("{")?;
    c.frame = Frame::new();

    let mut format = DEFAULT_FORMAT;
    let (mut arg_count, mut local_count, mut tree_type, mut header_flag) = (0, 0, 0, 0);
    let mut tree_version = 0;
    let mut cache_flags = None;
    let mut filename_tail = Vec::new();
    let mut trailing = Vec::new();
    let mut seen = Vec::new();
    while let Some(field) = c.peek_ident() {
        if !matches!(
            field,
            "format"
                | "args"
                | "locals"
                | "tree_type"
                | "header_flag"
                | "tree_version"
                | "cache_flags"
                | "filename_tail"
                | "trailing"
        ) {
            break;
        }
        let at = c.pos();
        c.ident();
        if seen.contains(&field) {
            return Err(c.error_at(at, format!("`{field}` given twice")));
        }
        seen.push(field);
        match field {
            "format" => format = c.u16()?,
            "args" => (arg_count, c.frame.params) = declaration(c)?,
            "locals" => (local_count, c.frame.locals) = declaration(c)?,
            "tree_type" => tree_type = c.u8()?,
            "header_flag" => header_flag = c.u8()?,
            "tree_version" => tree_version = c.u32()?,
            "cache_flags" => cache_flags = Some((at, c.u8()?)),
            "filename_tail" => filename_tail = c.bytes()?,
            _ => trailing = c.bytes()?,
        }
    }
    let layout = Layout::for_format(format);
    if let Some((at, _)) = cache_flags
        && !layout.has_cache_flags
    {
        return Err(c.error_at(at, "cache_flags needs format 0x8009 or later"));
    }

    let mut filename = [0; FILENAME_LEN];
    let stored_len = if filename_tail.is_empty() {
        name.len()
    } else {
        name.len() + 1 + filename_tail.len()
    };
    if stored_len > FILENAME_LEN {
        return Err(c.error_at(name_at, format!("name and filename_tail exceed {FILENAME_LEN} bytes")));
    }
    filename[..name.len()].copy_from_slice(&name);
    if !filename_tail.is_empty() {
        filename[name.len() + 1..stored_len].copy_from_slice(&filename_tail);
    }

    let mut labels = HashMap::new();
    let mut pending = Vec::new();
    let mut nodes_at = Vec::new();
    while !c.eat("}") {
        if c.at_end() {
            return Err(c.error("expected `}`"));
        }
        let start = c.pos();
        if let Some(label) = c.ident() {
            if c.eat(":") {
                if RESERVED.contains(&label) {
                    return Err(c.error_at(start, format!("`{label}` can't be a label")));
                }
                if labels.insert(label, pending.len()).is_some() {
                    return Err(c.error_at(start, format!("label `{label}` defined twice")));
                }
            } else {
                c.set_pos(start);
            }
        }
        c.skip_ws();
        nodes_at.push(c.pos());
        pending.push(node(c, format, layout)?);
    }

    let max_index = if layout.wide_targets { 0xFFFB } else { 0xFC };
    if pending.len() > 0xFFFF {
        return Err(c.error("more than 65535 nodes"));
    }
    let check_index = |index: usize, at: usize| {
        if index > max_index {
            return Err(c.error_at(at, format!("node {index} can't be a target in format 0x{format:04X}")));
        }
        Ok(index as u16)
    };
    let resolve = |i: usize, t: &TargetRef| -> Result<u16, AsmError> {
        let (error, true_, false_) = if layout.wide_targets {
            (0xFFFC, 0xFFFD, 0xFFFE)
        } else {
            (0xFD, 0xFE, 0xFF)
        };
        Ok(match *t {
            TargetRef::True => true_,
            TargetRef::False => false_,
            TargetRef::Error => error,
            TargetRef::Invalid(v, at) => {
                if !layout.wide_targets && v > 0xFF {
                    return Err(c.error_at(at, "format below 0x8007 has 8-bit targets"));
                }
                v
            }
            TargetRef::Next(at) => {
                if i + 1 == pending.len() {
                    return Err(c.error_at(at, "the last node needs a true target (`-> …`)"));
                }
                check_index(i + 1, at)?
            }
            TargetRef::Label(name, at) => {
                let index = *labels
                    .get(name)
                    .ok_or_else(|| c.error_at(at, format!("unknown label `{name}`")))?;
                check_index(index, at)?
            }
        })
    };
    let nodes = pending
        .iter()
        .enumerate()
        .map(|(i, p)| {
            Ok(Node {
                opcode: p.opcode,
                true_target: resolve(i, &p.true_target)?,
                false_target: resolve(i, &p.false_target)?,
                node_version: p.node_version,
                operands: p.operands,
            })
        })
        .collect::<Result<_, AsmError>>()?;

    Ok(Assembled {
        instance,
        bhav: Bhav {
            filename,
            format,
            tree_type,
            arg_count,
            local_count,
            header_flag,
            tree_version,
            cache_flags: layout.has_cache_flags.then(|| cache_flags.map_or(0, |(_, f)| f)),
            nodes,
            trailing,
        },
        nodes_at,
    })
}

/// `2`, or names like `sim, _, target` (`_` for a value without a name).
fn declaration(c: &mut Cursor) -> Result<(u8, Table), AsmError> {
    if matches!(c.peek(), Some(ch) if ch.is_ascii_digit()) {
        return Ok((c.u8()?, Table::new()));
    }
    let mut names = Vec::new();
    loop {
        c.skip_ws();
        let at = c.pos();
        let name = c.ident().ok_or_else(|| c.error("expected a count or names"))?;
        if name == "_" {
            names.push(None);
        } else if !is_symbol(name) {
            return Err(c.error_at(at, format!("`{name}` can't be a name")));
        } else if names.iter().flatten().any(|n: &String| n == name) {
            return Err(c.error_at(at, format!("`{name}` given twice")));
        } else {
            names.push(Some(name.to_owned()));
        }
        if !c.eat(",") {
            break;
        }
    }
    let count = u8::try_from(names.len()).map_err(|_| c.error("at most 255"))?;
    Ok((count, Table::from_names(names)))
}

fn node<'a>(c: &mut Cursor<'a>, format: u16, layout: Layout) -> Result<PendingNode<'a>, AsmError> {
    c.skip_ws();
    let start = c.pos();
    let (opcode, node_version, mut form, operands_at) = instruction(c, format, layout)?;
    if node_version != 0 && !layout.has_node_version {
        return Err(c.error_at(start, "node versions need format 0x8005 or later"));
    }
    c.skip_ws();
    let true_target = if c.eat("->") {
        target(c)?
    } else {
        TargetRef::Next(c.pos())
    };
    let false_target = if c.eat_keyword("else") {
        target(c)?
    } else {
        TargetRef::Error
    };

    if c.peek_ident() == Some("unused") {
        if matches!(form, Form::Raw(_)) {
            return Err(c.error("raw operands have no unused bytes"));
        }
        let bytes = parse_unused(c, &form.unused_mask())?;
        form.set_unused(bytes);
    }
    let operands = form.encode();
    if let Form::Call(args, _) = &form {
        let read_as = CallMode::of(&operands, format);
        if read_as != args.mode() {
            return Err(c.error_at(
                operands_at,
                format!("in format 0x{format:04X} the game would read these arguments as {read_as}"),
            ));
        }
    }
    if operands[layout.operand_len..].iter().any(|&b| b != 0) {
        return Err(c.error_at(start, "these operands need format 0x8003 or later (16 operand bytes)"));
    }
    Ok(PendingNode {
        opcode,
        node_version,
        operands,
        true_target,
        false_target,
    })
}

fn target<'a>(c: &mut Cursor<'a>) -> Result<TargetRef<'a>, AsmError> {
    c.skip_ws();
    let at = c.pos();
    let name = c
        .ident()
        .ok_or_else(|| c.error("expected a label, true, false, error or invalid(…)"))?;
    Ok(match name {
        "true" => TargetRef::True,
        "false" => TargetRef::False,
        "error" => TargetRef::Error,
        "invalid" => {
            c.expect("(")?;
            let v = c.u16()?;
            c.expect(")")?;
            TargetRef::Invalid(v, at)
        }
        label => TargetRef::Label(label, at),
    })
}

/// Parses an instruction up to its targets: opcode, node version, operands and where the
/// operands start (for error messages).
fn instruction(c: &mut Cursor, format: u16, layout: Layout) -> Result<(u16, u8, Form, usize), AsmError> {
    let Some(word) = c
        .peek_ident()
        .filter(|w| matches!(*w, "call" | "prim") || mnemonic::opcode(w).is_some())
    else {
        let at = c.pos();
        return Ok((EXPRESSION, 0, Form::Expr(Expr::parse(c)?, Unused::default()), at));
    };
    c.ident();
    let version = if c.eat_here(".v") { c.u8()? } else { 0 };
    let raw = |c: &mut Cursor| -> Result<Form, AsmError> {
        c.skip_ws();
        let at = c.pos();
        let bytes = c.bytes()?;
        if bytes.len() > layout.operand_len {
            return Err(c.error_at(
                at,
                format!("format 0x{format:04X} has {} operand bytes", layout.operand_len),
            ));
        }
        let mut ops = [0; 16];
        ops[..bytes.len()].copy_from_slice(&bytes);
        Ok(Form::Raw(ops))
    };
    let (opcode, form) = match word {
        "call" => {
            let scope = c.ident();
            c.skip_ws();
            let at = c.pos();
            let opcode = if c.peek() == Some('"') {
                let name = String::from_utf8_lossy(&c.string()?).into_owned();
                let scope = scope
                    .and_then(|s| Scope::ALL.into_iter().find(|x| x.name() == s))
                    .ok_or_else(|| c.error_at(at, "a call by name needs private, semiglobal or global"))?;
                c.symbols.tree_by_name(scope, &name).ok_or_else(|| {
                    let hint = if c.symbols.has(scope) {
                        ""
                    } else {
                        " (no names given; assemble with a context package)"
                    };
                    c.error_at(at, format!("no single {} tree named \"{name}\"{hint}", scope.name()))
                })?
            } else {
                c.u16()?
            };
            if opcode < 0x100 {
                return Err(c.error_at(at, "call opcodes start at 0x0100"));
            }
            if scope != scope_name(opcode as u32) {
                return Err(c.error_at(
                    at,
                    match scope_name(opcode as u32) {
                        Some(s) => format!("0x{opcode:04X} is a {s} tree"),
                        None => format!("0x{opcode:04X} has no scope; write `call 0x{opcode:04X}`"),
                    },
                ));
            }
            if c.peek() == Some('[') {
                (opcode, raw(c)?)
            } else {
                (opcode, Form::Call(CallArgs::parse(c)?, Unused::default()))
            }
        }
        "prim" => (c.u8()? as u16, raw(c)?),
        m => {
            let opcode = mnemonic::opcode(m).unwrap() as u16;
            if c.peek() == Some('[') {
                (opcode, raw(c)?)
            } else if opcode == EXPRESSION {
                (opcode, Form::Expr(Expr::parse(c)?, Unused::default()))
            } else {
                let spec = prims::spec(opcode as u8)
                    .ok_or_else(|| c.error(format!("`{m}` has no decoded form yet; give raw operands `[..]`")))?;
                (opcode, Form::Prim(Prim::parse(c, spec, version)?, Unused::default()))
            }
        }
    };
    c.skip_ws();
    Ok((opcode, version, form, c.pos()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disasm::disassemble;
    use crate::symbols::Context;

    const SAMPLE: &str = r#"
// A hand-written tree.
bhav 0x1003 "Juggle - Can Juggle" {
    args 1
    locals 1
    tree_version 0xFFFF8009

    stack.id = param[0]
    stack.person[58] >= bcon(global 0x0105, 2)     else false
    call global 0x0123 (param[0], 5)
    local[0] = temp[0]
    local[0] > 20                                   -> true else false
    dialog.v1 [04 00 1A]                            -> invalid(0xFFFF) else extra
extra:
    call.v1 private 0x1004 params                   -> true  unused(b0: 0xFF)
    temp[0] += 1                                    -> extra  unused(b8: 0x01, b9: 0x02)
}
"#;

    #[test]
    fn assembles_and_round_trips() {
        let out = assemble(SAMPLE).unwrap();
        let Assembled { instance, bhav, .. } = &out[0];
        assert_eq!(*instance, 0x1003);
        assert_eq!(bhav.name(), "Juggle - Can Juggle");
        assert_eq!(bhav.format, 0x8009);
        assert_eq!(bhav.cache_flags, Some(0));
        assert_eq!(bhav.nodes.len(), 8);
        assert_eq!(bhav.nodes[6].operands[0], 0xFF);
        assert_eq!(bhav.nodes[6].operands[12], 2);
        assert_eq!(bhav.nodes[7].operands[8..10], [1, 2]);
        assert_eq!(bhav.nodes[7].true_target, 6);
        assert_eq!(bhav.nodes[0].true_target, 1);
        assert_eq!(bhav.nodes[0].false_target, 0xFFFC);
        assert_eq!(bhav.nodes[1].false_target, 0xFFFE);
        assert_eq!(bhav.nodes[5].true_target, 0xFFFF);
        assert_eq!(bhav.nodes[5].false_target, 6);
        assert_eq!(bhav.nodes[5].node_version, 1);
        assert_eq!(bhav.nodes[2].operands[..6], [0x09, 0, 0, 0x07, 5, 0]);
        assert_eq!(bhav.nodes[2].operands[12], 1);

        let text = disassemble(*instance, bhav, Context::empty());
        let again = assemble(&text).unwrap();
        assert_eq!(again[0].bhav.to_bytes(), bhav.to_bytes(), "{text}");
    }

    #[test]
    fn names_round_trip() {
        use std::sync::Arc;

        use crate::symbols::{Frame, Layer, Table};

        let mut private = Layer::default();
        private.attrs = Table::from_labels(&["Power (Off/On)", "Channel"]);
        private.add_tree(0x1004, "Juggle - Drop".to_owned());
        private.add_constants(0x1000, "Tuning", &["Max Balls"]);
        let mut global = Layer::default();
        global.add_tree(0x0123, "Wait".to_owned());
        global.add_constants(0x0105, "Tuning", &[] as &[&str]);
        let symbols = Symbols {
            layers: [Some(Arc::new(private)), None, Some(Arc::new(global))],
            objects: None,
        };
        let frame = Frame {
            params: Table::from_labels(&["Ball Count"]),
            locals: Table::new(),
        };
        let src = r#"
bhav 0x1003 "x" {
    args ball_count
    locals 1
    me.attr.power = private.tuning.max_balls
    param.ball_count == global.tuning[2]
    call private "Juggle - Drop" temps
    call global "Wait" (me.attr.channel, global.hour) -> true
}
"#;
        let out = assemble_with(src, |_| symbols.clone()).unwrap();
        let bhav = &out[0].bhav;
        assert_eq!(bhav.arg_count, 1);
        assert_eq!(bhav.nodes[0].operands[..8], [0, 0, 0, 0, 0, 5, 0x00, 0x1A]);
        assert_eq!(bhav.nodes[2].opcode, 0x1004);
        let cx = Context {
            symbols: &symbols,
            frame: &frame,
        };
        let text = disassemble(0x1003, bhav, cx);
        assert!(text.contains("me.attr.power = private.tuning.max_balls"), "{text}");
        assert!(
            text.contains("call global \"Wait\" (me.attr.channel, global.hour)"),
            "{text}"
        );
        let again = assemble_with(&text, |_| symbols.clone()).unwrap();
        assert_eq!(again[0].bhav.to_bytes(), bhav.to_bytes(), "{text}");
        assert!(assemble(&text).is_err());
    }

    #[test]
    fn keeps_filename_tail_and_trailing_bytes() {
        let src = "bhav 0x2000 \"A\\x80\\\"\" { format 0x8001 filename_tail [55] trailing [00 01] \
                   n0: random [01] -> n0 else true }";
        let bhav = &assemble(src).unwrap()[0].bhav;
        assert_eq!(&bhav.filename[..5], b"A\x80\"\0\x55");
        assert_eq!(bhav.cache_flags, None);
        assert_eq!(bhav.trailing, [0, 1]);
        assert_eq!(bhav.nodes[0].true_target, 0);
        assert_eq!(bhav.nodes[0].false_target, 0xFE);
        let text = disassemble(0x2000, bhav, Context::empty());
        assert_eq!(assemble(&text).unwrap()[0].bhav, *bhav, "{text}");
    }

    #[test]
    fn instances_can_be_left_out() {
        let src = "bhav \"A\" { local[0] = 1 -> true else true }";
        let out = assemble_allocated(src, |name| (name == b"A").then_some(0x1004), |_| Symbols::new()).unwrap();
        assert_eq!(out[0].instance, 0x1004);
        assert_eq!(declared_trees(src).unwrap(), [(None, b"A".to_vec())]);
        assert!(assemble(src).unwrap_err().message.contains("no instance"));
    }

    #[test]
    fn reports_errors_with_positions() {
        let err = |src: &str| assemble(src).unwrap_err();
        assert!(err("bhav 1 \"x\" { local[0] = 1 }").message.contains("last node"));
        assert!(
            err("bhav 1 \"x\" { else: local[0] = 1 -> true }")
                .message
                .contains("label")
        );
        let e = err("bhav 1 \"x\" {\n  n0: local[0] = 1 -> nowhere\n}");
        assert_eq!((e.line, e.column), (2, 23));
        assert!(e.message.contains("nowhere"));
        assert!(
            err("bhav 1 \"x\" { format 0x8002 call global 0x100 (param[0]) -> true }")
                .message
                .contains("literals")
        );
        assert!(
            err("bhav 1 \"x\" { format 0x8007 call literals 0x100 temps -> true }")
                .message
                .contains("global")
        );
        assert!(
            err("bhav 1 \"x\" { format 0x8004 expr.v1 local[0] = 1 -> true }")
                .message
                .contains("0x8005")
        );
        assert!(
            err("bhav 1 \"x\" { format 0x8001 sleep [00 00 00 00 00 00 00 00 01] -> true }")
                .message
                .contains("8 operand")
        );
        assert!(
            err("bhav 1 \"x\" { true: local[0] = 1 -> true }")
                .message
                .contains("label")
        );
        assert!(
            err("bhav 1 \"x\" { format 0x8007 cache_flags 1 }")
                .message
                .contains("0x8009")
        );
        // Literal argument 6's low byte is the mode flag byte.
        assert!(
            err("bhav 1 \"x\" { call global 0x100 literals(0, 0, 0, 0, 0, 0, 1) -> true }")
                .message
                .contains("values")
        );
    }
}
