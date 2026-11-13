//! Register dataflow: a virtual stack of the temporaries of the statement being compiled,
//! turned into locals when the code proves them so.
//!
//! `luac` keeps the active locals in the first registers and allocates temporaries above them,
//! freeing each as the instruction consuming it is coded. The decompiler runs the same
//! discipline forwards. A value written to the first free register is pushed on the stack of
//! pending values; an instruction reading the top of the stack consumes it into an expression;
//! a pending value becomes a `local` when it is read out of order (not from the top, twice, or
//! into a register that is not where its consumer's result would land), when a statement
//! completes above it, or when the code that follows uses the registers above it (so the
//! register stays occupied). Where `a = f(); g(a)` and `g(f())` compile to the same bytes
//! except for registers used afterwards, those later registers decide.

use std::collections::HashMap;

use super::ast::{BinOp, Call, Expr, Func, Id, Item, Stat, UnOp};
use super::print::{IdInfo, IdKind};
use crate::chunk::{Constant, LuaStr, Proto};
use crate::op::{Instruction, LFIELDS_PER_FLUSH, MAXSTACK, OpCode};

#[derive(Debug)]
pub struct Fail {
    pub func: String,
    pub pc: usize,
    pub reason: &'static str,
}

pub type R<T> = Result<T, Fail>;

/// What a pending value is besides an expression.
#[derive(Clone)]
pub enum Tag {
    Val,
    /// A call with all its results, the last item of a list.
    Open,
    /// The function slot of `SELF`: the object and the method name; the next slot is `SelfObj`.
    SelfFn(Box<Expr>, LuaStr, usize),
    SelfObj,
    /// The first of `n` results of one call, followed by `n - 1` tails.
    MultiHead(usize),
    MultiTail,
    /// A table constructor under way.
    Table(Box<Cons>),
}

#[derive(Clone)]
pub struct Cons {
    pub pos: Vec<Expr>,
    /// Record fields with the number of positional items before each.
    pub recs: Vec<(usize, Expr, Expr)>,
    /// The hash size `NEWTABLE` was given: 0, or one more than the log2 of the number of
    /// fields written `name = value`. Fields written `[key] = value` are not counted.
    pub hash_hint: u32,
    /// The array size `NEWTABLE` was given, as the compiler encodes it.
    pub array_hint: u32,
    pub list_done: bool,
}

/// Key and value of fields written as assignments after a constructor.
type Fields = Vec<(Expr, Expr)>;

fn named_key(k: &Expr) -> bool {
    matches!(k, Expr::Str(s, _) if super::print::is_identifier(s.as_bytes()))
}

impl Cons {
    /// Whether another `SETTABLE` on the table can still be a field of the constructor: until
    /// the last `SETLIST`, and for a table without an array part until the value is used.
    pub fn open(&self) -> bool {
        self.array_hint == 0 || !self.list_done
    }

    fn named_range(&self) -> (usize, usize) {
        match self.hash_hint {
            0 => (0, 0),
            c => (1usize << (c - 1).min(30), (1usize << c.min(30)) - 1),
        }
    }

    /// How many of the recorded fields stay in the constructor when the table is declared as a
    /// local: the later ones are written as assignments.
    fn keep(&self) -> usize {
        // A constructor with an array part ends with its last `SETLIST`, after every field.
        if self.array_hint != 0 {
            return self.recs.len();
        }
        let (min, _) = self.named_range();
        let mut named = 0;
        for (i, (_, k, _)) in self.recs.iter().enumerate() {
            if named >= min {
                return i;
            }
            named += named_key(k) as usize;
        }
        self.recs.len()
    }

    /// The constructor with its first `keep` fields, and the fields left over.
    fn build(&self, keep: usize) -> Result<(Expr, Fields), &'static str> {
        let (min, max) = self.named_range();
        let eligible = self.recs[..keep].iter().filter(|(_, k, _)| named_key(k)).count();
        if eligible < min {
            return Err("constructor has fewer named fields than its hash size");
        }
        let mut named_left = eligible.min(max);
        let mut items = Vec::new();
        let mut recs = self.recs[..keep].iter().peekable();
        for i in 0..=self.pos.len() {
            while let Some((at, k, v)) = recs.peek() {
                if *at > i {
                    break;
                }
                let named = named_key(k) && named_left > 0;
                if named {
                    named_left -= 1;
                }
                items.push(Item::Rec(k.clone(), v.clone(), named));
                recs.next();
            }
            if let Some(p) = self.pos.get(i) {
                items.push(Item::Pos(p.clone()));
            }
        }
        let rest = self.recs[keep..]
            .iter()
            .map(|(_, k, v)| (k.clone(), v.clone()))
            .collect();
        Ok((Expr::Table(items), rest))
    }
}

#[derive(Clone)]
pub struct Ent {
    pub e: Expr,
    pub tag: Tag,
}

/// The block being decompiled: its active locals by register, the pending values above them
/// and the statements written so far.
#[derive(Clone, Default)]
pub struct Blk {
    pub locals: Vec<Id>,
    pub stack: Vec<Ent>,
    pub out: Vec<Stat>,
    /// While a leaf of a value chain runs, the register whose write is captured instead of
    /// assigned: its register and the captured value.
    pub cap: Option<(u32, Option<Expr>)>,
    /// Pending values below this many are outside the expression being read; reading one means
    /// it is a local.
    pub floor: usize,
}

