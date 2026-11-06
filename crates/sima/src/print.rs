//! The formatter: prints a syntax tree in canonical form (`docs/sima-reference.md`, "Canonical
//! form"), so decompiled and hand-written code look alike.
//!
//! Besides the text it gives what a code view needs without parsing it
//! (`docs/tree-source-design.md`, "Result"): the tokens, each with what it names, and the span
//! of every node expression whose origin is a node.

use std::cell::Cell;
use std::collections::BTreeMap;

use simantics_asm::operands::EXPRESSION;
use simantics_asm::owner::{CONST, CONST_TEMP, LITERAL, LOCAL, PARAM, TEMP};
use simantics_asm::symbols::Scope;
use simantics_asm::{Context, mnemonic};

pub use crate::ast::DefSite;
use crate::ast::*;

/// Conditions longer than this break before each `||` or `&&` at their top level.
const WIDTH: usize = 100;
const INDENT: &str = "    ";

/// Printed code. Offsets are bytes into `text`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Printed {
    pub text: String,
    /// In order, without overlaps; text between them is punctuation and space.
    pub tokens: Vec<Token>,
    /// One per printed node expression, in order; they never nest, and a node copied into
    /// several places has a span for each.
    pub spans: Vec<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub start: u32,
    pub end: u32,
    pub kind: TokenKind,
    pub refers: Option<Ref>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Keyword,
    Name,
    Call,
    Primitive,
    Operator,
    Number,
    String,
    Comment,
    Constant,
    Label,
    Anchor,
}

impl TokenKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Keyword => "keyword",
            Self::Name => "name",
            Self::Call => "call",
            Self::Primitive => "primitive",
            Self::Operator => "operator",
            Self::Number => "number",
            Self::String => "string",
            Self::Comment => "comment",
            Self::Constant => "constant",
            Self::Label => "label",
            Self::Anchor => "anchor",
        }
    }
}

/// What a token names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ref {
    /// A tree, by instance; the scope follows from it.
    Tree {
        instance: u16,
        scope: Option<Scope>,
    },
    /// A BCON entry; `entry` is `None` when a temp selects it.
    Bcon {
        scope: Option<Scope>,
        instance: u16,
        entry: Option<u16>,
    },
    /// A slot; for a temp or local in a node, also the variable it holds there, by where
    /// that variable's web is first defined.
    Slot {
        kind: SlotKind,
        index: u16,
        def: Option<DefSite>,
    },
    /// Any other place: an engine field, by data owner and value.
    Field {
        owner: u8,
        value: u16,
    },
    Primitive {
        opcode: u16,
    },
    /// A STR# entry, 0-based.
    String {
        scope: Scope,
        table: u16,
        index: u16,
    },
    /// An object, by GUID.
    Guid(u32),
    /// A statement label, without the quote.
    Label(String),
    /// A node index, as an anchor gives it.
    Node(u16),
    /// A literal enum's variant, by the enum's name and the variant's value.
    Variant {
        enum_name: String,
        value: i16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SlotKind {
    Temp,
    Param,
    Local,
    /// The stack object, as a `for` loop's object.
    Stack,
}

impl SlotKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Temp => "temp",
            Self::Param => "param",
            Self::Local => "local",
            Self::Stack => "stack",
        }
    }
}

/// The node number [`Extras::webs`] gives the true exit, for what it reads: a function's
/// results.
pub const EXIT: u16 = u16::MAX;

/// What a printout adds to the function itself.
#[derive(Debug, Clone, Default)]
pub struct Extras {
    /// Comments on nodes, printed as `//` lines above the statements that run them.
    pub comments: BTreeMap<u16, String>,
    /// The variable each temp and local holds at a node: (node, kind, index) → its web.
    pub webs: BTreeMap<(u16, SlotKind, u16), DefSite>,
    /// Names for variables by address (slot kind, index, web), over the names they declare.
    pub names: BTreeMap<(SlotKind, u16, DefSite), String>,
    /// The object types, whose fields typed objects' attributes print as.
    pub types: Option<std::sync::Arc<crate::types::Types>>,
    /// Leaves out the notes the printer adds after statements, such as the names of trees and
    /// constants: a formatter's printout, which keeps only what the source says.
    pub without_notes: bool,
}

/// The text a node's expression occupies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub node: u16,
    pub start: u32,
    pub end: u32,
}

pub fn file(f: &File, cx: Context) -> String {
    file_with(f, cx, &Extras::default())
}

