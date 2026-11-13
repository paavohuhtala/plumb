//! Source text for a syntax tree: names for locals, operator precedence by tree shape, and
//! numbers that read back as the same double.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::ast::{BinOp, Call, Expr, Func, Id, Item, Stat, UnOp};

/// What a local is, which decides its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdKind {
    Param,
    Local,
    /// A register the compiler uses for a loop; never written.
    Hidden,
    /// The vararg table.
    Arg,
}

#[derive(Clone, Copy, Debug)]
pub struct IdInfo {
    pub kind: IdKind,
}

pub const KEYWORDS: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "if", "in", "local", "nil", "not", "or",
    "repeat", "return", "then", "true", "until", "while",
];

pub fn is_identifier(s: &[u8]) -> bool {
    let Some(&first) = s.first() else { return false };
    (first == b'_' || first.is_ascii_alphabetic())
        && s.iter().all(|&c| c == b'_' || c.is_ascii_alphanumeric())
        && !KEYWORDS.iter().any(|k| k.as_bytes() == s)
}

/// A number as source text that reads back as the same double.
pub fn number(x: f64) -> String {
    if x == x.trunc() && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else {
        format!("{x:?}")
    }
}

pub struct Printer<'a> {
    infos: &'a [IdInfo],
    names: HashMap<Id, String>,
    out: String,
    indent: usize,
    /// Statements on one line, so that every function's line can still be reached.
    compact: u8,
}

const UNARY_PRIORITY: u8 = 8;
const ATOM: u8 = 100;

impl<'a> Printer<'a> {
    pub fn new(infos: &'a [IdInfo], compact: u8) -> Self {
        Printer {
            infos,
            names: HashMap::new(),
            out: String::new(),
            indent: 0,
            compact,
        }
    }

    pub fn finish(self) -> String {
        self.out
    }

    /// The main function's body, at no indentation.
    pub fn chunk(&mut self, body: &[Stat]) {
        let mut counters = Counters::default();
        self.block(body, &mut counters, 0);
    }

    fn name(&mut self, id: Id, counters: &mut Counters, depth: usize) -> String {
        if let Some(n) = self.names.get(&id) {
            return n.clone();
        }
        let n = match self.infos[id as usize].kind {
            IdKind::Arg => "arg".to_owned(),
            IdKind::Hidden => "_".to_owned(),
            IdKind::Param => {
                counters.params += 1;
                suffixed("a", counters.params, depth)
            }
            IdKind::Local => {
                counters.locals += 1;
                suffixed("l", counters.locals, depth)
            }
        };
        self.names.insert(id, n.clone());
        n
    }

    fn nl(&mut self) {
        if self.compact >= 2 {
            self.out.push(' ');
            return;
        }
        self.out.push('\n');
        for _ in 0..self.indent {
            self.out.push_str("  ");
        }
    }

    /// Marks that the next token must be on `line` of the finished text; see `place_lines`.
    fn at_line(&mut self, line: i32) {
        if line > 0 {
            let _ = write!(self.out, "{MARK_OPEN}{line}{MARK_CLOSE}");
        }
    }

    fn block(&mut self, body: &[Stat], c: &mut Counters, depth: usize) {
        for (i, s) in body.iter().enumerate() {
            if i > 0 || self.indent > 0 {
                self.nl();
            }
            self.stat(s, c, depth);
        }
    }