impl Blk {
    pub fn nact(&self) -> u32 {
        self.locals.len() as u32
    }

    pub fn top(&self) -> u32 {
        (self.locals.len() + self.stack.len()) as u32
    }

    /// A block that starts with the same locals and nothing pending.
    pub fn child(&self) -> Blk {
        Blk {
            locals: self.locals.clone(),
            ..Blk::default()
        }
    }
}

pub struct Loop {
    pub exit: usize,
    pub repeat_start: Option<usize>,
}

pub struct Fx<'a> {
    pub p: &'a Proto,
    pub path: String,
    pub depth: usize,
    pub ids: &'a mut Vec<IdInfo>,
    pub ups: Vec<Id>,
    pub loops: Vec<Loop>,
    /// End of the block being decompiled, where scans for register use stop.
    pub hi: usize,
    /// For each `MOVE` or `GETUPVAL` that follows a `CLOSURE`, the `CLOSURE`'s instruction.
    pub pseudo: HashMap<usize, usize>,
    /// Backward test-jumps that close a `repeat`, by the instruction the body starts at: the
    /// jump instruction of the last test.
    pub repeat_ends: HashMap<usize, usize>,
    pub steps: usize,
    /// The next `block` may stop at a jump to its end, which belongs to an enclosing `if`.
    pub thread: u8,
    /// Where the last block stopped at such a jump.
    pub stopped: Option<usize>,
    /// Registers `take` must treat as locals, up to this one, for its next call.
    pub pre_force: Option<u32>,
    /// The next `take` reads operands that may be in either order (`a > b` is coded `b < a`).
    pub unordered: bool,
    /// The register a read above reached below the floor of the block.
    pub need_local: Option<u32>,
}

pub fn function(p: &Proto, path: &str, depth: usize, ids: &mut Vec<IdInfo>, ups: Vec<Id>) -> R<Func> {
    let mut fx = Fx::new(p, path, depth, ids, ups);
    let mut b = Blk::default();
    let mut params = Vec::new();
    for _ in 0..p.num_params {
        let id = fx.new_id(IdKind::Param);
        params.push(id);
        b.locals.push(id);
    }
    if p.is_vararg {
        let id = fx.new_id(IdKind::Arg);
        params.push(id);
        b.locals.push(id);
    }
    let n = p.code.len();
    let last = p.code.last().copied();
    if n == 0 || last.is_none_or(|i| i.op() != Ok(OpCode::Return) || i.a() != 0 || i.b() != 1) {
        return fx.fail(n.saturating_sub(1), "function does not end with RETURN");
    }
    fx.block(&mut b, 0, n - 1)?;
    Ok(Func {
        params,
        vararg: p.is_vararg,
        body: b.out,
        depth,
        line: p.line_defined,
    })
}

/// The registers an instruction reads, and the first register it writes.
pub struct Rw {
    pub reads: Vec<u32>,
    pub write: Option<u32>,
}

impl<'a> Fx<'a> {
    fn new(p: &'a Proto, path: &str, depth: usize, ids: &'a mut Vec<IdInfo>, ups: Vec<Id>) -> Self {
        let mut pseudo = HashMap::new();
        for (pc, i) in p.code.iter().enumerate() {
            if i.op() == Ok(OpCode::Closure)
                && let Some(child) = p.protos.get(i.bx() as usize)
            {
                for k in 1..=child.num_upvalues as usize {
                    pseudo.insert(pc + k, pc);
                }
            }
        }
        let mut repeat_ends: HashMap<usize, usize> = HashMap::new();
        for (pc, i) in p.code.iter().enumerate() {
            if matches!(i.op(), Ok(OpCode::Eq | OpCode::Lt | OpCode::Le | OpCode::Test))
                && let Some(j) = p.code.get(pc + 1)
                && j.op() == Ok(OpCode::Jmp)
            {
                let target = pc as i64 + 2 + j.sbx() as i64;
                if target >= 1 && target <= pc as i64 {
                    let t = target as usize;
                    // A `while` condition at the bottom jumps back to the body, which follows
                    // the loop's initial jump to the condition.
                    let while_body = p.code.get(t - 1).is_some_and(|prev| {
                        prev.op() == Ok(OpCode::Jmp) && {
                            let c = (t - 1) as i64 + 1 + prev.sbx() as i64;
                            c > (t - 1) as i64 && c <= pc as i64
                        }
                    });
                    if !while_body {
                        let e = repeat_ends.entry(t).or_insert(pc + 1);
                        *e = (*e).max(pc + 1);
                    }
                }
            }
        }
        Fx {
            p,
            path: path.to_owned(),
            depth,
            ids,
            ups,
            loops: Vec::new(),
            hi: p.code.len(),
            pseudo,
            repeat_ends,
            steps: 0,
            thread: 0,
            stopped: None,
            pre_force: None,
            unordered: false,
            need_local: None,
        }
    }

    pub fn fail<T>(&self, pc: usize, reason: &'static str) -> R<T> {
        Err(Fail {
            func: self.path.clone(),
            pc,
            reason,
        })
    }