/// [`file`], with `extras` for each function.
pub fn file_with(f: &File, cx: Context, extras: &Extras) -> String {
    let mut out = String::new();
    for (i, func) in f.functions.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&printed_with(func, cx, extras).text);
    }
    let mut end = f
        .comments
        .0
        .iter()
        .skip_while(|l| l.is_empty() && f.functions.is_empty())
        .peekable();
    while let Some(line) = end.next() {
        if !line.is_empty() || end.peek().is_some() {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

pub fn function(f: &Function, cx: Context) -> String {
    printed(f, cx).text
}

/// A function with its tokens and node spans.
pub fn printed(f: &Function, cx: Context) -> Printed {
    printed_with(f, cx, &Extras::default())
}

/// [`printed`], with comments (as tokens naming their node) and the variables slots hold.
pub fn printed_with(f: &Function, cx: Context, extras: &Extras) -> Printed {
    let mut p = Printer {
        e: Exprs {
            cx,
            alias: Default::default(),
            alias_type: Default::default(),
            types: extras.types.as_deref(),
            me_type: f.me_type.as_ref(),
            vars: &f.vars,
            params: &f.params,
            param_types: &f.param_types,
            result_types: f.results.as_ref().map_or(&[], |r| r.types.as_slice()),
            names: &extras.names,
            webs: &extras.webs,
            node: Cell::new(None),
            option: f.results.as_ref().is_some_and(|r| r.option),
        },
        out: Text {
            quiet: extras.without_notes,
            ..Text::default()
        },
        comments: &extras.comments,
        open_written: Vec::new(),
    };
    p.lines("", &f.comments.before, true);
    p.e.header(&mut p.out, &f.header);
    p.trail(&f.comments.attribute);
    if let Some(r) = f.results.as_ref().filter(|r| !r.in_order()) {
        p.out.plain("#[").kw("results").plain("(");
        for (i, &t) in r.temps.iter().enumerate() {
            if i > 0 {
                p.out.plain(", ");
            }
            p.e.value(&mut p.out, &Place::Ref(DataRef::new(simantics_asm::owner::TEMP, t)));
        }
        p.out.plain(")]\n");
    }
    let o = &mut p.out;
    o.kw("fn").plain(" ").tok(TokenKind::Name, &f.name, None).plain("(");
    if f.me {
        o.kw("me");
        if let Some(t) = &f.me_type {
            o.plain(": ").ty(Some(t));
        }
    }
    for (i, name) in f.params.iter().enumerate() {
        if i > 0 || f.me {
            o.plain(", ");
        }
        match name {
            Some(n) => o.tok(
                TokenKind::Name,
                n,
                Some(Ref::Slot {
                    kind: SlotKind::Param,
                    index: i as u16,
                    def: None,
                }),
            ),
            None => o.kw("_"),
        };
        o.plain(": ").ty(f.param_types.get(i).and_then(Option::as_ref));
    }
    o.plain(") ").op("->").plain(" ");
    match &f.results {
        None => {
            o.kw("bool");
        }
        Some(r) => {
            if r.option {
                o.kw("Option").plain("<");
            }
            let n = r.temps.len();
            if n > 1 {
                o.plain("(");
            }
            for i in 0..n {
                if i > 0 {
                    o.plain(", ");
                }
                o.ty(r.types.get(i).and_then(Option::as_ref));
            }
            if n > 1 {
                o.plain(")");
            }
            if r.option {
                o.plain(">");
            }
        }
    }
    o.plain(" ");
    p.block_body(&f.body, 0, Vec::new());
    p.out.plain("\n");
    p.trail(&f.comments.after);
    let Text { s, tokens, spans, .. } = p.out;
    Printed { text: s, tokens, spans }
}

/// Text with its tokens and spans, which move along when appended.
#[derive(Debug, Clone, Default)]
struct Text {
    s: String,
    tokens: Vec<Token>,
    spans: Vec<Span>,
    /// Leaves notes out.
    quiet: bool,
}

impl Text {
    fn len(&self) -> usize {
        self.s.len()
    }

    fn plain(&mut self, s: &str) -> &mut Self {
        self.s.push_str(s);
        self
    }

    fn tok(&mut self, kind: TokenKind, s: &str, refers: Option<Ref>) -> &mut Self {
        let start = self.s.len() as u32;
        self.s.push_str(s);
        self.tokens.push(Token {
            start,
            end: self.s.len() as u32,
            kind,
            refers,
        });
        self
    }

    fn kw(&mut self, s: &str) -> &mut Self {
        self.tok(TokenKind::Keyword, s, None)
    }

    fn op(&mut self, s: &str) -> &mut Self {
        self.tok(TokenKind::Operator, s, None)
    }

    fn num(&mut self, s: &str) -> &mut Self {
        self.tok(TokenKind::Number, s, None)
    }

    fn primitive(&mut self, name: &str, opcode: u16) -> &mut Self {
        self.tok(TokenKind::Primitive, name, Some(Ref::Primitive { opcode }))
    }

    /// A type; `None` is `i16`.
    fn ty(&mut self, t: Option<&Type>) -> &mut Self {
        match t {
            None => self.kw("i16"),
            Some(Type::Name(n)) if n == "bool" || n == "i16" => self.kw(n),
            Some(Type::Name(n)) => self.tok(TokenKind::Name, n, None),
            Some(Type::Option(inner)) => self.kw("Option").plain("<").ty(Some(inner)).plain(">"),
            Some(Type::Tuple(items)) => {
                self.plain("(");
                for (i, t) in items.iter().enumerate() {
                    if i > 0 {
                        self.plain(", ");
                    }
                    self.ty(Some(t));
                }
                self.plain(")")
            }
        }
    }

    fn label(&mut self, l: &str) -> &mut Self {
        self.tok(TokenKind::Label, &format!("'{l}"), Some(Ref::Label(l.to_owned())))
    }

    /// `keyword ` unless it is empty.
    fn keyword(&mut self, keyword: &str) -> &mut Self {
        if !keyword.is_empty() {
            self.kw(keyword).plain(" ");
        }
        self
    }

    fn append(&mut self, t: &Text) -> &mut Self {
        let d = self.s.len() as u32;
        self.s.push_str(&t.s);
        self.tokens.extend(t.tokens.iter().map(|k| Token {
            start: k.start + d,
            end: k.end + d,
            ..k.clone()
        }));
        self.spans.extend(t.spans.iter().map(|k| Span {
            start: k.start + d,
            end: k.end + d,
            ..*k
        }));
        self
    }

    /// Records the text since `start` as the span of `origin`'s node.
    fn span(&mut self, origin: Origin, start: usize) {
        if let Some(node) = origin.node {
            self.spans.push(Span {
                node,
                start: start as u32,
                end: self.s.len() as u32,
            });
        }
    }

    /// A trailing comment.
    fn notes(&mut self, n: &[String]) -> &mut Self {
        if !n.is_empty() && !self.quiet {
            self.plain("  ")
                .tok(TokenKind::Comment, &format!("// {}", n.join("; ")), None);
        }
        self
    }

    /// The items joined by ` op `.
    fn join(items: impl IntoIterator<Item = Text>, op: &str) -> Text {
        let mut t = Text::default();
        for (i, item) in items.into_iter().enumerate() {
            if i > 0 {
                t.plain(" ").op(op).plain(" ");
            }
            t.append(&item);
        }
        t
    }
}

struct Printer<'a> {
    e: Exprs<'a>,
    out: Text,
    comments: &'a BTreeMap<u16, String>,
    /// Comments on a condition printed on one line, which go after the `{` that follows it.
    open_written: Vec<String>,
}

/// Prints expressions; separate from [`Printer`] so it can write into the printer's text.
struct Exprs<'a> {
    cx: Context<'a>,
    /// The name of the `for` loop object being printed, which stands for `stack`.
    alias: std::cell::RefCell<Option<String>>,
    /// The loop object's type.
    alias_type: std::cell::RefCell<Option<Type>>,
    types: Option<&'a crate::types::Types>,
    me_type: Option<&'a Type>,
    vars: &'a [Var],
    /// The parameters' names, which `param[i]` prints as.
    params: &'a [Option<String>],
    param_types: &'a [Option<Type>],
    /// The types of the function's results.
    result_types: &'a [Option<Type>],
    names: &'a BTreeMap<(SlotKind, u16, DefSite), String>,
    webs: &'a BTreeMap<(u16, SlotKind, u16), DefSite>,
    /// The node whose expression is being printed.
    node: Cell<Option<u16>>,
    /// Whether the function returns `Option`, so its false exit is `None`.
    option: bool,
}

/// A condition as printed pieces: the operator joining them at the top level, and each piece
/// with the notes of its nodes.
struct Pieces {
    op: &'static str,
    items: Vec<(Text, Vec<String>)>,
}

impl Pieces {
    fn flat(&self) -> Text {
        Text::join(self.items.iter().map(|(t, _)| t.clone()), self.op)
    }

