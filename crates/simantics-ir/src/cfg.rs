//! Control flow over a tree's nodes: successors with live edges, dominators, natural loops and
//! reducibility.

use plumb_resources::bhav::Target;

use crate::ir::Tree;
use crate::semantics::{Effects, FalseExit};

/// How a frame ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Exit {
    True,
    False,
    /// The Error exit, which raises error 1100.
    Error,
    /// A target that names no node, which raises 1100 or 1104.
    Invalid,
}

/// A branch target: a node or an exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Succ {
    Node(u32),
    Exit(Exit),
}

impl From<Target> for Succ {
    fn from(t: Target) -> Self {
        match t {
            Target::Node(i) => Self::Node(i as u32),
            Target::True => Self::Exit(Exit::True),
            Target::False => Self::Exit(Exit::False),
            Target::Error => Self::Exit(Exit::Error),
            Target::Invalid(_) => Self::Exit(Exit::Invalid),
        }
    }
}

pub struct Graph {
    /// Distinct successors per node, true edge first.
    pub succ: Vec<Vec<Succ>>,
}

impl Graph {
    /// Every stored edge.
    pub fn structural(tree: &Tree) -> Self {
        Self::build(tree, |_| (true, true))
    }

    /// Edges a node can take: no false edge where the node never takes it, no true edge where
    /// it always takes the false one. `effects` has one entry per node.
    pub fn live(tree: &Tree, effects: &[Effects]) -> Self {
        Self::build(tree, |i| match effects[i].false_exit {
            FalseExit::Never => (true, false),
            FalseExit::Always => (false, true),
            _ => (true, true),
        })
    }

    fn build(tree: &Tree, keep: impl Fn(usize) -> (bool, bool)) -> Self {
        let succ = tree
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let (t, f) = keep(i);
                let mut s = Vec::with_capacity(2);
                if t {
                    s.push(Succ::from(n.on_true));
                }
                let false_ = Succ::from(n.on_false);
                if f && !s.contains(&false_) {
                    s.push(false_);
                }
                s
            })
            .collect();
        Self { succ }
    }
}

pub struct Dom {
    /// Nodes in reverse postorder (reachable only).
    pub order: Vec<u32>,
    /// Position in `order`, `usize::MAX` if unreachable.
    pub rpo: Vec<usize>,
    pub idom: Vec<u32>,
    /// Predecessors among reachable nodes.
    pub preds: Vec<Vec<u32>>,
}

impl Dom {
    pub fn reachable(&self, n: u32) -> bool {
        self.rpo[n as usize] != usize::MAX
    }

    pub fn dominates(&self, a: u32, mut b: u32) -> bool {
        loop {
            if a == b {
                return true;
            }
            let up = self.idom[b as usize];
            if up == b {
                return false;
            }
            b = up;
        }
    }

    /// Edge u→v is a back edge (v dominates u).
    pub fn is_back(&self, u: u32, v: u32) -> bool {
        self.dominates(v, u)
    }

    /// Edge u→v is retreating in the DFS order.
    pub fn is_retreating(&self, u: u32, v: u32) -> bool {
        self.rpo[v as usize] <= self.rpo[u as usize]
    }
}