    pub fn new_id(&mut self, kind: IdKind) -> Id {
        self.ids.push(IdInfo { kind });
        (self.ids.len() - 1) as Id
    }

    pub fn ins(&self, pc: usize) -> Instruction {
        self.p.code[pc]
    }

    pub fn op(&self, pc: usize) -> R<OpCode> {
        match self.p.code.get(pc) {
            Some(i) => i.op().or_else(|_| self.fail(pc, "invalid opcode")),
            None => self.fail(pc, "ran past the end of the code"),
        }
    }

    pub fn jump_target(&self, pc: usize) -> usize {
        (pc as i64 + 1 + self.p.code[pc].sbx() as i64) as usize
    }

    pub fn konst(&self, pc: usize, idx: usize) -> R<Expr> {
        match self.p.constants.get(idx) {
            Some(Constant::Nil) => Ok(Expr::Nil),
            Some(Constant::Number(n)) => {
                if !n.is_finite() {
                    return self.fail(pc, "constant is not a finite number");
                }
                Ok(Expr::Num(*n, idx))
            }
            Some(Constant::Str(s)) => Ok(Expr::Str(s.clone(), idx)),
            None => self.fail(pc, "constant index out of range"),
        }
    }

    fn global_name(&self, pc: usize, idx: usize) -> R<LuaStr> {
        match self.p.constants.get(idx) {
            Some(Constant::Str(s)) if super::print::is_identifier(s.as_bytes()) => Ok(s.clone()),
            _ => self.fail(pc, "global name is not an identifier"),
        }
    }

    // Register reads and writes, for scans of what the code after a point does.

    pub fn rw(&self, pc: usize) -> Rw {
        let i = self.ins(pc);
        let mut reads = Vec::new();
        let mut write = None;
        let rk = |x: u32, reads: &mut Vec<u32>| {
            if x < MAXSTACK {
                reads.push(x);
            }
        };
        if self.pseudo.contains_key(&pc) {
            if i.op() == Ok(OpCode::Move) {
                reads.push(i.b());
            }
            return Rw { reads, write };
        }
        let Ok(op) = i.op() else {
            return Rw { reads, write };
        };
        let (a, b, c) = (i.a(), i.b(), i.c());
        match op {
            OpCode::Move => {
                reads.push(b);
                write = Some(a);
            }
            OpCode::LoadK | OpCode::LoadBool | OpCode::GetUpval | OpCode::GetGlobal | OpCode::NewTable => {
                write = Some(a)
            }
            OpCode::LoadNil => write = Some(a),
            OpCode::GetTable => {
                reads.push(b);
                rk(c, &mut reads);
                write = Some(a);
            }
            OpCode::SetGlobal | OpCode::SetUpval => reads.push(a),
            OpCode::SetTable => {
                reads.push(a);
                rk(b, &mut reads);
                rk(c, &mut reads);
            }
            OpCode::Self_ => {
                reads.push(b);
                rk(c, &mut reads);
                write = Some(a);
            }
            OpCode::Add | OpCode::Sub | OpCode::Mul | OpCode::Div | OpCode::Pow => {
                rk(b, &mut reads);
                rk(c, &mut reads);
                write = Some(a);
            }
            OpCode::Unm | OpCode::Not => {
                reads.push(b);
                write = Some(a);
            }
            OpCode::Concat => {
                reads.extend(b..=c);
                write = Some(a);
            }
            OpCode::Eq | OpCode::Lt | OpCode::Le => {
                rk(b, &mut reads);
                rk(c, &mut reads);
            }
            OpCode::Test => {
                reads.push(b);
                if a != b {
                    write = Some(a);
                }
            }
            OpCode::Call => {
                let n = if b == 0 { 1 } else { b };
                reads.extend(a..a + n);
                write = Some(a);
            }
            OpCode::TailCall => {
                let n = if b == 0 { 1 } else { b };
                reads.extend(a..a + n);
            }
            OpCode::Return => {
                if b >= 2 {
                    reads.extend(a..a + b - 1);
                } else if b == 0 {
                    reads.push(a);
                }
            }
            OpCode::ForLoop => {
                reads.extend(a..a + 3);
                write = Some(a);
            }
            OpCode::TForLoop => {
                reads.extend(a..a + 3);
                write = Some(a + 2);
            }
            OpCode::SetList | OpCode::SetListO => reads.push(a),
            OpCode::Closure => write = Some(a),
            OpCode::Jmp | OpCode::TForPrep | OpCode::Close => {}
        }
        Rw { reads, write }
    }

    /// The register the code after `from` first uses at or above `m0`, up to the end of the
    /// block: `Some(0)` when a value is written to `m0` itself (the register is free), a
    /// positive count of registers from `m0` that something reads or writes above it (they are
    /// occupied), none when the block ends first.
    pub fn occ(&self, from: usize, m0: u32) -> Option<u32> {
        for pc in from..self.hi.min(self.p.code.len()) {
            let rw = self.rw(pc);
            if let Some(r) = rw.reads.iter().copied().filter(|&r| r >= m0).max() {
                return Some(r - m0 + 1);
            }
            if let Some(w) = rw.write
                && w >= m0
            {
                return Some(w - m0);
            }
        }
        None
    }

