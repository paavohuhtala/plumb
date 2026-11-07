//! Data flow over a tree's slots (temps, params, locals, the stack object): liveness and
//! reaching definitions, over the edges a node can take.
//!
//! A write that happens only on the true exit (a search's result) kills along the true edge
//! only. Pushed frames share the thread's temps, so a call node also reads and writes what its
//! callee does; [`Flow::new`] takes that from a [`CallSummary`] per call, and assumes the worst
//! for calls without one.

use std::collections::HashMap;
use std::fmt;
use std::ops::{BitAnd, BitOr, BitOrAssign, Sub};

use simantics_asm::operands::ExprOp;

use crate::cfg::{Exit, Succ};
use crate::ir::Tree;
use crate::semantics::{Effects, FalseExit, Push, Slot, Write};

const TEMPS: usize = 8;
const STACK: usize = TEMPS;
const PARAMS: usize = STACK + 1;
const LOCALS: usize = PARAMS + 256;
const BITS: usize = LOCALS + 256;
const WORDS: usize = BITS.div_ceil(64);

/// A set of concrete slots: the 8 temps, the stack object, and params and locals below 256.
/// Indices beyond those raise a VM error when used, so they are left out.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SlotSet([u64; WORDS]);

impl SlotSet {
    pub const EMPTY: Self = Self([0; WORDS]);

    /// Temps by bit mask, bit n = temp n.
    pub fn temps(mask: u8) -> Self {
        let mut s = Self::EMPTY;
        s.0[0] = mask as u64;
        s
    }

    pub fn all_temps() -> Self {
        Self::temps(0xFF)
    }

    /// Every slot: the top of must-analyses.
    pub fn all() -> Self {
        let mut s = Self([!0; WORDS]);
        s.0[WORDS - 1] &= (1 << (BITS % 64)) - 1;
        s
    }

    pub fn stack_object() -> Self {
        let mut s = Self::EMPTY;
        s.set(STACK);
        s
    }

    fn bit(slot: Slot) -> Option<usize> {
        match slot {
            Slot::Temp(i) if (i as usize) < TEMPS => Some(i as usize),
            Slot::StackObject => Some(STACK),
            Slot::Param(i) if i < 256 => Some(PARAMS + i as usize),
            Slot::Local(i) if i < 256 => Some(LOCALS + i as usize),
            _ => None,
        }
    }

    fn slot(bit: usize) -> Slot {
        match bit {
            b if b < TEMPS => Slot::Temp(b as u16),
            STACK => Slot::StackObject,
            b if b < LOCALS => Slot::Param((b - PARAMS) as u16),
            b => Slot::Local((b - LOCALS) as u16),
        }
    }

    fn set(&mut self, bit: usize) {
        self.0[bit / 64] |= 1 << (bit % 64);
    }

    /// Adds a slot; a wildcard adds every slot of its kind the tree has.
    fn insert(&mut self, slot: Slot, tree: &Tree) {
        match slot {
            Slot::AnyTemp => *self |= Self::all_temps(),
            Slot::AnyParam => (0..tree.args as usize).for_each(|i| self.set(PARAMS + i)),
            Slot::AnyLocal => (0..tree.locals as usize).for_each(|i| self.set(LOCALS + i)),
            s => {
                if let Some(b) = Self::bit(s) {
                    self.set(b);
                }
            }
        }
    }

    pub fn contains(&self, slot: Slot) -> bool {
        Self::bit(slot).is_some_and(|b| self.0[b / 64] & 1 << (b % 64) != 0)
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|&w| w == 0)
    }

    pub fn iter(&self) -> impl Iterator<Item = Slot> + '_ {
        (0..BITS)
            .filter(|&b| self.0[b / 64] & 1 << (b % 64) != 0)
            .map(Self::slot)
    }

    /// The temps, bit n = temp n.
    pub fn temp_mask(&self) -> u8 {
        self.0[0] as u8
    }
}

impl BitOr for SlotSet {
    type Output = Self;
    fn bitor(mut self, o: Self) -> Self {
        self |= o;
        self
    }
}

impl BitOrAssign for SlotSet {
    fn bitor_assign(&mut self, o: Self) {
        for (a, b) in self.0.iter_mut().zip(o.0) {
            *a |= b;
        }
    }
}

