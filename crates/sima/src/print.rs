//! The formatter: prints a syntax tree in canonical form (`docs/sima-reference.md`, "Canonical
//! form"), so decompiled and hand-written code look alike.

use std::fmt::Write as _;

use simantics_asm::Context;
use simantics_asm::owner::{DataRef, LITERAL};

use crate::ast::*;

/// Conditions longer than this break before each `||` or `&&` at their top level.
const WIDTH: usize = 100;
const INDENT: &str = "    ";

pub fn file(f: &File, cx: Context) -> String {
    let mut out = String::new();
    for (i, func) in f.functions.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&function(func, cx));
    }
    out
}

pub fn function(f: &Function, cx: Context) -> String {
    let mut p = Printer { cx, out: String::new() };
    p.header(&f.header);
    let mut params: Vec<String> = Vec::new();
    if f.me {
        params.push("me".to_owned());
    }
    for name in &f.params {
        params.push(format!("{}: i16", name.as_deref().unwrap_or("_")));
    }
    let _ = write!(p.out, "fn {}({}) -> bool ", f.name, params.join(", "));
    p.block_body(&f.body, 0, Vec::new());
    p.out.push('\n');
    p.out
}

struct Printer<'a> {
    cx: Context<'a>,
    out: String,
}

/// A condition as printed pieces: the operator joining them at the top level, and each piece
/// with the notes of its nodes.
struct Pieces {
    op: &'static str,
    items: Vec<(String, Vec<String>)>,
}