    /// Whether the code from `from` pushes a value above register `s + 1` before anything
    /// reads `s` or above, which leaves `s + 1` occupied by a local.
    pub fn skips_after(&self, from: usize, s: u32) -> bool {
        for pc in from..self.hi.min(self.p.code.len()) {
            let rw = self.rw(pc);
            if rw.reads.iter().any(|&r| r >= s) {
                return false;
            }
            if let Some(w) = rw.write
                && w > s
            {
                return w > s + 1;
            }
        }
        false
    }

    /// `occ` for a statement with a body that ends at `fin`: a register the next code writes
    /// is still occupied when the code at `fin` reads it before writing it, because then the
    /// body's write is an assignment to a local that is read after the structure.
    pub fn occ_to(&self, from: usize, m0: u32, fin: Option<usize>) -> Option<u32> {
        let first = self.occ(from, m0);
        match (first, fin) {
            (Some(0) | None, Some(fin)) => {
                let saved = from;
                let _ = saved;
                match self.occ(fin, m0) {
                    Some(j) if j > 0 => Some(j),
                    _ => first,
                }
            }
            _ => first,
        }
    }

    /// Declares the lowest `count` pending values as locals, in order.
    pub fn flush(&mut self, b: &mut Blk, count: usize, pc: usize) -> R<()> {
        let mut left = count;
        while left > 0 {
            if b.stack.is_empty() {
                return self.fail(pc, "no pending value to declare");
            }
            let ent = b.stack.remove(0);
            match ent.tag {
                Tag::MultiHead(n) => {
                    let mut ids = vec![self.new_id(IdKind::Local)];
                    for _ in 1..n {
                        if b.stack.is_empty() || !matches!(b.stack[0].tag, Tag::MultiTail) {
                            return self.fail(pc, "call results split across statements");
                        }
                        b.stack.remove(0);
                        ids.push(self.new_id(IdKind::Local));
                    }
                    b.locals.extend(&ids);
                    b.out.push(Stat::Local(ids, vec![ent.e]));
                    left = left.saturating_sub(n);
                }
                Tag::MultiTail | Tag::SelfFn(..) | Tag::SelfObj => {
                    return self.fail(pc, "partial pending value declared");
                }
                Tag::Open => return self.fail(pc, "open call kept as a local"),
                Tag::Val | Tag::Table(_) => {
                    let (e, rest) = match ent.tag {
                        Tag::Table(c) => match c.build(c.keep()) {
                            Ok(x) => x,
                            Err(r) => return self.fail(pc, r),
                        },
                        _ => (ent.e, Vec::new()),
                    };
                    let id = self.new_id(IdKind::Local);
                    b.locals.push(id);
                    b.out.push(Stat::Local(vec![id], vec![e]));
                    for (k, v) in rest {
                        b.out.push(Stat::Assign(
                            vec![Expr::Index(Box::new(Expr::Local(id)), Box::new(k))],
                            vec![v],
                        ));
                    }
                    left -= 1;
                }
            }
        }
        Ok(())
    }

    pub fn flush_all(&mut self, b: &mut Blk) -> R<()> {
        let n = b.stack.len();
        self.flush(b, n, self.p.code.len().saturating_sub(1))
    }

    fn ent_expr(&self, ent: Ent, pc: usize) -> R<Expr> {
        match ent.tag {
            Tag::Val | Tag::Open => Ok(ent.e),
            Tag::Table(c) => self.cons_expr(&c, pc),
            _ => self.fail(pc, "pending value used as an expression"),
        }
    }

    /// A constructor used as a value: every recorded field is part of it.
    pub fn cons_expr(&self, c: &Cons, pc: usize) -> R<Expr> {
        match c.build(c.recs.len()) {
            Ok((e, _)) => Ok(e),
            Err(r) => self.fail(pc, r),
        }
    }

