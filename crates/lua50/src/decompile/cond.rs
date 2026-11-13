//! Conditions: runs of test-and-jump instructions merged into expressions.
//!
//! Each test (`EQ`, `LT`, `LE`, `TEST`) is followed by a `JMP`. A run of them is a node graph:
//! every node has an atom (the value it tests) and two exits, the position it jumps to and
//! the one it falls through to. `luac` codes `and`, `or` and `not` so that neighbouring nodes
//! share exits, which is how they are merged back (the compound-condition reduction of
//! structured decompilers): `A and B` when A continues to B and both leave the same way on
//! false, `A or B` when A leaves to B on false and both leave the same way on true, and the
//! two forms with `not A`.
//!
//! The same shape appears in two contexts. In a control context (an `if`, `while` or `until`)
//! the exits are the code positions of the body and of what follows. In a value context the
//! expression is computed into a register: the last operand is a leaf that loads it, tests copy
//! the register they test, and a comparison is turned into a boolean by a `LOADBOOL` pair. Both
//! reduce the same way once the pair's two positions are treated as the end of the expression.

use super::ast::Expr;
use super::lift::{Blk, Fx, Mode, R};
use crate::op::{MAXSTACK, OpCode};

/// The end of a value expression.
pub const FINAL: usize = usize::MAX;

#[derive(Clone)]
pub struct Node {
    pub atom: Expr,
    /// Where the node's operand code starts; jumps to the node land here.
    pub start: usize,
    /// Where the atom's truth (a truthy value) goes, and where its falsehood does.
    pub t: usize,
    pub f: usize,
    /// The instruction of the test and the position its jump goes to.
    pub test: usize,
    pub jump: usize,
    /// In a value chain, the node yields the value of its atom, not a boolean.
    pub val: bool,
}

pub enum Seg {
    /// A test at this instruction, for the chain being read.
    Test(usize),
    /// Something that is not part of an expression.
    Other(usize),
    /// The end of the range, reached.
    End,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Value,
    Control,
}

pub struct Scan {
    pub m: usize,
    /// A test jumping to the end copies a register into a different one.
    pub copies: bool,
    /// A test jumps to a `LOADBOOL` pair.
    pub pair_jump: bool,
    /// A `LOADBOOL` pair ends the expression.
    pub pair: bool,
    /// A comparison among the tests.
    pub has_cmp: bool,
    /// The register the expression's last instruction writes.
    pub dest: Option<u32>,
}

fn merge(a: &Node, b: &Node) -> Option<Node> {
    let bool_ok = !a.val && !b.val;
    let (atom, t, f) = if a.t == b.start && a.f == b.f {
        (Expr::and(a.atom.clone(), b.atom.clone()), b.t, b.f)
    } else if a.f == b.start && a.t == b.t {
        (Expr::or(a.atom.clone(), b.atom.clone()), b.t, b.f)
    } else if bool_ok && a.t == b.start && a.f == b.t {
        (Expr::or(Expr::not(a.atom.clone()), b.atom.clone()), b.t, b.f)
    } else if bool_ok && a.f == b.start && a.t == b.f {
        (Expr::and(Expr::not(a.atom.clone()), b.atom.clone()), b.t, b.f)
    } else {
        return None;
    };
    Some(Node {
        atom,
        start: a.start,
        t,
        f,
        test: b.test,
        jump: b.jump,
        val: b.val,
    })
}

/// Merges neighbouring nodes until none can be.
pub fn reduce(mut v: Vec<Node>) -> Vec<Node> {
    let mut i = 0;
    while i + 1 < v.len() {
        if let Some(m) = merge(&v[i], &v[i + 1]) {
            v[i] = m;
            v.remove(i + 1);
            i = i.saturating_sub(1);
        } else {
            i += 1;
        }
    }
    v
}

impl<'a> Fx<'a> {
    fn is_lb(&self, pc: usize, b: u32, c: u32) -> bool {
        self.p
            .code
            .get(pc)
            .is_some_and(|i| i.op() == Ok(OpCode::LoadBool) && i.b() == b && i.c() == c)
    }