impl BitAnd for SlotSet {
    type Output = Self;
    fn bitand(mut self, o: Self) -> Self {
        for (a, b) in self.0.iter_mut().zip(o.0) {
            *a &= b;
        }
        self
    }
}

impl Sub for SlotSet {
    type Output = Self;
    fn sub(mut self, o: Self) -> Self {
        for (a, b) in self.0.iter_mut().zip(o.0) {
            *a &= !b;
        }
        self
    }
}

impl fmt::Debug for SlotSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

/// What a pushed frame does to the caller's slots. It starts with a copy of the caller's stack
/// object and can't change the caller's, so only the temps are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallSummary {
    /// Temps, and the stack object, the callee may read before writing them.
    pub reads: SlotSet,
    /// Temps written on every path that returns.
    pub writes: SlotSet,
    /// Temps written on every path that returns true, besides `writes`.
    pub writes_on_true: SlotSet,
    /// Temps written on some paths.
    pub may_write: SlotSet,
}

impl CallSummary {
    /// A callee nothing is known about: it may read every temp and the stack object, and
    /// write every temp.
    pub fn unknown() -> Self {
        Self {
            reads: SlotSet::all_temps() | SlotSet::stack_object(),
            writes: SlotSet::EMPTY,
            writes_on_true: SlotSet::EMPTY,
            may_write: SlotSet::all_temps(),
        }
    }
}

/// One node's uses and definitions, and the edges it can take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeFlow {
    pub uses: SlotSet,
    /// Written whichever exit the node takes.
    pub defs: SlotSet,
    /// Written only when the node takes its true exit.
    pub defs_on_true: SlotSet,
    /// Possibly written.
    pub may_defs: SlotSet,
    /// `None` where the node never takes the edge: a dead false edge, or both edges of a node
    /// that always raises an error.
    pub on_true: Option<Succ>,
    pub on_false: Option<Succ>,
}

pub struct Flow {
    pub nodes: Vec<NodeFlow>,
}

impl Flow {
    /// `effects` has one entry per node; `callee` gives the summary of the frame a node pushes
    /// (by node index), if known.
    pub fn new(tree: &Tree, effects: &[Effects], callee: impl Fn(usize) -> Option<CallSummary>) -> Self {
        let nodes = tree
            .nodes
            .iter()
            .zip(effects)
            .enumerate()
            .map(|(i, (node, e))| {
                let mut f = NodeFlow {
                    uses: SlotSet::EMPTY,
                    defs: SlotSet::EMPTY,
                    defs_on_true: SlotSet::EMPTY,
                    may_defs: SlotSet::EMPTY,
                    on_true: Some(node.on_true.into()),
                    on_false: Some(node.on_false.into()),
                };
                for &s in &e.reads {
                    f.uses.insert(s, tree);
                }
                for &(s, w) in &e.writes {
                    let set = match (s, w) {
                        // A write to a slot picked at run time kills none of them.
                        (Slot::AnyTemp | Slot::AnyParam | Slot::AnyLocal, _) | (_, Write::May) => &mut f.may_defs,
                        (_, Write::Always) => &mut f.defs,
                        (_, Write::OnTrue) => &mut f.defs_on_true,
                    };
                    set.insert(s, tree);
                }
                if e.push != Push::None {
                    let c = callee(i).unwrap_or_else(CallSummary::unknown);
                    let stack = SlotSet::stack_object();
                    f.uses |= c.reads;
                    f.defs |= c.writes - stack;
                    f.defs_on_true |= c.writes_on_true - stack;
                    f.may_defs |= c.may_write - stack;
                }
                if e.error.is_some() {
                    f.on_true = None;
                    f.on_false = None;
                }
                match e.false_exit {
                    FalseExit::Never => f.on_false = None,
                    FalseExit::Always => f.on_true = None,
                    _ => {}
                }
                f
            })
            .collect();
        Self { nodes }
    }

    /// The nodes reachable from node 0.
    pub fn reachable(&self) -> Vec<bool> {
        let n = self.nodes.len();
        let mut seen = vec![false; n];
        let mut work = if n > 0 { vec![0] } else { Vec::new() };
        while let Some(i) = work.pop() {
            if std::mem::replace(&mut seen[i], true) {
                continue;
            }
            let f = &self.nodes[i];
            for t in [f.on_true, f.on_false] {
                if let Some(Succ::Node(m)) = t
                    && (m as usize) < n
                {
                    work.push(m as usize);
                }
            }
        }
        seen
    }
}