    /// Reads registers: locals as themselves, pending values consumed when they are at the top
    /// of the stack and nothing says they are locals. See the module documentation.
    pub fn take(&mut self, b: &mut Blk, pc: usize, regs: &[u32], mode: Mode) -> R<Vec<Expr>> {
        let nact = b.nact();
        let top = b.top();
        if regs.iter().any(|&r| r >= top) {
            return self.fail(pc, "read of a register nothing wrote");
        }
        let mut pend: Vec<u32> = regs.iter().copied().filter(|&r| r >= nact).collect();
        // Temporaries are read in the order they were pushed, so a register read after a
        // higher one is a local.
        let floor_reg = nact + b.floor as u32;
        if let Some(r) = pend.iter().copied().filter(|&r| r < floor_reg).max() {
            self.need_local = Some(r);
            return self.fail(pc, "expression reads a value declared before it");
        }
        // Results of a call that gives several are locals once read one by one.
        let mut multi = None;
        for &r in &pend {
            if let Some(ent) = b.stack.get((r - nact) as usize)
                && matches!(ent.tag, Tag::MultiHead(_) | Tag::MultiTail)
            {
                multi = multi.max(Some(r));
            }
        }
        let mut out_of_order = None;
        let mut highest = None;
        let unordered = std::mem::take(&mut self.unordered);
        for &r in &pend {
            match highest {
                Some(h) if r < h && !unordered => out_of_order = out_of_order.max(Some(r)),
                _ => highest = Some(r),
            }
        }
        pend.sort_unstable();
        let mut dup = None;
        for w in pend.windows(2) {
            if w[0] == w[1] {
                dup = Some(w[0]);
            }
        }
        pend.dedup();
        let mut seg_low = top;
        while seg_low > nact && pend.binary_search(&(seg_low - 1)).is_ok() {
            seg_low -= 1;
        }
        let mut force: Option<u32> = pend.iter().copied().filter(|&r| r < seg_low).max();
        force = force.max(dup).max(out_of_order).max(self.pre_force.take()).max(multi);
        let seg_start = |force: Option<u32>| seg_low.max(force.map_or(0, |f| f + 1));
        match mode {
            Mode::Value(Some(dest)) => {
                let s = seg_start(force);
                if s < top && dest == s && top - s >= 2 {
                    // The result lands in the lowest consumed register; the others are
                    // free afterwards unless the code after uses them, which makes them
                    // locals and this an assignment.
                    if self.skips_after(pc + 1, s) {
                        force = Some(top - 1);
                    }
                }
                if s < top && dest != s {
                    if dest < s {
                        // An assignment to a variable below the consumed values: pending
                        // values up to it are locals.
                        force = force.max(Some(dest));
                    }
                    let nact2 = nact.max(force.map_or(0, |f| f + 1));
                    if dest < nact2 {
                        let j = self.occ(pc + 1, s).unwrap_or(0).min(top - s);
                        if j > 0 {
                            force = force.max(Some(s + j - 1));
                        }
                    } else {
                        force = Some(top - 1);
                    }
                }
            }
            Mode::Value(None) => {}
            Mode::Stmt { after, fin } => {
                let s = seg_start(force);
                if s < top {
                    if s > nact {
                        force = force.max(Some(s - 1));
                    }
                    let j = self.occ_to(after, s, fin).unwrap_or(0).min(top - s);
                    if j > 0 {
                        force = force.max(Some(s + j - 1));
                    }
                } else if top > nact {
                    force = Some(top - 1);
                }
            }
        }
        let count = force.map_or(0, |f| (f + 1).saturating_sub(nact)) as usize;
        self.flush(b, count, pc)?;
        let nact2 = b.nact();
        let s = seg_low.max(nact2);
        let mut consumed: Vec<Ent> = if s < top {
            b.stack.split_off((s - nact2) as usize)
        } else {
            Vec::new()
        };
        let mut out = Vec::with_capacity(regs.len());
        let mut exprs: Vec<Option<Expr>> = Vec::new();
        for ent in consumed.drain(..) {
            exprs.push(Some(self.ent_expr(ent, pc)?));
        }
        for &r in regs {
            if r < nact2 {
                out.push(Expr::Local(b.locals[r as usize]));
            } else {
                out.push(exprs[(r - s) as usize].clone().unwrap());
            }
        }
        Ok(out)
    }

    /// The expressions of RK operands: registers are read through `take`, constants decoded.
    pub fn rk_exprs(&mut self, b: &mut Blk, pc: usize, xs: &[u32], mode: Mode) -> R<Vec<Expr>> {
        let regs: Vec<u32> = xs.iter().copied().filter(|&x| x < MAXSTACK).collect();
        self.force_literals(b, &regs);
        let mut regd = self.take(b, pc, &regs, mode)?.into_iter();
        let mut out = Vec::new();
        for &x in xs {
            if x < MAXSTACK {
                out.push(regd.next().unwrap());
            } else {
                out.push(self.konst(pc, (x - MAXSTACK) as usize)?);
            }
        }
        Ok(out)
    }

    /// Writes a value to register `dest`: a push when it is the first free register, an
    /// assignment when it is a local.
    pub fn place(&mut self, b: &mut Blk, pc: usize, dest: u32, ents: Vec<Ent>) -> R<()> {
        if let Some((r, slot)) = &mut b.cap
            && *r == dest
            && slot.is_none()
            && ents.len() == 1
            && matches!(ents[0].tag, Tag::Val)
        {
            *slot = Some(ents[0].e.clone());
            return Ok(());
        }
        let nact = b.nact();
        let top = b.top();
        if dest == top {
            b.stack.extend(ents);
            return Ok(());
        }
        if ents.len() != 1 || !matches!(ents[0].tag, Tag::Val) {
            return self.fail(pc, "multiple values assigned to existing locals");
        }
        let e = ents.into_iter().next().unwrap().e;
        if dest < nact {
            self.flush_all(b)?;
        } else if dest < top {
            let n = (dest + 1 - nact) as usize;
            self.flush(b, n, pc)?;
            self.flush_all(b)?;
        } else {
            return self.fail(pc, "write skips a register");
        }
        b.out
            .push(Stat::Assign(vec![Expr::Local(b.locals[dest as usize])], vec![e]));
        Ok(())
    }

    pub fn put(&mut self, b: &mut Blk, pc: usize, dest: u32, e: Expr) -> R<()> {
        self.place(b, pc, dest, vec![Ent { e, tag: Tag::Val }])
    }

