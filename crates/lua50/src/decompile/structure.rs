//! Statements and blocks: the control structures `lparser.c` emits, recognized by their jumps.
//!
//! - `if`: the condition's tests, the block, and for an `else` a forward `JMP` as the block's
//!   last instruction (luac emits it even after a `return`).
//! - `while`: a `JMP` to the condition, which is coded after the body and jumps back to it.
//! - `repeat`: no marker at its start; the condition at the end jumps back when false.
//! - numeric `for`: `SUB A A A+2; JMP` to a `FORLOOP A` that jumps back to the body.
//! - generic `for`: `TFORPREP A` to a `TFORLOOP A` followed by a `JMP` back to the body.
//! - `break`: a `JMP` to the end of the innermost loop.

use super::ast::{Expr, Stat};
use super::cond::{Node, Role, Seg, reduce};
use super::lift::{Blk, Fx, Loop, Mode, R, Tag};
use super::print::IdKind;
use crate::op::{MAXSTACK, OpCode};

enum Tgt {
    Reg(u32),
    Global(Expr),
    Up(u32),
    Index,
}

pub enum Step {
    Next(usize),
    Until(Expr, usize),
}

impl<'a> Fx<'a> {
    /// Decompiles `lo..hi` into `b`; returns the condition when the block is a `repeat` body.
    pub fn block(&mut self, b: &mut Blk, lo: usize, hi: usize) -> R<Option<Expr>> {
        let saved = self.hi;
        let thread = std::mem::take(&mut self.thread);
        let mut end = hi;
        while end > lo && self.p.code[end - 1].op() == Ok(OpCode::Close) {
            end -= 1;
        }
        self.hi = end;
        let mut pc = lo;
        let mut until = None;
        while pc < end {
            // A jump to the end of the block that is not a `break` is the escape jump of an
            // enclosing `if`; jumps that would have gone to it were sent past it, so the
            // block ends here.
            if thread != 0
                && self.p.code[pc].op() == Ok(OpCode::Jmp)
                && self.jump_target(pc) == hi
                && (thread == 2 || !self.leaves_loop(hi) || (pc > lo && self.p.code[pc - 1].op() == Ok(OpCode::Return)))
            {
                self.stopped = Some(pc);
                break;
            }
            match self.stmt(b, pc, end)? {
                Step::Next(n) => pc = n,
                Step::Until(e, n) => {
                    until = Some(e);
                    pc = n;
                    break;
                }
            }
        }
        if pc > end && until.is_none() && self.stopped.is_none() {
            return self.fail(end, "a statement runs past the end of its block");
        }
        let r = self.flush_all(b);
        self.hi = saved;
        r?;
        Ok(until)
    }

    /// The stores of a multiple assignment from `from`: each takes the value on top of the
    /// stack, down to the stack's bottom or the first instruction that is not one.
    fn store_run(&mut self, b: &Blk, from: usize) -> R<(Vec<(Tgt, usize)>, usize)> {
        let nact = b.nact();
        let mut run = Vec::new();
        let mut want = b.top();
        let mut p = from;
        while p < self.hi && want > nact {
            let i = self.ins(p);
            let src = want - 1;
            let tgt = match i.op() {
                Ok(OpCode::Move) if i.b() == src && i.a() < src => Tgt::Reg(i.a()),
                Ok(OpCode::SetGlobal) if i.a() == src => Tgt::Global(self.konst(p, i.bx() as usize)?),
                Ok(OpCode::SetUpval) if i.a() == src => Tgt::Up(i.b()),
                Ok(OpCode::SetTable)
                    if i.c() == src
                        && i.a() < src
                        && (i.b() >= MAXSTACK || i.b() < src)
                        && (i.a() < nact || !matches!(b.stack[(i.a() - nact) as usize].tag, Tag::Table(_))) =>
                {
                    Tgt::Index
                }
                _ => break,
            };
            run.push((tgt, p));
            want -= 1;
            p += 1;
        }
        Ok((run, p))
    }