    pub fn is_test_at(&self, pc: usize) -> bool {
        self.is_test(pc)
    }

    fn is_test(&self, pc: usize) -> bool {
        self.p
            .code
            .get(pc)
            .is_some_and(|i| matches!(i.op(), Ok(OpCode::Eq | OpCode::Lt | OpCode::Le | OpCode::Test)))
            && self.p.code.get(pc + 1).is_some_and(|i| i.op() == Ok(OpCode::Jmp))
    }

    fn is_pair(&self, pc: usize) -> bool {
        self.is_lb(pc, 0, 1) && self.is_lb(pc + 1, 1, 0)
    }

    /// The register an instruction leaves a finished value in, for the instruction just before
    /// the end of a value expression.
    fn value_dest(&self, pc: usize, lo: usize) -> Option<u32> {
        if let Some(&cl) = self.pseudo.get(&pc) {
            return self.value_dest(cl, lo);
        }
        let i = self.p.code[pc];
        let op = i.op().ok()?;
        match op {
            OpCode::Move
            | OpCode::LoadK
            | OpCode::LoadNil
            | OpCode::GetUpval
            | OpCode::GetGlobal
            | OpCode::GetTable
            | OpCode::Self_
            | OpCode::Add
            | OpCode::Sub
            | OpCode::Mul
            | OpCode::Div
            | OpCode::Pow
            | OpCode::Unm
            | OpCode::Not
            | OpCode::Concat
            | OpCode::Closure
            | OpCode::NewTable => Some(i.a()),
            // A constructor ends with the instructions that fill it, so one is a value only
            // when its `NEWTABLE` is part of the expression.
            OpCode::SetList | OpCode::SetListO | OpCode::SetTable => (lo..pc)
                .any(|p| {
                    let n = self.p.code[p];
                    n.op() == Ok(OpCode::NewTable) && n.a() == i.a()
                })
                .then(|| i.a()),
            OpCode::LoadBool => (i.c() == 0).then(|| i.a()),
            OpCode::Call => (i.c() != 1).then(|| i.a()),
            _ => None,
        }
    }

    fn test_regs(&self, pc: usize) -> Vec<u32> {
        let i = self.ins(pc);
        match i.op() {
            Ok(OpCode::Test) => vec![i.b()],
            _ => [i.b(), i.c()].into_iter().filter(|&x| x < MAXSTACK).collect(),
        }
    }

    /// How many pending values would remain after the test at `pc` consumes its operands.
    pub fn test_depth(&self, b: &Blk, pc: usize) -> usize {
        let i = self.ins(pc);
        let mut regs: Vec<u32> = match i.op() {
            Ok(OpCode::Test) => vec![i.b()],
            _ => [i.b(), i.c()].into_iter().filter(|&x| x < MAXSTACK).collect(),
        };
        regs.sort_unstable();
        regs.dedup();
        let nact = b.nact();
        let top = b.top();
        let mut low = top;
        while low > nact && regs.binary_search(&(low - 1)).is_ok() {
            low -= 1;
        }
        b.stack.len() - (top - low) as usize
    }