/// Slots live on entry to each node.
pub struct Liveness {
    pub live_in: Vec<SlotSet>,
    /// Live where the tree returns true or false; nothing is live at an error.
    pub at_exit: SlotSet,
}

impl Liveness {
    /// What the tree reads from its caller: params, temps and the inherited stack object it
    /// may read before writing them.
    pub fn entry(&self) -> SlotSet {
        self.live_in.first().copied().unwrap_or_default()
    }

    fn at(&self, t: Option<Succ>) -> SlotSet {
        match t {
            Some(Succ::Node(m)) => self.live_in.get(m as usize).copied().unwrap_or_default(),
            Some(Succ::Exit(Exit::True | Exit::False)) => self.at_exit,
            _ => SlotSet::EMPTY,
        }
    }

    /// Live right after node `n`, on any edge it takes. A definition of a slot outside this
    /// set is dead.
    pub fn live_out(&self, flow: &Flow, n: usize) -> SlotSet {
        let f = &flow.nodes[n];
        self.at(f.on_true) | self.at(f.on_false)
    }
}

/// Backward liveness. `at_exit` is what the caller may read after the tree returns: temps
/// are the thread's, so all of them unless the tree's results are known.
pub fn liveness(flow: &Flow, at_exit: SlotSet) -> Liveness {
    let mut l = Liveness {
        live_in: vec![SlotSet::EMPTY; flow.nodes.len()],
        at_exit,
    };
    let mut changed = true;
    while changed {
        changed = false;
        for (i, f) in flow.nodes.iter().enumerate().rev() {
            let after = (l.at(f.on_true) - f.defs_on_true) | l.at(f.on_false);
            let live = f.uses | (after - f.defs);
            if live != l.live_in[i] {
                l.live_in[i] = live;
                changed = true;
            }
        }
    }
    l
}

/// Slots written on every path from entry: to each node, and to each exit.
pub struct Assigned {
    /// [`SlotSet::all`] for unreachable nodes.
    pub assigned_in: Vec<SlotSet>,
    /// [`SlotSet::all`] when the tree never returns true.
    pub at_true: SlotSet,
    pub at_false: SlotSet,
}

/// Forward definite assignment: the slots every path from entry has written. Entry values
/// don't count, so a tree's results are what it assigns on every path to an exit.
pub fn assigned(flow: &Flow) -> Assigned {
    let n = flow.nodes.len();
    let mut a = Assigned {
        assigned_in: vec![SlotSet::all(); n],
        at_true: SlotSet::all(),
        at_false: SlotSet::all(),
    };
    if n == 0 {
        return a;
    }
    a.assigned_in[0] = SlotSet::EMPTY;
    let mut changed = true;
    while changed {
        changed = false;
        a.at_true = SlotSet::all();
        a.at_false = SlotSet::all();
        for i in 0..n {
            let f = &flow.nodes[i];
            let before = a.assigned_in[i];
            let after_false = before | f.defs;
            let after_true = after_false | f.defs_on_true;
            for (target, out) in [(f.on_true, after_true), (f.on_false, after_false)] {
                let slot = match target {
                    Some(Succ::Node(m)) if (m as usize) < n => &mut a.assigned_in[m as usize],
                    Some(Succ::Exit(Exit::True)) => &mut a.at_true,
                    Some(Succ::Exit(Exit::False)) => &mut a.at_false,
                    _ => continue,
                };
                let met = *slot & out;
                if let Some(Succ::Node(m)) = target
                    && met != *slot
                    && m != 0
                {
                    changed = true;
                }
                if !matches!(target, Some(Succ::Node(0))) {
                    *slot = met;
                }
            }
        }
    }
    a
}