    fn stat(&mut self, s: &Stat, c: &mut Counters, depth: usize) {
        match s {
            Stat::Local(ids, init) => {
                self.out.push_str("local ");
                let names: Vec<_> = ids.iter().map(|&i| self.name(i, c, depth)).collect();
                self.out.push_str(&names.join(", "));
                let only_nil = init.len() == ids.len() && init.iter().all(|e| matches!(e, Expr::Nil));
                if !init.is_empty() && !only_nil {
                    self.out.push_str(" = ");
                    self.assign_list(init, ids.len(), c, depth);
                }
            }
            Stat::LocalFunc(id, f) => {
                let n = self.name(*id, c, depth);
                self.at_line(f.line);
                let _ = write!(self.out, "local function {n}");
                self.func_rest(f);
            }
            Stat::Assign(lhs, rhs) => {
                if let ([target], [Expr::Func(f)]) = (lhs.as_slice(), rhs.as_slice())
                    && let Some(path) = self.func_path(target, c, depth)
                {
                    self.at_line(f.line);
                    let _ = write!(self.out, "function {path}");
                    self.func_rest(f);
                    return;
                }
                let l: Vec<_> = lhs.iter().map(|e| self.expr_str(e, 0, c, depth)).collect();
                self.out.push_str(&l.join(", "));
                self.out.push_str(" = ");
                self.assign_list(rhs, lhs.len(), c, depth);
            }
            Stat::Call(e) => {
                let t = self.expr_str(e, 0, c, depth);
                self.out.push_str(&t);
            }
            Stat::If(arms, els) => {
                for (i, (cond, body)) in arms.iter().enumerate() {
                    self.out.push_str(if i == 0 { "if " } else { "elseif " });
                    let t = self.expr_str(cond, 0, c, depth);
                    self.out.push_str(&t);
                    self.out.push_str(" then");
                    self.indent += 1;
                    self.block_lead(body, c, depth);
                    self.indent -= 1;
                    self.nl();
                }
                if let Some(body) = els {
                    self.out.push_str("else");
                    self.indent += 1;
                    self.block_lead(body, c, depth);
                    self.indent -= 1;
                    self.nl();
                }
                self.out.push_str("end");
            }
            Stat::While(cond, body) => {
                let t = self.expr_str(cond, 0, c, depth);
                let _ = write!(self.out, "while {t} do");
                self.indent += 1;
                self.block_lead(body, c, depth);
                self.indent -= 1;
                self.nl();
                self.out.push_str("end");
            }
            Stat::Repeat(body, cond) => {
                self.out.push_str("repeat");
                self.indent += 1;
                self.block_lead(body, c, depth);
                self.indent -= 1;
                self.nl();
                let t = self.expr_str(cond, 0, c, depth);
                let _ = write!(self.out, "until {t}");
            }
            Stat::NumFor {
                var,
                start,
                limit,
                step,
                body,
            } => {
                let n = self.name(*var, c, depth);
                let a = self.expr_str(start, 0, c, depth);
                let b = self.expr_str(limit, 0, c, depth);
                let _ = write!(self.out, "for {n} = {a}, {b}");
                if let Some(step) = step {
                    let s = self.expr_str(step, 0, c, depth);
                    let _ = write!(self.out, ", {s}");
                }
                self.out.push_str(" do");
                self.indent += 1;
                self.block_lead(body, c, depth);
                self.indent -= 1;
                self.nl();
                self.out.push_str("end");
            }
            Stat::GenFor { vars, exprs, body } => {
                let names: Vec<_> = vars.iter().map(|&i| self.name(i, c, depth)).collect();
                let _ = write!(self.out, "for {} in ", names.join(", "));
                self.explist(exprs, c, depth);
                self.out.push_str(" do");
                self.indent += 1;
                self.block_lead(body, c, depth);
                self.indent -= 1;
                self.nl();
                self.out.push_str("end");
            }
            Stat::Return(values) => {
                self.out.push_str("return");
                if !values.is_empty() {
                    self.out.push(' ');
                    self.explist(values, c, depth);
                }
            }
            Stat::Break => self.out.push_str("break"),
        }
    }

    /// A body after its opening keyword: each statement on its own line.
    fn block_lead(&mut self, body: &[Stat], c: &mut Counters, depth: usize) {
        for s in body {
            self.nl();
            self.stat(s, c, depth);
        }
    }

    /// `a.b.c` for a function name written with `function`, none when the target is not one.
    fn func_path(&mut self, target: &Expr, c: &mut Counters, depth: usize) -> Option<String> {
        match target {
            Expr::Global(name, _) => Some(name.to_string_lossy()),
            Expr::Index(base, key) => {
                let Expr::Str(k, _) = &**key else { return None };
                if !is_identifier(k.as_bytes()) {
                    return None;
                }
                let base = self.func_path(base, c, depth)?;
                Some(format!("{base}.{}", k.to_string_lossy()))
            }
            Expr::Local(id) => Some(self.name(*id, c, depth)),
            _ => None,
        }
    }