    /// Whether the test at `q` belongs to an expression computed into a register or to a
    /// control structure.
    pub fn role(&self, b: &Blk, q: usize) -> Role {
        let code = &self.p.code;
        let Some(j) = code.get(q + 1) else {
            return Role::Control;
        };
        if j.op() != Ok(OpCode::Jmp) {
            return Role::Control;
        }
        let x = self.jump_target(q + 1);
        if x <= q + 1 {
            return Role::Control;
        }
        let ins = code[q];
        if ins.op() == Ok(OpCode::Test) && ins.a() != ins.b() {
            return Role::Value;
        }
        if self.is_pair(q + 2) {
            return Role::Value;
        }
        let pair_target = |t: usize| (self.is_lb(t, 1, 0) && self.is_lb(t - 1, 0, 1)) || self.is_pair(t);
        if pair_target(x) {
            return Role::Value;
        }
        let Some(scan) = self.scan_chain(q) else {
            return Role::Control;
        };
        if scan.pair_jump || scan.pair {
            return Role::Value;
        }
        let Some(d) = scan.dest else {
            return Role::Control;
        };
        // A comparison can only be a value through a `LOADBOOL` pair.
        if scan.has_cmp && !scan.pair {
            return Role::Control;
        }
        // Jumps of a condition that end at an unconditional jump are sent past it; an
        // expression's are patched to its end directly.
        if self.p.code.get(scan.m).is_some_and(|i| i.op() == Ok(OpCode::Jmp)) {
            return Role::Value;
        }
        let nact = b.nact();
        if d < nact {
            return if scan.copies { Role::Value } else { Role::Control };
        }
        let d0 = nact + self.test_depth(b, q) as u32;
        if d == d0 || d == b.top() {
            // The leaf starts by pushing a value at the register the result lands in.
            if !scan.pair && self.occ(q + 2, d).is_some_and(|j| j > 0) {
                return Role::Control;
            }
            return match self.occ(scan.m, d) {
                Some(0) => Role::Control,
                _ => Role::Value,
            };
        }
        Role::Control
    }

    /// The extent of the tests that start at `q` and jump forward: where the furthest jump
    /// lands and what is written just before it.
    pub fn scan_chain(&self, q: usize) -> Option<Scan> {
        let code = &self.p.code;
        let ins = code[q];
        let x = self.jump_target(q + 1);
        let pair_target = |t: usize| (self.is_lb(t, 1, 0) && self.is_lb(t - 1, 0, 1)) || self.is_pair(t);
        let pair_jump = pair_target(x);
        let mut m = x;
        let mut copies = ins.op() == Ok(OpCode::Test) && ins.a() != ins.b();
        let mut pc = q + 2;
        while pc < m {
            if self.is_test(pc) {
                let t = self.jump_target(pc + 1);
                if t > pc + 1 {
                    m = m.max(t);
                }
            }
            pc += 1;
        }
        let mut has_cmp = false;
        for (pc, &i) in code.iter().enumerate().take(m).skip(q) {
            if self.is_test(pc) {
                has_cmp |= i.op() != Ok(OpCode::Test);
                if self.jump_target(pc + 1) == m && i.op() == Ok(OpCode::Test) && i.a() != i.b() {
                    copies = true;
                }
            }
        }
        if m == 0 || m > code.len() {
            return None;
        }
        let pair = [m - 1, m, m.wrapping_sub(2)]
            .into_iter()
            .find(|&p| p != usize::MAX && self.is_pair(p));
        let dest = match pair {
            Some(p) => Some(code[p].a()),
            None => self.value_dest(m - 1, q),
        };
        Some(Scan {
            m,
            copies,
            pair_jump,
            pair: pair.is_some(),
            has_cmp,
            dest,
        })
    }