    /// Runs the value-producing instruction at `pc`; returns the next instruction.
    pub fn exec_value(&mut self, b: &mut Blk, pc: usize) -> R<usize> {
        let i = self.ins(pc);
        let op = self.op(pc)?;
        let (a, bb, c) = (i.a(), i.b(), i.c());
        match op {
            OpCode::Move => {
                let e = self.take(b, pc, &[bb], Mode::Value(Some(a)))?.remove(0);
                self.put(b, pc, a, e)?;
            }
            OpCode::LoadK => {
                let e = self.konst(pc, i.bx() as usize)?;
                self.put(b, pc, a, e)?;
            }
            OpCode::LoadBool => {
                if c != 0 {
                    return self.fail(pc, "LOADBOOL that skips outside a comparison value");
                }
                self.put(b, pc, a, if bb != 0 { Expr::True } else { Expr::False })?;
            }
            OpCode::LoadNil => {
                for r in a..=bb {
                    self.put(b, pc, r, Expr::Nil)?;
                }
            }
            OpCode::GetUpval => {
                let Some(&id) = self.ups.get(bb as usize) else {
                    return self.fail(pc, "upvalue index out of range");
                };
                self.put(b, pc, a, Expr::Local(id))?;
            }
            OpCode::GetGlobal => {
                let name = self.global_name(pc, i.bx() as usize)?;
                self.put(b, pc, a, Expr::Global(name, i.bx() as usize))?;
            }
            OpCode::GetTable => {
                let mut v = self.rk_exprs_obj(b, pc, bb, c, Mode::Value(Some(a)))?;
                let key = v.pop().unwrap();
                let obj = v.pop().unwrap();
                self.put(b, pc, a, Expr::Index(Box::new(obj), Box::new(key)))?;
            }
            OpCode::NewTable => {
                let cons = Cons {
                    pos: Vec::new(),
                    recs: Vec::new(),
                    hash_hint: c,
                    array_hint: bb,
                    list_done: false,
                };
                self.place(
                    b,
                    pc,
                    a,
                    vec![Ent {
                        e: Expr::Nil,
                        tag: Tag::Table(Box::new(cons)),
                    }],
                )?;
            }
            OpCode::Self_ => {
                let mut v = self.rk_exprs_obj(b, pc, bb, c, Mode::Value(Some(a)))?;
                let key = v.pop().unwrap();
                let obj = v.pop().unwrap();
                let Expr::Str(name, k) = key else {
                    return self.fail(pc, "method name is not a string constant");
                };
                if !super::print::is_identifier(name.as_bytes()) {
                    return self.fail(pc, "method name is not an identifier");
                }
                self.place(
                    b,
                    pc,
                    a,
                    vec![
                        Ent {
                            e: Expr::Nil,
                            tag: Tag::SelfFn(Box::new(obj), name, k),
                        },
                        Ent {
                            e: Expr::Nil,
                            tag: Tag::SelfObj,
                        },
                    ],
                )?;
            }
            OpCode::Add | OpCode::Sub | OpCode::Mul | OpCode::Div | OpCode::Pow => {
                let mut v = self.rk_exprs(b, pc, &[bb, c], Mode::Value(Some(a)))?;
                let r = v.pop().unwrap();
                let l = v.pop().unwrap();
                let bop = match op {
                    OpCode::Add => BinOp::Add,
                    OpCode::Sub => BinOp::Sub,
                    OpCode::Mul => BinOp::Mul,
                    OpCode::Div => BinOp::Div,
                    _ => BinOp::Pow,
                };
                self.put(b, pc, a, Expr::Bin(bop, Box::new(l), Box::new(r)))?;
            }
            OpCode::Unm | OpCode::Not => {
                self.force_direct(b, &[bb], false);
                let e = self.take(b, pc, &[bb], Mode::Value(Some(a)))?.remove(0);
                let uop = if op == OpCode::Unm { UnOp::Neg } else { UnOp::Not };
                self.put(b, pc, a, Expr::Un(uop, Box::new(e)))?;
            }
            OpCode::Concat => {
                if c < bb {
                    return self.fail(pc, "CONCAT range is empty");
                }
                let regs: Vec<u32> = (bb..=c).collect();
                let parts = self.take(b, pc, &regs, Mode::Value(Some(a)))?;
                self.put(b, pc, a, Expr::Concat(parts))?;
            }
            OpCode::Closure => return self.closure(b, pc),
            OpCode::Call => return self.call(b, pc),
            _ => return self.fail(pc, "instruction is not a value"),
        }
        Ok(pc + 1)
    }

    /// A number or string constant that fits an operand is never loaded into a register to be
    /// one, so a pending value like that read as an RK operand is a local.
    pub fn force_literals(&mut self, b: &Blk, regs: &[u32]) {
        self.force_direct(b, regs, true);
    }