/// How deeply structured code for `g` would nest, without structuring it: the most branches
/// enclosing a node, where a branch (a node with two node successors) encloses the nodes it
/// dominates that don't post-dominate it. Exit edges are left out of post-dominance, so an early
/// return doesn't enclose the rest. Counting stops past `limit`, which keeps the work to
/// O(nodes × limit) and is what the result is then.
pub fn nesting(g: &Graph, entry: u32, limit: usize) -> usize {
    let n = g.succ.len();
    if n == 0 {
        return 0;
    }
    let dom = dominators(g, entry);
    // Post-dominators: dominators of the reversed graph from a virtual exit joined to every
    // node without node successors.
    let exit = n as u32;
    let mut rev = vec![Vec::new(); n + 1];
    for (u, succ) in g.succ.iter().enumerate() {
        let mut sink = true;
        for s in succ {
            if let Succ::Node(v) = *s
                && (v as usize) < n
            {
                rev[v as usize].push(Succ::Node(u as u32));
                sink = false;
            }
        }
        if sink {
            rev[n].push(Succ::Node(u as u32));
        }
    }
    let pdom = dominators(&Graph { succ: rev }, exit);
    // Pre- and postorder numbers of the post-dominator tree, so `a` post-dominates `b` is two
    // comparisons.
    let mut children = vec![Vec::new(); n + 1];
    for &v in &pdom.order {
        let p = pdom.idom[v as usize];
        if p != v {
            children[p as usize].push(v);
        }
    }
    let (mut pre, mut post) = (vec![usize::MAX; n + 1], vec![0; n + 1]);
    let mut clock = 0;
    let mut stack = vec![(exit, 0usize)];
    pre[n] = clock;
    while let Some(&mut (v, ref mut i)) = stack.last_mut() {
        if let Some(&c) = children[v as usize].get(*i) {
            *i += 1;
            clock += 1;
            pre[c as usize] = clock;
            stack.push((c, 0));
        } else {
            clock += 1;
            post[v as usize] = clock;
            stack.pop();
        }
    }
    let post_dominates = |a: u32, b: u32| {
        let (a, b) = (a as usize, b as usize);
        pre[a] != usize::MAX && pre[b] != usize::MAX && pre[a] <= pre[b] && post[b] <= post[a]
    };
    let branch = |v: u32| g.succ[v as usize].iter().filter(|s| matches!(s, Succ::Node(_))).count() > 1;
    // Per node, its enclosing branches as a shared stack: (branch, enclosing it, depth).
    const NONE: usize = usize::MAX;
    let mut arena: Vec<(u32, usize, usize)> = Vec::new();
    let mut enclosing = vec![NONE; n];
    let mut deepest = 0;
    for &v in dom.order.iter().skip(1) {
        let d = dom.idom[v as usize];
        let mut s = enclosing[d as usize];
        while s != NONE && post_dominates(v, arena[s].0) {
            s = arena[s].1;
        }
        if branch(d) && !post_dominates(v, d) {
            let depth = if s == NONE { 1 } else { arena[s].2 + 1 };
            arena.push((d, s, depth));
            s = arena.len() - 1;
            deepest = deepest.max(depth);
            if deepest > limit {
                return deepest;
            }
        }
        enclosing[v as usize] = s;
    }
    deepest
}

/// Dominators by Cooper, Harvey and Kennedy's iterative algorithm.
pub fn dominators(g: &Graph, entry: u32) -> Dom {
    let n = g.succ.len();
    let mut rpo = vec![usize::MAX; n];
    let mut post = Vec::with_capacity(n);
    // Iterative DFS for postorder.
    let mut visited = vec![false; n];
    let mut stack: Vec<(u32, usize)> = vec![(entry, 0)];
    visited[entry as usize] = true;
    while let Some(&mut (x, ref mut i)) = stack.last_mut() {
        let succ = &g.succ[x as usize];
        if *i < succ.len() {
            let t = succ[*i];
            *i += 1;
            if let Succ::Node(y) = t
                && !visited[y as usize]
            {
                visited[y as usize] = true;
                stack.push((y, 0));
            }
        } else {
            post.push(x);
            stack.pop();
        }
    }
    let order: Vec<u32> = post.into_iter().rev().collect();
    for (i, &x) in order.iter().enumerate() {
        rpo[x as usize] = i;
    }
    let mut preds = vec![Vec::new(); n];
    for &x in &order {
        for t in &g.succ[x as usize] {
            if let Succ::Node(y) = *t {
                preds[y as usize].push(x);
            }
        }
    }
    const UNDEF: u32 = u32::MAX;
    let mut idom = vec![UNDEF; n];
    idom[entry as usize] = entry;
    let mut changed = true;
    while changed {
        changed = false;
        for &b in order.iter().skip(1) {
            let mut new = UNDEF;
            for &p in &preds[b as usize] {
                if idom[p as usize] == UNDEF {
                    continue;
                }
                new = if new == UNDEF {
                    p
                } else {
                    let (mut a, mut c) = (p, new);
                    while a != c {
                        while rpo[a as usize] > rpo[c as usize] {
                            a = idom[a as usize];
                        }
                        while rpo[c as usize] > rpo[a as usize] {
                            c = idom[c as usize];
                        }
                    }
                    a
                };
            }
            if new != UNDEF && idom[b as usize] != new {
                idom[b as usize] = new;
                changed = true;
            }
        }
    }
    for (i, d) in idom.iter_mut().enumerate() {
        if *d == UNDEF {
            *d = i as u32;
        }
    }
    Dom {
        order,
        rpo,
        idom,
        preds,
    }
}

