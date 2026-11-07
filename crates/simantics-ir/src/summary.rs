//! Effect summaries per tree, over the call graph: what a tree reads from and leaves in the
//! thread's temps, whether it can yield, which engine kinds and data it touches, and how much
//! of that is unknown because it reaches dynamic or unresolved calls.
//!
//! A tree is analysed in a program context: which tree each of its static calls runs depends
//! on the code owner's tree table, so the caller resolves calls and a tree may appear as
//! several units, one per context. Summaries are computed bottom-up over the call graph's
//! strongly connected components, iterating recursive ones to a fixpoint.

use std::collections::HashMap;

use plumb_resources::bhav::Bhav;

use crate::cfg::{Exit, Succ};
use crate::dataflow::{self, CallSummary, Flow, SlotSet};
use crate::ir::{Op, Tree};
use crate::semantics::{Effects, Engine, Push, World, effects};

/// A tree in its program context.
pub struct Unit<'a> {
    pub tree: &'a Tree,
    /// One per node, from [`crate::effects`] with the callee's parameter count.
    pub effects: &'a [Effects],
    /// One per node: for a static call, the unit it runs, or `None` when it doesn't resolve.
    pub callees: &'a [Option<usize>],
}

/// A set of engine kinds.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct EngineSet([u64; 5]);

const NAMED: [Engine; 20] = [
    Engine::Scheduler,
    Engine::Autonomy,
    Engine::Queue,
    Engine::Search,
    Engine::Rng,
    Engine::Geometry,
    Engine::Placement,
    Engine::Routing,
    Engine::Animation,
    Engine::Slots,
    Engine::Lifecycle,
    Engine::Audio,
    Engine::Render,
    Engine::Effects,
    Engine::Camera,
    Engine::Ui,
    Engine::Timers,
    Engine::Messages,
    Engine::Cheat,
    Engine::Lua,
];
const GENERIC: usize = 32;

impl EngineSet {
    fn bit(kind: Engine) -> usize {
        match kind {
            Engine::Generic(id) => GENERIC + id as usize,
            k => NAMED.iter().position(|&n| n == k).unwrap_or(0),
        }
    }

    fn kind(bit: usize) -> Engine {
        if bit >= GENERIC {
            Engine::Generic((bit - GENERIC) as u8)
        } else {
            NAMED[bit]
        }
    }

    pub fn insert(&mut self, kind: Engine) {
        let b = Self::bit(kind);
        self.0[b / 64] |= 1 << (b % 64);
    }

    pub fn contains(&self, kind: Engine) -> bool {
        let b = Self::bit(kind);
        self.0[b / 64] & 1 << (b % 64) != 0
    }

    pub fn len(&self) -> usize {
        self.0.iter().map(|w| w.count_ones() as usize).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|&w| w == 0)
    }

    pub fn iter(&self) -> impl Iterator<Item = Engine> + '_ {
        (0..GENERIC + 256)
            .filter(|&b| self.0[b / 64] & 1 << (b % 64) != 0)
            .map(Self::kind)
    }

    fn union(&mut self, o: &Self) {
        for (a, b) in self.0.iter_mut().zip(o.0) {
            *a |= b;
        }
    }
}

impl std::fmt::Debug for EngineSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

/// What running a tree does, as seen from its caller. Facts from reachable nodes only; exits
/// by the tree's own edges, without pruning calls whose callee never takes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// Temps, and the inherited stack object, read before being written on some path.
    pub reads: SlotSet,
    /// Temps written on every path that returns true; empty if none does.
    pub writes_on_true: SlotSet,
    /// Temps written on every path that returns false; empty if none does.
    pub writes_on_false: SlotSet,
    /// Temps written on some path.
    pub may_write: SlotSet,
    pub can_true: bool,
    pub can_false: bool,
    /// Some reachable node, or a resolved callee, can suspend the thread.
    pub yields: bool,
    /// Engine kinds of reachable nodes and resolved callees.
    pub engine: EngineSet,
    /// Reads or writes world data.
    pub data: bool,
    /// Reaches a frame whose tree isn't known statically (Run Functional Tree, Run Tree by
    /// Name, Lua, …).
    pub dynamic: bool,
    /// Reaches a dynamic frame that may yield: a tree found at run time (a functional, named,
    /// chosen action, interaction or routing failure tree) that doesn't run to completion at once.
    pub dynamic_yield: bool,
    /// Reaches a static call that doesn't resolve.
    pub unresolved: bool,
}