    /// Builds the node of the test at `q`, consuming its operands.
    pub fn test_node(&mut self, st: &mut Blk, q: usize, mode: Mode, start: usize, value: bool) -> R<Node> {
        let ins = self.ins(q);
        let op = self.op(q)?;
        if self.op(q + 1)? != OpCode::Jmp {
            return self.fail(q, "test is not followed by a jump");
        }
        let jump = self.jump_target(q + 1);
        let s = q + 2;
        let (atom, truthy_jumps, val) = match op {
            OpCode::Eq | OpCode::Lt | OpCode::Le => {
                let regs = [ins.b(), ins.c()];
                self.force_literals(st, &regs.iter().copied().filter(|&x| x < MAXSTACK).collect::<Vec<_>>());
                self.unordered = op != OpCode::Eq;
                let mut v = self.rk_exprs(st, q, &regs, mode)?;
                let r = v.pop().unwrap();
                let l = v.pop().unwrap();
                // Two temporaries of `a > b`: the left operand was evaluated first, into the
                // lower register, and the instruction has them swapped.
                let nact = st.nact();
                let swapped = op != OpCode::Eq && ins.b() > ins.c() && ins.c() >= nact && ins.b() < MAXSTACK;
                let atom = if swapped {
                    let bop = if op == OpCode::Lt {
                        super::ast::BinOp::Gt
                    } else {
                        super::ast::BinOp::Ge
                    };
                    Expr::Bin(bop, Box::new(r), Box::new(l))
                } else {
                    let bop = match op {
                        OpCode::Eq => super::ast::BinOp::Eq,
                        OpCode::Lt => super::ast::BinOp::Lt,
                        _ => super::ast::BinOp::Le,
                    };
                    Expr::Bin(bop, Box::new(l), Box::new(r))
                };
                (atom, ins.a() != 0, false)
            }
            OpCode::Test => {
                self.force_direct(st, &[ins.b()], false);
                let e = self.take(st, q, &[ins.b()], mode)?.remove(0);
                (e, ins.c() != 0, value)
            }
            _ => return self.fail(q, "not a test"),
        };
        let (t, f) = if truthy_jumps { (jump, s) } else { (s, jump) };
        Ok(Node {
            atom,
            start,
            t,
            f,
            test: q,
            jump,
            val,
        })
    }

    /// Runs value instructions from `from` up to `hi` on `st`, stopping at the next test of the
    /// chain being read: one that leaves `d0` pending values and either lies before `bound` or
    /// is a control test.
    pub fn run_segment(&mut self, st: &mut Blk, from: usize, hi: usize, d0: usize, bound: Option<usize>) -> R<Seg> {
        let mut pc = from;
        while pc < hi {
            let op = self.op(pc)?;
            match op {
                OpCode::Eq | OpCode::Lt | OpCode::Le | OpCode::Test => {
                    let role = self.role(st, pc);
                    let sibling =
                        self.test_depth(st, pc) == d0 && (bound.is_some_and(|m| pc < m) || role == Role::Control);
                    if sibling {
                        return Ok(Seg::Test(pc));
                    }
                    if role == Role::Value {
                        pc = self.value_chain(st, pc)?;
                    } else {
                        return Ok(Seg::Other(pc));
                    }
                }
                OpCode::Move
                | OpCode::LoadK
                | OpCode::LoadBool
                | OpCode::LoadNil
                | OpCode::GetUpval
                | OpCode::GetGlobal
                | OpCode::GetTable
                | OpCode::NewTable
                | OpCode::Self_
                | OpCode::Add
                | OpCode::Sub
                | OpCode::Mul
                | OpCode::Div
                | OpCode::Pow
                | OpCode::Unm
                | OpCode::Not
                | OpCode::Concat
                | OpCode::Closure => pc = self.exec_value(st, pc)?,
                OpCode::Call if self.ins(pc).c() != 1 => pc = self.exec_value(st, pc)?,
                OpCode::SetTable if st.stack.iter().any(|e| matches!(e.tag, super::lift::Tag::Table(_))) => {
                    pc = self.set_table(st, pc)?
                }
                OpCode::SetList | OpCode::SetListO => pc = self.set_list(st, pc)?,
                _ => return Ok(Seg::Other(pc)),
            }
        }
        Ok(Seg::End)
    }

    /// The nodes of a control condition whose first test is at `q0`, operands pending in `b`.
    pub fn collect_control(&mut self, b: &mut Blk, q0: usize, first: Mode) -> R<Vec<Node>> {
        loop {
            let mut t = b.clone();
            match self.collect_control_once(&mut t, q0, first) {
                Ok(nodes) => {
                    *b = t;
                    return Ok(nodes);
                }
                Err(f) => match self.need_local.take() {
                    Some(r) if r < b.nact() + b.floor as u32 => {
                        self.need_local = Some(r);
                        return Err(f);
                    }
                    Some(r) => {
                        let count = (r + 1).saturating_sub(b.nact()) as usize;
                        self.flush(b, count, q0)?;
                    }
                    None => return Err(f),
                },
            }
        }
    }