/// Where a definition happens: on entry, as the caller's temps, params and stack object and
/// the zeroed locals, or at a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Site {
    Entry,
    Node(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Def {
    pub site: Site,
    pub slot: Slot,
    pub write: Write,
}

/// Definitions reaching each node's entry, and the true exit.
pub struct Reaching {
    pub defs: Vec<Def>,
    reach_in: Vec<Vec<u64>>,
    at_true: Vec<u64>,
}

impl Reaching {
    /// Definitions reaching node `n`; none if `n` is unreachable.
    pub fn at(&self, n: usize) -> impl Iterator<Item = &Def> + '_ {
        let set = &self.reach_in[n];
        self.defs
            .iter()
            .enumerate()
            .filter(|(d, _)| set[d / 64] & 1 << (d % 64) != 0)
            .map(|(_, def)| def)
    }

    /// Definitions of `slot` reaching node `n`.
    pub fn of(&self, n: usize, slot: Slot) -> impl Iterator<Item = &Def> + '_ {
        self.at(n).filter(move |d| d.slot == slot)
    }

    /// Definitions of `slot` reaching the true exit.
    pub fn at_true(&self, slot: Slot) -> impl Iterator<Item = &Def> + '_ {
        self.defs
            .iter()
            .enumerate()
            .filter(move |(d, def)| self.at_true[d / 64] & 1 << (d % 64) != 0 && def.slot == slot)
            .map(|(_, def)| def)
    }
}

/// Forward reaching definitions from node 0.
pub fn reaching(tree: &Tree, flow: &Flow) -> Reaching {
    let n = flow.nodes.len();
    let mut defs = Vec::new();
    let mut entry_slots = SlotSet::all_temps();
    entry_slots.insert(Slot::StackObject, tree);
    entry_slots.insert(Slot::AnyParam, tree);
    entry_slots.insert(Slot::AnyLocal, tree);
    for slot in entry_slots.iter() {
        defs.push(Def {
            site: Site::Entry,
            slot,
            write: Write::Always,
        });
    }
    let entry_count = defs.len();
    // Per node, its definitions' indices: on the true edge, and on the false edge.
    let mut gen_true = vec![Vec::new(); n];
    let mut gen_false = vec![Vec::new(); n];
    for (i, f) in flow.nodes.iter().enumerate() {
        for (set, write) in [
            (f.defs, Write::Always),
            (f.defs_on_true, Write::OnTrue),
            (f.may_defs, Write::May),
        ] {
            for slot in set.iter() {
                gen_true[i].push(defs.len());
                if write != Write::OnTrue {
                    gen_false[i].push(defs.len());
                }
                defs.push(Def {
                    site: Site::Node(i as u32),
                    slot,
                    write,
                });
            }
        }
    }
    let words = defs.len().div_ceil(64);
    let bits = |idx: &mut dyn Iterator<Item = usize>| {
        let mut v = vec![0u64; words];
        for d in idx {
            v[d / 64] |= 1 << (d % 64);
        }
        v
    };
    // Every definition of each slot, for kills.
    let of_slot = |set: SlotSet| bits(&mut (0..defs.len()).filter(|&d| set.contains(defs[d].slot)));
    let kill_true: Vec<Vec<u64>> = flow.nodes.iter().map(|f| of_slot(f.defs | f.defs_on_true)).collect();
    let kill_false: Vec<Vec<u64>> = flow.nodes.iter().map(|f| of_slot(f.defs)).collect();
    let gen_true: Vec<Vec<u64>> = gen_true.iter().map(|g| bits(&mut g.iter().copied())).collect();
    let gen_false: Vec<Vec<u64>> = gen_false.iter().map(|g| bits(&mut g.iter().copied())).collect();
    let entry = bits(&mut (0..entry_count));

    let mut reach_in = vec![vec![0u64; words]; n];
    let mut reached = vec![false; n];
    if n > 0 {
        reach_in[0] = entry;
        reached[0] = true;
    }
    let mut changed = true;
    while changed {
        changed = false;
        for i in 0..n {
            if !reached[i] {
                continue;
            }
            let f = &flow.nodes[i];
            for (target, kill, gen_) in [
                (f.on_true, &kill_true[i], &gen_true[i]),
                (f.on_false, &kill_false[i], &gen_false[i]),
            ] {
                let Some(Succ::Node(m)) = target else { continue };
                let m = m as usize;
                if m >= n {
                    continue;
                }
                let mut grew = !reached[m];
                reached[m] = true;
                for w in 0..words {
                    let out = gen_[w] | (reach_in[i][w] & !kill[w]);
                    let merged = reach_in[m][w] | out;
                    grew |= merged != reach_in[m][w];
                    reach_in[m][w] = merged;
                }
                changed |= grew;
            }
        }
    }
    let mut at_true = vec![0u64; words];
    for i in (0..n).filter(|&i| reached[i]) {
        let f = &flow.nodes[i];
        for (target, kill, gen_) in [
            (f.on_true, &kill_true[i], &gen_true[i]),
            (f.on_false, &kill_false[i], &gen_false[i]),
        ] {
            if target == Some(Succ::Exit(Exit::True)) {
                for w in 0..words {
                    at_true[w] |= gen_[w] | (reach_in[i][w] & !kill[w]);
                }
            }
        }
    }
    Reaching {
        defs,
        reach_in,
        at_true,
    }
}