#[derive(Debug, Clone)]
pub struct Loop {
    pub header: u32,
    pub body: Vec<u32>,
    /// Distinct exit targets that are nodes.
    pub node_exits: usize,
    /// Distinct exit targets including return/error exits.
    pub all_exits: usize,
    /// Nesting depth, 1 = outermost.
    pub depth: usize,
}

pub struct LoopInfo {
    pub irreducible: bool,
    pub loops: Vec<Loop>,
}

/// Natural loops, one per header with its back edges merged.
pub fn loops(g: &Graph, dom: &Dom) -> LoopInfo {
    let n = g.succ.len();
    let mut irreducible = false;
    let mut back: std::collections::BTreeMap<u32, Vec<u32>> = Default::default();
    for &u in &dom.order {
        for t in &g.succ[u as usize] {
            if let Succ::Node(v) = *t
                && dom.is_retreating(u, v)
            {
                if dom.is_back(u, v) {
                    back.entry(v).or_default().push(u);
                } else {
                    irreducible = true;
                }
            }
        }
    }
    let mut loops = Vec::new();
    let mut in_body = vec![false; n];
    for (&h, sources) in &back {
        let mut body = vec![h];
        in_body[h as usize] = true;
        let mut work: Vec<u32> = Vec::new();
        for &s in sources {
            if !in_body[s as usize] {
                in_body[s as usize] = true;
                body.push(s);
                work.push(s);
            }
        }
        while let Some(x) = work.pop() {
            for &p in &dom.preds[x as usize] {
                if !in_body[p as usize] {
                    in_body[p as usize] = true;
                    body.push(p);
                    work.push(p);
                }
            }
        }
        let mut exits = std::collections::BTreeSet::new();
        for &x in &body {
            for t in &g.succ[x as usize] {
                match *t {
                    Succ::Node(y) if in_body[y as usize] => {}
                    t => {
                        exits.insert(t);
                    }
                }
            }
        }
        for &x in &body {
            in_body[x as usize] = false;
        }
        body.sort_unstable();
        loops.push(Loop {
            header: h,
            node_exits: exits.iter().filter(|t| matches!(t, Succ::Node(_))).count(),
            all_exits: exits.len(),
            body,
            depth: 0,
        });
    }
    let headers: Vec<u32> = loops.iter().map(|l| l.header).collect();
    for i in 0..loops.len() {
        let h = headers[i];
        loops[i].depth = loops.iter().filter(|l| l.body.binary_search(&h).is_ok()).count();
    }
    LoopInfo { irreducible, loops }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Succ::Node as N;

    fn g(edges: &[&[Succ]]) -> Graph {
        Graph {
            succ: edges.iter().map(|e| e.to_vec()).collect(),
        }
    }
    const T: Succ = Succ::Exit(Exit::True);
    const F: Succ = Succ::Exit(Exit::False);

    #[test]
    fn nesting_counts_enclosing_branches() {
        // Guards that return early enclose nothing.
        let guards: Vec<Vec<Succ>> = (0..1000).map(|i| vec![N(i + 1), F]).chain([vec![T]]).collect();
        assert_eq!(nesting(&Graph { succ: guards }, 0, 256), 0);
        // n_i tests and goes on to n_i+1 or to J_i, and every J_i joins J_i-1: nested ifs.
        let deep = |n: u32| {
            let mut succ: Vec<Vec<Succ>> = (0..n).map(|i| vec![N(i + 1), N(n + 1 + i)]).collect();
            succ.push(vec![N(2 * n)]);
            succ.extend((0..n).map(|i| vec![if i == 0 { T } else { N(n + i) }]));
            Graph { succ }
        };
        assert_eq!(nesting(&deep(10), 0, 256), 10);
        // Counting stops past the limit.
        assert_eq!(nesting(&deep(30_000), 0, 256), 257);
        // Two ifs in a row nest one deep.
        let seq = g(&[&[N(1), N(2)], &[N(2)], &[N(3), N(4)], &[N(4)], &[T]]);
        assert_eq!(nesting(&seq, 0, 256), 1);
    }

    #[test]
    fn diamond_dominators() {
        // 0 → 1 | 2; 1 → 3; 2 → 3; 3 → T
        let graph = g(&[&[N(1), N(2)], &[N(3)], &[N(3)], &[T]]);
        let dom = dominators(&graph, 0);
        assert_eq!(dom.idom, [0, 0, 0, 0]);
        assert!(dom.dominates(0, 3) && !dom.dominates(1, 3));
        assert!(loops(&graph, &dom).loops.is_empty());
    }

    #[test]
    fn loop_with_two_exit_targets() {
        // 0 (header) → 1 | 2 ; 1 → 0 | 3 ; 2 → 4 ; 3 → 4 ; 4 → T: exits to 2 and 3 join at 4.
        let graph = g(&[&[N(1), N(2)], &[N(0), N(3)], &[N(4)], &[N(4)], &[T]]);
        let dom = dominators(&graph, 0);
        let l = loops(&graph, &dom);
        assert_eq!(l.loops.len(), 1);
        assert_eq!(l.loops[0].body, [0, 1]);
        assert_eq!(l.loops[0].node_exits, 2);
    }

    #[test]
    fn irreducible() {
        // 0 → 1 | 2 ; 1 → 2 ; 2 → 1 | T
        let graph = g(&[&[N(1), N(2)], &[N(2)], &[N(1), T]]);
        let dom = dominators(&graph, 0);
        assert!(loops(&graph, &dom).irreducible);
    }

    #[test]
    fn live_edges_drop_dead_false_edges() {
        use crate::ir::{Node, Op};
        use crate::semantics::effects;
        use simantics_asm::operands::Expr;
        use simantics_asm::owner::{DataRef, LITERAL, TEMP};
        // temp[0] := 1, false edge to Error; then temp[0] == 1.
        let node = |op, on_true, on_false| {
            let x = Expr {
                lhs: DataRef::new(TEMP, 0),
                op,
                rhs: DataRef::new(LITERAL, 1),
            };
            Node {
                opcode: 0x02,
                version: 0,
                op: Op::Expr(x),
                on_true,
                on_false,
                operands: x.encode(),
            }
        };
        let tree = Tree {
            format: 0x8009,
            tree_type: 0,
            args: 0,
            locals: 0,
            nodes: vec![
                node(simantics_asm::operands::ExprOp::Assign, Target::Node(1), Target::Error),
                node(simantics_asm::operands::ExprOp::Eq, Target::True, Target::False),
            ],
        };
        let fx: Vec<_> = tree.nodes.iter().map(|n| effects(n, None)).collect();
        assert_eq!(Graph::structural(&tree).succ[0], [N(1), Succ::Exit(Exit::Error)]);
        assert_eq!(Graph::live(&tree, &fx).succ[0], [N(1)]);
        assert_eq!(Graph::live(&tree, &fx).succ[1], [T, Succ::Exit(Exit::False)]);
    }
}
