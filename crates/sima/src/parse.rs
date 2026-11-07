//! The parser for Sima's core language (`docs/sima-reference.md`, "Grammar"). Places are
//! read as `.sasm` reads data owners, with names from the symbols given; intrinsic arguments
//! by the primitive's field descriptions.

use simantics_asm::AsmError;
use simantics_asm::cursor::Cursor;
use simantics_asm::mnemonic;
use simantics_asm::owner::{DataRef, LITERAL};
use simantics_asm::prim::{Field, Kind};
use simantics_asm::prims;
use simantics_asm::symbols::Symbols;
use std::ops::{Deref, DerefMut};

use crate::ast::*;

/// The cursor, with the function's variables and the names in scope.
struct P<'a> {
    c: Cursor<'a>,
    vars: Vec<Var>,
    /// Per open block, the names its `let`s declared so far.
    scopes: Vec<Vec<(String, u16)>>,
    /// The function's results, which its exits give.
    results: Option<Results>,
    /// The function's parameters' names, which stand for `param[i]` where no variable has them.
    params: Vec<Option<String>>,
    /// The object types, whose fields name typed objects' attributes.
    types: Option<std::sync::Arc<crate::types::Types>>,
    me_type: Option<Type>,
    /// The types of the loops' objects, as `c.aliases` names them.
    alias_types: Vec<Option<Type>>,
    /// Reading an `#[inline]` wrapper, whose parameters may stand for numbers too.
    wrapper: bool,
    /// The source with block comments blank, which the cursor reads.
    text: &'a str,
    /// The comments and blank lines of the source, in order, and the first not yet placed.
    written: Vec<Written>,
    next: usize,
    /// Per statement being read, the comments before its blocks' `{`s, which go above it or
    /// after pieces of its condition.
    held: Vec<Vec<Written>>,
    /// Per statement being read, where the pieces of its first condition end, as the printer
    /// breaks it: at its top-level `||`s, or with none, its `&&`s.
    pieces: Vec<Option<Vec<usize>>>,
    /// How deep the condition being read is, and where its top-level `&&` pieces end.
    cond_depth: usize,
    and_ends: Vec<usize>,
    /// What the names read refer to.
    named: Vec<Named>,
    /// How many blocks, parentheses and `!`s the parser is inside, up to [`MAX_NESTING`].
    nesting: usize,
}

/// The deepest the parser reads blocks, parentheses and `!`s, so text can't overflow its stack.
pub const MAX_NESTING: usize = 256;

/// Text nested deeper than this, by a count that doesn't recurse, is parsed on a thread of its
/// own with [`DEEP_STACK`]: a level of blocks takes tens of kilobytes of stack in a debug build
/// and about 8 KB in a release build, so the limit is more than a 1 MB main thread or the
/// language server's 2 MB one holds. Shallower text parses in place, since spawning a thread
/// per parse is slow when many threads parse at once.
const INLINE_NESTING: usize = if cfg!(debug_assertions) { 8 } else { 32 };
const DEEP_STACK: usize = 256 << 20;

/// How deep `src` might nest, from its brackets and runs of `!`, without recursing. It may count
/// brackets in strings and comments, which only moves a parse to the deep stack.
fn nesting_bound(src: &str) -> usize {
    let (mut depth, mut deepest, mut nots) = (0usize, 0, 0);
    for b in src.bytes() {
        match b {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        nots = if b == b'!' { nots + 1 } else { 0 };
        deepest = deepest.max(depth + nots);
    }
    deepest
}

/// Runs `f` on a thread with [`DEEP_STACK`] if `src` nests deeper than [`INLINE_NESTING`].
fn with_stack_for<T: Send>(src: &str, f: impl FnOnce() -> T + Send) -> T {
    if nesting_bound(src) <= INLINE_NESTING {
        return f();
    }
    std::thread::scope(|s| {
        let parser = std::thread::Builder::new()
            .name("sima parser".into())
            .stack_size(DEEP_STACK)
            .spawn_scoped(s, f)
            .expect("a thread for the parser");
        parser.join().unwrap_or_else(|p| std::panic::resume_unwind(p))
    })
}

/// Runs `f` one level deeper, or fails past [`MAX_NESTING`].
fn nested<T>(c: &mut P, f: impl FnOnce(&mut P) -> Result<T, AsmError>) -> Result<T, AsmError> {
    if c.nesting >= MAX_NESTING {
        return Err(c.error(format!("nested more than {MAX_NESTING} deep")));
    }
    c.nesting += 1;
    let r = f(c);
    c.nesting -= 1;
    r
}

/// A name in the source and what the parser read it as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub start: usize,
    pub end: usize,
    pub name: Name,
}

/// What a name refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Name {
    /// A call's callee by name: a tree or a wrapper.
    Call(String),
    /// `bhav(0x…)`.
    Tree(u16),
    /// An interface's method.
    Method(String),
    /// A primitive by its name.
    Primitive(u8),
    /// A place other than a literal or a variable: a constant, an attribute, a temp, ….
    Place(DataRef),
    /// A typed object's attribute by its field's name.
    Field { ty: Type, name: String, attribute: DataRef },
}

/// A comment as written, or a blank line (empty text).
#[derive(Debug, Clone)]
struct Written {
    start: usize,
    text: String,
}

impl<'a> P<'a> {
    fn new(text: &'a str, written: Vec<Written>, wrapper: bool) -> Self {
        Self {
            c: Cursor::new(text),
            vars: Vec::new(),
            scopes: Vec::new(),
            results: None,
            params: Vec::new(),
            types: None,
            me_type: None,
            alias_types: Vec::new(),
            wrapper,
            text,
            written,
            next: 0,
            held: vec![Vec::new()],
            pieces: vec![None],
            cond_depth: 0,
            and_ends: Vec::new(),
            named: Vec::new(),
            nesting: 0,
        }
    }

    fn name(&mut self, start: usize, end: usize, name: Name) {
        self.named.push(Named { start, end, name });
    }

    /// Starts reading a statement or function.
    fn open(&mut self) {
        self.held.push(Vec::new());
        self.pieces.push(None);
    }

    /// Ends reading one, with the comments before it: its comments.
    fn close(&mut self, mut before: Vec<String>) -> Comments {
        let mut inner = self.held.pop().unwrap_or_default();
        let pieces = self.pieces.pop().flatten().unwrap_or_default();
        let end = self.c.end();
        inner.extend(self.take_written(end));
        inner.sort_by_key(|w| w.start);
        let mut written = Vec::new();
        for w in &inner {
            // A comment ending the line of a piece of the condition stays there.
            let piece = pieces
                .iter()
                .rposition(|&e| e <= w.start)
                .filter(|&i| self.text[pieces[i]..w.start].chars().all(|ch| ch == ' ' || ch == '\t'));
            match piece {
                Some(i) => written.push((i, w.text.clone())),
                None => before.push(w.text.clone()),
            }
        }
        Comments {
            before,
            after: self.take_after(end),
            pieces: written,
        }
    }

    /// The comments and blank lines before `pos` not yet placed, with runs of blank lines as
    /// one.
    fn take_before(&mut self, pos: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        while let Some(w) = self.written.get(self.next).filter(|w| w.start < pos) {
            if !(w.text.is_empty() && out.last().is_some_and(String::is_empty)) {
                out.push(w.text.clone());
            }
            self.next += 1;
        }
        if out.last().is_some_and(String::is_empty) && pos == usize::MAX {
            out.pop();
        }
        out
    }

    /// The comments before `pos` not yet placed, without the blank lines.
    fn take_written(&mut self, pos: usize) -> Vec<Written> {
        let mut out = Vec::new();
        while let Some(w) = self.written.get(self.next).filter(|w| w.start < pos) {
            if !w.text.is_empty() {
                out.push(w.clone());
            }
            self.next += 1;
        }
        out
    }

    /// The comment after `end` on the same line, if there is one.
    fn take_after(&mut self, end: usize) -> Option<String> {
        let w = self.written.get(self.next)?;
        let between = self.text.get(end..w.start)?;
        if w.text.is_empty() || !between.chars().all(|ch| ch == ' ' || ch == '\t') {
            return None;
        }
        self.next += 1;
        Some(w.text.clone())
    }
}