/// Def–use webs of the slots `keep` selects. Every use joins the definitions that reach it,
/// and a node that reads and writes a slot (`x += 1`) joins its read and its write, so each
/// web is one variable.
#[derive(Debug, Clone, Default)]
pub struct Webs {
    /// The web of each kept slot a reachable node reads or writes.
    pub at: HashMap<(u32, Slot), usize>,
    /// Per web: whether a value from entry (the caller's, or a local's zero) reaches a use.
    pub entry: Vec<bool>,
    /// Per web: its lowest defining node.
    pub first: Vec<Option<u32>>,
}

impl Webs {
    /// The node number [`Webs::at`] gives the true exit, which reads the slots
    /// [`webs_reading`] names.
    pub const EXIT: u32 = u32::MAX;
}

pub fn webs(tree: &Tree, flow: &Flow, keep: impl Fn(Slot) -> bool) -> Webs {
    webs_reading(tree, flow, keep, SlotSet::EMPTY)
}

/// [`webs`], with the true exit reading `at_true`, as callers read a function's results: the
/// definitions that reach it join one web.
pub fn webs_reading(tree: &Tree, flow: &Flow, keep: impl Fn(Slot) -> bool, at_true: SlotSet) -> Webs {
    if tree.nodes.is_empty() {
        return Webs::default();
    }
    let reach = reaching(tree, flow);
    let reachable = flow.reachable();
    let index: HashMap<Def, usize> = reach.defs.iter().enumerate().map(|(i, d)| (*d, i)).collect();
    let mut parent: Vec<usize> = (0..reach.defs.len()).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let union = |p: &mut Vec<usize>, a: usize, b: usize| {
        let (a, b) = (find(p, a), find(p, b));
        p[a] = b;
    };
    // A use's web, by one of the definitions reaching it.
    let mut uses: HashMap<(u32, Slot), usize> = HashMap::new();
    for n in (0..tree.nodes.len()).filter(|&n| reachable[n]) {
        for slot in flow.nodes[n].uses.iter().filter(|&s| keep(s)) {
            let defs: Vec<usize> = reach.of(n, slot).map(|d| index[d]).collect();
            for w in defs.windows(2) {
                union(&mut parent, w[0], w[1]);
            }
            if let Some(&d) = defs.first() {
                uses.insert((n as u32, slot), d);
            }
        }
    }
    let mut exit_entry: HashMap<Slot, bool> = HashMap::new();
    for slot in at_true.iter().filter(|&s| keep(s)) {
        let defs: Vec<usize> = reach.at_true(slot).map(|d| index[d]).collect();
        for w in defs.windows(2) {
            union(&mut parent, w[0], w[1]);
        }
        if let Some(&d) = defs.first() {
            uses.insert((Webs::EXIT, slot), d);
            exit_entry.insert(slot, reach.at_true(slot).any(|d| d.site == Site::Entry));
        }
    }
    let mut at_def: Vec<((u32, Slot), usize)> = Vec::new();
    for (i, d) in reach.defs.iter().enumerate() {
        if let Site::Node(n) = d.site
            && keep(d.slot)
            && reachable[n as usize]
        {
            if let Some(&u) = uses.get(&(n, d.slot)) {
                union(&mut parent, i, u);
            }
            at_def.push(((n, d.slot), i));
        }
    }
    // Dense web numbers, in order of first definition.
    let mut number: HashMap<usize, usize> = HashMap::new();
    let mut w = Webs::default();
    let mut web_of = |p: &mut Vec<usize>, d: usize, w: &mut Webs| {
        let root = find(p, d);
        *number.entry(root).or_insert_with(|| {
            w.entry.push(false);
            w.first.push(None);
            w.entry.len() - 1
        })
    };
    for (i, d) in reach.defs.iter().enumerate() {
        if !keep(d.slot) {
            continue;
        }
        let k = web_of(&mut parent, i, &mut w);
        match d.site {
            Site::Entry => {}
            Site::Node(n) => w.first[k] = Some(w.first[k].map_or(n, |f| f.min(n))),
        }
    }
    for (&at, &d) in &uses {
        let k = web_of(&mut parent, d, &mut w);
        w.at.insert(at, k);
        // A use the entry value reaches.
        let entry = match at.0 {
            Webs::EXIT => exit_entry[&at.1],
            n => reach.of(n as usize, at.1).any(|d| d.site == Site::Entry),
        };
        w.entry[k] |= entry;
    }
    for (at, d) in at_def {
        let k = web_of(&mut parent, d, &mut w);
        w.at.entry(at).or_insert(k);
    }
    w
}