    fn notes(&self) -> Vec<String> {
        self.items.iter().flat_map(|(_, n)| n.clone()).collect()
    }
}

impl Printer<'_> {
    /// `{` with `open_notes`, the block's lines one level deeper than `depth`, and `}`
    /// (without a newline).
    fn block_body(&mut self, b: &Block, depth: usize, open_notes: Vec<String>) {
        let comments = &*b.comments;
        self.out.plain("{").notes(&open_notes).plain("\n");
        for c in std::mem::take(&mut self.open_written) {
            self.trail(&Some(c));
        }
        self.trail(&comments.open);
        let indent = INDENT.repeat(depth + 1);
        for (i, s) in b.stmts.iter().enumerate() {
            self.stmt(s, depth + 1, i == 0);
        }
        if let Some(c) = &b.tail {
            self.lines(&indent, &comments.tail.before, b.stmts.is_empty());
            let mut nodes = Vec::new();
            c.origins(&mut nodes);
            self.comment_lines(&indent, &nodes);
            self.out.plain(&indent);
            self.cond_line(indent.len(), &indent, "", c, "", &comments.tail.pieces);
            self.trail(&comments.tail.after);
        }
        let end = comments.end.iter().rposition(|l| !l.is_empty()).map_or(0, |n| n + 1);
        self.lines(&indent, &comments.end[..end], b.is_empty());
        self.out.plain(&INDENT.repeat(depth)).plain("}");
    }

    /// Written lines at `indent`: comments, and blank lines but at the start of a block.
    fn lines(&mut self, indent: &str, lines: &[String], first: bool) {
        let skip = if first {
            lines.iter().take_while(|l| l.is_empty()).count()
        } else {
            0
        };
        for line in &lines[skip..] {
            if !line.is_empty() {
                self.out.plain(indent).tok(TokenKind::Comment, line, None);
            }
            self.out.plain("\n");
        }
    }

    /// A written comment at the end of the line just printed.
    fn trail(&mut self, comment: &Option<String>) {
        if let Some(c) = comment
            && self.out.s.ends_with('\n')
        {
            self.out.s.pop();
            self.out.plain("  ").tok(TokenKind::Comment, c, None).plain("\n");
        }
    }

    /// The comments on `nodes`, one `//` line each, at `indent`.
    fn comment_lines(&mut self, indent: &str, nodes: &[Origin]) {
        for n in nodes.iter().filter_map(|o| o.node) {
            if let Some(text) = self.comments.get(&n) {
                for line in text.lines() {
                    self.out
                        .plain(indent)
                        .tok(TokenKind::Comment, format!("// {line}").trim_end(), Some(Ref::Node(n)))
                        .plain("\n");
                }
            }
        }
    }

    fn stmt(&mut self, s: &Stmt, depth: usize, first: bool) {
        let indent = INDENT.repeat(depth);
        self.lines(&indent, &s.comments.before, first);
        if !self.comments.is_empty() {
            let mut nodes = Vec::new();
            match &s.kind {
                StmtKind::Assign(a) => nodes.push(a.at.0),
                StmtKind::Eval(e, _) => nodes.push(e.origin()),
                StmtKind::LetPrim(_, i) => nodes.push(i.at.0),
                StmtKind::Let(_, Some(a)) => nodes.push(a.at.0),
                StmtKind::LetCall(l) => {
                    nodes.push(l.call.origin());
                    nodes.extend(l.binds.iter().map(|b| b.at.0));
                }
                StmtKind::Assert(c) | StmtKind::Return(c) | StmtKind::While(c, _) => c.origins(&mut nodes),
                StmtKind::Match(_, arms, _) => nodes.extend(arms.iter().flat_map(|a| a.pats.iter().map(|p| p.at.0))),
                StmtKind::For(f) => nodes.extend([f.init.at.0, f.search.origin()]),
                StmtKind::If(c, _, otherwise) => {
                    c.origins(&mut nodes);
                    let mut otherwise = otherwise.as_ref();
                    while let Some((c, _, rest)) = otherwise.and_then(else_if) {
                        c.origins(&mut nodes);
                        otherwise = rest;
                    }
                }
                _ => {}
            }
            self.comment_lines(&indent, &nodes);
        }
        if let StmtKind::Let(v, _) | StmtKind::LetPrim(v, _) = s.kind
            && let Some(n) = self.e.vars[v as usize].slot
        {
            self.out
                .plain(&indent)
                .plain("#[")
                .kw("slot")
                .plain("(")
                .num(&n.to_string())
                .plain(")]\n");
        }
        let line = self.out.len();
        self.out.plain(&indent);
        if let Some(l) = &s.label {
            self.out.label(l).plain(": ");
        }
        let column = self.out.len() - line;
        match &s.kind {
            StmtKind::Assign(a) => {
                self.e.assign(&mut self.out, a);
                let notes = self.e.constant_notes(&[a.lhs, a.rhs]);
                self.out.plain(";").notes(&notes).plain("\n");
            }
            StmtKind::Let(v, init) => {
                self.out.kw("let").plain(" ");
                if self.e.vars[*v as usize].mutable {
                    self.out.kw("mut").plain(" ");
                }
                let mut notes = Vec::new();
                let var_type = self.e.vars[*v as usize].ty.as_ref();
                match init {
                    Some(a) => {
                        let start = self.out.len();
                        let outer = self.e.node.replace(a.at.0.node);
                        self.e.value(&mut self.out, &Place::Var(*v));
                        if var_type.is_some() {
                            self.out.plain(": ").ty(var_type);
                        }
                        self.out.plain(" ").op("=").plain(" ");
                        self.e.typed(&mut self.out, &a.rhs, var_type, true);
                        self.out.span(a.at.0, start);
                        self.e.node.set(outer);
                        notes = self.e.constant_notes(&[a.rhs]);
                    }
                    None => {
                        self.e.value(&mut self.out, &Place::Var(*v));
                        if var_type.is_some() {
                            self.out.plain(": ").ty(var_type);
                        }
                    }
                }
                self.out.plain(";").notes(&notes).plain("\n");
            }
            StmtKind::LetPrim(v, i) => {
                self.out.kw("let").plain(" ");
                if self.e.vars[*v as usize].mutable {
                    self.out.kw("mut").plain(" ");
                }
                let e = NodeExpr::Intrinsic((**i).clone());
                self.e.node_expr(&mut self.out, &e);
                let notes = self.e.notes(&e);
                self.out.plain(";").notes(&notes).plain("\n");
            }
            StmtKind::Eval(e, on_false) => {
                if *on_false == OnFalse::Ignore {
                    self.out.kw("_").plain(" ").op("=").plain(" ");
                }
                self.e.node_expr(&mut self.out, e);
                if *on_false == OnFalse::Return {
                    self.out.op("?");
                }
                let notes = self.e.notes(e);
                self.out.plain(";").notes(&notes).plain("\n");
            }
            StmtKind::LetCall(l) => {
                if matches!(l.otherwise, Otherwise::IfLet(..)) {
                    self.out.kw("if").plain(" ");
                }
                self.out.kw("let").plain(" ");
                let some = matches!(l.otherwise, Otherwise::Else(_) | Otherwise::IfLet(..));
                if some {
                    self.out.kw("Some").plain("(");
                }
                let tuple = l.binds.len() > 1;
                if tuple {
                    self.out.plain("(");
                }
                for (i, b) in l.binds.iter().enumerate() {
                    if i > 0 {
                        self.out.plain(", ");
                    }
                    match b.var {
                        None => {
                            self.out.kw("_");
                        }
                        Some(v) => {
                            if self.e.vars[v as usize].mutable {
                                self.out.kw("mut").plain(" ");
                            }
                            let start = self.out.len();
                            let outer = self.e.node.replace(b.at.0.node);
                            self.e.value(&mut self.out, &Place::Var(v));
                            self.out.span(b.at.0, start);
                            self.e.node.set(outer);
                        }
                    }
                }
                if tuple {
                    self.out.plain(")");
                }
                if some {
                    self.out.plain(")");
                }
                self.out.plain(" ").op("=").plain(" ");
                self.e.node_expr(&mut self.out, &l.call);
                let notes = self.e.notes(&l.call);
                match &l.otherwise {
                    Otherwise::Error => {
                        self.out.plain(";").notes(&notes).plain(
                            "
",
                        );
                    }
                    Otherwise::Return => {
                        self.out.op("?").plain(";").notes(&notes).plain(
                            "
",
                        );
                    }
                    Otherwise::Else(b) => {
                        self.out.plain(" ").kw("else").plain(" ");
                        self.block_body(b, depth, notes);
                        self.out.plain(
                            ";
",
                        );
                    }
                    Otherwise::IfLet(then, otherwise) => {
                        self.out.plain(" ");
                        self.block_body(then, depth, notes);
                        if let Some(b) = otherwise {
                            self.out.plain(" ").kw("else").plain(" ");
                            self.block_body(b, depth, Vec::new());
                        }
                        self.out.plain("\n");
                    }
                }
            }
            StmtKind::Assert(c) => self.cond_line(column, &indent, "assert", c, ";", &s.comments.pieces),
            StmtKind::Return(c) => self.cond_line(column, &indent, "return", c, ";", &s.comments.pieces),
            StmtKind::If(c, then, otherwise) => {
                let n = self.cond_open(column, &indent, "if", c, &s.comments.pieces);
                self.block_body(then, depth, n);
                let mut otherwise = otherwise.as_ref();
                while let Some(b) = otherwise {
                    self.out.plain(" ").kw("else").plain(" ");
                    match else_if(b) {
                        Some((c, then, rest)) => {
                            // It continues the line of the closing brace.
                            let n = self.cond_open(indent.len() + "} else ".len(), &indent, "if", c, &[]);
                            self.block_body(then, depth, n);
                            otherwise = rest;
                        }
                        None => {
                            self.block_body(b, depth, Vec::new());
                            otherwise = None;
                        }
                    }
                }
                self.out.plain("\n");
            }
            StmtKind::Loop(b) => {
                self.out.kw("loop").plain(" ");
                self.block_body(b, depth, Vec::new());
                self.out.plain("\n");
            }
            StmtKind::Block(b) => {
                self.block_body(b, depth, Vec::new());
                self.out.plain("\n");
            }
            StmtKind::For(fr) => {
                let def = fr.web.0;
                let name = def
                    .and_then(|d| self.e.names.get(&(SlotKind::Stack, 0, d)))
                    .map_or(fr.name.as_str(), String::as_str)
                    .to_owned();
                self.out.kw("for").plain(" ");
                let start = self.out.len();
                self.out.tok(
                    TokenKind::Name,
                    &name,
                    Some(Ref::Slot {
                        kind: SlotKind::Stack,
                        index: 0,
                        def,
                    }),
                );
                self.out.span(fr.init.at.0, start);
                if fr.ty.is_some() {
                    self.out.plain(": ").ty(fr.ty.as_ref());
                }
                self.out.plain(" ").kw("in").plain(" ");
                let start = self.out.len();
                if let NodeExpr::Intrinsic(i) = &fr.search {
                    let outer = self.e.node.replace(i.at.0.node);
                    marks(&mut self.out, i.marks);
                    self.out.primitive("objects", 0x1F).plain("(");
                    for (k, a) in i.args.iter().enumerate() {
                        if k > 0 {
                            self.out.plain(", ");
                        }
                        self.e.arg(&mut self.out, a, &i.refs.0);
                    }
                    self.out.plain(")");
                    self.e.node.set(outer);
                }
                self.out.span(fr.search.origin(), start);
                self.out.plain(" ");
                let notes: Vec<String> = fr.search.note().into_iter().map(str::to_owned).collect();
                let outer = self.e.alias.replace(Some(name));
                let outer_type = self.e.alias_type.replace(fr.ty.clone());
                self.block_body(&fr.body, depth, notes);
                *self.e.alias.borrow_mut() = outer;
                *self.e.alias_type.borrow_mut() = outer_type;
                self.out.plain("\n");
            }
            StmtKind::Match(x, arms, other) => {
                let inner = INDENT.repeat(depth + 1);
                let first = arms.first().and_then(|a| a.pats.first()).and_then(|p| p.at.0.node);
                let outer = self.e.node.replace(first);
                self.out.kw("match").plain(" ");
                self.e.value(&mut self.out, x);
                let ty = self.e.place_type(x);
                self.e.node.set(outer);
                self.out.plain(" {\n");
                for a in arms {
                    self.lines(&inner, &a.body.comments.head, false);
                    self.out.plain(&inner);
                    for (i, p) in a.pats.iter().enumerate() {
                        if i > 0 {
                            self.out.plain(" ").op("|").plain(" ");
                        }
                        let start = self.out.len();
                        let outer = self.e.node.replace(p.at.0.node);
                        self.e.typed(&mut self.out, &p.rhs, ty.as_ref(), true);
                        self.out.span(p.at.0, start);
                        self.e.node.set(outer);
                    }
                    self.out.plain(" ").op("=>").plain(" ");
                    let rhs: Vec<Place> = a.pats.iter().map(|p| p.rhs).collect();
                    let notes = self.e.constant_notes(&rhs);
                    self.block_body(&a.body, depth + 1, notes);
                    self.out.plain("\n");
                    self.trail(&a.body.comments.close);
                }
                if let Some(b) = other {
                    self.lines(&inner, &b.comments.head, false);
                    self.out.plain(&inner).kw("_").plain(" ").op("=>").plain(" ");
                    self.block_body(b, depth + 1, Vec::new());
                    self.out.plain("\n");
                    self.trail(&b.comments.close);
                }
                self.out.plain(&indent).plain("}\n");
            }
            StmtKind::While(c, b) => {
                let n = self.cond_open(column, &indent, "while", c, &s.comments.pieces);
                self.block_body(b, depth, n);
                self.out.plain("\n");
            }
            StmtKind::Break(l) | StmtKind::Continue(l) => {
                self.out.kw(if matches!(s.kind, StmtKind::Break(_)) {
                    "break"
                } else {
                    "continue"
                });
                if let Some(l) = l {
                    self.out.plain(" ").label(l);
                }
                self.out.plain(";\n");
            }
            StmtKind::Goto(l) => {
                self.out.kw("goto").plain(" ").label(l).plain(";\n");
            }
            StmtKind::Error => {
                self.out.kw("error").plain("();\n");
            }
            StmtKind::FallOffEnd => {
                self.out.kw("fall_off_end").plain("();\n");
            }
        }
        self.trail(&s.comments.after);
    }

    /// `keyword cond suffix` from `column`, broken before each top-level `||` or `&&` when too
    /// long, with continuation lines indented from `indent`.
    /// The comments in `written` go after their pieces, which print a line each.
    fn cond_line(
        &mut self,
        column: usize,
        indent: &str,
        keyword: &str,
        c: &Cond,
        suffix: &str,
        written: &[(usize, String)],
    ) {
        let pieces = self.e.pieces(c);
        let flat = pieces.flat();
        let kw = if keyword.is_empty() { 0 } else { keyword.len() + 1 };
        let fits = column + kw + flat.len() + suffix.len() <= WIDTH && written.is_empty();
        if fits || pieces.items.len() < 2 {
            let notes = pieces.notes();
            self.out
                .keyword(keyword)
                .append(&flat)
                .plain(suffix)
                .notes(&notes)
                .plain("\n");
            self.piece_comments(written, |_| true);
            return;
        }
        let last = pieces.items.len() - 1;
        for (i, (text, n)) in pieces.items.iter().enumerate() {
            let end = if i == last { suffix } else { "" };
            if i == 0 {
                self.out.keyword(keyword);
            } else {
                self.out.plain(indent).plain(INDENT).op(pieces.op).plain(" ");
            }
            self.out.append(text).plain(end).notes(n).plain("\n");
            self.piece_comments(written, |p| p == i || (i == last && p > last));
        }
    }

    /// The comments of `written` whose pieces `on` takes, at the end of the line just printed.
    fn piece_comments(&mut self, written: &[(usize, String)], on: impl Fn(usize) -> bool) {
        for (_, c) in written.iter().filter(|(p, _)| on(*p)) {
            self.trail(&Some(c.clone()));
        }
    }

    /// `keyword cond ` before a block's `{`, or the broken form with `{` on a line of its
    /// own. Returns the notes that go after the `{`.
    /// The comments in `written` go after their pieces, which print a line each, or with one
    /// piece, after the `{`.
    fn cond_open(
        &mut self,
        column: usize,
        indent: &str,
        keyword: &str,
        c: &Cond,
        written: &[(usize, String)],
    ) -> Vec<String> {
        let pieces = self.e.pieces(c);
        let flat = pieces.flat();
        let fits = column + keyword.len() + 1 + flat.len() + 2 <= WIDTH && written.is_empty();
        if fits || pieces.items.len() < 2 {
            self.out.keyword(keyword).append(&flat).plain(" ");
            self.open_written = written.iter().map(|(_, c)| c.clone()).collect();
            return pieces.notes();
        }
        let last = pieces.items.len() - 1;
        for (i, (text, n)) in pieces.items.iter().enumerate() {
            if i == 0 {
                self.out.keyword(keyword);
            } else {
                self.out.plain(indent).plain(INDENT).op(pieces.op).plain(" ");
            }
            self.out.append(text).notes(n).plain("\n");
            self.piece_comments(written, |p| p == i || (i == last && p > last));
        }
        self.out.plain(indent);
        Vec::new()
    }
}