impl<'a> Deref for P<'a> {
    type Target = Cursor<'a>;

    fn deref(&self) -> &Cursor<'a> {
        &self.c
    }
}

impl DerefMut for P<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.c
    }
}

/// A type.
fn ty(c: &mut P) -> Result<Type, AsmError> {
    crate::library::ty(&mut c.c).map_err(|(at, message)| c.error_at(at, message))
}

/// A place: a variable in scope, or a data owner.
fn place(c: &mut P) -> Result<Place, AsmError> {
    c.skip_ws();
    let at = c.pos();
    let fields = c.named.len();
    let p = place_here(c)?;
    let field = c.named[fields..].iter().any(|n| matches!(n.name, Name::Field { .. }));
    if let Place::Ref(r) = p
        && r.owner != LITERAL
        && !field
    {
        let end = c.end();
        c.name(at, end, Name::Place(r));
    }
    Ok(p)
}

fn place_here(c: &mut P) -> Result<Place, AsmError> {
    let at = c.pos();
    if let Some(name) = c.ident()
        && let Some(v) = c
            .scopes
            .iter()
            .rev()
            .flatten()
            .rev()
            .find(|(n, _)| n == name)
            .map(|&(_, v)| v)
    {
        return Ok(Place::Var(v));
    }
    c.set_pos(at);
    if let Some(name) = c.ident()
        && let Some(i) = c.params.iter().position(|p| p.as_deref() == Some(name))
    {
        return Ok(Place::Ref(DataRef::new(simantics_asm::owner::PARAM, i as u16)));
    }
    c.set_pos(at);
    if let Some(r) = field(c) {
        return Ok(Place::Ref(r));
    }
    c.set_pos(at);
    let literal = |v: u16| Ok(Place::Ref(DataRef::new(LITERAL, v)));
    if c.eat_keyword("true") {
        return literal(1);
    }
    if c.eat_keyword("false") || c.eat_keyword("None") {
        return literal(0);
    }
    if let Some(name) = c.ident()
        && c.eat_here("::")
    {
        let types = c.types.clone();
        let e = types
            .as_deref()
            .and_then(|ts| ts.enum_named(name))
            .ok_or_else(|| c.error_at(at, format!("no enum is named `{name}`")))?;
        let v_at = c.pos();
        let variant = c.ident().ok_or_else(|| c.error("expected a variant"))?;
        let value = e
            .value(variant)
            .ok_or_else(|| c.error_at(v_at, format!("`{name}` has no variant `{variant}`")))?;
        return match e.bcon() {
            Some(bcon) => constant(c, at, bcon, value as u16),
            None => literal(value as u16),
        };
    }
    c.set_pos(at);
    let types = c.types.clone();
    if let Some(name) = c.ident()
        && let Some(table) = types.as_deref().and_then(|ts| ts.table_named(name))
        && c.eat_here(".")
    {
        let f_at = c.pos();
        let field = c.ident().ok_or_else(|| c.error("expected a field"))?;
        let f = table
            .field(field)
            .ok_or_else(|| c.error_at(f_at, format!("`{name}` has no field `{field}`")))?;
        let entry = match f.len {
            None => f.start,
            Some(len) => {
                c.expect("[")?;
                c.skip_ws();
                let i_at = c.pos();
                let index = if matches!(c.peek(), Some(ch) if ch.is_ascii_digit()) {
                    c.u16()?
                } else {
                    let e = c.ident().unwrap_or_default();
                    if f.index.as_deref() != Some(e) || !c.eat_here("::") {
                        return Err(c.error_at(i_at, format!("`{field}` is indexed by a number or its enum's variant")));
                    }
                    let v = c.ident().unwrap_or_default();
                    types
                        .as_deref()
                        .and_then(|ts| ts.enum_named(e)?.position(v))
                        .ok_or_else(|| c.error_at(i_at, format!("`{e}` has no variant `{v}`")))?
                };
                c.expect("]")?;
                if index >= len {
                    return Err(c.error_at(i_at, format!("`{field}` has {len} entries")));
                }
                f.start + index
            }
        };
        return constant(c, at, table.bcon(), entry);
    }
    c.set_pos(at);
    Ok(Place::Ref(DataRef::parse(&mut c.c)?))
}

/// Entry `entry` of a BCON, by group and instance, as a reference from this tree.
fn constant(c: &P, at: usize, (group, instance): (u32, u16), entry: u16) -> Result<Place, AsmError> {
    c.symbols
        .scope_of_group(group)
        .and_then(|scope| DataRef::constant_entry(scope, instance, entry))
        .map(Place::Ref)
        .ok_or_else(|| {
            c.error_at(
                at,
                format!("entry {entry} of BCON 0x{instance:04X} in group 0x{group:08X} isn't reachable from here"),
            )
        })
}

/// A place standing alone as a condition, as `bool`: `x` for `x != 0`. `None`, with nothing
/// read, where a comparison, a method test or a call starts here instead.
fn bare_place(c: &mut P) -> Option<Place> {
    c.skip_ws();
    let at = c.pos();
    if starts_call(c) {
        return None;
    }
    let p = place(c).ok();
    let after = c.pos();
    let alone = p.is_some() && !c.eat_here(".") && !COMPARE.iter().any(|(s, _)| c.eat(s));
    c.set_pos(if alone { after } else { at });
    p.filter(|_| alone)
}

/// `p != 0`, or `p == 0` for `!p`, spanning from `start`.
fn truth(c: &P, p: Place, op: CmpOp, start: usize) -> NodeExpr {
    NodeExpr::Compare(Compare {
        lhs: p,
        op,
        rhs: Place::Ref(DataRef::new(LITERAL, 0)),
        at: Origin::span(start, c.end()),
    })
}

/// `me.power` or `channel.fun_inc_mod`: an attribute of a typed object by its field.
fn field(c: &mut P) -> Option<DataRef> {
    use crate::types::Attrs;
    let at = c.pos();
    let object = c.ident()?;
    let ty = if object == "me" {
        c.me_type.clone()?
    } else {
        let i = c.aliases.iter().rposition(|a| a == object)?;
        c.alias_types.get(i).cloned().flatten()?
    };
    if !c.eat_here(".") {
        return None;
    }
    let name = c.ident()?;
    if crate::types::is_member(name) || matches!(c.c.peek(), Some('[' | '(')) {
        return None;
    }
    let (attrs, index) = c.types.as_ref()?.object(&ty)?.field(name)?;
    let owner = match (object == "me", attrs) {
        (true, Attrs::Own) => 0x00,
        (true, Attrs::Semi) => 0x02,
        (false, Attrs::Own) => 0x01,
        (false, Attrs::Semi) => 0x05,
    };
    let attribute = DataRef::new(owner, index);
    let (end, name) = (c.end(), name.to_owned());
    c.name(at, end, Name::Field { ty, name, attribute });
    Some(attribute)
}

/// Parses a file, with `symbols` naming data, constants and trees.
pub fn parse(src: &str, symbols: Symbols) -> Result<File, AsmError> {
    parse_with(src, symbols, None)
}

/// [`parse`], with the object types whose fields name typed objects' attributes.
pub fn parse_with(
    src: &str,
    symbols: Symbols,
    types: Option<std::sync::Arc<crate::types::Types>>,
) -> Result<File, AsmError> {
    parse_names(src, symbols, types).map(|(f, _)| f)
}

/// [`parse_with`], and what the file's names refer to, in order, each once.
pub fn parse_names(
    src: &str,
    symbols: Symbols,
    types: Option<std::sync::Arc<crate::types::Types>>,
) -> Result<(File, Vec<Named>), AsmError> {
    with_stack_for(src, || parse_names_here(src, symbols, types))
}

fn parse_names_here(
    src: &str,
    symbols: Symbols,
    types: Option<std::sync::Arc<crate::types::Types>>,
) -> Result<(File, Vec<Named>), AsmError> {
    let (src, written) = scan(src);
    let mut c = P::new(&src, written, false);
    c.types = types;
    c.symbols = symbols;
    let mut functions = Vec::new();
    while !c.at_end() {
        let at = c.pos();
        let before = c.take_before(at);
        c.open();
        let mut f = function(&mut c)?;
        let Comments { before, after, .. } = c.close(before);
        (f.comments.before, f.comments.after) = (before, after);
        functions.push(f);
    }
    let file = File {
        functions,
        comments: Meta(c.take_before(usize::MAX)),
    };
    // Read ahead and read again, a name is recorded each time.
    let mut named = std::mem::take(&mut c.named);
    named.sort_by_key(|n| (n.start, n.end));
    named.dedup_by(|a, b| (a.start, a.end) == (b.start, b.end));
    Ok((file, named))
}