    /// Parameters and body of a function, after its name.
    fn func_rest(&mut self, f: &Func) {
        let mut counters = Counters::default();
        let mut params = Vec::new();
        for &p in &f.params {
            params.push(self.name(p, &mut counters, f.depth));
        }
        if f.vararg {
            // The vararg table is the last parameter id; it is shown as `...`.
            params.pop();
            params.push("...".to_owned());
        }
        let _ = write!(self.out, "({})", params.join(", "));
        self.indent += 1;
        self.block_lead(&f.body, &mut counters, f.depth);
        self.indent -= 1;
        self.nl();
        self.out.push_str("end");
    }

    /// The right side of an assignment: a call that gives one value only needs parentheses
    /// when the variables outnumber the expressions.
    fn assign_list(&mut self, list: &[Expr], nvars: usize, c: &mut Counters, depth: usize) {
        if nvars == list.len() {
            for (i, e) in list.iter().enumerate() {
                if i > 0 {
                    self.out.push_str(", ");
                }
                let t = self.expr_str(e, 0, c, depth);
                self.out.push_str(&t);
            }
        } else {
            self.explist(list, c, depth);
        }
    }

    fn explist(&mut self, list: &[Expr], c: &mut Counters, depth: usize) {
        for (i, e) in list.iter().enumerate() {
            if i > 0 {
                self.out.push_str(", ");
            }
            let last = i + 1 == list.len();
            let t = if last {
                self.last_expr(e, c, depth)
            } else {
                self.expr_str(e, 0, c, depth)
            };
            self.out.push_str(&t);
        }
    }

    /// The last expression of a list: a call that gives one value is parenthesized so it does
    /// not take them all.
    fn last_expr(&mut self, e: &Expr, c: &mut Counters, depth: usize) -> String {
        let t = self.expr_str(e, 0, c, depth);
        match e {
            Expr::Call(call) if call.closed => format!("({t})"),
            _ => t,
        }
    }