    fn collect_control_once(&mut self, b: &mut Blk, q0: usize, first: Mode) -> R<Vec<Node>> {
        let n1 = self.test_node(b, q0, first, usize::MAX, false)?;
        let d0 = b.stack.len();
        let mut base = b.clone();
        base.floor = d0;
        let mut nodes = vec![n1];
        let mut q = q0;
        loop {
            let s = q + 2;
            if s >= self.hi {
                break;
            }
            let mut st2 = base.clone();
            st2.out.clear();
            let seg = self.run_segment(&mut st2, s, self.hi, d0, None);
            if seg.is_err() && self.need_local.is_some() {
                return seg.map(|_| Vec::new());
            }
            let Ok(Seg::Test(q2)) = seg else {
                break;
            };
            // Statements between two tests mean the second belongs to a block.
            if !st2.out.is_empty() || st2.locals.len() != base.locals.len() {
                break;
            }
            // The test consumes the values its operands pushed, unless the code after it uses
            // their registers, which makes them locals declared inside a block.
            let fin = self.scan_chain(q2).map(|s| s.m).filter(|&m| m > q2 + 1);
            let node = self.test_node(&mut st2, q2, Mode::Stmt { after: q2 + 2, fin }, s, false);
            if node.is_err() && self.need_local.is_some() {
                return node.map(|_| Vec::new());
            }
            let Ok(node) = node else {
                break;
            };
            if !st2.out.is_empty() || st2.locals.len() != base.locals.len() {
                break;
            }
            nodes.push(node);
            q = q2;
        }
        Ok(nodes)
    }

    /// Where the leaf of a value chain ends and the `LOADBOOL` pair, if any, starts.
    fn leaf_bounds(&self, s: usize, maxt: usize) -> (usize, Option<usize>) {
        let pair = [maxt.wrapping_sub(1), maxt, maxt.wrapping_sub(2)]
            .into_iter()
            .find(|&p| p != usize::MAX && self.is_pair(p));
        let seg_hi = match pair {
            Some(p) => {
                if p > s && self.p.code[p - 1].op() == Ok(OpCode::Jmp) {
                    p - 1
                } else {
                    p
                }
            }
            None => maxt,
        };
        (seg_hi, pair)
    }

    /// An expression computed into a register by tests, a leaf and perhaps a `LOADBOOL` pair,
    /// starting at the test `q0`. Leaves its value pending, or assigns it to a local; returns
    /// the instruction after the expression.
    pub fn value_chain(&mut self, b: &mut Blk, q0: usize) -> R<usize> {
        loop {
            let mut t = b.clone();
            match self.value_chain_once(&mut t, q0) {
                Ok(n) => {
                    *b = t;
                    return Ok(n);
                }
                Err(f) => match self.need_local.take() {
                    Some(r) if r < b.nact() + b.floor as u32 => {
                        // A value below this expression is read by an enclosing one.
                        self.need_local = Some(r);
                        return Err(f);
                    }
                    Some(r) if r < b.nact() + b.stack.len() as u32 => {
                        let count = (r + 1).saturating_sub(b.nact()) as usize;
                        self.flush(b, count, q0)?;
                    }
                    _ => return Err(f),
                },
            }
        }
    }