/// An `#[inline]` wrapper's function, from `fn` to its closing `}`, and whether it returns
/// `bool`. A wrapper returns nothing or `bool`, and a parameter can stand for a number where a
/// primitive takes one.
pub fn wrapper(src: &str) -> Result<(Function, bool), AsmError> {
    with_stack_for(src, || wrapper_here(src))
}

fn wrapper_here(src: &str) -> Result<(Function, bool), AsmError> {
    let (src, written) = scan(src);
    let mut c = P::new(&src, written, true);
    c.skip_ws();
    let returns = {
        let at = c.pos();
        skip_to(&mut c, '{', '\0')?;
        let arrow = src[at..c.pos()].contains("->");
        c.set_pos(at);
        arrow
    };
    let f = function(&mut c)?;
    c.skip_ws();
    if !c.at_end() {
        return Err(c.error("expected the end of the wrapper"));
    }
    Ok((f, returns))
}

/// The trees a file declares, read before names resolve: each function's tree ID, if
/// `#[bhav(…)]` gives one, and its BHAV name.
pub fn declared(src: &str) -> Result<Vec<simantics_asm::asm::Declared>, AsmError> {
    let src = blank_block_comments(src);
    let mut c = P::new(&src, Vec::new(), false);
    let mut out = Vec::new();
    while !c.at_end() {
        let mut header = Header::default();
        while c.eat("#[") {
            let at = c.pos();
            match c.ident() {
                Some("bhav") => header = bhav_attr(&mut c)?,
                Some(_) => skip_to(&mut c, ']', '[')?,
                None => return Err(c.error_at(at, "expected an attribute")),
            }
            c.expect("]")?;
        }
        c.expect_keyword("fn")?;
        let name = c.ident().ok_or_else(|| c.error("expected the function's name"))?;
        let name = header.name.unwrap_or_else(|| name.as_bytes().to_vec());
        out.push((header.id.map(u32::from), name));
        skip_to(&mut c, '{', '\0')?;
        c.expect("{")?;
        skip_to(&mut c, '}', '{')?;
        c.expect("}")?;
    }
    Ok(out)
}

/// Moves to the next `close` outside strings and outside pairs of `open` and `close`.
fn skip_to(c: &mut P, close: char, open: char) -> Result<(), AsmError> {
    let mut depth = 0;
    loop {
        match c.peek() {
            None => return Err(c.error(format!("expected `{close}`"))),
            Some('"') => drop(c.string()?),
            Some(ch) if ch == close && depth == 0 => return Ok(()),
            Some(ch) => {
                if ch == open {
                    depth += 1;
                } else if ch == close {
                    depth -= 1;
                }
                let at = c.pos();
                c.set_pos(at + ch.len_utf8());
            }
        }
    }
}

/// The comments of `src` as written, in order.
pub fn comments(src: &str) -> Vec<String> {
    scan(src)
        .1
        .into_iter()
        .map(|w| w.text)
        .filter(|t| !t.is_empty())
        .collect()
}

/// [`comments`], each with where it starts.
pub fn comments_at(src: &str) -> Vec<(usize, String)> {
    scan(src)
        .1
        .into_iter()
        .filter(|w| !w.text.is_empty())
        .map(|w| (w.start, w.text))
        .collect()
}

/// `/* … */` comments, which nest, as spaces, so positions stay where they are.
pub(crate) fn blank_block_comments(src: &str) -> String {
    scan(src).0
}