    /// Operands the compiler reads from the register of a local, without copying it: a pending
    /// copy of a local (a `MOVE`) can't be one, so it is a variable declared on its own. With
    /// `rk` the operand may also be a constant, and a pending number or string that fits is a
    /// variable too.
    pub fn force_direct(&mut self, b: &Blk, regs: &[u32], rk: bool) {
        let nact = b.nact();
        let big = self.p.constants.len() > 261;
        for &r in regs {
            if r >= nact
                && let Some(ent) = b.stack.get((r - nact) as usize)
                && matches!(ent.tag, Tag::Val)
            {
                let direct = match &ent.e {
                    Expr::Local(id) => b.locals.contains(id),
                    Expr::Num(_, k) | Expr::Str(_, k) => rk && *k <= 261,
                    Expr::Nil => rk && !big,
                    _ => false,
                };
                if direct {
                    self.pre_force = self.pre_force.max(Some(r));
                }
            }
        }
    }

    /// The object and key operands of `GETTABLE` and `SELF`.
    fn rk_exprs_obj(&mut self, b: &mut Blk, pc: usize, obj: u32, key: u32, mode: Mode) -> R<Vec<Expr>> {
        let regs: Vec<u32> = std::iter::once(obj).chain((key < MAXSTACK).then_some(key)).collect();
        if key < MAXSTACK {
            self.force_literals(b, &[key]);
        }
        self.force_direct(b, &[obj], false);
        let mut got = self.take(b, pc, &regs, mode)?.into_iter();
        let o = got.next().unwrap();
        let k = match got.next() {
            Some(k) => k,
            None => self.konst(pc, (key - MAXSTACK) as usize)?,
        };
        Ok(vec![o, k])
    }

    fn closure(&mut self, b: &mut Blk, pc: usize) -> R<usize> {
        let i = self.ins(pc);
        let a = i.a();
        let idx = i.bx() as usize;
        let Some(child) = self.p.protos.get(idx) else {
            return self.fail(pc, "function index out of range");
        };
        let n = child.num_upvalues as usize;
        if pc + n >= self.p.code.len() {
            return self.fail(pc, "closure captures run past the code");
        }
        let own = (0..n).any(|k| {
            let m = self.ins(pc + 1 + k);
            m.op() == Ok(OpCode::Move) && m.b() == a
        });
        let mut local_fn = None;
        if own && a == b.top() {
            self.flush_all(b)?;
            let id = self.new_id(IdKind::Local);
            b.locals.push(id);
            local_fn = Some(id);
        }
        let mut ups = Vec::new();
        for k in 0..n {
            let m = self.ins(pc + 1 + k);
            match m.op() {
                Ok(OpCode::Move) => {
                    let r = m.b();
                    if r >= b.nact() {
                        if r >= b.top() {
                            return self.fail(pc + 1 + k, "closure captures an unwritten register");
                        }
                        let count = (r + 1 - b.nact()) as usize;
                        self.flush(b, count, pc)?;
                    }
                    ups.push(b.locals[r as usize]);
                }
                Ok(OpCode::GetUpval) => match self.ups.get(m.b() as usize) {
                    Some(&id) => ups.push(id),
                    None => return self.fail(pc + 1 + k, "upvalue index out of range"),
                },
                _ => return self.fail(pc + 1 + k, "closure capture is not MOVE or GETUPVAL"),
            }
        }
        let path = format!("{}.{idx}", self.path);
        let f = function(child, &path, self.depth + 1, self.ids, ups)?;
        let next = pc + 1 + n;
        if let Some(id) = local_fn {
            b.out.push(Stat::LocalFunc(id, f));
            return Ok(next);
        }
        self.put(b, pc, a, Expr::Func(Box::new(f)))?;
        Ok(next)
    }

    /// `CALL`: a statement when it gives no results, otherwise a pending value.
    pub fn call(&mut self, b: &mut Blk, pc: usize) -> R<usize> {
        let i = self.ins(pc);
        let (a, bb, c) = (i.a(), i.b(), i.c());
        let call = self.build_call(b, pc, a, bb, c == 1, c == 2)?;
        match c {
            1 => b.out.push(Stat::Call(call)),
            0 => {
                self.place(
                    b,
                    pc,
                    a,
                    vec![Ent {
                        e: call,
                        tag: Tag::Open,
                    }],
                )?;
            }
            2 => self.put(b, pc, a, call)?,
            n => {
                let n = n as usize - 1;
                let mut ents = vec![Ent {
                    e: call,
                    tag: Tag::MultiHead(n),
                }];
                for _ in 1..n {
                    ents.push(Ent {
                        e: Expr::Nil,
                        tag: Tag::MultiTail,
                    });
                }
                self.place(b, pc, a, ents)?;
            }
        }
        Ok(pc + 1)
    }