    /// `a, b = x, y`: the values are pushed in order and stored from the last variable to the
    /// first, each store taking the value on top of the stack. The last value is not pushed
    /// when a single instruction can compute it into its variable.
    fn multi_assign(&mut self, b: &mut Blk, pc: usize) -> R<Option<usize>> {
        let top = b.top();
        let nact = b.nact();
        let (mut run, mut p) = self.store_run(b, pc)?;
        let mut direct = None;
        if run.len() < 2 {
            // The last value computed straight into its variable, the others stored after it.
            let i = self.ins(pc);
            let operands_are_locals = |x: u32| x >= MAXSTACK || x < nact;
            let direct_write = match i.op() {
                Ok(OpCode::Move | OpCode::Unm | OpCode::Not) => i.b() < nact,
                Ok(OpCode::LoadK | OpCode::GetGlobal | OpCode::GetUpval) => true,
                Ok(OpCode::LoadBool) => i.c() == 0,
                Ok(OpCode::GetTable) => i.b() < nact && operands_are_locals(i.c()),
                Ok(OpCode::Add | OpCode::Sub | OpCode::Mul | OpCode::Div | OpCode::Pow) => {
                    operands_are_locals(i.b()) && operands_are_locals(i.c())
                }
                _ => false,
            };
            if direct_write && i.a() < top {
                let (r2, p2) = self.store_run(b, pc + 1)?;
                if !r2.is_empty() && i.a() < top - r2.len() as u32 {
                    direct = Some(i.a());
                    run = r2;
                    p = p2;
                }
            }
        }
        let k = run.len();
        if k < 2 && direct.is_none() {
            return Ok(None);
        }
        let head_multi = b
            .stack
            .get((top - k as u32 - nact) as usize)
            .is_some_and(|e| matches!(e.tag, Tag::MultiHead(_)))
            && k >= 2;
        let base = top - k as u32;
        // Locals that stay occupied after the stores are declarations followed by assignments.
        if !head_multi && self.occ(p, base).is_some_and(|j| j > 0) {
            return Ok(None);
        }
        let last = match direct {
            Some(dest) => {
                let mut trial = b.clone();
                trial.cap = Some((dest, None));
                self.exec_value(&mut trial, pc)?;
                match trial.cap.take() {
                    Some((_, Some(e))) => Some((dest, e)),
                    _ => return Ok(None),
                }
            }
            None => None,
        };
        self.flush(b, (base - nact) as usize, pc)?;
        let ents = b.stack.split_off(0);
        let mut rhs = Vec::new();
        for e in ents {
            match e.tag {
                Tag::Val => rhs.push(e.e),
                Tag::MultiHead(_) => rhs.push(e.e),
                Tag::MultiTail => {}
                _ => return self.fail(pc, "multiple assignment of a partial value"),
            }
        }
        let mut lhs = Vec::new();
        if let Some((dest, e)) = last {
            rhs.push(e);
            lhs.push(Expr::Local(b.locals[dest as usize]));
        }
        for (tgt, at) in &run {
            let i = self.ins(*at);
            lhs.push(match tgt {
                Tgt::Reg(r) => Expr::Local(b.locals[*r as usize]),
                Tgt::Global(name) => match name {
                    Expr::Str(s, k) => Expr::Global(s.clone(), *k),
                    _ => return self.fail(*at, "global name is not a string"),
                },
                Tgt::Up(u) => match self.ups.get(*u as usize) {
                    Some(&id) => Expr::Local(id),
                    None => return self.fail(*at, "upvalue index out of range"),
                },
                Tgt::Index => {
                    let table = Expr::Local(b.locals[i.a() as usize]);
                    let key = if i.b() >= MAXSTACK {
                        self.konst(*at, (i.b() - MAXSTACK) as usize)?
                    } else {
                        Expr::Local(b.locals[i.b() as usize])
                    };
                    Expr::Index(Box::new(table), Box::new(key))
                }
            });
        }
        lhs.reverse();
        b.out.push(Stat::Assign(lhs, rhs));
        Ok(Some(p))
    }