impl Exprs<'_> {
    fn header(&self, t: &mut Text, h: &Header) {
        let mut args: Vec<(&str, TokenKind, String)> = Vec::new();
        if let Some(id) = h.id {
            args.push(("", TokenKind::Number, format!("0x{id:04X}")));
        }
        if let Some(name) = &h.name {
            args.push(("name", TokenKind::String, quote(name)));
        }
        let mut num = |key, v: u32, show: String| {
            if v != 0 {
                args.push((key, TokenKind::Number, show));
            }
        };
        num("locals", h.locals as u32, h.locals.to_string());
        num("tree_type", h.tree_type as u32, h.tree_type.to_string());
        num("tree_version", h.tree_version, format!("0x{:X}", h.tree_version));
        num("header_flag", h.header_flag as u32, format!("0x{:02X}", h.header_flag));
        num("cache_flags", h.cache_flags as u32, format!("0x{:02X}", h.cache_flags));
        t.plain("#[").kw("bhav");
        if !args.is_empty() {
            t.plain("(");
            for (i, (key, kind, v)) in args.iter().enumerate() {
                if i > 0 {
                    t.plain(", ");
                }
                if !key.is_empty() {
                    t.tok(TokenKind::Name, key, None).plain(" = ");
                }
                t.tok(*kind, v, None);
            }
            t.plain(")");
        }
        t.plain("]\n");
    }

    /// The notes on a node expression: what its numbers name, and its constants' values.
    fn notes(&self, e: &NodeExpr) -> Vec<String> {
        let mut n: Vec<String> = e.note().into_iter().map(str::to_owned).collect();
        n.extend(self.constant_notes(&places(e)));
        n
    }

    /// `[4] = 3` for each constant entry among `refs` whose value is known; `label = 3` when
    /// the entry has a label.
    fn constant_notes(&self, refs: &[Place]) -> Vec<String> {
        let mut n: Vec<String> = Vec::new();
        for r in refs.iter().filter_map(|p| p.data_ref()) {
            let Some((Some(scope), instance, Some(entry))) = r.constant() else {
                continue;
            };
            // A variant or field keeps its value for the hover.
            if self.claimed(&r).is_some() {
                continue;
            }
            let Some(v) = self.cx.symbols.constant_value(scope, instance, entry) else {
                continue;
            };
            let note = match self.cx.symbols.constant_label(scope, instance, entry) {
                Some(label) => format!("{label} = {v}"),
                None => format!("[{entry}] = {v}"),
            };
            if !n.contains(&note) {
                n.push(note);
            }
        }
        n
    }

    fn collect_notes(&self, c: &Cond, out: &mut Vec<String>) {
        match c {
            Cond::Node(e) => out.extend(self.notes(e)),
            Cond::Not(c) => self.collect_notes(c, out),
            Cond::And(v) | Cond::Or(v) => v.iter().for_each(|c| self.collect_notes(c, out)),
            Cond::Values(v) => out.extend(self.constant_notes(&v.iter().map(|a| a.rhs).collect::<Vec<_>>())),
            Cond::Chance(ch) => out.extend(self.constant_notes(&[ch.cmp.rhs])),
            Cond::True | Cond::False => {}
        }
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
                    self.collect_notes(c, &mut n);
                    (self.cond(c, prec), n)
                })
                .collect(),
        }
    }

    /// `c` printed where it binds at least as tightly as `prec`: 1 for `||`, 2 for `&&`, 3 for
    /// an operand of `&&` or `!`.
    fn cond(&self, c: &Cond, prec: u8) -> Text {
        let mut t = Text::default();
        match c {
            Cond::True => {
                t.kw("true");
            }
            // Only exits hold `false` in a function returning `Option`.
            Cond::False if self.option => {
                t.kw("None");
            }
            Cond::False => {
                t.kw("false");
            }
            Cond::Values(v) => {
                if self.option {
                    t.kw("Some").plain("(");
                }
                if v.len() > 1 {
                    t.plain("(");
                }
                for (i, a) in v.iter().enumerate() {
                    if i > 0 {
                        t.plain(", ");
                    }
                    let start = t.len();
                    // A value with no node of its own is what the true exit reads.
                    let outer = self.node.replace(a.at.0.node.or(Some(EXIT)));
                    let ty = self.result_types.get(i).and_then(Option::as_ref);
                    self.typed(&mut t, &a.rhs, ty, true);
                    t.span(a.at.0, start);
                    self.node.set(outer);
                }
                if v.len() > 1 {
                    t.plain(")");
                }
                if self.option {
                    t.plain(")");
                }
            }
            Cond::Node(e) => self.node_expr(&mut t, e),
            Cond::Chance(ch) => {
                let outer = self.node.replace(ch.random.at.0.node);
                let start = t.len();
                t.tok(TokenKind::Primitive, "chance", Some(Ref::Primitive { opcode: 0x08 }));
                t.span(ch.random.at.0, start);
                self.node.set(ch.cmp.at.0.node);
                t.plain("(");
                let start = t.len();
                self.value(&mut t, &ch.cmp.rhs);
                t.op("%");
                t.span(ch.cmp.at.0, start);
                t.plain(")");
                self.node.set(outer);
            }
            Cond::Not(inner) => match &**inner {
                // Canonical form: `!(a > b)` is `a <= b`.
                Cond::Node(NodeExpr::Compare(c)) => self.node_expr(&mut t, &NodeExpr::Compare(c.negated())),
                Cond::Node(_) | Cond::Not(_) | Cond::Chance(_) => {
                    t.op("!").append(&self.cond(inner, 3));
                }
                _ => {
                    t.op("!").plain("(").append(&self.cond(inner, 1)).plain(")");
                }
            },
            Cond::Or(items) | Cond::And(items) => {
                let (op, inner, outer) = if matches!(c, Cond::Or(_)) {
                    ("||", 2, 1)
                } else {
                    ("&&", 3, 2)
                };
                let s = Text::join(items.iter().map(|c| self.cond(c, inner)), op);
                if prec > outer {
                    t.plain("(").append(&s).plain(")");
                } else {
                    t = s;
                }
            }
        }
        t
    }

    /// A variable's name, as annotated or declared, and the address of its web.
    fn var(&self, v: u16) -> (&str, Option<Ref>) {
        let var = &self.vars[v as usize];
        let web = var.web.0;
        // A parameter's name would read as the parameter.
        let name = web
            .and_then(|(i, d)| self.names.get(&(SlotKind::Local, i, d)))
            .filter(|n| !self.params.iter().flatten().any(|p| p == *n))
            .map_or(var.name.as_str(), String::as_str);
        let refers = web.map(|(index, def)| Ref::Slot {
            kind: SlotKind::Local,
            index,
            def: Some(def),
        });
        (name, refers)
    }

    fn value(&self, t: &mut Text, p: &Place) {
        let r = match p {
            Place::Ref(r) => r,
            Place::Var(v) => {
                let (name, refers) = self.var(*v);
                t.tok(TokenKind::Name, name, refers);
                return;
            }
        };
        let slot = |kind| {
            Some(Ref::Slot {
                kind,
                index: r.value,
                def: self
                    .node
                    .get()
                    .and_then(|n| self.webs.get(&(n, kind, r.value)).copied()),
            })
        };
        if r.owner == PARAM
            && let Some(Some(name)) = self.params.get(usize::from(r.value))
        {
            t.tok(TokenKind::Name, name, slot(SlotKind::Param));
            return;
        }
        let (kind, refers) = match r.owner {
            LITERAL => (TokenKind::Number, None),
            TEMP => (TokenKind::Name, slot(SlotKind::Temp)),
            PARAM => (TokenKind::Name, slot(SlotKind::Param)),
            LOCAL => (TokenKind::Name, slot(SlotKind::Local)),
            CONST | CONST_TEMP => (
                TokenKind::Constant,
                r.constant()
                    .map(|(scope, instance, entry)| Ref::Bcon { scope, instance, entry }),
            ),
            owner => (TokenKind::Name, Some(Ref::Field { owner, value: r.value })),
        };
        if let Some(c) = self.claimed(r) {
            t.tok(kind, &c, refers);
            return;
        }
        if let Some(field) = self.field(r) {
            t.tok(kind, &field, refers);
            return;
        }
        let mut shown = r.show(self.cx);
        if let Some(alias) = self.alias.borrow().as_deref()
            && let Some(rest) = shown.strip_prefix("stack")
            && (rest.is_empty() || rest.starts_with(['.', '[']))
        {
            shown = format!("{alias}{rest}");
        }
        t.tok(kind, &shown, refers);
    }

    /// A constant reference as the BCON entry's variant or table field, where the declarations
    /// name it and the parser can read it back to the same scope.
    fn claimed(&self, r: &DataRef) -> Option<String> {
        let (Some(scope), instance, Some(entry)) = r.constant()? else {
            return None;
        };
        let group = self.cx.symbols.group(scope)?;
        if self.cx.symbols.scope_of_group(group) != Some(scope) {
            return None;
        }
        self.types?.constant(group, instance, entry)
    }

    /// The type of a place where the text says it: a variable's, a parameter's, or a typed
    /// object's field's.
    fn place_type(&self, p: &Place) -> Option<Type> {
        match p {
            Place::Var(v) => self.vars[*v as usize].ty.clone(),
            Place::Ref(r) if r.owner == PARAM => self.param_types.get(usize::from(r.value)).cloned().flatten(),
            Place::Ref(r) => {
                let (_, ty, attrs) = self.object_of(r)?;
                self.types?.object(&ty)?.ty(attrs, r.value).cloned()
            }
        }
    }

    /// `p` where a place of type `ty` takes it: a literal as an enum's variant, as `true` or
    /// `false` for `bool` where `truth` allows, or 0 as `None` for an `Option`.
    fn typed(&self, t: &mut Text, p: &Place, ty: Option<&Type>, truth: bool) {
        if let (Some(ty), Some(r)) = (ty, p.data_ref().filter(|r| r.owner == LITERAL)) {
            if matches!(ty, Type::Option(_)) && r.value == 0 {
                t.kw("None");
                return;
            }
            if truth && ty.is_bool() && r.value <= 1 {
                t.kw(if r.value == 1 { "true" } else { "false" });
                return;
            }
            if let Some((name, e)) = self.types.and_then(|ts| ts.enumeration(ty))
                && let Some(v) = e.variant(r.value as i16)
            {
                let refers = Ref::Variant {
                    enum_name: name.to_owned(),
                    value: r.value as i16,
                };
                t.tok(TokenKind::Constant, &format!("{name}::{v}"), Some(refers));
                return;
            }
        }
        self.value(t, p);
    }

    /// The typed object an attribute place is of: its name, its type and which attributes.
    fn object_of(&self, r: &DataRef) -> Option<(String, Type, crate::types::Attrs)> {
        use crate::types::Attrs;
        let (object, attrs) = match r.owner {
            0x00 => ("me".to_owned(), Attrs::Own),
            0x02 => ("me".to_owned(), Attrs::Semi),
            0x01 => (self.alias.borrow().clone()?, Attrs::Own),
            0x05 => (self.alias.borrow().clone()?, Attrs::Semi),
            _ => return None,
        };
        let ty = if object == "me" {
            self.me_type?.clone()
        } else {
            self.alias_type.borrow().clone()?
        };
        Some((object, ty, attrs))
    }

    /// An attribute of a typed object by its field: `me.power`, `channel.fun_inc_mod`. `me`
    /// with a type that names no field for it prints the attribute by index, since the code
    /// owner's labels don't describe it.
    fn field(&self, r: &DataRef) -> Option<String> {
        let (object, ty, attrs) = self.object_of(r)?;
        let name = self
            .types
            .and_then(|ts| ts.object(&ty))
            .and_then(|f| f.name(attrs, r.value));
        match name {
            Some(n) => Some(format!("{object}.{n}")),
            None if object == "me" => Some(r.show(Context::empty())),
            None => None,
        }
    }

    /// A flag argument: its name when the place's flags have names.
    fn flag(&self, t: &mut Text, lhs: &Place, rhs: &Place) {
        match lhs
            .data_ref()
            .and_then(|l| l.flag_names())
            .zip(rhs.data_ref())
            .filter(|(_, rhs)| rhs.owner == LITERAL)
            .and_then(|(names, rhs)| names.iter().find(|(v, _)| *v == rhs.value as u32))
        {
            Some((_, n)) => {
                t.tok(TokenKind::Constant, n, None);
            }
            None => self.value(t, rhs),
        }
    }

    /// `l.name(…)`, where `arg` writes the argument.
    fn method(&self, t: &mut Text, l: &Place, name: &str, arg: impl FnOnce(&mut Text)) {
        self.value(t, l);
        t.plain(".").primitive(name, EXPRESSION).plain("(");
        arg(t);
        t.plain(")");
    }

    fn assign(&self, t: &mut Text, a: &Assign) {
        let start = t.len();
        let outer = self.node.replace(a.at.0.node);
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
            _ => "",
        };
        match a.op {
            0x05 => {
                self.value(t, &a.lhs);
                t.plain(" ").op("=").plain(" ");
                self.typed(t, &a.rhs, self.place_type(&a.lhs).as_ref(), true);
            }
            _ if !infix.is_empty() => {
                self.value(t, &a.lhs);
                t.plain(" ").op(infix).plain(" ");
                self.value(t, &a.rhs);
            }
            0x09 => self.method(t, &a.lhs, "set_flag", |t| self.flag(t, &a.lhs, &a.rhs)),
            0x0A => self.method(t, &a.lhs, "clear_flag", |t| self.flag(t, &a.lhs, &a.rhs)),
            0x14 => {
                self.value(t, &a.lhs);
                t.plain(" ").op("=").plain(" ").primitive("abs", EXPRESSION).plain("(");
                self.value(t, &a.rhs);
                t.plain(")");
            }
            0x15 => {
                t.primitive("wide", EXPRESSION).plain("(");
                self.value(t, &a.lhs);
                t.plain(") ")
                    .op("=")
                    .plain(" ")
                    .primitive("wide", EXPRESSION)
                    .plain("(");
                self.value(t, &a.rhs);
                t.plain(")");
            }
            op => {
                t.primitive("expression", EXPRESSION).plain("(");
                self.value(t, &a.lhs);
                t.plain(", ").num(&format!("0x{op:02X}")).plain(", ");
                self.value(t, &a.rhs);
                t.plain(")");
            }
        }
        t.span(a.at.0, start);
        self.node.set(outer);
    }

    fn node_expr(&self, t: &mut Text, e: &NodeExpr) {
        let start = t.len();
        let outer = self.node.replace(e.origin().node);
        match e {
            NodeExpr::Compare(c) => {
                let lhs = self.place_type(&c.lhs);
                let zero = c.rhs.data_ref().is_some_and(|r| r.owner == LITERAL && r.value == 0);
                let truth = matches!(c.op, CmpOp::Eq | CmpOp::Ne);
                if zero && truth && lhs.as_ref().is_some_and(Type::is_bool) {
                    if c.op == CmpOp::Eq {
                        t.op("!");
                    }
                    self.value(t, &c.lhs);
                } else {
                    let rhs = self.place_type(&c.rhs);
                    self.typed(t, &c.lhs, rhs.as_ref(), truth);
                    t.plain(" ").op(c.op.symbol()).plain(" ");
                    self.typed(t, &c.rhs, lhs.as_ref(), truth);
                }
            }
            NodeExpr::Method(m) => match m.op {
                0x08 => self.method(t, &m.lhs, "has_flag", |t| self.flag(t, &m.lhs, &m.rhs)),
                0x0B => self.method(t, &m.lhs, "inc_lt", |t| self.value(t, &m.rhs)),
                _ => self.method(t, &m.lhs, "dec_gt", |t| self.value(t, &m.rhs)),
            },
            NodeExpr::Call(c) => {
                marks(t, c.marks);
                let tree = |instance: u16| Ref::Tree {
                    instance,
                    scope: Scope::of_tree(instance as u32),
                };
                match &c.callee {
                    Callee::Name(n) => t.tok(TokenKind::Call, n, c.tree.0.map(tree)),
                    Callee::Id(id) => t.tok(TokenKind::Call, &format!("bhav(0x{id:04X})"), Some(tree(*id))),
                    Callee::Method { name, .. } => {
                        let receiver = self.alias.borrow().clone().unwrap_or_else(|| "stack".to_owned());
                        let def = self
                            .node
                            .get()
                            .and_then(|n| self.webs.get(&(n, SlotKind::Stack, 0)).copied());
                        let refers = Ref::Slot {
                            kind: SlotKind::Stack,
                            index: 0,
                            def,
                        };
                        t.tok(TokenKind::Name, &receiver, Some(refers))
                            .plain(".")
                            .tok(TokenKind::Call, name, None)
                    }
                };
                t.plain("(");
                if let Callee::Method { me: true, .. } = c.callee {
                    t.kw("me");
                    if !matches!(&c.args, CallArgs::List(v) if v.is_empty()) {
                        t.plain(", ");
                    }
                }
                match &c.args {
                    CallArgs::Temps => {
                        t.op("..").kw("temps");
                    }
                    CallArgs::Params => {
                        t.op("..").kw("params");
                    }
                    CallArgs::List(v) => {
                        for (i, r) in v.iter().enumerate() {
                            if i > 0 {
                                t.plain(", ");
                            }
                            self.typed(t, r, c.params.0.get(i).and_then(Option::as_ref), true);
                        }
                    }
                }
                t.plain(")");
            }
            NodeExpr::Intrinsic(i) => {
                if let Some(out) = &i.out {
                    self.value(t, out);
                    t.plain(" ").op("=").plain(" ");
                }
                marks(t, i.marks);
                let opcode = match (i.name.as_str(), i.args.first()) {
                    ("prim", Some(Arg::Positional(ArgValue::Hex(n, _)))) => Some(*n as u16),
                    _ => mnemonic::opcode(&i.name).map(u16::from),
                };
                t.tok(
                    TokenKind::Primitive,
                    &i.name,
                    opcode.map(|opcode| Ref::Primitive { opcode }),
                )
                .plain("(");
                for (k, a) in i.args.iter().enumerate() {
                    if k > 0 {
                        t.plain(", ");
                    }
                    self.arg(t, a, &i.refs.0);
                }
                t.plain(")");
            }
        }
        t.span(e.origin(), start);
        self.node.set(outer);
    }

    /// An argument; `refs` says what the intrinsic's numbers name.
    fn arg(&self, t: &mut Text, a: &Arg, refs: &[(&str, PrimRef)]) {
        match a {
            Arg::Named(n, v) => {
                t.tok(TokenKind::Name, n, None).plain(": ");
                let refers = refs.iter().find(|(f, _)| f == n).map(|(_, r)| match *r {
                    PrimRef::String { scope, table, index } => Ref::String { scope, table, index },
                    PrimRef::Guid(guid) => Ref::Guid(guid),
                });
                self.arg_value(t, v, refers);
            }
            Arg::Flag(n) => {
                t.tok(TokenKind::Name, n, None);
            }
            Arg::Positional(v) => self.arg_value(t, v, None),
            Arg::Bytes(b) => {
                t.plain("[");
                for (i, x) in b.iter().enumerate() {
                    if i > 0 {
                        t.plain(", ");
                    }
                    t.num(&format!("0x{x:02X}"));
                }
                t.plain("]");
            }
            Arg::Unknown(bits) => {
                t.kw("unknown").plain("(");
                for (i, (b, v)) in bits.iter().enumerate() {
                    if i > 0 {
                        t.plain(", ");
                    }
                    t.tok(TokenKind::Name, &format!("b{b}"), None)
                        .plain(": ")
                        .num(&format!("0x{v:02X}"));
                }
                t.plain(")");
            }
        }
    }

    /// A value, whose number names `refers`.
    fn arg_value(&self, t: &mut Text, v: &ArgValue, refers: Option<Ref>) {
        match v {
            ArgValue::Int(n) => {
                t.tok(TokenKind::Number, &n.to_string(), refers);
            }
            ArgValue::Hex(n, digits) => {
                t.tok(TokenKind::Number, &format!("0x{n:0digits$X}"), refers);
            }
            ArgValue::Decimal(s) => {
                t.num(s);
            }
            ArgValue::Ident(s) => {
                t.tok(TokenKind::Constant, s, refers);
            }
            ArgValue::Place(r) => self.value(t, r),
            ArgValue::List(v) => {
                t.plain("(");
                for (i, r) in v.iter().enumerate() {
                    if i > 0 {
                        t.plain(", ");
                    }
                    self.value(t, r);
                }
                t.plain(")");
            }
        }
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
                    comments,
                },
            ],
            None,
        ) if comments.is_empty() && *b.comments == BlockComments::default() => Some((c, then, otherwise.as_ref())),
        _ => None,
    }
}