    /// Consumes the function and arguments of a call at base register `a`.
    pub fn build_call(&mut self, b: &mut Blk, pc: usize, a: u32, bb: u32, is_stmt: bool, closed: bool) -> R<Expr> {
        let nact = b.nact();
        if a < nact {
            return self.fail(pc, "call base is below the locals");
        }
        let mut idx = (a - nact) as usize;
        if idx >= b.stack.len() {
            return self.fail(pc, "call function was not pushed");
        }
        let end = if bb == 0 { b.stack.len() } else { idx + bb as usize };
        if end != b.stack.len() {
            return self.fail(pc, "call arguments are not at the top of the stack");
        }
        if is_stmt {
            self.flush(b, idx, pc)?;
            idx = 0;
        }
        let mut it = b.stack.split_off(idx).into_iter();
        let first = it.next().unwrap();
        let (func, method) = match first.tag {
            Tag::SelfFn(obj, name, k) => {
                match it.next() {
                    Some(Ent { tag: Tag::SelfObj, .. }) => {}
                    _ => return self.fail(pc, "method call lost its object slot"),
                }
                (*obj, Some((name, k)))
            }
            _ => (self.ent_expr(first, pc)?, None),
        };
        let mut args = Vec::new();
        for ent in it {
            args.push(self.ent_expr(ent, pc)?);
        }
        let open_args = bb == 0;
        if open_args && !matches!(args.last(), Some(Expr::Call(c)) if !c.closed) {
            return self.fail(pc, "open call without an open last argument");
        }
        Ok(Expr::Call(Box::new(Call {
            func,
            method,
            args,
            closed,
        })))
    }

    /// `SETTABLE`: a record field of a constructor under way, or an assignment.
    pub fn set_table(&mut self, b: &mut Blk, pc: usize) -> R<usize> {
        let i = self.ins(pc);
        let (a, bb, c) = (i.a(), i.b(), i.c());
        let nact = b.nact();
        if a >= nact && ((a - nact) as usize) < b.stack.len() {
            let idx = (a - nact) as usize;
            // Without an array part, anything pending above the table besides the key and the
            // value is a local declared after it, so its assignments are statements.
            let temps = [bb, c].iter().filter(|&&x| x < MAXSTACK && x >= nact).count();
            let above = b.stack.len() - idx - 1;
            if let Tag::Table(cons) = &b.stack[idx].tag
                && cons.open()
                && (cons.array_hint != 0 || above <= temps)
            {
                let mut kv = self.rk_exprs(b, pc, &[bb, c], Mode::Value(None))?;
                let v = kv.pop().unwrap();
                let k = kv.pop().unwrap();
                // Reading the key and value may have declared locals below the table.
                let idx = (a - b.nact()) as usize;
                let pending_above = b.stack.len() - idx - 1;
                if let Tag::Table(cons) = &mut b.stack[idx].tag {
                    let at = cons.pos.len() + pending_above;
                    cons.recs.push((at, k, v));
                }
                return Ok(pc + 1);
            }
        }
        let mut regs = vec![a];
        for x in [bb, c] {
            if x < MAXSTACK {
                regs.push(x);
            }
        }
        let rk_regs: Vec<u32> = regs[1..].to_vec();
        self.force_direct(b, &regs[..1], false);
        let saved = self.pre_force.take();
        self.force_literals(b, &rk_regs);
        self.pre_force = self.pre_force.max(saved);
        let mut got = self
            .take(
                b,
                pc,
                &regs,
                Mode::Stmt {
                    after: pc + 1,
                    fin: None,
                },
            )?
            .into_iter();
        let table = got.next().unwrap();
        let mut operand = |x: u32, fx: &Self| -> R<Expr> {
            if x < MAXSTACK {
                Ok(got.next().unwrap())
            } else {
                fx.konst(pc, (x - MAXSTACK) as usize)
            }
        };
        let key = operand(bb, self)?;
        let val = operand(c, self)?;
        b.out.push(Stat::Assign(
            vec![Expr::Index(Box::new(table), Box::new(key))],
            vec![val],
        ));
        Ok(pc + 1)
    }

    pub fn set_list(&mut self, b: &mut Blk, pc: usize) -> R<usize> {
        let i = self.ins(pc);
        let a = i.a();
        let nact = b.nact();
        if a < nact || ((a - nact) as usize) >= b.stack.len() {
            return self.fail(pc, "SETLIST table is not pending");
        }
        let idx = (a - nact) as usize;
        let count = if i.op() == Ok(OpCode::SetList) {
            (i.bx() % LFIELDS_PER_FLUSH) as usize + 1
        } else {
            b.stack.len() - idx - 1
        };
        if b.stack.len() < idx + 1 + count {
            return self.fail(pc, "SETLIST items are missing");
        }
        let items = b.stack.split_off(b.stack.len() - count);
        if b.stack.len() != idx + 1 {
            return self.fail(pc, "SETLIST does not take every pending item");
        }
        let mut exprs = Vec::new();
        for ent in items {
            exprs.push(self.ent_expr(ent, pc)?);
        }
        let Tag::Table(cons) = &mut b.stack[idx].tag else {
            return self.fail(pc, "SETLIST target is not a constructor");
        };
        cons.pos.extend(exprs);
        cons.list_done = int2fb(cons.pos.len() as u32) == cons.array_hint;
        Ok(pc + 1)
    }
}

/// `luaO_int2fb`: the array size `NEWTABLE` stores.
pub fn int2fb(mut x: u32) -> u32 {
    let mut m = 0;
    while x >= 8 {
        x = (x + 1) >> 1;
        m += 1;
    }
    (m << 3) | x
}

#[derive(Clone, Copy)]
pub enum Mode {
    /// The result goes to a register (none: the values are only consumed).
    Value(Option<u32>),
    /// The instruction completes a statement; what follows is at `after`.
    Stmt { after: usize, fin: Option<usize> },
}