/// Stores nothing can observe: `local[k] = v` nodes whose local nothing reads again, where `v`
/// is a literal, an in-range temp, param or local, or the stack object, so reading it raises no
/// error. Locals
/// belong to the frame, so leaving such a node out changes nothing but the node count. Reads by
/// dead stores don't count, so a chain of them is dead as a whole.
pub fn dead_stores(tree: &Tree, flow: &Flow) -> Vec<bool> {
    let mut dead = vec![false; tree.nodes.len()];
    let mut flow = Flow {
        nodes: flow.nodes.clone(),
    };
    loop {
        let found = dead_once(tree, &flow);
        if found == dead {
            return dead;
        }
        for (i, &d) in found.iter().enumerate() {
            if d {
                flow.nodes[i].uses = SlotSet::EMPTY;
            }
        }
        dead = found;
    }
}

fn dead_once(tree: &Tree, flow: &Flow) -> Vec<bool> {
    use simantics_asm::owner::{LITERAL, LOCAL, PARAM, STACK_ID, TEMP};
    let live = liveness(flow, SlotSet::EMPTY);
    let reachable = flow.reachable();
    tree.nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let crate::ir::Op::Expr(e) = n.op else { return false };
            let safe = match e.rhs.owner {
                LITERAL => true,
                TEMP => e.rhs.value < 8,
                PARAM => e.rhs.value < u16::from(tree.args),
                LOCAL => e.rhs.value < u16::from(tree.locals),
                STACK_ID => true,
                _ => false,
            };
            reachable[i]
                && e.op == ExprOp::Assign
                && e.lhs.owner == LOCAL
                && e.lhs.value < u16::from(tree.locals)
                && safe
                && !live.live_out(flow, i).contains(Slot::Local(e.lhs.value))
        })
        .collect()
}

/// Copies into a local whose reads can take the value from where it came instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    /// The `local[l] = x` nodes, which between them are every write of the local its reads see.
    pub nodes: Vec<u32>,
    pub local: u16,
    pub from: simantics_asm::owner::DataRef,
    /// The Expression nodes reading the local as an operand.
    pub uses: Vec<u32>,
}