impl Printer<'_> {
    fn header(&mut self, h: &Header) {
        let mut args = Vec::new();
        if let Some(id) = h.id {
            args.push(format!("0x{id:04X}"));
        }
        if let Some(name) = &h.name {
            args.push(format!("name = {}", quote(name)));
        }
        if h.locals != 0 {
            args.push(format!("locals = {}", h.locals));
        }
        if h.tree_type != 0 {
            args.push(format!("tree_type = {}", h.tree_type));
        }
        if h.tree_version != 0 {
            args.push(format!("tree_version = 0x{:X}", h.tree_version));
        }
        if h.header_flag != 0 {
            args.push(format!("header_flag = 0x{:02X}", h.header_flag));
        }
        if h.cache_flags != 0 {
            args.push(format!("cache_flags = 0x{:02X}", h.cache_flags));
        }
        if args.is_empty() {
            self.out.push_str("#[bhav]\n");
        } else {
            let _ = writeln!(self.out, "#[bhav({})]", args.join(", "));
        }
    }

    /// `{` with `open_notes`, the block's lines one level deeper than `depth`, and `}`
    /// (without a newline).
    fn block_body(&mut self, b: &Block, depth: usize, open_notes: Vec<String>) {
        let _ = writeln!(self.out, "{{{}", notes(open_notes));
        for s in &b.stmts {
            self.stmt(s, depth + 1);
        }
        if let Some(c) = &b.tail {
            let indent = INDENT.repeat(depth + 1);
            self.cond_line(&indent, "", c, "");
        }
        let _ = write!(self.out, "{}}}", INDENT.repeat(depth));
    }

    fn stmt(&mut self, s: &Stmt, depth: usize) {
        let indent = INDENT.repeat(depth);
        let label = s.label.as_ref().map(|l| format!("'{l}: ")).unwrap_or_default();
        let lead = format!("{indent}{label}");
        match &s.kind {
            StmtKind::Assign(a) => {
                let _ = writeln!(self.out, "{lead}{};", self.assign(a));
            }
            StmtKind::Eval(e, on_false) => {
                let text = self.node_expr(e);
                let text = match on_false {
                    OnFalse::Error => format!("{text};"),
                    OnFalse::Return => format!("{text}?;"),
                    OnFalse::Ignore => format!("_ = {text};"),
                };
                let _ = writeln!(
                    self.out,
                    "{lead}{text}{}",
                    notes(e.note().into_iter().map(str::to_owned).collect())
                );
            }
            StmtKind::Assert(c) => self.cond_line(&lead, "assert ", c, ";"),
            StmtKind::Return(c) => self.cond_line(&lead, "return ", c, ";"),
            StmtKind::If(c, then, otherwise) => {
                let n = self.cond_open(&lead, &indent, "if ", c);
                self.block_body(then, depth, n);
                let mut otherwise = otherwise.as_ref();
                while let Some(b) = otherwise {
                    match else_if(b) {
                        Some((c, then, rest)) => {
                            let n = self.cond_open(" else ", &indent, "if ", c);
                            self.block_body(then, depth, n);
                            otherwise = rest;
                        }
                        None => {
                            self.out.push_str(" else ");
                            self.block_body(b, depth, Vec::new());
                            otherwise = None;
                        }
                    }
                }
                self.out.push('\n');
            }
            StmtKind::Loop(b) => {
                let _ = write!(self.out, "{lead}loop ");
                self.block_body(b, depth, Vec::new());
                self.out.push('\n');
            }
            StmtKind::While(c, b) => {
                let n = self.cond_open(&lead, &indent, "while ", c);
                self.block_body(b, depth, n);
                self.out.push('\n');
            }
            StmtKind::Break(l) => {
                let _ = writeln!(self.out, "{lead}break{};", label_suffix(l));
            }
            StmtKind::Continue(l) => {
                let _ = writeln!(self.out, "{lead}continue{};", label_suffix(l));
            }
            StmtKind::Goto(l) => {
                let _ = writeln!(self.out, "{lead}goto '{l};");
            }
            StmtKind::Error => {
                let _ = writeln!(self.out, "{lead}error();");
            }
            StmtKind::FallOffEnd => {
                let _ = writeln!(self.out, "{lead}fall_off_end();");
            }
        }
    }

    /// `lead keyword cond suffix`, broken before each top-level `||` or `&&` when too long.
    fn cond_line(&mut self, lead: &str, keyword: &str, c: &Cond, suffix: &str) {
        let pieces = self.pieces(c);
        let flat = pieces.flat();
        let all_notes: Vec<String> = pieces.items.iter().flat_map(|(_, n)| n.clone()).collect();
        if lead.len() + keyword.len() + flat.len() + suffix.len() <= WIDTH || pieces.items.len() < 2 {
            let _ = writeln!(self.out, "{lead}{keyword}{flat}{suffix}{}", notes(all_notes));
            return;
        }
        let indent: String = lead.chars().take_while(|c| *c == ' ').collect();
        let last = pieces.items.len() - 1;
        for (i, (text, n)) in pieces.items.iter().enumerate() {
            let end = if i == last { suffix } else { "" };
            if i == 0 {
                let _ = writeln!(self.out, "{lead}{keyword}{text}{end}{}", notes(n.clone()));
            } else {
                let _ = writeln!(
                    self.out,
                    "{indent}{INDENT}{} {text}{end}{}",
                    pieces.op,
                    notes(n.clone())
                );
            }
        }
    }

    /// `lead keyword cond ` before a block's `{`, or the broken form with `{` on a line of its
    /// own. Returns the notes that go after the `{`.
    fn cond_open(&mut self, lead: &str, indent: &str, keyword: &str, c: &Cond) -> Vec<String> {
        let pieces = self.pieces(c);
        let flat = pieces.flat();
        // An `else if` continues the line of the closing brace.
        let column = if lead.starts_with(" else") {
            indent.len() + 1 + lead.len()
        } else {
            lead.len()
        };
        if column + keyword.len() + flat.len() + 2 <= WIDTH || pieces.items.len() < 2 {
            let _ = write!(self.out, "{lead}{keyword}{flat} ");
            return pieces.items.into_iter().flat_map(|(_, n)| n).collect();
        }
        for (i, (text, n)) in pieces.items.iter().enumerate() {
            if i == 0 {
                let _ = writeln!(self.out, "{lead}{keyword}{text}{}", notes(n.clone()));
            } else {
                let _ = writeln!(self.out, "{indent}{INDENT}{} {text}{}", pieces.op, notes(n.clone()));
            }
        }
        self.out.push_str(indent);
        Vec::new()
    }

    fn pieces(&self, c: &Cond) -> Pieces {
        let (op, items): (&'static str, Vec<&Cond>) = match c {
            Cond::Or(items) => ("||", items.iter().collect()),
            Cond::And(items) => ("&&", items.iter().collect()),
            c => ("", vec![c]),
        };
        let prec = if op == "||" { 2 } else { 3 };
        Pieces {
            op,
            items: items
                .into_iter()
                .map(|c| {
                    let mut n = Vec::new();
                    collect_notes(c, &mut n);
                    (self.cond(c, prec), n)
                })
                .collect(),
        }
    }

    /// `c` printed where it binds at least as tightly as `prec`: 1 for `||`, 2 for `&&`, 3 for
    /// an operand of `&&` or `!`.
    fn cond(&self, c: &Cond, prec: u8) -> String {
        match c {
            Cond::True => "true".to_owned(),
            Cond::False => "false".to_owned(),
            Cond::Node(e) => self.node_expr(e),
            Cond::Not(inner) => match &**inner {
                // Canonical form: `!(a > b)` is `a <= b`.
                Cond::Node(NodeExpr::Compare(c)) => self.node_expr(&NodeExpr::Compare(c.negated())),
                Cond::Node(_) | Cond::Not(_) => format!("!{}", self.cond(inner, 3)),
                _ => format!("!({})", self.cond(inner, 1)),
            },
            Cond::Or(items) => {
                let s = items.iter().map(|c| self.cond(c, 2)).collect::<Vec<_>>().join(" || ");
                if prec > 1 { format!("({s})") } else { s }
            }
            Cond::And(items) => {
                let s = items.iter().map(|c| self.cond(c, 3)).collect::<Vec<_>>().join(" && ");
                if prec > 2 { format!("({s})") } else { s }
            }
        }
    }

    fn value(&self, r: &DataRef) -> String {
        r.show(self.cx)
    }

    /// A flag argument: its name when the place's flags have names.
    fn flag(&self, lhs: &DataRef, rhs: &DataRef) -> String {
        lhs.flag_names()
            .filter(|_| rhs.owner == LITERAL)
            .and_then(|names| names.iter().find(|(v, _)| *v == rhs.value as u32))
            .map_or_else(|| self.value(rhs), |(_, n)| (*n).to_owned())
    }

    fn assign(&self, a: &Assign) -> String {
        let (l, r) = (self.value(&a.lhs), self.value(&a.rhs));
        let infix = match a.op {
            0x05 => "=",
            0x03 => "+=",
            0x04 => "-=",
            0x06 => "*=",
            0x07 => "/=",
            0x0C => "%=",
            0x0D => "&=",
            0x12 => "|=",
            0x13 => "^=",
            0x09 => return format!("{l}.set_flag({})", self.flag(&a.lhs, &a.rhs)),
            0x0A => return format!("{l}.clear_flag({})", self.flag(&a.lhs, &a.rhs)),
            0x14 => return format!("{l} = abs({r})"),
            0x15 => return format!("wide({l}) = wide({r})"),
            op => return format!("expression({l}, 0x{op:02X}, {r})"),
        };
        format!("{l} {infix} {r}")
    }

    fn node_expr(&self, e: &NodeExpr) -> String {
        match e {
            NodeExpr::Compare(c) => format!("{} {} {}", self.value(&c.lhs), c.op.symbol(), self.value(&c.rhs)),
            NodeExpr::Method(m) => {
                let l = self.value(&m.lhs);
                match m.op {
                    0x08 => format!("{l}.has_flag({})", self.flag(&m.lhs, &m.rhs)),
                    0x0B => format!("{l}.inc_lt({})", self.value(&m.rhs)),
                    _ => format!("{l}.dec_gt({})", self.value(&m.rhs)),
                }
            }
            NodeExpr::Call(c) => {
                let callee = match &c.callee {
                    Callee::Name(n) => n.clone(),
                    Callee::Id(id) => format!("bhav(0x{id:04X})"),
                };
                let args = match &c.args {
                    CallArgs::Temps => "..temps".to_owned(),
                    CallArgs::Params => "..params".to_owned(),
                    CallArgs::List(v) => v.iter().map(|r| self.value(r)).collect::<Vec<_>>().join(", "),
                };
                format!("{}{callee}({args})", marks(c.marks))
            }
            NodeExpr::Intrinsic(i) => {
                let args: Vec<String> = i.args.iter().map(|a| self.arg(a)).collect();
                format!("{}{}({})", marks(i.marks), i.name, args.join(", "))
            }
        }
    }

    fn arg(&self, a: &Arg) -> String {
        match a {
            Arg::Named(n, v) => format!("{n}: {}", self.arg_value(v)),
            Arg::Flag(n) => n.clone(),
            Arg::Positional(v) => self.arg_value(v),
            Arg::Bytes(b) => format!(
                "[{}]",
                b.iter().map(|x| format!("0x{x:02X}")).collect::<Vec<_>>().join(", ")
            ),
            Arg::Unknown(bits) => format!(
                "unknown({})",
                bits.iter()
                    .map(|(b, v)| format!("b{b}: 0x{v:02X}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    fn arg_value(&self, v: &ArgValue) -> String {
        match v {
            ArgValue::Int(n) => n.to_string(),
            ArgValue::Hex(n, digits) => format!("0x{n:0digits$X}"),
            ArgValue::Decimal(s) | ArgValue::Ident(s) => s.clone(),
            ArgValue::Place(r) => self.value(r),
            ArgValue::List(v) => format!("({})", v.iter().map(|r| self.value(r)).collect::<Vec<_>>().join(", ")),
        }
    }
}

impl Pieces {
    fn flat(&self) -> String {
        self.items
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>()
            .join(&format!(" {} ", self.op))
    }
}

/// An `else` block that is a lone `if`: its condition, branch and own `else`.
fn else_if(b: &Block) -> Option<(&Cond, &Block, Option<&Block>)> {
    match (&b.stmts[..], &b.tail) {
        (
            [
                Stmt {
                    label: None,
                    kind: StmtKind::If(c, then, otherwise),
                },
            ],
            None,
        ) => Some((c, then, otherwise.as_ref())),
        _ => None,
    }
}

fn collect_notes(c: &Cond, out: &mut Vec<String>) {
    match c {
        Cond::Node(e) => out.extend(e.note().map(str::to_owned)),
        Cond::Not(c) => collect_notes(c, out),
        Cond::And(v) | Cond::Or(v) => v.iter().for_each(|c| collect_notes(c, out)),
        Cond::True | Cond::False => {}
    }
}

fn notes(n: Vec<String>) -> String {
    if n.is_empty() {
        String::new()
    } else {
        format!("  // {}", n.join("; "))
    }
}

fn marks(m: Marks) -> String {
    let mut s = String::new();
    if let Some(n) = m.anchor {
        let _ = write!(s, "@n{n} ");
    }
    if m.awaits {
        s.push_str("await ");
    }
    s
}

fn label_suffix(l: &Option<String>) -> String {
    l.as_ref().map(|l| format!(" '{l}")).unwrap_or_default()
}

/// A byte string as a Sima string literal: printable ASCII as is, other bytes as `\xNN`.
pub fn quote(bytes: &[u8]) -> String {
    let mut s = String::from("\"");
    for &b in bytes {
        match b {
            b'"' => s.push_str("\\\""),
            b'\\' => s.push_str("\\\\"),
            0x20..=0x7E => s.push(b as char),
            _ => {
                let _ = write!(s, "\\x{b:02X}");
            }
        }
    }
    s.push('"');
    s
}