impl Summary {
    /// A tree nothing is known about.
    pub fn unknown() -> Self {
        Self {
            reads: SlotSet::all_temps() | SlotSet::stack_object(),
            writes_on_true: SlotSet::EMPTY,
            writes_on_false: SlotSet::EMPTY,
            may_write: SlotSet::all_temps(),
            can_true: true,
            can_false: true,
            yields: false,
            engine: EngineSet::default(),
            data: false,
            dynamic: false,
            dynamic_yield: false,
            unresolved: true,
        }
    }

    /// The bottom of the fixpoint for recursive units: writes start full and shrink, the rest
    /// grows.
    fn bottom() -> Self {
        Self {
            reads: SlotSet::EMPTY,
            writes_on_true: SlotSet::all_temps(),
            writes_on_false: SlotSet::all_temps(),
            may_write: SlotSet::EMPTY,
            can_true: false,
            can_false: false,
            yields: false,
            engine: EngineSet::default(),
            data: false,
            dynamic: false,
            dynamic_yield: false,
            unresolved: false,
        }
    }

    /// The other facts are lower bounds: more may happen through calls nothing is known about.
    pub fn is_complete(&self) -> bool {
        !self.dynamic && !self.unresolved
    }

    /// What a call to this tree does to the caller's slots.
    pub fn call(&self) -> CallSummary {
        let writes = self.writes_on_true & self.writes_on_false;
        CallSummary {
            reads: self.reads,
            writes,
            writes_on_true: self.writes_on_true - writes,
            may_write: self.may_write,
        }
    }

    /// Clears the vacuous writes of exits the tree never takes.
    fn settle(mut self) -> Self {
        if !self.can_true {
            self.writes_on_true = SlotSet::EMPTY;
        }
        if !self.can_false {
            self.writes_on_false = SlotSet::EMPTY;
        }
        self
    }
}

/// Summaries of `root` and every tree its static calls reach, by tree ID; `None` for a tree
/// `resolve` doesn't find. `resolve` gives the tree a call of an ID runs (through the code
/// owner's tree table), `args` its parameter count. `None` when more than `limit` trees are
/// reachable.
pub fn reachable(
    root: u16,
    resolve: &dyn Fn(u16) -> Option<Bhav>,
    args: &dyn Fn(u16) -> Option<u8>,
    limit: usize,
) -> Option<HashMap<u16, Option<Summary>>> {
    // The trees `root` reaches, callees after their first caller.
    let mut ids = vec![root];
    let mut at: HashMap<u16, usize> = HashMap::from([(root, 0)]);
    let mut trees: Vec<Option<(Tree, Vec<Effects>)>> = Vec::new();
    while trees.len() < ids.len() {
        if ids.len() > limit {
            return None;
        }
        let unit = resolve(ids[trees.len()]).map(|bhav| {
            let tree = Tree::from_bhav(&bhav);
            let fx: Vec<Effects> = tree
                .nodes
                .iter()
                .map(|n| {
                    let a = match n.op {
                        Op::Call { tree, .. } => args(tree),
                        _ => None,
                    };
                    effects(n, a)
                })
                .collect();
            for e in &fx {
                if let Push::Tree(c) = e.push
                    && !at.contains_key(&c)
                {
                    at.insert(c, ids.len());
                    ids.push(c);
                }
            }
            (tree, fx)
        });
        trees.push(unit);
    }
    let callees: Vec<Vec<Option<usize>>> = trees
        .iter()
        .map(|t| match t {
            Some((_, fx)) => fx
                .iter()
                .map(|e| match e.push {
                    Push::Tree(c) => at.get(&c).copied().filter(|&i| trees[i].is_some()),
                    _ => None,
                })
                .collect(),
            None => Vec::new(),
        })
        .collect();
    let units: Vec<Option<Unit>> = trees
        .iter()
        .zip(&callees)
        .map(|(t, callees)| t.as_ref().map(|(tree, effects)| Unit { tree, effects, callees }))
        .collect();
    let summaries = summarize(&units);
    Some(
        ids.iter()
            .zip(summaries)
            .zip(&trees)
            .map(|((&id, s), t)| (id, t.is_some().then_some(s)))
            .collect(),
    )
}