    fn value_chain_once(&mut self, b: &mut Blk, q0: usize) -> R<usize> {
        // When the value goes above the tested register, the register is a local that stays.
        if let Some(scan) = self.scan_chain(q0)
            && let Some(d) = scan.dest
            && d >= b.nact()
            && d == b.top()
            && d != b.nact() + self.test_depth(b, q0) as u32
        {
            let regs = self.test_regs(q0);
            if let Some(hi) = regs.into_iter().filter(|&r| r >= b.nact()).max() {
                if hi < b.nact() + b.floor as u32 {
                    self.need_local = Some(hi);
                    return self.fail(q0, "expression reads a value declared before it");
                }
                let count = (hi + 1 - b.nact()) as usize;
                self.flush(b, count, q0)?;
            }
        }
        let n1 = self.test_node(b, q0, Mode::Value(None), usize::MAX, true)?;
        let d0 = b.stack.len();
        let mut base = b.clone();
        base.floor = base.floor.max(d0);
        let nact = b.nact();
        let mut nodes = vec![n1];
        let mut last = q0;
        let mut maxt = nodes[0].jump;
        let mut leaf: Option<(Blk, usize)> = None;
        let mut pair;
        let mut leaf_hi = 0;
        loop {
            let s = last + 2;
            if self.is_pair(s) {
                pair = Some(s);
                break;
            }
            let (seg_hi, p) = self.leaf_bounds(s, maxt);
            pair = p;
            leaf_hi = seg_hi;
            if seg_hi <= s {
                break;
            }
            let dest = match p {
                Some(p) => Some(self.ins(p).a()),
                None => self.value_dest(seg_hi - 1, s),
            };
            let mut st2 = base.clone();
            st2.out.clear();
            if let Some(d) = dest
                && d < nact
            {
                st2.cap = Some((d, None));
            }
            match self.run_segment(&mut st2, s, seg_hi, d0, Some(maxt))? {
                Seg::Test(q) => {
                    if !st2.out.is_empty() || st2.locals.len() != base.locals.len() {
                        return self.fail(q, "statement inside a value expression");
                    }
                    let node = self.test_node(&mut st2, q, Mode::Value(None), s, true)?;
                    maxt = maxt.max(node.jump);
                    nodes.push(node);
                    last = q;
                }
                Seg::End => {
                    leaf = Some((st2, s));
                    break;
                }
                Seg::Other(pc) => return self.fail(pc, "value expression ends inside a statement"),
            }
        }
        let (pf, pt, fin) = match pair {
            Some(p) => (Some(p), Some(p + 1), p + 2),
            None => (None, None, leaf_hi),
        };
        if pair.is_none() && leaf.is_none() {
            return self.fail(q0, "value expression has no value");
        }
        let dest = match pair {
            Some(p) => self.ins(p).a(),
            None => match self.value_dest(fin - 1, q0) {
                Some(d) => d,
                None => return self.fail(q0, "value expression does not end in a write"),
            },
        };
        let canon = |p: usize| {
            if Some(p) == pf || Some(p) == pt || p == fin {
                FINAL
            } else {
                p
            }
        };
        for n in &mut nodes {
            if Some(n.t) == pf || Some(n.f) == pt {
                n.atom = Expr::not(n.atom.clone());
                std::mem::swap(&mut n.t, &mut n.f);
                n.val = false;
            }
            n.t = canon(n.t);
            n.f = canon(n.f);
        }
        if let Some((mut st2, s)) = leaf {
            let e = if let Some((_, slot)) = st2.cap.take() {
                match slot {
                    Some(e) => e,
                    None => return self.fail(q0, "leaf of a value expression wrote nothing"),
                }
            } else {
                if st2.stack.len() != d0 + 1 {
                    return self.fail(q0, "leaf of a value expression left no single value");
                }
                let ent = st2.stack.pop().unwrap();
                match ent.tag {
                    super::lift::Tag::Val | super::lift::Tag::Open => ent.e,
                    super::lift::Tag::Table(c) => self.cons_expr(&c, q0)?,
                    _ => return self.fail(q0, "leaf of a value expression is not a value"),
                }
            };
            nodes.push(Node {
                atom: e,
                start: s,
                t: FINAL,
                f: FINAL,
                test: usize::MAX,
                jump: FINAL,
                val: true,
            });
        }
        let red = reduce(nodes);
        if red.len() != 1 || red[0].t != FINAL || red[0].f != FINAL {
            return self.fail(q0, "and/or chain does not reduce to one expression");
        }
        let expr = red.into_iter().next().unwrap().atom;
        self.put(b, q0, dest, expr)?;
        Ok(fin)
    }
}