/// Copies `local[l] = x`, with `x` an in-range param or the stack object, grouped so that each
/// read of the local in the group sees only the group's copies, every read is an Expression
/// operand, and no path from a copy to a read writes `x` first. Each read can take `x` instead,
/// after which nothing reads the copies.
pub fn copies(tree: &Tree, flow: &Flow) -> Vec<Copy> {
    use crate::ir::Op;
    use simantics_asm::owner::{DataRef, LOCAL, PARAM, STACK_ID};
    let n = tree.nodes.len();
    let reach = reaching(tree, flow);
    let reachable = flow.reachable();
    // The copy at a node: its local and where its value comes from.
    let copy = |d: usize| -> Option<(u16, DataRef, Slot)> {
        let Op::Expr(e) = tree.nodes[d].op else { return None };
        if !reachable[d] || e.op != ExprOp::Assign || e.lhs.owner != LOCAL || e.lhs.value >= u16::from(tree.locals) {
            return None;
        }
        let from = match e.rhs.owner {
            PARAM if e.rhs.value < u16::from(tree.args) => Slot::Param(e.rhs.value),
            STACK_ID => Slot::StackObject,
            _ => return None,
        };
        Some((e.lhs.value, e.rhs, from))
    };
    let succ = |m: usize| {
        let f = &flow.nodes[m];
        [f.on_true, f.on_false].into_iter().filter_map(move |t| match t {
            Some(crate::cfg::Succ::Node(k)) if (k as usize) < n => Some(k as usize),
            _ => None,
        })
    };
    let mut done = vec![false; n];
    let mut out = Vec::new();
    for d in 0..n {
        if done[d] {
            continue;
        }
        let Some((l, rhs, x)) = copy(d) else { continue };
        let r = DataRef::new(LOCAL, l);
        // Grow the group: the copies the group's reads see, until it is closed.
        let mut group = vec![d];
        let mut uses: Vec<usize> = Vec::new();
        let mut ok = true;
        let mut changed = true;
        while ok && changed {
            changed = false;
            for u in (0..n).filter(|&u| reachable[u] && flow.nodes[u].uses.contains(Slot::Local(l))) {
                let sites: Vec<Site> = reach.of(u, Slot::Local(l)).map(|x| x.site).collect();
                if !sites
                    .iter()
                    .any(|s| matches!(s, Site::Node(k) if group.contains(&(*k as usize))))
                {
                    continue;
                }
                let operand = match tree.nodes[u].op {
                    // Comparisons read both sides; the rest write the left one.
                    Op::Expr(e)
                        if matches!(
                            e.op,
                            ExprOp::Gt
                                | ExprOp::Lt
                                | ExprOp::Eq
                                | ExprOp::HasFlag
                                | ExprOp::Ge
                                | ExprOp::Le
                                | ExprOp::Ne
                        ) =>
                    {
                        e.lhs == r || e.rhs == r
                    }
                    // `local[l] = local[l]` included: it can copy `x` as well.
                    Op::Expr(e) => e.op != ExprOp::Wide && e.rhs == r && (e.lhs != r || e.op == ExprOp::Assign),
                    _ => false,
                };
                if !operand {
                    ok = false;
                    break;
                }
                for s in sites {
                    match s {
                        Site::Node(k) if group.contains(&(k as usize)) => {}
                        Site::Node(k) if copy(k as usize).is_some_and(|(cl, crhs, _)| cl == l && crhs == rhs) => {
                            group.push(k as usize);
                            changed = true;
                        }
                        _ => ok = false,
                    }
                }
                if !uses.contains(&u) {
                    uses.push(u);
                }
            }
        }
        for &k in &group {
            done[k] = true;
        }
        if !ok || uses.is_empty() {
            continue;
        }
        // No path from a copy to a read writes `x` first; another copy starts afresh.
        let kills = |m: usize| {
            let f = &flow.nodes[m];
            (f.defs | f.defs_on_true | f.may_defs).contains(x)
        };
        'copies: for &c in &group {
            let mut seen = vec![[false; 2]; n];
            let mut work: Vec<(usize, bool)> = succ(c).map(|m| (m, false)).collect();
            while let Some((m, written)) = work.pop() {
                if group.contains(&m) || std::mem::replace(&mut seen[m][usize::from(written)], true) {
                    continue;
                }
                if written && uses.contains(&m) {
                    ok = false;
                    break 'copies;
                }
                let after = written || kills(m);
                work.extend(succ(m).map(|k| (k, after)));
            }
        }
        if ok {
            group.sort_unstable();
            uses.sort_unstable();
            out.push(Copy {
                nodes: group.into_iter().map(|k| k as u32).collect(),
                local: l,
                from: rhs,
                uses: uses.into_iter().map(|u| u as u32).collect(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use simantics_asm::assemble;

    use super::*;
    use crate::semantics::effects;

    fn flow(src: &str) -> (Tree, Flow) {
        let bhav = &assemble(src).unwrap_or_else(|e| panic!("{e}"))[0].bhav;
        let tree = Tree::from_bhav(bhav);
        let fx: Vec<_> = tree.nodes.iter().map(|n| effects(n, Some(0))).collect();
        let flow = Flow::new(&tree, &fx, |_| None);
        (tree, flow)
    }

    #[test]
    fn entry_liveness_is_the_trees_inputs() {
        let (_, f) = flow(
            r#"
bhav 0x1000 "t" {
    args 2
    locals 1
    temp[1] = temp[0]
    local[0] = param[1]
    local[0] += temp[1]          -> true
}
"#,
        );
        let l = liveness(&f, SlotSet::EMPTY);
        assert_eq!(l.entry().iter().collect::<Vec<_>>(), [Slot::Temp(0), Slot::Param(1)]);
        // The sum is never read.
        assert!(!l.live_out(&f, 2).contains(Slot::Local(0)));
        // With every temp live at the return, temp 1 stays live after the copy.
        let l = liveness(&f, SlotSet::all_temps());
        assert!(l.live_out(&f, 0).contains(Slot::Temp(1)));
    }

    #[test]
    fn dead_false_edges_carry_nothing() {
        let (tree, f) = flow(
            r#"
bhav 0x1000 "t" {
    locals 1
    local[0] = 1                 else after
    local[0] > 0                 -> true else false
after:
    temp[0] = 5                  -> true
}
"#,
        );
        assert_eq!(f.nodes[0].on_false, None);
        // `after` is only reachable through the assignment's dead false edge.
        assert_eq!(reaching(&tree, &f).at(2).count(), 0);
        assert!(!liveness(&f, SlotSet::EMPTY).live_out(&f, 0).contains(Slot::Temp(0)));
    }

    #[test]
    fn true_only_writes_kill_on_the_true_edge() {
        // set_to_next moves the stack object only when it finds one; on the false edge the
        // inherited stack object still reaches the read.
        let (tree, f) = flow(
            r#"
bhav 0x1000 "t" {
    set_to_next(search: object)  -> found else none
found:
    stack.attr[0] = 1            -> true
none:
    stack.attr[1] = 1            -> true
}
"#,
        );
        assert_eq!(f.nodes[0].defs_on_true.iter().collect::<Vec<_>>(), [Slot::StackObject]);
        let r = reaching(&tree, &f);
        let sites = |n| r.of(n, Slot::StackObject).map(|d| d.site).collect::<Vec<_>>();
        assert_eq!(sites(1), [Site::Node(0)]);
        assert_eq!(sites(2), [Site::Entry]);
        // The search reads the inherited stack object, so it is live on entry either way.
        assert!(liveness(&f, SlotSet::EMPTY).entry().contains(Slot::StackObject));
    }

    #[test]
    fn calls_read_and_write_temps_by_summary() {
        let src = r#"
bhav 0x1000 "t" {
    temp[0] = 1
    call global 0x0123 ()
    temp[1] = temp[0]            -> true
}
"#;
        let bhav = &assemble(src).unwrap()[0].bhav;
        let tree = Tree::from_bhav(bhav);
        let fx: Vec<_> = tree.nodes.iter().map(|n| effects(n, Some(0))).collect();
        // Unknown callee: temp 0 may be read by it and may be rewritten, so the first write
        // is live and both definitions reach node 2.
        let f = Flow::new(&tree, &fx, |_| None);
        assert!(liveness(&f, SlotSet::EMPTY).live_out(&f, 0).contains(Slot::Temp(0)));
        let r = reaching(&tree, &f);
        assert_eq!(r.of(2, Slot::Temp(0)).count(), 2);
        // A callee that always writes temp 0 and reads nothing: the first write is dead.
        let summary = CallSummary {
            reads: SlotSet::EMPTY,
            writes: SlotSet::temps(1),
            writes_on_true: SlotSet::EMPTY,
            may_write: SlotSet::EMPTY,
        };
        let f = Flow::new(&tree, &fx, |_| Some(summary));
        assert!(!liveness(&f, SlotSet::EMPTY).live_out(&f, 0).contains(Slot::Temp(0)));
        let r = reaching(&tree, &f);
        assert_eq!(
            r.of(2, Slot::Temp(0)).map(|d| d.site).collect::<Vec<_>>(),
            [Site::Node(1)]
        );
    }

    #[test]
    fn loops_reach_a_fixpoint() {
        let (tree, f) = flow(
            r#"
bhav 0x1000 "t" {
    locals 1
top:
    ++local[0] < 5               -> top else false
}
"#,
        );
        // The counter starts at 0 on entry and is redefined by the loop itself.
        let r = reaching(&tree, &f);
        let mut sites: Vec<_> = r.of(0, Slot::Local(0)).map(|d| d.site).collect();
        sites.sort_by_key(|s| matches!(s, Site::Node(_)));
        assert_eq!(sites, [Site::Entry, Site::Node(0)]);
        assert!(liveness(&f, SlotSet::EMPTY).entry().contains(Slot::Local(0)));
    }
}