/// Summaries of every unit; `None` units are trees nothing is known about.
pub fn summarize(units: &[Option<Unit>]) -> Vec<Summary> {
    let n = units.len();
    let callees: Vec<Vec<usize>> = units
        .iter()
        .map(|u| {
            let Some(u) = u else { return Vec::new() };
            let mut cs: Vec<usize> = u.callees.iter().flatten().copied().filter(|&c| c < n).collect();
            cs.sort_unstable();
            cs.dedup();
            cs
        })
        .collect();
    let mut out: Vec<Option<Summary>> = vec![None; n];
    for scc in sccs(&callees) {
        let recursive = scc.len() > 1 || callees[scc[0]].contains(&scc[0]);
        for &u in &scc {
            out[u] = Some(match units[u] {
                Some(_) if recursive => Summary::bottom(),
                Some(_) => continue,
                None => Summary::unknown(),
            });
        }
        loop {
            let mut changed = false;
            for &u in &scc {
                let Some(unit) = &units[u] else { continue };
                let s = summarize_unit(unit, |c| out.get(c).and_then(Option::as_ref));
                if out[u].as_ref() != Some(&s) {
                    out[u] = Some(s);
                    changed = true;
                }
            }
            if !recursive || !changed {
                break;
            }
        }
        for &u in &scc {
            out[u] = out[u].take().map(Summary::settle);
        }
    }
    out.into_iter().map(|s| s.unwrap_or_else(Summary::unknown)).collect()
}

fn summarize_unit<'s>(unit: &Unit, summary: impl Fn(usize) -> Option<&'s Summary>) -> Summary {
    let callee = |i: usize| unit.callees.get(i).copied().flatten().and_then(&summary);
    let flow = Flow::new(unit.tree, unit.effects, |i| callee(i).map(Summary::call));
    let reach = flow.reachable();
    let mut s = Summary::bottom();
    s.writes_on_true = SlotSet::EMPTY;
    s.writes_on_false = SlotSet::EMPTY;
    for (i, (f, e)) in flow.nodes.iter().zip(unit.effects).enumerate() {
        if !reach[i] {
            continue;
        }
        s.may_write |= (f.defs | f.defs_on_true | f.may_defs) & SlotSet::all_temps();
        for t in [f.on_true, f.on_false] {
            match t {
                Some(Succ::Exit(Exit::True)) => s.can_true = true,
                Some(Succ::Exit(Exit::False)) => s.can_false = true,
                _ => {}
            }
        }
        // A pushed frame yields as its push says: a run mode of Run Tree by Name and a Lua
        // script finish at once, other dynamic pushes are unknown unless the node itself yields.
        match e.push {
            Push::Tree(_) => s.yields |= e.yields,
            push => match push.yields(e.yields, |_| None) {
                Some(y) => s.yields |= y,
                None => s.dynamic_yield = true,
            },
        }
        match e.world {
            World::Engine(k) => s.engine.insert(k),
            World::Data => s.data = true,
            World::Pure => {}
        }
        s.data |= !e.world_reads.is_empty() || !e.world_writes.is_empty();
        s.dynamic |= e.push.is_dynamic();
        if let Push::Tree(_) = e.push {
            match callee(i) {
                Some(c) => {
                    s.yields |= c.yields;
                    s.engine.union(&c.engine);
                    s.data |= c.data;
                    s.dynamic |= c.dynamic;
                    s.dynamic_yield |= c.dynamic_yield;
                    s.unresolved |= c.unresolved;
                }
                None => s.unresolved = true,
            }
        }
    }
    let temps = SlotSet::all_temps();
    s.reads = dataflow::liveness(&flow, SlotSet::EMPTY).entry() & (temps | SlotSet::stack_object());
    let assigned = dataflow::assigned(&flow);
    s.writes_on_true = assigned.at_true & temps;
    s.writes_on_false = assigned.at_false & temps;
    s
}