    fn stmt(&mut self, b: &mut Blk, pc: usize, hi: usize) -> R<Step> {
        self.steps += 1;
        if self.steps > 5_000_000 {
            return self.fail(pc, "decompilation takes too many steps");
        }
        if self.repeat_ends.contains_key(&pc) && self.loops.last().is_none_or(|l| l.repeat_start != Some(pc)) {
            self.flush_all(b)?;
            return self.repeat(b, pc);
        }
        let i = self.ins(pc);
        let op = self.op(pc)?;
        let (a, bb) = (i.a(), i.b());
        if matches!(
            op,
            OpCode::Move
                | OpCode::SetGlobal
                | OpCode::SetUpval
                | OpCode::SetTable
                | OpCode::LoadK
                | OpCode::GetGlobal
                | OpCode::GetUpval
                | OpCode::LoadBool
                | OpCode::GetTable
                | OpCode::Unm
                | OpCode::Not
                | OpCode::Add
                | OpCode::Sub
                | OpCode::Mul
                | OpCode::Div
                | OpCode::Pow
        ) && !b.stack.is_empty()
            && let Some(next) = self.multi_assign(b, pc)?
        {
            return Ok(Step::Next(next));
        }
        match op {
            OpCode::Sub => {
                if let Some(step) = self.numeric_for(b, pc)? {
                    return Ok(step);
                }
                Ok(Step::Next(self.exec_value(b, pc)?))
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
            | OpCode::Mul
            | OpCode::Div
            | OpCode::Pow
            | OpCode::Unm
            | OpCode::Not
            | OpCode::Concat
            | OpCode::Closure
            | OpCode::Call => Ok(Step::Next(self.exec_value(b, pc)?)),
            OpCode::SetGlobal => {
                let name = match self.konst(pc, i.bx() as usize)? {
                    Expr::Str(s, k) => (s, k),
                    _ => return self.fail(pc, "global name is not a string"),
                };
                self.force_direct(b, &[a], false);
                let e = self
                    .take(
                        b,
                        pc,
                        &[a],
                        Mode::Stmt {
                            after: pc + 1,
                            fin: None,
                        },
                    )?
                    .remove(0);
                b.out.push(Stat::Assign(vec![Expr::Global(name.0, name.1)], vec![e]));
                Ok(Step::Next(pc + 1))
            }
            OpCode::SetUpval => {
                let Some(&id) = self.ups.get(bb as usize) else {
                    return self.fail(pc, "upvalue index out of range");
                };
                self.force_direct(b, &[a], false);
                let e = self
                    .take(
                        b,
                        pc,
                        &[a],
                        Mode::Stmt {
                            after: pc + 1,
                            fin: None,
                        },
                    )?
                    .remove(0);
                b.out.push(Stat::Assign(vec![Expr::Local(id)], vec![e]));
                Ok(Step::Next(pc + 1))
            }
            OpCode::SetTable => Ok(Step::Next(self.set_table(b, pc)?)),
            OpCode::SetList | OpCode::SetListO => Ok(Step::Next(self.set_list(b, pc)?)),
            OpCode::TailCall => {
                let call = self.build_call(b, pc, a, bb, true, false)?;
                let next = self.p.code.get(pc + 1).copied();
                if !next.is_some_and(|n| n.op() == Ok(OpCode::Return) && n.a() == a && n.b() == 0) {
                    return self.fail(pc, "TAILCALL is not followed by its RETURN");
                }
                b.out.push(Stat::Return(vec![call]));
                Ok(Step::Next(pc + 2))
            }
            OpCode::Return => self.ret(b, pc),
            OpCode::Close => Ok(Step::Next(pc + 1)),
            OpCode::Jmp => self.jump(b, pc, hi),
            OpCode::Eq | OpCode::Lt | OpCode::Le | OpCode::Test => match self.role(b, pc) {
                Role::Value => Ok(Step::Next(self.value_chain(b, pc)?)),
                Role::Control => self.control(b, pc, hi),
            },
            OpCode::TForPrep => self.generic_for(b, pc),
            OpCode::ForLoop | OpCode::TForLoop => self.fail(pc, "loop end outside a loop"),
        }
    }

    /// Whether a jump to `t` leaves the innermost loop: to its end, or to where a jump at its
    /// end goes, since a jump emitted right after a loop takes over the loop's pending breaks.
    fn leaves_loop(&self, t: usize) -> bool {
        self.loops.last().is_some_and(|l| {
            l.exit == t
                || self
                    .p
                    .code
                    .get(l.exit)
                    .is_some_and(|i| i.op() == Ok(OpCode::Jmp) && self.jump_target(l.exit) == t)
        })
    }

    fn ret(&mut self, b: &mut Blk, pc: usize) -> R<Step> {
        let i = self.ins(pc);
        let (a, bb) = (i.a(), i.b());
        let values = match bb {
            1 => {
                self.flush_all(b)?;
                Vec::new()
            }
            0 => {
                let nact = b.nact();
                if a < nact || ((a - nact) as usize) >= b.stack.len() {
                    return self.fail(pc, "RETURN values were not pushed");
                }
                let idx = (a - nact) as usize;
                self.flush(b, idx, pc)?;
                let ents = b.stack.split_off(0);
                let mut out = Vec::new();
                for e in ents {
                    match e.tag {
                        Tag::Val | Tag::Open => out.push(e.e),
                        Tag::Table(c) => out.push(self.cons_expr(&c, pc)?),
                        _ => return self.fail(pc, "RETURN of a partial value"),
                    }
                }
                out
            }
            n => {
                let regs: Vec<u32> = (a..a + n - 1).collect();
                if n == 2 {
                    self.force_direct(b, &regs, false);
                }
                self.take(
                    b,
                    pc,
                    &regs,
                    Mode::Stmt {
                        after: pc + 1,
                        fin: None,
                    },
                )?
            }
        };
        b.out.push(Stat::Return(values));
        Ok(Step::Next(pc + 1))
    }

    fn jump(&mut self, b: &mut Blk, pc: usize, hi: usize) -> R<Step> {
        let t = self.jump_target(pc);
        if t > pc {
            if self.leaves_loop(t) {
                self.flush_all(b)?;
                b.out.push(Stat::Break);
                return Ok(Step::Next(pc + 1));
            }
            return self.while_loop(b, pc, hi);
        }
        self.fail(pc, "backward jump outside a loop")
    }

    fn control(&mut self, b: &mut Blk, q0: usize, hi: usize) -> R<Step> {
        let fin = self.scan_chain(q0).map(|s| s.m).filter(|&m| m > q0 + 1);
        let nodes = self.collect_control(b, q0, Mode::Stmt { after: q0 + 2, fin })?;
        for n in (1..=nodes.len()).rev() {
            let tn = nodes[n - 1].test + 2;
            let red = reduce(self.exit_through_jump(&nodes[..n], tn));
            if red.len() != 1 {
                continue;
            }
            let node = &red[0];
            if let Some(rs) = self.loops.last().and_then(|l| l.repeat_start) {
                if node.f == rs && node.t == tn {
                    return Ok(Step::Until(node.atom.clone(), tn));
                }
                if node.t == rs && node.f == tn {
                    return Ok(Step::Until(Expr::not(node.atom.clone()), tn));
                }
            }
            // The false exit may lie past the block: jumps to an escape jump that ends it
            // were sent to its target.
            if node.t == tn && node.f >= tn {
                return self.if_stmt(b, node.atom.clone(), tn, node.f, hi);
            }
            if node.f == tn && node.t >= tn {
                return self.if_stmt(b, Expr::not(node.atom.clone()), tn, node.t, hi);
            }
        }
        self.fail(q0, "condition is not an if or a loop end")
    }

    /// The nodes of a loop condition ending at `tn` with the exits sent through a jump at `tn`
    /// (the next statement's first jump) put back to `tn`.
    fn exit_through_jump(&self, nodes: &[Node], tn: usize) -> Vec<Node> {
        let through = self
            .p
            .code
            .get(tn)
            .filter(|i| i.op() == Ok(OpCode::Jmp))
            .map(|_| self.jump_target(tn));
        nodes
            .iter()
            .map(|n| {
                let mut n = n.clone();
                if through == Some(n.t) {
                    n.t = tn;
                }
                if through == Some(n.f) {
                    n.f = tn;
                }
                n
            })
            .collect()
    }

    fn if_stmt(&mut self, b: &mut Blk, cond: Expr, then_start: usize, f: usize, hi: usize) -> R<Step> {
        let mut then_end = f;
        let mut els = None;
        if f > then_start && f <= hi && self.op(f - 1)? == OpCode::Jmp {
            let e = self.jump_target(f - 1);
            // After a `return` or a `break` a jump can only be the escape of an `else`.
            let after_exit = f - 1 > then_start
                && (self.p.code[f - 2].op() == Ok(OpCode::Return)
                    || (self.p.code[f - 2].op() == Ok(OpCode::Jmp) && !self.is_test_at(f - 3)));
            // An else part that ends past the block needs a jump inside the block that ends
            // it; without one the jump leaves the loop.
            let reaches = e <= hi
                || (f..=hi)
                    .any(|p| self.p.code.get(p).is_some_and(|i| i.op() == Ok(OpCode::Jmp)) && self.jump_target(p) == e);
            if e >= f && reaches && (!self.leaves_loop(e) || after_exit) {
                then_end = f - 1;
                els = Some((f, e));
            }
        }
        let mut tb = b.child();
        // A false exit past the block was sent past a jump that ends the if, a `break` too.
        self.thread = if f > hi { 2 } else { 1 };
        self.stopped = None;
        self.block(&mut tb, then_start, then_end)?;
        let mut arms = vec![(cond, tb.out)];
        let mut else_body = None;
        let mut next = self.stopped.take().unwrap_or(f);
        if let Some((fs, e)) = els {
            let mut eb = b.child();
            self.thread = if e > hi { 2 } else { 1 };
            self.stopped = None;
            self.block(&mut eb, fs, e)?;
            next = self.stopped.take().unwrap_or(e);
            let mut stats = eb.out;
            if stats.len() == 1 && matches!(stats[0], Stat::If(..)) {
                if let Some(Stat::If(more, last)) = stats.pop() {
                    arms.extend(more);
                    else_body = last;
                }
            } else {
                else_body = Some(stats);
            }
        }
        if next > hi {
            return self.fail(then_start, "an if runs past the end of its block");
        }
        b.out.push(Stat::If(arms, else_body));
        Ok(Step::Next(next))
    }

    fn while_loop(&mut self, b: &mut Blk, pc: usize, hi: usize) -> R<Step> {
        let c = self.jump_target(pc);
        if c < pc + 1 || c >= hi {
            return self.fail(pc, "jump forward is not a break or a while loop");
        }
        self.flush_all(b)?;
        let body_start = pc + 1;
        // `while true`: an unconditional jump back to the body.
        if self.op(c)? == OpCode::Jmp && self.jump_target(c) == body_start {
            return self.finish_while(b, Expr::True, body_start, c, c + 1);
        }
        let mut cb = b.child();
        let q = match self.run_segment(&mut cb, c, hi, 0, None)? {
            Seg::Test(q) => q,
            _ => return self.fail(c, "while condition not found"),
        };
        let nodes = self.collect_control(&mut cb, q, Mode::Value(None))?;
        for n in (1..=nodes.len()).rev() {
            let tn = nodes[n - 1].test + 2;
            let red = reduce(self.exit_through_jump(&nodes[..n], tn));
            if red.len() != 1 {
                continue;
            }
            let node = &red[0];
            let cond = if node.t == body_start && node.f == tn {
                node.atom.clone()
            } else if node.f == body_start && node.t == tn {
                Expr::not(node.atom.clone())
            } else {
                continue;
            };
            if !cb.out.is_empty() || tn > hi {
                return self.fail(c, "while condition declares locals");
            }
            return self.finish_while(b, cond, body_start, c, tn);
        }
        self.fail(c, "while condition does not jump back to its body")
    }

    fn finish_while(&mut self, b: &mut Blk, cond: Expr, body_start: usize, c: usize, exit: usize) -> R<Step> {
        self.loops.push(Loop {
            exit,
            repeat_start: None,
        });
        let mut bb = b.child();
        let r = self.block(&mut bb, body_start, c);
        self.loops.pop();
        r?;
        b.out.push(Stat::While(cond, bb.out));
        Ok(Step::Next(exit))
    }

    fn repeat(&mut self, b: &mut Blk, start: usize) -> R<Step> {
        let exit = self.repeat_ends[&start] + 1;
        self.loops.push(Loop {
            exit,
            repeat_start: Some(start),
        });
        let mut bb = b.child();
        let r = self.block(&mut bb, start, exit);
        self.loops.pop();
        let Some(cond) = r? else {
            return self.fail(start, "repeat body has no condition");
        };
        b.out.push(Stat::Repeat(bb.out, cond));
        Ok(Step::Next(exit))
    }

    /// `SUB A A A+2` of a numeric `for`, when it is one.
    fn numeric_for(&mut self, b: &mut Blk, pc: usize) -> R<Option<Step>> {
        let i = self.ins(pc);
        let a = i.a();
        if i.b() != a || i.c() != a + 2 || pc + 1 >= self.p.code.len() || self.op(pc + 1)? != OpCode::Jmp {
            return Ok(None);
        }
        let t = self.jump_target(pc + 1);
        if t >= self.p.code.len() || self.p.code[t].op() != Ok(OpCode::ForLoop) || self.p.code[t].a() != a {
            return Ok(None);
        }
        if self.jump_target(t) != pc + 2 {
            return Ok(None);
        }
        let nact = b.nact();
        if a < nact || (a - nact) as usize + 3 != b.stack.len() {
            return self.fail(pc, "for loop control values are not the pending values");
        }
        self.flush(b, (a - nact) as usize, pc)?;
        let ents = b.stack.split_off(0);
        let mut exprs = Vec::new();
        for e in ents {
            match e.tag {
                Tag::Val => exprs.push(e.e),
                _ => return self.fail(pc, "for loop control value is not a plain value"),
            }
        }
        let step = exprs.pop().unwrap();
        let limit = exprs.pop().unwrap();
        let start = exprs.pop().unwrap();
        let var = self.new_id(IdKind::Local);
        let h1 = self.new_id(IdKind::Hidden);
        let h2 = self.new_id(IdKind::Hidden);
        let mut bb = b.child();
        bb.locals.extend([var, h1, h2]);
        self.loops.push(Loop {
            exit: t + 1,
            repeat_start: None,
        });
        let r = self.block(&mut bb, pc + 2, t);
        self.loops.pop();
        r?;
        let step = match step {
            Expr::Num(1.0, _) => None,
            s => Some(s),
        };
        b.out.push(Stat::NumFor {
            var,
            start,
            limit,
            step,
            body: bb.out,
        });
        Ok(Some(Step::Next(self.skip_close(t + 1, a))))
    }

    fn skip_close(&self, pc: usize, a: u32) -> usize {
        match self.p.code.get(pc) {
            Some(i) if i.op() == Ok(OpCode::Close) && i.a() == a => pc + 1,
            _ => pc,
        }
    }

    fn generic_for(&mut self, b: &mut Blk, pc: usize) -> R<Step> {
        let a = self.ins(pc).a();
        let t = self.jump_target(pc);
        let ok = t + 1 < self.p.code.len()
            && self.p.code[t].op() == Ok(OpCode::TForLoop)
            && self.p.code[t].a() == a
            && self.p.code[t + 1].op() == Ok(OpCode::Jmp)
            && self.jump_target(t + 1) == pc + 1;
        if !ok {
            return self.fail(pc, "TFORPREP does not lead to its TFORLOOP");
        }
        let names = self.p.code[t].c() as usize + 1;
        let nact = b.nact();
        if a < nact || (a - nact) as usize >= b.stack.len() {
            return self.fail(pc, "for loop values were not pushed");
        }
        self.flush(b, (a - nact) as usize, pc)?;
        let ents = b.stack.split_off(0);
        let mut exprs = Vec::new();
        for e in ents {
            match e.tag {
                Tag::Val | Tag::Open | Tag::MultiHead(_) => exprs.push(e.e),
                Tag::MultiTail => {}
                _ => return self.fail(pc, "for loop value is not a plain value"),
            }
        }
        while exprs.len() > 1 && matches!(exprs.last(), Some(Expr::Nil)) {
            exprs.pop();
        }
        let h1 = self.new_id(IdKind::Hidden);
        let h2 = self.new_id(IdKind::Hidden);
        let vars: Vec<_> = (0..names).map(|_| self.new_id(IdKind::Local)).collect();
        let mut bb = b.child();
        bb.locals.extend([h1, h2]);
        bb.locals.extend(&vars);
        self.loops.push(Loop {
            exit: t + 2,
            repeat_start: None,
        });
        let r = self.block(&mut bb, pc + 1, t);
        self.loops.pop();
        r?;
        b.out.push(Stat::GenFor {
            vars,
            exprs,
            body: bb.out,
        });
        Ok(Step::Next(self.skip_close(t + 2, a)))
    }
}

#[allow(dead_code)]
const _: u32 = MAXSTACK;