    fn expr_str(&mut self, e: &Expr, _min: u8, c: &mut Counters, depth: usize) -> String {
        match e {
            Expr::Nil => "nil".to_owned(),
            Expr::True => "true".to_owned(),
            Expr::False => "false".to_owned(),
            Expr::Num(n, _) => number(*n),
            Expr::Str(s, _) => format!("\"{s}\""),
            Expr::Local(id) => self.name(*id, c, depth),
            Expr::Global(name, _) => name.to_string_lossy(),
            Expr::Index(base, key) => {
                let b = self.prefix(base, c, depth);
                match &**key {
                    Expr::Str(k, _) if is_identifier(k.as_bytes()) => format!("{b}.{}", k.to_string_lossy()),
                    k => {
                        let k = self.expr_str(k, 0, c, depth);
                        format!("{b}[{k}]")
                    }
                }
            }
            Expr::Call(call) => self.call(call, c, depth),
            Expr::Func(f) => {
                let saved = std::mem::take(&mut self.out);
                // From level 1 on, a function inside an expression is written on one line.
                let level = self.compact;
                self.compact = if level >= 1 { 2 } else { level };
                self.at_line(f.line);
                self.out.push_str("function");
                self.func_rest(f);
                self.compact = level;
                std::mem::replace(&mut self.out, saved)
            }
            Expr::Table(items) => self.table(items, c, depth),
            Expr::Bin(op, l, r) => {
                // `a > b` compiles to `b < a`; when constant order shows the source had the
                // other operand first, write it that way.
                let (l, r, text) = match (op, l.first_constant(), r.first_constant()) {
                    (BinOp::Lt | BinOp::Le, Some(a), Some(b)) if b < a => {
                        (r, l, if *op == BinOp::Lt { ">" } else { ">=" })
                    }
                    _ => (l, r, op.text()),
                };
                let (lp, rp) = op.priorities();
                let ls = self.expr_str(l, 0, c, depth);
                let rs = self.expr_str(r, 0, c, depth);
                let ls = if left_prio_right(l) >= lp {
                    ls
                } else {
                    format!("({ls})")
                };
                let rs = if left_prio_left(r) > rp { rs } else { format!("({rs})") };
                let ls = self.fix_unary_left(l, ls, lp);
                format!("{ls} {text} {rs}")
            }
            Expr::And(l, r) => {
                let ls = self.expr_str(l, 0, c, depth);
                let rs = self.expr_str(r, 0, c, depth);
                let ls = if left_prio_right(l) >= 2 { ls } else { format!("({ls})") };
                let rs = if left_prio_left(r) > 2 { rs } else { format!("({rs})") };
                format!("{ls} and {rs}")
            }
            Expr::Or(l, r) => {
                let ls = self.expr_str(l, 0, c, depth);
                let rs = self.expr_str(r, 0, c, depth);
                let ls = if left_prio_right(l) >= 1 { ls } else { format!("({ls})") };
                let rs = if left_prio_left(r) > 1 { rs } else { format!("({rs})") };
                format!("{ls} or {rs}")
            }
            Expr::Un(op, a) => {
                let s = self.expr_str(a, 0, c, depth);
                let s = if left_prio_right(a) >= UNARY_PRIORITY {
                    s
                } else {
                    format!("({s})")
                };
                match op {
                    UnOp::Neg => {
                        if s.starts_with('-') {
                            format!("- {s}")
                        } else {
                            format!("-{s}")
                        }
                    }
                    UnOp::Not => format!("not {s}"),
                }
            }
            Expr::Concat(parts) => {
                let mut out = String::new();
                for (i, p) in parts.iter().enumerate() {
                    if i > 0 {
                        out.push_str(" .. ");
                    }
                    let s = self.expr_str(p, 0, c, depth);
                    // A nested concat or a lower-priority operand needs parentheses; the left
                    // priority of `..` is 5, its right 4.
                    let bare = if i + 1 == parts.len() {
                        left_prio_left(p) > 4 && !matches!(p, Expr::Concat(_))
                    } else {
                        left_prio_right(p) >= 5 && !matches!(p, Expr::Concat(_))
                    };
                    if bare {
                        out.push_str(&s);
                    } else {
                        let _ = write!(out, "({s})");
                    }
                }
                out
            }
        }
    }

    /// A left operand that is a unary operator or a negative number needs parentheses before a
    /// right-associative operator that binds tighter than unary ones.
    fn fix_unary_left(&self, l: &Expr, ls: String, lp: u8) -> String {
        if lp > UNARY_PRIORITY && is_unary(l) && !ls.starts_with('(') {
            format!("({ls})")
        } else {
            ls
        }
    }

    fn prefix(&mut self, e: &Expr, c: &mut Counters, depth: usize) -> String {
        let s = self.expr_str(e, 0, c, depth);
        match e {
            Expr::Local(_) | Expr::Global(..) | Expr::Index(..) | Expr::Call(_) => s,
            _ => format!("({s})"),
        }
    }

    fn call(&mut self, call: &Call, c: &mut Counters, depth: usize) -> String {
        let mut out = String::new();
        let f = self.prefix(&call.func, c, depth);
        out.push_str(&f);
        if let Some((m, _)) = &call.method {
            out.push(':');
            out.push_str(&m.to_string_lossy());
        }
        out.push('(');
        for (i, a) in call.args.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let t = if i + 1 == call.args.len() {
                self.last_expr(a, c, depth)
            } else {
                self.expr_str(a, 0, c, depth)
            };
            out.push_str(&t);
        }
        out.push(')');
        out
    }

    fn table(&mut self, items: &[Item], c: &mut Counters, depth: usize) -> String {
        if items.is_empty() {
            return "{}".to_owned();
        }
        let saved_indent = self.indent;
        self.indent += 1;
        let mut parts = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let last = i + 1 == items.len();
            parts.push(match item {
                Item::Pos(e) => {
                    if last {
                        self.last_expr(e, c, depth)
                    } else {
                        self.expr_str(e, 0, c, depth)
                    }
                }
                Item::Rec(k, v, named) => {
                    let v = self.expr_str(v, 0, c, depth);
                    // A function's line marker goes in front of the field, where the line
                    // can be padded.
                    let (mark, v) = split_marker(&v);
                    mark.to_owned()
                        + &match k {
                            Expr::Str(s, _) if *named => format!("{} = {v}", s.to_string_lossy()),
                            k => {
                                let k = self.expr_str(k, 0, c, depth);
                                format!("[{k}] = {v}")
                            }
                        }
                }
            });
        }
        self.indent = saved_indent;
        let flat = format!("{{ {} }}", parts.join(", "));
        if (self.compact >= 1 || flat.len() <= 100) && !flat.contains('\n') {
            return flat;
        }
        let pad = "  ".repeat(self.indent + 1);
        let close = "  ".repeat(self.indent);
        let mut out = String::from("{\n");
        for p in &parts {
            let _ = writeln!(out, "{pad}{p},");
        }
        let _ = write!(out, "{close}}}");
        out
    }
}