/// Each unit's results: the temps it writes on every path that returns true which a caller
/// in `units` reads after it returns true. A caller that returns right away passes its
/// callee's temps on to its own callers, so results are found together, to a fixpoint.
pub fn results(units: &[Option<Unit>], summaries: &[Summary]) -> Vec<SlotSet> {
    let n = units.len();
    let temps = SlotSet::all_temps();
    let mut out = vec![SlotSet::EMPTY; n];
    loop {
        let mut read = vec![SlotSet::EMPTY; n];
        for (u, unit) in units.iter().enumerate() {
            let Some(unit) = unit else { continue };
            let callee = |i: usize| unit.callees.get(i).copied().flatten().filter(|&c| c < n);
            let flow = Flow::new(unit.tree, unit.effects, |i| callee(i).map(|c| summaries[c].call()));
            let live = dataflow::liveness(&flow, out[u]);
            for (i, f) in flow.nodes.iter().enumerate() {
                let Some(c) = callee(i) else { continue };
                let after = match f.on_true {
                    Some(Succ::Node(m)) => live.live_in.get(m as usize).copied().unwrap_or_default(),
                    Some(Succ::Exit(Exit::True | Exit::False)) => live.at_exit,
                    _ => SlotSet::EMPTY,
                };
                read[c] |= after & temps;
            }
        }
        let next: Vec<SlotSet> = read.iter().zip(summaries).map(|(&r, s)| r & s.writes_on_true).collect();
        if next == out {
            return out;
        }
        out = next;
    }
}