/// [`blank_block_comments`], and the comments and blank lines of `src` in order.
fn scan(src: &str) -> (String, Vec<Written>) {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut written = Vec::new();
    let (mut depth, mut i, mut line_comment, mut string) = (0usize, 0, false, false);
    // Where the open comment and the line started, and whether the line has anything yet.
    let (mut comment, mut line, mut blank) = (0, 0, true);
    while i < b.len() {
        let two = &b[i..(i + 2).min(b.len())];
        if b[i] == b'\n' && depth == 0 {
            if line_comment {
                written.push(Written {
                    start: comment,
                    text: src[comment..i].trim_end().to_owned(),
                });
            } else if blank && line > 0 {
                written.push(Written {
                    start: line,
                    text: String::new(),
                });
            }
            (line, blank) = (i + 1, true);
        } else if !b[i].is_ascii_whitespace() {
            blank = false;
        }
        if depth == 0 && !line_comment && !string && two == b"//" {
            line_comment = true;
            comment = i;
        } else if line_comment && b[i] == b'\n' {
            line_comment = false;
        } else if depth == 0 && !line_comment && b[i] == b'"' {
            string = !string;
        } else if string && b[i] == b'\\' {
            out.push_str(&src[i..i + 2]);
            i += 2;
            continue;
        } else if !line_comment && !string && two == b"/*" {
            if depth == 0 {
                comment = i;
            }
            depth += 1;
            out.push_str("  ");
            i += 2;
            continue;
        } else if depth > 0 && two == b"*/" {
            depth -= 1;
            out.push_str("  ");
            i += 2;
            if depth == 0 {
                written.push(Written {
                    start: comment,
                    text: src[comment..i].to_owned(),
                });
            }
            continue;
        }
        if depth > 0 {
            out.push(if b[i] == b'\n' { '\n' } else { ' ' });
            i += 1;
        } else {
            let ch = src[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    if line_comment {
        written.push(Written {
            start: comment,
            text: src[comment..].trim_end().to_owned(),
        });
    }
    (out, written)
}

fn function(c: &mut P) -> Result<Function, AsmError> {
    let (mut header, mut attribute) = (None, None);
    let mut temps: Option<(usize, Vec<u16>)> = None;
    while c.eat("#[") {
        let at = c.pos();
        match c.ident() {
            Some("bhav") => {
                header = Some(bhav_attr(c)?);
                c.expect("]")?;
                let end = c.end();
                attribute = c.take_after(end);
                continue;
            }
            Some("results") => {
                c.expect("(")?;
                let mut list = Vec::new();
                while !c.eat(")") {
                    if !list.is_empty() {
                        c.expect(",")?;
                    }
                    c.skip_ws();
                    let r = DataRef::parse(&mut c.c)?;
                    if r.owner != simantics_asm::owner::TEMP || r.value >= 8 {
                        return Err(c.error("results are temps 0 to 7"));
                    }
                    list.push(r.value);
                }
                temps = Some((at, list));
            }
            Some(other) => return Err(c.error_at(at, format!("unknown attribute `{other}`"))),
            None => return Err(c.error("expected an attribute")),
        }
        c.expect("]")?;
    }
    c.expect_keyword("fn")?;
    let name = c
        .ident()
        .ok_or_else(|| c.error("expected the function's name"))?
        .to_owned();
    c.expect("(")?;
    let (mut me, mut me_type, mut params, mut param_types) = (false, None, Vec::new(), Vec::new());
    while !c.eat(")") {
        if me || !params.is_empty() {
            c.expect(",")?;
            if c.eat(")") {
                break;
            }
        }
        if c.eat_keyword("me") {
            if me || !params.is_empty() {
                return Err(c.error("`me` comes first"));
            }
            me = true;
            if c.eat(":") {
                me_type = Some(ty(c)?);
            }
            continue;
        }
        let p = c.ident().ok_or_else(|| c.error("expected a parameter"))?;
        c.expect(":")?;
        let at = c.pos();
        let t = ty(c)?;
        if matches!(t, Type::Tuple(_)) {
            return Err(c.error_at(at, "a parameter is one word"));
        }
        params.push((p != "_").then(|| p.to_owned()));
        param_types.push(t.stored());
    }
    if c.wrapper && !c.eat("->") {
        c.vars.clear();
        c.params = params.clone();
        let body = block(c)?;
        return Ok(Function {
            header: header.unwrap_or_default(),
            name,
            me,
            params,
            param_types,
            me_type,
            vars: std::mem::take(&mut c.vars),
            results: None,
            body,
            comments: Aside::new(FunctionComments {
                attribute,
                ..Default::default()
            }),
        });
    }
    if !c.wrapper {
        c.expect("->")?;
    }
    let at = c.pos();
    let (option, types) = match ty(c)? {
        Type::Name(n) if n == "bool" => (false, Vec::new()),
        Type::Option(inner) => match *inner {
            Type::Tuple(items) => (true, items),
            t => (true, vec![t]),
        },
        Type::Tuple(items) => (false, items),
        t => (false, vec![t]),
    };
    let results = if types.is_empty() {
        if option {
            return Err(c.error_at(at, "`Option` holds a value"));
        }
        None
    } else {
        let n = types.len();
        let temps = match temps.take() {
            Some((_, list)) if list.len() == n => list,
            Some((at, _)) => return Err(c.error_at(at, "`#[results(…)]` names a temp per result")),
            None if n > 8 => return Err(c.error("at most 8 results")),
            None => (0..n as u16).collect(),
        };
        let types = types.into_iter().map(Type::stored).collect();
        Some(Results { temps, option, types })
    };
    if let Some((at, _)) = temps {
        return Err(c.error_at(at, "`#[results(…)]` needs results"));
    }
    c.vars.clear();
    c.results = results.clone();
    c.params = params.clone();
    c.me_type = me_type.clone();
    let body = block(c)?;
    Ok(Function {
        header: header.unwrap_or_default(),
        name,
        me,
        params,
        param_types,
        me_type,
        vars: std::mem::take(&mut c.vars),
        results,
        body,
        comments: Aside::new(FunctionComments {
            attribute,
            ..Default::default()
        }),
    })
}

fn bhav_attr(c: &mut P) -> Result<Header, AsmError> {
    let mut h = Header::default();
    if !c.eat("(") {
        return Ok(h);
    }
    let mut first = true;
    while !c.eat(")") {
        if !first {
            c.expect(",")?;
            if c.eat(")") {
                break;
            }
        }
        if first && matches!(c.peek(), Some(ch) if ch.is_ascii_digit()) {
            h.id = Some(c.u16()?);
            first = false;
            continue;
        }
        first = false;
        let at = c.pos();
        let key = c.ident().ok_or_else(|| c.error("expected a field of `bhav`"))?;
        c.expect("=")?;
        match key {
            "name" => h.name = Some(c.string()?),
            "locals" => h.locals = c.u8()?,
            "tree_type" => h.tree_type = c.u8()?,
            "tree_version" => h.tree_version = c.u32()?,
            "header_flag" => h.header_flag = c.u8()?,
            "cache_flags" => h.cache_flags = c.u8()?,
            other => return Err(c.error_at(at, format!("unknown field `{other}` of `bhav`"))),
        }
    }
    Ok(h)
}

/// A block, with the comments inside it. Those before its `{` go above the statement it is in.
fn block(c: &mut P) -> Result<Block, AsmError> {
    nested(c, block_here)
}

fn block_here(c: &mut P) -> Result<Block, AsmError> {
    c.skip_ws();
    let brace = c.pos();
    let head = c.take_written(brace);
    c.held.last_mut().expect("a statement being read").extend(head);
    c.expect("{")?;
    let mut b = Block::default();
    if let Some(open) = c.take_after(brace + 1) {
        b.comments.open = Some(open);
    }
    c.scopes.push(Vec::new());
    loop {
        c.skip_ws();
        let at = c.pos();
        if c.eat("}") {
            let end = c.take_before(at);
            if !end.is_empty() {
                b.comments.end = end;
            }
            c.scopes.pop();
            return Ok(b);
        }
        if b.tail.is_some() {
            return Err(c.error("expected `}` after the block's condition"));
        }
        let before = c.take_before(at);
        c.open();
        let item = item(c)?;
        let comments = c.close(before);
        match item {
            Item::Stmt(mut s) => {
                if !comments.is_empty() {
                    s.comments = Aside::new(comments);
                }
                b.stmts.push(*s);
            }
            Item::Tail(t) => {
                b.tail = Some(t);
                if !comments.is_empty() {
                    b.comments.tail = comments;
                }
            }
        }
    }
}

enum Item {
    Stmt(Box<Stmt>),
    Tail(Cond),
}

fn item(c: &mut P) -> Result<Item, AsmError> {
    if c.eat("#[") {
        let at = c.pos();
        if c.ident() != Some("slot") {
            return Err(c.error_at(at, "a statement takes only `#[slot(n)]`"));
        }
        c.expect("(")?;
        let n = c.u16()?;
        c.expect(")")?;
        c.expect("]")?;
        let Item::Stmt(s) = item(c)? else {
            return Err(c.error_at(at, "`#[slot(n)]` goes on a `let`"));
        };
        let (StmtKind::Let(v, _) | StmtKind::LetPrim(v, _)) = s.kind else {
            return Err(c.error_at(at, "`#[slot(n)]` goes on a `let`"));
        };
        c.vars[v as usize].slot = Some(n);
        return Ok(Item::Stmt(s));
    }
    if c.eat("'") {
        let label = c.ident().ok_or_else(|| c.error("expected a label"))?.to_owned();
        c.expect(":")?;
        let kind = stmt(c)?;
        return Ok(Item::Stmt(Box::new(Stmt::labelled(Some(label), kind))));
    }
    // A condition followed by `}` is the block's tail.
    let at = c.pos();
    let keyword = c.peek_ident();
    if !matches!(
        keyword,
        Some(
            "if" | "loop"
                | "while"
                | "break"
                | "continue"
                | "goto"
                | "return"
                | "assert"
                | "_"
                | "wide"
                | "expression"
                | "let"
                | "match"
                | "for"
        )
    ) && let Ok(cond) = exit(c)
        && c.peek() == Some('}')
    {
        return Ok(Item::Tail(cond));
    }
    c.set_pos(at);
    *c.pieces.last_mut().expect("a statement being read") = None;
    Ok(Item::Stmt(Box::new(Stmt::new(stmt(c)?))))
}

fn label(c: &mut P) -> Result<Option<String>, AsmError> {
    if c.eat("'") {
        Ok(Some(c.ident().ok_or_else(|| c.error("expected a label"))?.to_owned()))
    } else {
        Ok(None)
    }
}

fn stmt(c: &mut P) -> Result<StmtKind, AsmError> {
    c.skip_ws();
    if c.peek() == Some('{') {
        return Ok(StmtKind::Block(block(c)?));
    }
    let start = c.pos();
    let mut kind = match c.peek_ident() {
        Some("for") => {
            c.ident();
            c.skip_ws();
            let at = c.pos();
            let name = c.ident().ok_or_else(|| c.error("expected the loop's name"))?.to_owned();
            let init = Assign {
                lhs: Place::Ref(DataRef::new(simantics_asm::owner::STACK_ID, 0)),
                op: ExprOp::Assign,
                rhs: Place::Ref(DataRef::new(LITERAL, 0)),
                at: Origin::span(at, c.end()),
            };
            let loop_type = if c.eat(":") { ty(c)?.stored() } else { None };
            c.expect_keyword("in")?;
            c.skip_ws();
            let at = c.pos();
            c.expect_keyword("objects")?;
            let spec = prims::spec(0x1F).expect("Set to Next has a description");
            let version = simantics_asm::upgrade::newest(0x1F).max(spec.variants.last().map_or(0, |v| v.0));
            let args = prim_args(c, spec.fields(version))?;
            let search = NodeExpr::Intrinsic(Intrinsic {
                marks: Marks::default(),
                name: "set_to_next".to_owned(),
                out: None,
                args,
                note: Meta(None),
                refs: Meta(Vec::new()),
                at: Origin::span(at, c.end()),
            });
            c.aliases.push(name.clone());
            c.alias_types.push(loop_type.clone());
            let body = block(c);
            c.aliases.pop();
            c.alias_types.pop();
            return Ok(StmtKind::For(Box::new(For {
                name,
                init,
                search,
                body: body?,
                web: Meta(None),
                ty: loop_type,
            })));
        }
        Some("match") => {
            c.ident();
            let x = place(c)?;
            c.expect("{")?;
            let (mut arms, mut other) = (Vec::new(), None);
            loop {
                c.skip_ws();
                let at = c.pos();
                if c.eat("}") {
                    break;
                }
                let head = c.take_before(at);
                if other.is_some() {
                    return Err(c.error("`_` is the last arm"));
                }
                if c.eat_keyword("_") {
                    c.expect("=>")?;
                    let mut b = block(c)?;
                    b.comments.head = head;
                    other = Some(b);
                } else {
                    let mut pats = Vec::new();
                    loop {
                        c.skip_ws();
                        let at = c.pos();
                        let rhs = place(c)?;
                        pats.push(Compare {
                            lhs: x,
                            op: CmpOp::Eq,
                            rhs,
                            at: Origin::span(at, c.end()),
                        });
                        if !c.eat("|") {
                            break;
                        }
                    }
                    c.expect("=>")?;
                    let mut body = block(c)?;
                    body.comments.head = head;
                    arms.push(Arm { pats, body });
                }
                c.eat(",");
                let end = c.end();
                let close = c.take_after(end);
                let last = arms
                    .last_mut()
                    .map(|a| &mut a.body)
                    .into_iter()
                    .chain(other.as_mut())
                    .last();
                last.expect("an arm").comments.close = close;
            }
            if arms.is_empty() {
                return Err(c.error("a `match` needs an arm with a pattern"));
            }
            return Ok(StmtKind::Match(x, arms, other));
        }
        Some("let") => {
            c.ident();
            if let Some(kind) = let_call(c, false)? {
                return Ok(kind);
            }
            let mutable = c.eat_keyword("mut");
            c.skip_ws();
            let at = c.pos();
            let name = c
                .ident()
                .ok_or_else(|| c.error("expected the variable's name"))?
                .to_owned();
            let mut var_type = None;
            if c.eat(":") {
                let at = c.pos();
                let t = ty(c)?;
                if matches!(t, Type::Tuple(_)) {
                    return Err(c.error_at(at, "a variable is one word"));
                }
                var_type = t.stored();
            }
            // The value is read before the name is in scope.
            let init = if c.eat("=") { Some(place(c)?) } else { None };
            let v = c.vars.len() as u16;
            c.vars.push(Var {
                name: name.clone(),
                mutable,
                slot: None,
                ty: var_type,
                web: Meta(None),
            });
            c.scopes.last_mut().expect("a block").push((name, v));
            let init = init.map(|rhs| Assign {
                lhs: Place::Var(v),
                op: ExprOp::Assign,
                rhs,
                at: Origin::span(at, c.end()),
            });
            c.expect(";")?;
            return Ok(StmtKind::Let(v, init));
        }
        Some("if") => {
            c.ident();
            if c.eat_keyword("let") {
                return Ok(let_call(c, true)?.expect("an `if let`"));
            }
            let cond = condition(c)?;
            let then = block(c)?;
            let otherwise = if c.eat_keyword("else") {
                if c.peek_ident() == Some("if") {
                    Some(Block::new(vec![Stmt::new(nested(c, stmt)?)]))
                } else {
                    Some(block(c)?)
                }
            } else {
                None
            };
            return Ok(StmtKind::If(cond, then, otherwise));
        }
        Some("loop") => {
            c.ident();
            return Ok(StmtKind::Loop(block(c)?));
        }
        Some("while") => {
            c.ident();
            let cond = condition(c)?;
            return Ok(StmtKind::While(cond, block(c)?));
        }
        Some("break") => {
            c.ident();
            StmtKind::Break(label(c)?)
        }
        Some("continue") => {
            c.ident();
            StmtKind::Continue(label(c)?)
        }
        Some("goto") => {
            c.ident();
            StmtKind::Goto(label(c)?.ok_or_else(|| c.error("expected a label"))?)
        }
        Some("return") => {
            c.ident();
            StmtKind::Return(exit(c)?)
        }
        Some("assert") => {
            c.ident();
            StmtKind::Assert(condition(c)?)
        }
        Some("_") => {
            c.ident();
            c.expect("=")?;
            c.skip_ws();
            let bang = c.pos();
            let e = match c.eat("!").then(|| bare_place(c)).flatten() {
                Some(p) => truth(c, p, CmpOp::Eq, bang),
                None => {
                    c.set_pos(bang);
                    node_expr(c)?
                }
            };
            StmtKind::Eval(e, OnFalse::Ignore)
        }
        Some("error") if followed_by_call(c) => {
            c.ident();
            c.expect("(")?;
            c.expect(")")?;
            StmtKind::Error
        }
        Some("fall_off_end") if followed_by_call(c) => {
            c.ident();
            c.expect("(")?;
            c.expect(")")?;
            StmtKind::FallOffEnd
        }
        Some("wide") => {
            c.ident();
            let lhs = parenthesized(c)?;
            c.expect("=")?;
            c.expect_keyword("wide")?;
            let rhs = parenthesized(c)?;
            StmtKind::Assign(Assign {
                lhs,
                op: ExprOp::Wide,
                rhs,
                at: Meta::default(),
            })
        }
        Some("expression") => {
            c.ident();
            c.expect("(")?;
            let lhs = place(c)?;
            c.expect(",")?;
            let op = ExprOp::from_code(c.u8()?);
            c.expect(",")?;
            let rhs = place(c)?;
            c.expect(")")?;
            StmtKind::Assign(Assign {
                lhs,
                op,
                rhs,
                at: Meta::default(),
            })
        }
        _ if starts_call(c) => {
            let e = node_expr(c)?;
            if c.eat("?") {
                StmtKind::Eval(e, OnFalse::Return)
            } else {
                StmtKind::Eval(e, OnFalse::Error)
            }
        }
        _ => match assigned_prim(c, start)? {
            Some(e) if c.eat("?") => StmtKind::Eval(e, OnFalse::Return),
            Some(e) => StmtKind::Eval(e, OnFalse::Error),
            None => StmtKind::Assign(assignment(c)?),
        },
    };
    if let StmtKind::Assign(a) = &mut kind {
        a.at = Origin::span(start, c.end());
    }
    c.expect(";")?;
    Ok(kind)
}

/// `place = prim(…)`: a primitive whose output goes to the place, or `None` with the cursor
/// back at `start` for anything else.
fn assigned_prim(c: &mut P, start: usize) -> Result<Option<NodeExpr>, AsmError> {
    let Ok(out) = place(c) else {
        c.set_pos(start);
        return Ok(None);
    };
    c.skip_ws();
    let assigns = c.peek() == Some('=') && !c.eat("==") && c.eat("=");
    let prim = assigns
        && starts_call(c)
        && match c.peek_ident() {
            Some(name) => mnemonic::opcode(name).is_some(),
            None => true,
        };
    if !prim {
        c.set_pos(start);
        return Ok(None);
    }
    let NodeExpr::Intrinsic(mut i) = node_call(c)? else {
        return Err(c.error_at(start, "only a primitive's output can be assigned"));
    };
    i.out = Some(out);
    i.at = Origin::span(start, c.end());
    Ok(Some(NodeExpr::Intrinsic(i)))
}

fn parenthesized(c: &mut P) -> Result<Place, AsmError> {
    c.expect("(")?;
    let r = place(c)?;
    c.expect(")")?;
    Ok(r)
}

/// Assignment operators by spelling, longest first.
const ASSIGN: &[(&str, ExprOp)] = &[
    ("+=", ExprOp::Add),
    ("-=", ExprOp::Sub),
    ("*=", ExprOp::Mul),
    ("/=", ExprOp::Div),
    ("%=", ExprOp::Mod),
    ("&=", ExprOp::And),
    ("|=", ExprOp::Or),
    ("^=", ExprOp::Xor),
    ("=", ExprOp::Assign),
];

fn assignment(c: &mut P) -> Result<Assign, AsmError> {
    let lhs = place(c)?;
    if c.eat_here(".") {
        let at = c.pos();
        let op = match c.ident() {
            Some("set_flag") => ExprOp::SetFlag,
            Some("clear_flag") => ExprOp::ClearFlag,
            _ => return Err(c.error_at(at, "expected `set_flag` or `clear_flag`")),
        };
        let rhs = flag_arg(c, &lhs)?;
        return Ok(Assign {
            lhs,
            op,
            rhs,
            at: Meta::default(),
        });
    }
    c.skip_ws();
    if c.peek() == Some('=') && c.eat("==") {
        return Err(c.error("a comparison isn't a statement; use `assert` or `_ =`"));
    }
    let (_, op) = ASSIGN
        .iter()
        .find(|(s, _)| c.eat(s))
        .ok_or_else(|| c.error("expected an assignment"))?;
    if *op == ExprOp::Assign && c.eat_keyword("abs") {
        return Ok(Assign {
            lhs,
            op: ExprOp::Abs,
            rhs: parenthesized(c)?,
            at: Meta::default(),
        });
    }
    Ok(Assign {
        lhs,
        op: *op,
        rhs: place(c)?,
        at: Meta::default(),
    })
}

/// `(n)` after `has_flag`, `set_flag` or `clear_flag`: a flag name the place's flags have, or
/// a value.
fn flag_arg(c: &mut P, lhs: &Place) -> Result<Place, AsmError> {
    c.expect("(")?;
    let at = c.pos();
    if let (Some(names), Some(name)) = (lhs.data_ref().and_then(|l| l.flag_names()), c.peek_ident())
        && let Some((v, _)) = names.iter().find(|(_, n)| *n == name)
    {
        c.ident();
        if c.eat(")") {
            return Ok(DataRef::new(LITERAL, *v as u16).into());
        }
        c.set_pos(at);
    }
    let r = place(c)?;
    c.expect(")")?;
    Ok(r)
}

/// A condition. The statement's first top-level one keeps where its pieces end.
fn condition(c: &mut P) -> Result<Cond, AsmError> {
    let top = c.cond_depth == 0;
    if top {
        c.and_ends.clear();
    }
    c.cond_depth += 1;
    let items = or_items(c);
    c.cond_depth -= 1;
    let (items, ends) = items?;
    if top && let Some(slot @ None) = c.pieces.last_mut() {
        *slot = Some(if ends.len() > 1 {
            ends
        } else {
            std::mem::take(&mut c.and_ends)
        });
    }
    Ok(or(items))
}

/// The pieces of a condition joined by `||`, and where they end.
fn or_items(c: &mut P) -> Result<(Vec<Cond>, Vec<usize>), AsmError> {
    let mut items = vec![and_cond(c)?];
    let mut ends = vec![c.end()];
    while c.eat("||") {
        items.push(and_cond(c)?);
        ends.push(c.end());
    }
    Ok((items, ends))
}

fn or(mut items: Vec<Cond>) -> Cond {
    if items.len() == 1 {
        items.pop().unwrap()
    } else {
        Cond::Or(items)
    }
}

/// `let (x, _) = f(…);`, `let x = f(…)?;` or `let Some(x) = f(…) else { … };` after `let`,
/// or `None` (back where it started) for a plain `let`.
fn let_call(c: &mut P, if_let: bool) -> Result<Option<StmtKind>, AsmError> {
    c.skip_ws();
    let save = c.pos();
    let some = c.eat_keyword("Some");
    if if_let && !some {
        return Err(c.error("expected `Some(…)`"));
    }
    if some {
        c.expect("(")?;
    }
    let tuple = c.eat("(");
    // (mutable, name, start, end); `None` for `_`.
    let mut names: Vec<Option<(bool, String, usize, usize)>> = Vec::new();
    loop {
        if !names.is_empty() && !(tuple && c.eat(",")) {
            break;
        }
        c.skip_ws();
        if c.eat_keyword("_") {
            names.push(None);
            continue;
        }
        let mutable = c.eat_keyword("mut");
        c.skip_ws();
        let start = c.pos();
        let Some(name) = c.ident() else {
            if some || tuple {
                return Err(c.error("expected a variable or `_`"));
            }
            c.set_pos(save);
            return Ok(None);
        };
        let name = name.to_owned();
        names.push(Some((mutable, name, start, c.end())));
    }
    if tuple {
        c.expect(")")?;
    }
    if some {
        c.expect(")")?;
    }
    let call = c.eat("=") && starts_call(c);
    if !call {
        if some || tuple {
            return Err(c.error("expected `=` and a call"));
        }
        c.set_pos(save);
        return Ok(None);
    }
    let call = node_expr(c)?;
    if let NodeExpr::Intrinsic(mut i) = call {
        let end = c.end();
        let (false, false, [Some((mutable, name, start, _))]) = (some, tuple, &names[..]) else {
            return Err(c.error("a primitive's output goes to one variable"));
        };
        c.expect(";")?;
        let v = c.vars.len() as u16;
        c.vars.push(Var {
            name: name.clone(),
            mutable: *mutable,
            slot: None,
            ty: None,
            web: Meta(None),
        });
        c.scopes.last_mut().expect("a block").push((name.clone(), v));
        i.out = Some(Place::Var(v));
        i.at = Origin::span(*start, end);
        return Ok(Some(StmtKind::LetPrim(v, Box::new(i))));
    }
    if !matches!(call, NodeExpr::Call(_)) {
        return Err(c.error("results come from a call of a function"));
    }
    if if_let {
        // The variables are the `if` block's.
        c.scopes.push(Vec::new());
        let binds = binds(c, names);
        let then = block(c)?;
        c.scopes.pop();
        let otherwise = if c.eat_keyword("else") {
            Some(if c.peek_ident() == Some("if") {
                Block::new(vec![Stmt::new(nested(c, stmt)?)])
            } else {
                block(c)?
            })
        } else {
            None
        };
        let otherwise = Otherwise::IfLet(then, otherwise);
        return Ok(Some(StmtKind::LetCall(Box::new(LetCall { binds, call, otherwise }))));
    }
    let otherwise = if some {
        c.expect_keyword("else")?;
        let b = block(c)?;
        let leaves = b.tail.is_some()
            || matches!(
                b.stmts.last().map(|s| &s.kind),
                Some(
                    StmtKind::Return(_)
                        | StmtKind::Break(_)
                        | StmtKind::Continue(_)
                        | StmtKind::Goto(_)
                        | StmtKind::Error
                        | StmtKind::FallOffEnd
                )
            );
        if !leaves {
            return Err(c.error("the `else` block of a `let` has to leave"));
        }
        Otherwise::Else(b)
    } else if c.eat("?") {
        Otherwise::Return
    } else {
        Otherwise::Error
    };
    c.expect(";")?;
    let binds = binds(c, names);
    Ok(Some(StmtKind::LetCall(Box::new(LetCall { binds, call, otherwise }))))
}

/// The variables a call's results go to, declared in the innermost scope; `None` for `_`.
fn binds(c: &mut P, names: Vec<Option<(bool, String, usize, usize)>>) -> Vec<Bind> {
    names
        .into_iter()
        .map(|n| match n {
            None => Bind {
                var: None,
                temp: Meta::default(),
                at: Meta::default(),
            },
            Some((mutable, name, start, end)) => {
                let v = c.vars.len() as u16;
                c.vars.push(Var {
                    name: name.clone(),
                    mutable,
                    slot: None,
                    ty: None,
                    web: Meta(None),
                });
                c.scopes.last_mut().expect("a block").push((name, v));
                Bind {
                    var: Some(v),
                    temp: Meta::default(),
                    at: Origin::span(start, end),
                }
            }
        })
        .collect()
}

/// What an exit returns: a condition, or the function's results.
fn exit(c: &mut P) -> Result<Cond, AsmError> {
    let Some(r) = c.results.clone() else {
        return condition(c);
    };
    c.skip_ws();
    if r.option {
        if c.eat_keyword("None") {
            return Ok(Cond::False);
        }
        if !c.eat_keyword("Some") {
            return Err(c.error("expected `Some(…)` or `None`"));
        }
        c.expect("(")?;
    }
    let tuple = r.temps.len() > 1;
    if tuple {
        c.expect("(")?;
    }
    let mut values = Vec::new();
    for (i, &t) in r.temps.iter().enumerate() {
        if i > 0 {
            c.expect(",")?;
        }
        c.skip_ws();
        let start = c.pos();
        let rhs = place(c)?;
        values.push(Assign {
            lhs: Place::Ref(DataRef::new(simantics_asm::owner::TEMP, t)),
            op: ExprOp::Assign,
            rhs,
            at: Origin::span(start, c.end()),
        });
    }
    if tuple {
        c.expect(")")?;
    }
    if r.option {
        c.expect(")")?;
    }
    Ok(Cond::Values(values))
}

fn and_cond(c: &mut P) -> Result<Cond, AsmError> {
    let mut items = vec![unary(c)?];
    let top = c.cond_depth == 1;
    if top {
        c.and_ends.push(c.end());
    }
    while c.eat("&&") {
        items.push(unary(c)?);
        if top {
            c.and_ends.push(c.end());
        }
    }
    Ok(if items.len() == 1 {
        items.pop().unwrap()
    } else {
        Cond::And(items)
    })
}

fn unary(c: &mut P) -> Result<Cond, AsmError> {
    nested(c, unary_here)
}

fn unary_here(c: &mut P) -> Result<Cond, AsmError> {
    c.skip_ws();
    let bang = c.pos();
    if c.eat("!") {
        // `!` binds to a call, a method test, a parenthesised condition, another `!` or a
        // `bool` place.
        let inner = if c.peek() == Some('(') || c.peek() == Some('!') {
            unary(c)?
        } else if let Some(ch) = chance(c)? {
            ch
        } else if let Some(p) = bare_place(c) {
            return Ok(Cond::Node(truth(c, p, CmpOp::Eq, bang)));
        } else {
            let e = node_expr(c)?;
            if matches!(e, NodeExpr::Compare(_)) {
                return Err(c.error("a comparison under `!` takes parentheses"));
            }
            Cond::Node(e)
        };
        return Ok(Cond::Not(Box::new(inner)));
    }
    if c.eat("(") {
        let inner = condition(c)?;
        c.expect(")")?;
        return Ok(inner);
    }
    if c.eat_keyword("true") {
        return Ok(Cond::True);
    }
    if c.eat_keyword("false") {
        return Ok(Cond::False);
    }
    if let Some(ch) = chance(c)? {
        return Ok(ch);
    }
    Ok(Cond::Node(node_expr(c)?))
}

/// `chance(p%)`, if it starts here.
fn chance(c: &mut P) -> Result<Option<Cond>, AsmError> {
    c.skip_ws();
    if c.peek_ident() != Some("chance") || !followed_by_call(c) {
        return Ok(None);
    }
    let at = c.pos();
    c.ident();
    let random = Origin::span(at, c.end());
    c.expect("(")?;
    c.skip_ws();
    let at = c.pos();
    let p = place(c)?;
    c.expect("%")?;
    let cmp = Origin::span(at, c.end());
    c.expect(")")?;
    Ok(Some(Cond::Chance(Box::new(Chance::new(p, random, cmp)))))
}

/// Comparison operators by spelling, longest first.
const COMPARE: &[(&str, CmpOp)] = &[
    ("==", CmpOp::Eq),
    ("!=", CmpOp::Ne),
    (">=", CmpOp::Ge),
    ("<=", CmpOp::Le),
    (">", CmpOp::Gt),
    ("<", CmpOp::Lt),
];

/// A node expression, with its span.
fn node_expr(c: &mut P) -> Result<NodeExpr, AsmError> {
    c.skip_ws();
    let start = c.pos();
    let mut e = bare_node_expr(c)?;
    let at = Origin::span(start, c.end());
    match &mut e {
        NodeExpr::Compare(x) => x.at = at,
        NodeExpr::Method(x) => x.at = at,
        NodeExpr::Call(x) => x.at = at,
        NodeExpr::Intrinsic(x) => x.at = at,
    }
    Ok(e)
}

fn bare_node_expr(c: &mut P) -> Result<NodeExpr, AsmError> {
    if starts_call(c) {
        return node_call(c);
    }
    let lhs = place(c)?;
    if c.eat_here(".") {
        let at = c.pos();
        let op = match c.ident() {
            Some("has_flag") => ExprOp::HasFlag,
            Some("inc_lt") => ExprOp::IncLt,
            Some("dec_gt") => ExprOp::DecGt,
            _ => return Err(c.error_at(at, "expected `has_flag`, `inc_lt` or `dec_gt`")),
        };
        let rhs = if op == ExprOp::HasFlag {
            flag_arg(c, &lhs)?
        } else {
            parenthesized(c)?
        };
        return Ok(NodeExpr::Method(Assign {
            lhs,
            op,
            rhs,
            at: Meta::default(),
        }));
    }
    let Some((_, op)) = COMPARE.iter().find(|(s, _)| c.eat(s)) else {
        // A `bool` place: `x` is `x != 0`.
        return Ok(NodeExpr::Compare(Compare {
            lhs,
            op: CmpOp::Ne,
            rhs: Place::Ref(DataRef::new(LITERAL, 0)),
            at: Meta::default(),
        }));
    };
    Ok(NodeExpr::Compare(Compare {
        lhs,
        op: *op,
        rhs: place(c)?,
        at: Meta::default(),
    }))
}

/// Whether an identifier and `(` follow, as `name(` with no space between.
fn followed_by_call(c: &mut P) -> bool {
    let at = c.pos();
    let yes = c.ident().is_some() && c.eat_here("(");
    c.set_pos(at);
    yes
}

/// Whether a call or primitive starts here: an anchor, `await`, or a name and `(` that isn't
/// a place such as `bcon(…)`.
fn starts_call(c: &mut P) -> bool {
    match c.peek() {
        Some('@') => return true,
        Some(ch) if !ch.is_ascii_alphabetic() => return false,
        _ => {}
    }
    match c.peek_ident() {
        Some("await") => true,
        Some("bcon" | "owner") => false,
        Some(_) => followed_by_call(c) || method_ahead(c).is_some(),
        None => false,
    }
}

/// `stack.name(`, or `o.name(` for the innermost loop's object `o`, where `name` is a
/// declared method: its name, with nothing read.
fn method_ahead(c: &mut P) -> Option<String> {
    fn ahead(c: &mut P) -> Option<String> {
        let recv = c.ident()?;
        if recv != "stack" && c.aliases.last().map(String::as_str) != Some(recv) {
            return None;
        }
        if !c.eat_here(".") {
            return None;
        }
        let name = c.ident()?.to_owned();
        if !c.eat_here("(") {
            return None;
        }
        c.types.as_ref()?.method_named(&name)?;
        Some(name)
    }
    let at = c.pos();
    let found = ahead(c);
    c.set_pos(at);
    found
}

/// A method call after its marks: `channel.like_value(me)`.
fn method_call(c: &mut P, marks: Marks, name: String) -> Result<NodeExpr, AsmError> {
    c.ident();
    c.eat_here(".");
    let at = c.pos();
    c.ident();
    let end = c.end();
    c.name(at, end, Name::Method(name.clone()));
    c.eat_here("(");
    let types = c.types.clone().expect("a method has types");
    let m = types.method_named(&name).expect("a declared method");
    // A method without `me` may still take a value of `me` first: `stack.ping(me.attr[3])`.
    if m.me && !c.eat_keyword("me") {
        return Err(c.error_at(at, format!("`{name}` takes `me` first")));
    }
    let args = if c.eat(")") {
        CallArgs::List(Vec::new())
    } else {
        if m.me {
            c.expect(",")?;
        }
        args_rest(c)?
    };
    let me = m.me;
    let n = m.params.len();
    match &args {
        CallArgs::Temps if n == 0 => return Err(c.error_at(at, format!("`{name}` takes no arguments"))),
        CallArgs::List(v) if v.is_empty() && n > 0 => {
            return Err(c.error_at(at, format!("`{name}` takes {n} arguments; pass them or `..temps`")));
        }
        CallArgs::List(v) if v.len() > n.min(3) => {
            return Err(c.error_at(
                at,
                format!("`{name}` takes {} values at most; pass more by `..temps`", n.min(3)),
            ));
        }
        _ => {}
    }
    let d = types.dynamic(m, &c.symbols).ok_or_else(|| {
        c.error_at(
            at,
            format!("\"{}\" isn't once in a table of tree names here", m.tree_name),
        )
    })?;
    Ok(NodeExpr::Call(Call {
        marks,
        params: Meta(m.params.clone()),
        callee: Callee::Method { name, me },
        args,
        note: Meta(None),
        tree: Meta(None),
        dynamic: Meta(Some(std::sync::Arc::new(d))),
        at: Meta::default(),
    }))
}

fn node_call(c: &mut P) -> Result<NodeExpr, AsmError> {
    let mut marks = Marks::default();
    if c.eat("@") {
        let at = c.pos();
        let a: u32 = c
            .ident()
            .filter(|a| a.starts_with('n'))
            .and_then(|a| a[1..].parse().ok())
            .ok_or_else(|| c.error_at(at, "expected an anchor `@n17`"))?;
        if a as usize >= crate::ast::MAX_NODES {
            return Err(c.error_at(at, format!("anchors go up to @n{}", crate::ast::MAX_NODES - 1)));
        }
        marks.anchor = Some(a);
    }
    if c.eat_keyword("await") {
        marks.awaits = true;
    }
    c.skip_ws();
    if let Some(name) = method_ahead(c) {
        return method_call(c, marks, name);
    }
    let at = c.pos();
    let name = c.ident().ok_or_else(|| c.error("expected a call"))?;
    let end = c.end();
    if name == "bhav" {
        c.expect("(")?;
        let id = c.u16()?;
        c.expect(")")?;
        let close = c.end();
        c.name(at, close, Name::Tree(id));
        return Ok(NodeExpr::Call(Call {
            marks,
            callee: Callee::Id(id),
            args: call_args(c)?,
            note: Meta(None),
            tree: Meta(None),
            params: Meta::default(),
            dynamic: Meta(None),
            at: Meta::default(),
        }));
    }
    if name == "tutorial" {
        c.expect("(")?;
        c.expect(")")?;
        return Ok(intrinsic(marks, name, Vec::new()));
    }
    if name == "prim" {
        c.expect("(")?;
        let op = c.u8()?;
        c.expect(",")?;
        let bytes = byte_list(c)?;
        c.expect(")")?;
        return Ok(intrinsic(
            marks,
            name,
            vec![Arg::Positional(ArgValue::Hex(op as u32, 2)), Arg::Bytes(bytes)],
        ));
    }
    if let Some(op) = mnemonic::opcode(name) {
        c.name(at, end, Name::Primitive(op));
        let Some(spec) = prims::spec(op) else {
            return Err(c.error_at(
                at,
                format!("`{name}` has no description; write `prim(0x{op:02X}, [...])`"),
            ));
        };
        // The layout the game converts older nodes to.
        let version = simantics_asm::upgrade::newest(op as u16).max(spec.variants.last().map_or(0, |v| v.0));
        let fields = spec.fields(version);
        return Ok(intrinsic(marks, name, prim_args(c, fields)?));
    }
    c.name(at, end, Name::Call(name.to_owned()));
    Ok(NodeExpr::Call(Call {
        marks,
        callee: Callee::Name(name.to_owned()),
        args: call_args(c)?,
        note: Meta(None),
        tree: Meta(None),
        params: Meta::default(),
        dynamic: Meta(None),
        at: Meta::default(),
    }))
}

fn intrinsic(marks: Marks, name: &str, args: Vec<Arg>) -> NodeExpr {
    NodeExpr::Intrinsic(Intrinsic {
        marks,
        name: name.to_owned(),
        out: None,
        args,
        note: Meta(None),
        refs: Meta(Vec::new()),
        at: Meta::default(),
    })
}

fn byte_list(c: &mut P) -> Result<Vec<u8>, AsmError> {
    c.expect("[")?;
    let mut out = Vec::new();
    while !c.eat("]") {
        if !out.is_empty() {
            c.expect(",")?;
        }
        out.push(c.u8()?);
    }
    Ok(out)
}

fn call_args(c: &mut P) -> Result<CallArgs, AsmError> {
    c.expect("(")?;
    args_rest(c)
}

/// A call's arguments after its `(`, through the `)`.
fn args_rest(c: &mut P) -> Result<CallArgs, AsmError> {
    if c.eat("..") {
        let at = c.pos();
        let args = match c.ident() {
            Some("temps") => CallArgs::Temps,
            Some("params") => CallArgs::Params,
            _ => return Err(c.error_at(at, "expected `..temps` or `..params`")),
        };
        c.expect(")")?;
        return Ok(args);
    }
    let mut v = Vec::new();
    while !c.eat(")") {
        if !v.is_empty() {
            c.expect(",")?;
        }
        v.push(place(c)?);
    }
    Ok(CallArgs::List(v))
}

fn prim_args(c: &mut P, fields: &'static [Field]) -> Result<Vec<Arg>, AsmError> {
    c.expect("(")?;
    let mut args = Vec::new();
    while !c.eat(")") {
        if !args.is_empty() {
            c.expect(",")?;
        }
        let at = c.pos();
        let name = c.ident().ok_or_else(|| c.error("expected an argument"))?;
        if name == "unknown" {
            args.push(unknown(c)?);
            continue;
        }
        let f = fields.iter().find(|f| f.name == name).ok_or_else(|| {
            let names: Vec<_> = fields.iter().filter(|f| !f.ignored).map(|f| f.name).collect();
            c.error_at(
                at,
                format!("unknown argument `{name}`; expected one of {}", names.join(", ")),
            )
        })?;
        if !c.eat(":") {
            if !matches!(f.kind, Kind::Flag(..)) {
                return Err(c.error(format!("expected `:` and a value for `{name}`")));
            }
            args.push(Arg::Flag(name.to_owned()));
            continue;
        }
        if f.implied.is_some() && c.eat_keyword("none") {
            args.push(Arg::Named(name.to_owned(), ArgValue::Ident("none".to_owned())));
            continue;
        }
        args.push(Arg::Named(name.to_owned(), arg_value(c, f)?));
    }
    Ok(args)
}

fn unknown(c: &mut P) -> Result<Arg, AsmError> {
    c.expect("(")?;
    let mut bits = Vec::new();
    while !c.eat(")") {
        if !bits.is_empty() {
            c.expect(",")?;
        }
        let at = c.pos();
        let byte = c
            .ident()
            .filter(|b| b.starts_with('b'))
            .and_then(|b| b[1..].parse::<u8>().ok())
            .filter(|&b| b < 16)
            .ok_or_else(|| c.error_at(at, "expected an operand byte `b0`…`b15`"))?;
        c.expect(":")?;
        bits.push((byte, c.u8()?));
    }
    Ok(Arg::Unknown(bits))
}

fn arg_value(c: &mut P, f: &Field) -> Result<ArgValue, AsmError> {
    // A wrapper's parameter where the primitive takes a number: the number the call passes.
    if c.wrapper
        && !matches!(
            f.kind,
            Kind::Owner(..) | Kind::Mode(..) | Kind::Fixed(..) | Kind::Choice(..) | Kind::Args(_)
        )
        && let Some(name) = c.peek_ident()
        && let Some(i) = c.params.iter().position(|p| p.as_deref() == Some(name))
    {
        c.ident();
        return Ok(ArgValue::Place(Place::Ref(DataRef::new(
            simantics_asm::owner::PARAM,
            i as u16,
        ))));
    }
    Ok(match f.kind {
        Kind::Num(_) | Kind::Signed(_) => ArgValue::Int(c.int()?),
        Kind::Hex(l) => ArgValue::Hex(c.u32()?, (l.width() as usize).div_ceil(4)),
        Kind::Scaled(_, den) => ArgValue::Decimal(decimal(c.scaled(den as i64)?, den)),
        Kind::Enum(..) | Kind::Index1(_) => match c.peek_ident() {
            Some(name) => {
                c.ident();
                ArgValue::Ident(name.to_owned())
            }
            None => ArgValue::Int(c.int()?),
        },
        Kind::Flag(..) => return Err(c.error(format!("`{}` is a flag; write it without a value", f.name))),
        Kind::Owner(..) | Kind::Mode(..) | Kind::Fixed(..) | Kind::Choice(..) => ArgValue::Place(place(c)?),
        Kind::Args(_) => {
            c.expect("(")?;
            let mut v = Vec::new();
            while !c.eat(")") {
                if !v.is_empty() {
                    c.expect(",")?;
                }
                v.push(place(c)?);
            }
            ArgValue::List(v)
        }
    })
}