const MARK_OPEN: char = '\u{1}';
const MARK_CLOSE: char = '\u{2}';

/// Replaces the line markers of printed text: before each marked token, blank lines are added
/// until the token is on its line. None when a token is already past its line.
pub fn place_lines(text: &str, first_line: usize) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut line = first_line;
    let mut marked = false;
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == MARK_OPEN {
            let mut digits = String::new();
            for d in chars.by_ref() {
                if d == MARK_CLOSE {
                    break;
                }
                digits.push(d);
            }
            let want: usize = digits.parse().ok()?;
            if line > want {
                return None;
            }
            if line < want {
                // Blank lines go in front of the line the token is on, which moves the whole
                // line down to where it must be; when an earlier function already sits on the
                // line, they go in front of the token.
                let at = if marked {
                    out.len()
                } else {
                    out.rfind('\n').map_or(0, |i| i + 1)
                };
                let rest = out.split_off(at);
                out.extend(std::iter::repeat_n('\n', want - line));
                out.push_str(&rest);
                line = want;
            }
            marked = true;
        } else {
            if ch == '\n' {
                line += 1;
                marked = false;
            }
            out.push(ch);
        }
    }
    Some(out)
}

/// A leading line marker and the rest of the text.
fn split_marker(s: &str) -> (&str, &str) {
    if s.starts_with(MARK_OPEN)
        && let Some(end) = s.find(MARK_CLOSE)
    {
        s.split_at(end + MARK_CLOSE.len_utf8())
    } else {
        ("", s)
    }
}

#[derive(Default)]
struct Counters {
    params: usize,
    locals: usize,
}

fn suffixed(base: &str, n: usize, depth: usize) -> String {
    if depth == 0 {
        format!("{base}{n}")
    } else {
        format!("{base}{n}_{depth}")
    }
}

fn is_unary(e: &Expr) -> bool {
    matches!(e, Expr::Un(..)) || matches!(e, Expr::Num(n, _) if n.is_sign_negative())
}

/// The priority an expression has as a left operand: the right priority of its operator, or
/// atom for anything that binds tighter than every operator.
fn left_prio_right(e: &Expr) -> u8 {
    match e {
        Expr::Bin(op, ..) => op.priorities().1,
        Expr::And(..) => 2,
        Expr::Or(..) => 1,
        Expr::Concat(_) => 4,
        Expr::Un(..) => UNARY_PRIORITY,
        Expr::Num(n, _) if n.is_sign_negative() => UNARY_PRIORITY,
        _ => ATOM,
    }
}

/// The priority an expression has as a right operand: the left priority of its operator.
fn left_prio_left(e: &Expr) -> u8 {
    match e {
        Expr::Bin(op, ..) => op.priorities().0,
        Expr::And(..) => 2,
        Expr::Or(..) => 1,
        Expr::Concat(_) => 5,
        // A unary operand starts a new operand, so it needs no parentheses on the right.
        Expr::Un(..) => ATOM,
        Expr::Num(n, _) if n.is_sign_negative() => ATOM,
        _ => ATOM,
    }
}