/// Strongly connected components, callees before callers (Tarjan, iterative).
fn sccs(succ: &[Vec<usize>]) -> Vec<Vec<usize>> {
    const UNSEEN: usize = usize::MAX;
    let n = succ.len();
    let mut index = vec![UNSEEN; n];
    let mut low = vec![0; n];
    let mut on_stack = vec![false; n];
    let mut stack = Vec::new();
    let mut out = Vec::new();
    let mut next = 0;
    for root in 0..n {
        if index[root] != UNSEEN {
            continue;
        }
        // (node, next successor to visit)
        let mut call = vec![(root, 0)];
        index[root] = next;
        low[root] = next;
        next += 1;
        stack.push(root);
        on_stack[root] = true;
        while let Some(&mut (v, ref mut k)) = call.last_mut() {
            if let Some(&w) = succ[v].get(*k) {
                *k += 1;
                if index[w] == UNSEEN {
                    index[w] = next;
                    low[w] = next;
                    next += 1;
                    stack.push(w);
                    on_stack[w] = true;
                    call.push((w, 0));
                } else if on_stack[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            call.pop();
            if let Some(&(parent, _)) = call.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == index[v] {
                let mut scc = Vec::new();
                loop {
                    let w = stack.pop().expect("v is on the stack");
                    on_stack[w] = false;
                    scc.push(w);
                    if w == v {
                        break;
                    }
                }
                out.push(scc);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use simantics_asm::assemble;

    use super::*;
    use crate::semantics::{Slot, effects};

    /// Summaries of every block in `src`, with calls resolved by instance.
    fn summaries(src: &str) -> Vec<Summary> {
        let blocks = assemble(src).unwrap_or_else(|e| panic!("{e}"));
        let trees: Vec<Tree> = blocks.iter().map(|b| Tree::from_bhav(&b.bhav)).collect();
        let find = |op: u16| blocks.iter().position(|b| b.instance == op as u32);
        let fx: Vec<Vec<Effects>> = trees
            .iter()
            .map(|t| {
                t.nodes
                    .iter()
                    .map(|n| effects(n, find(n.opcode).map(|c| trees[c].args)))
                    .collect()
            })
            .collect();
        let callees: Vec<Vec<Option<usize>>> = trees
            .iter()
            .map(|t| {
                t.nodes
                    .iter()
                    .map(|n| (n.opcode >= 0x100).then(|| find(n.opcode)).flatten())
                    .collect()
            })
            .collect();
        let units: Vec<Option<Unit>> = (0..trees.len())
            .map(|i| {
                Some(Unit {
                    tree: &trees[i],
                    effects: &fx[i],
                    callees: &callees[i],
                })
            })
            .collect();
        summarize(&units)
    }

    fn temps(s: SlotSet) -> Vec<u16> {
        s.iter()
            .filter_map(|x| match x {
                Slot::Temp(i) => Some(i),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn results_and_inputs_go_through_calls() {
        let s = summaries(
            r#"
bhav 0x1001 "get" {
    stack.attr[0] > 0            else false
    temp[1] = stack.attr[0]
    temp[0] = temp[1]            -> true
}
bhav 0x1002 "use" {
    temp[2] = temp[3]
    call private 0x1001 ()       else false
    temp[4] = temp[0]            -> true
}
"#,
        );
        let get = &s[0];
        assert_eq!(temps(get.writes_on_true), [0, 1]);
        assert_eq!(temps(get.writes_on_false), [] as [u16; 0]);
        assert!(get.reads.contains(Slot::StackObject));
        assert!(get.data && get.is_complete() && get.can_false);
        // The caller passes on the callee's results on true, and its stack object read.
        let user = &s[1];
        assert_eq!(temps(user.writes_on_true), [0, 1, 2, 4]);
        assert_eq!(temps(user.writes_on_false), [2]);
        assert_eq!(temps(user.reads), [3]);
        assert!(user.reads.contains(Slot::StackObject));
        assert_eq!(temps(user.may_write), [0, 1, 2, 4]);
    }

    #[test]
    fn unresolved_calls_make_a_summary_incomplete() {
        let s = summaries(
            r#"
bhav 0x1001 "t" {
    temp[0] = 1
    call private 0x1005 ()       -> true
}
"#,
        );
        assert!(s[0].unresolved && !s[0].is_complete());
        // The unknown callee may read every temp, but temp 0 is written before it runs.
        assert_eq!(temps(s[0].reads), [1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(temps(s[0].writes_on_true), [0]);
    }

    #[test]
    fn recursion_reaches_a_fixpoint() {
        // Mutual recursion: each writes temp 0 before returning, and only `a` yields.
        let s = summaries(
            r#"
bhav 0x1001 "a" {
    temp[1] < 3                  else done
    call private 0x1002 ()       -> true
done:
    temp[0] = 1
    sleep [00 00]                -> true
}
bhav 0x1002 "b" {
    temp[1] += 1
    call private 0x1001 ()       -> true
}
"#,
        );
        for t in &s {
            assert!(t.yields && t.is_complete() && t.can_true && !t.can_false);
            assert_eq!(temps(t.reads), [1]);
            assert_eq!(t.engine, s[0].engine);
        }
        assert_eq!(temps(s[0].writes_on_true), [0]);
        assert_eq!(temps(s[1].writes_on_true), [0, 1]);
    }

    #[test]
    fn sccs_come_callees_first() {
        let succ = vec![vec![1], vec![2], vec![1, 3], vec![]];
        let order = sccs(&succ);
        assert_eq!(order.len(), 3);
        assert_eq!(order[0], [3]);
        let mut cycle = order[1].clone();
        cycle.sort();
        assert_eq!(cycle, [1, 2]);
        assert_eq!(order[2], [0]);
    }
}