/// The places a node expression reads or writes.
fn places(e: &NodeExpr) -> Vec<Place> {
    match e {
        NodeExpr::Compare(c) => vec![c.lhs, c.rhs],
        NodeExpr::Method(m) => vec![m.lhs, m.rhs],
        NodeExpr::Call(c) => match &c.args {
            CallArgs::List(v) => v.clone(),
            _ => Vec::new(),
        },
        NodeExpr::Intrinsic(i) => i
            .out
            .iter()
            .copied()
            .chain(i.args.iter().flat_map(|a| match a {
                Arg::Named(_, ArgValue::Place(r)) | Arg::Positional(ArgValue::Place(r)) => vec![*r],
                Arg::Named(_, ArgValue::List(v)) | Arg::Positional(ArgValue::List(v)) => v.clone(),
                _ => Vec::new(),
            }))
            .collect(),
    }
}

fn marks(t: &mut Text, m: Marks) {
    if let Some(n) = m.anchor {
        t.tok(TokenKind::Anchor, &format!("@n{n}"), Some(Ref::Node(n as u16)))
            .plain(" ");
    }
    if m.awaits {
        t.kw("await").plain(" ");
    }
}

/// A byte string as a Sima string literal: printable ASCII as is, other bytes as `\xNN`.
pub fn quote(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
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
