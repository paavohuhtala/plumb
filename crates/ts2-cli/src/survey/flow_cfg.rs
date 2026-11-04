//! Graph algorithms for `plumb survey flow`: dominators, natural loops, short-circuit
//! collapsing and a structurer that counts the jumps a structured language can't express.
//!
//! The structurer follows Ramsey, "Beyond Relooper" (ICFP 2022): code for a node is placed by
//! the dominator tree, merge nodes (more than one forward predecessor) follow nested blocks,
//! loop headers open a loop. Every edge then becomes inline code, a `br` to the end of an
//! enclosing block, a `continue` of an enclosing loop or a return. A `br` that lands where
//! falling through would land anyway, a `br` that exits the innermost loop to the statement
//! right after it, and a `continue` of the innermost loop are free; every other jump needs a
//! labeled break/continue or a goto and is counted.

/// A branch target: a node or an exit (0 True, 1 False, 2 Error, 3 invalid).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tgt {
    N(u32),
    X(u8),
}

pub struct Graph {
    /// Distinct successors per node.
    pub succ: Vec<Vec<Tgt>>,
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
            if let Tgt::N(y) = t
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
            if let Tgt::N(y) = *t {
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

pub fn loops(g: &Graph, dom: &Dom) -> LoopInfo {
    let n = g.succ.len();
    let mut irreducible = false;
    let mut back: std::collections::BTreeMap<u32, Vec<u32>> = Default::default();
    for &u in &dom.order {
        for t in &g.succ[u as usize] {
            if let Tgt::N(v) = *t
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
                    Tgt::N(y) if in_body[y as usize] => {}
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
            node_exits: exits.iter().filter(|t| matches!(t, Tgt::N(_))).count(),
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

/// Collapses short-circuit conditions: A→{B, Y} and B→{X, Y}, where B's only predecessor is
/// A, become one node A→{X, Y}. Returns the collapsed graph and how many nodes were merged.
pub fn collapse_short_circuit(g: &Graph, dom: &Dom, entry: u32) -> (Graph, usize) {
    let n = g.succ.len();
    let mut succ = g.succ.clone();
    let mut preds: Vec<Vec<u32>> = dom.preds.clone();
    let mut alive: Vec<bool> = (0..n).map(|i| dom.reachable(i as u32)).collect();
    let mut merged = 0;
    let mut work: Vec<u32> = dom.order.clone();
    while let Some(a) = work.pop() {
        if !alive[a as usize] || succ[a as usize].len() != 2 {
            continue;
        }
        let sa = succ[a as usize].clone();
        let mut did = false;
        for (k, t) in sa.iter().enumerate() {
            let Tgt::N(b) = *t else { continue };
            let y = sa[1 - k];
            if b == a || b == entry || !alive[b as usize] {
                continue;
            }
            if preds[b as usize].len() != 1 || preds[b as usize][0] != a {
                continue;
            }
            let sb = &succ[b as usize];
            if sb.len() != 2 || !sb.contains(&y) {
                continue;
            }
            let x = if sb[0] == y { sb[1] } else { sb[0] };
            if x == Tgt::N(a) || x == Tgt::N(b) {
                continue;
            }
            succ[a as usize] = vec![x, y];
            succ[b as usize].clear();
            alive[b as usize] = false;
            if let Tgt::N(xn) = x {
                for p in preds[xn as usize].iter_mut() {
                    if *p == b {
                        *p = a;
                    }
                }
                preds[xn as usize].sort_unstable();
                preds[xn as usize].dedup();
            }
            if let Tgt::N(yn) = y {
                preds[yn as usize].retain(|&p| p != b);
            }
            merged += 1;
            did = true;
            break;
        }
        if did {
            work.push(a);
        }
    }
    (Graph { succ }, merged)
}

/// Tail duplication: a merge node that starts a short straight-line run ending only in exits
/// (at most `max_len` nodes, each with at most one node successor) is copied for each extra
/// predecessor, the way a compiler duplicates `return f(); ` tails. Returns the new graph and
/// the number of node copies added.
pub fn duplicate_tails(g: &Graph, entry: u32, max_len: usize) -> (Graph, usize) {
    let dom = dominators(g, entry);
    let n = g.succ.len();
    let chain = |m: u32| -> Option<Vec<u32>> {
        let mut out = vec![m];
        let mut x = m;
        loop {
            let nodes: Vec<u32> = g.succ[x as usize]
                .iter()
                .filter_map(|t| match t {
                    Tgt::N(y) => Some(*y),
                    _ => None,
                })
                .collect();
            match nodes.as_slice() {
                [] => return Some(out),
                [y] if out.len() < max_len && !out.contains(y) => {
                    out.push(*y);
                    x = *y;
                }
                _ => return None,
            }
        }
    };
    let mut succ = g.succ.clone();
    let mut added = 0;
    for m in 0..n as u32 {
        if !dom.reachable(m) || m == entry {
            continue;
        }
        let preds = &dom.preds[m as usize];
        if preds.len() < 2 || preds.iter().any(|&p| dom.is_retreating(p, m)) {
            continue;
        }
        let Some(nodes) = chain(m) else { continue };
        for &p in preds.iter().skip(1) {
            // Copy the chain, then point p's edge at the copy.
            let base = succ.len() as u32;
            for (k, &x) in nodes.iter().enumerate() {
                let s: Vec<Tgt> = g.succ[x as usize]
                    .iter()
                    .map(|t| match t {
                        Tgt::N(_) if k + 1 < nodes.len() => Tgt::N(base + k as u32 + 1),
                        t => *t,
                    })
                    .collect();
                succ.push(s);
                added += 1;
            }
            for t in succ[p as usize].iter_mut() {
                if *t == Tgt::N(m) {
                    *t = Tgt::N(base);
                }
            }
        }
    }
    (Graph { succ }, added)
}

#[derive(Debug, Clone)]
enum S {
    Code(u32),
    If(Vec<S>, Vec<S>),
    Block(u32, Vec<S>),
    Loop(u32, Vec<S>),
    Br(u32),
    Cont(u32),
    Ret,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Jumps {
    /// Forward jumps to a block end that aren't a fall-through and cross no loop.
    pub forward_goto: usize,
    /// Breaks out of more than the innermost loop, or out of a loop to somewhere other than
    /// right after it.
    pub multi_break: usize,
    /// Continues of an outer loop.
    pub multi_continue: usize,
    /// Free: innermost-loop breaks and continues (not counting fall-through continues).
    pub breaks: usize,
    pub continues: usize,
    pub blocks: usize,
    pub loops: usize,
}

impl Jumps {
    pub fn gotos(&self) -> usize {
        self.forward_goto + self.multi_break + self.multi_continue
    }
}

struct Gen<'a> {
    g: &'a Graph,
    dom: &'a Dom,
    merge: Vec<bool>,
    header: Vec<bool>,
    children: Vec<Vec<u32>>,
    /// Loop exit followers placed after a loop (its header) instead of inside it.
    placed: Vec<Option<u32>>,
    /// Per loop header, the followers placed after it.
    after: Vec<Vec<u32>>,
}

impl Gen<'_> {
    fn do_tree(&self, x: u32) -> Vec<S> {
        let mut merges: Vec<u32> = self.children[x as usize]
            .iter()
            .copied()
            .filter(|&c| self.merge[c as usize] && self.placed[c as usize].is_none())
            .collect();
        merges.sort_by_key(|&c| std::cmp::Reverse(self.dom.rpo[c as usize]));
        if !self.header[x as usize] {
            return self.node_within(x, &merges);
        }
        // A loop: its exit followers go after it, inside nested blocks, so exits become
        // breaks; merges inside the body stay inside.
        let mut outside = self.after[x as usize].clone();
        outside.sort_by_key(|&c| std::cmp::Reverse(self.dom.rpo[c as usize]));
        let lp = vec![S::Loop(x, self.node_within(x, &merges))];
        self.blocks(&outside, lp)
    }

    fn blocks(&self, ys: &[u32], inner: Vec<S>) -> Vec<S> {
        match ys.split_first() {
            None => inner,
            Some((&y, rest)) => {
                let mut v = vec![S::Block(y, self.blocks(rest, inner))];
                v.extend(self.do_tree(y));
                v
            }
        }
    }

    fn node_within(&self, x: u32, ys: &[u32]) -> Vec<S> {
        match ys.split_first() {
            None => {
                let mut v = vec![S::Code(x)];
                let succ = &self.g.succ[x as usize];
                match succ.len() {
                    0 => v.push(S::Ret),
                    1 => v.extend(self.do_branch(x, succ[0])),
                    _ => v.push(S::If(self.do_branch(x, succ[0]), self.do_branch(x, succ[1]))),
                }
                v
            }
            Some((&y, rest)) => {
                let mut v = vec![S::Block(y, self.node_within(x, rest))];
                v.extend(self.do_tree(y));
                v
            }
        }
    }

    fn do_branch(&self, src: u32, t: Tgt) -> Vec<S> {
        match t {
            Tgt::X(_) => vec![S::Ret],
            Tgt::N(v) => {
                if self.dom.is_retreating(src, v) {
                    vec![S::Cont(v)]
                } else if self.merge[v as usize] || self.placed[v as usize].is_some() {
                    vec![S::Br(v)]
                } else {
                    self.do_tree(v)
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Follow {
    Node(u32),
    Ret,
    None,
}

enum Ctx {
    Block(u32),
    Loop(u32, Follow),
}

fn start(seq: &[S], follow: Follow) -> Follow {
    match seq.first() {
        None => follow,
        Some(S::Code(x)) | Some(S::Loop(x, _)) | Some(S::Br(x)) | Some(S::Cont(x)) => Follow::Node(*x),
        Some(S::Block(_, body)) => start(body, follow),
        Some(S::Ret) => Follow::Ret,
        Some(S::If(..)) => Follow::None,
    }
}

fn walk(seq: &[S], follow: Follow, ctx: &mut Vec<Ctx>, j: &mut Jumps) {
    for (i, s) in seq.iter().enumerate() {
        let f = if i + 1 < seq.len() {
            start(&seq[i + 1..], follow)
        } else {
            follow
        };
        visit(s, f, ctx, j);
    }
}

fn visit(s: &S, f: Follow, ctx: &mut Vec<Ctx>, j: &mut Jumps) {
    match s {
        S::Code(_) | S::Ret => {}
        S::If(a, b) => {
            walk(a, f, ctx, j);
            walk(b, f, ctx, j);
        }
        S::Block(y, body) => {
            j.blocks += 1;
            ctx.push(Ctx::Block(*y));
            walk(body, f, ctx, j);
            ctx.pop();
        }
        S::Loop(h, body) => {
            j.loops += 1;
            ctx.push(Ctx::Loop(*h, f));
            walk(body, Follow::Node(*h), ctx, j);
            ctx.pop();
        }
        S::Br(y) => {
            if f == Follow::Node(*y) {
                return;
            }
            let bi = ctx
                .iter()
                .rposition(|c| matches!(c, Ctx::Block(b) if b == y))
                .unwrap_or(0);
            let li = ctx.iter().rposition(|c| matches!(c, Ctx::Loop(..)));
            match li {
                Some(li) if li > bi => {
                    if let Ctx::Loop(_, after) = ctx[li]
                        && after == Follow::Node(*y)
                    {
                        j.breaks += 1;
                    } else {
                        j.multi_break += 1;
                    }
                }
                _ => j.forward_goto += 1,
            }
        }
        S::Cont(h) => {
            let inner = ctx.iter().rev().find_map(|c| match c {
                Ctx::Loop(x, after) => Some((*x, *after)),
                _ => None,
            });
            match inner {
                Some((x, _)) if x == *h => {
                    if f != Follow::Node(*h) {
                        j.continues += 1;
                    }
                }
                // The inner loop ends the outer loop's body: `break` falls into the outer
                // loop's next iteration.
                Some((_, after)) if after == Follow::Node(*h) => j.breaks += 1,
                _ => j.multi_continue += 1,
            }
        }
    }
}

/// Where loop exit followers (nodes outside a loop whose immediate dominator is inside it)
/// are placed. Inline is Ramsey's placement; the others put followers after the outermost
/// loop they exit, so exits become breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Every follower stays inside the loop, at its dominator.
    Inline,
    /// Merge followers go after the loop.
    Merges,
    /// Merge followers, and followers whose region continues an outer loop, go after it.
    MergesAndContinuing,
    /// As `MergesAndContinuing`, but continuing followers only when no merge follows the loop.
    ContinuingIfAlone,
}

pub const PLACEMENTS: [Placement; 4] = [
    Placement::Inline,
    Placement::Merges,
    Placement::MergesAndContinuing,
    Placement::ContinuingIfAlone,
];

/// Structures a reducible graph with each placement and returns the one with the fewest
/// gotos. `None` for irreducible graphs.
pub fn structure(g: &Graph, entry: u32) -> Option<Jumps> {
    let mut best: Option<Jumps> = None;
    for p in PLACEMENTS {
        let j = structure_with(g, entry, p)?;
        if best.is_none_or(|b| j.gotos() < b.gotos()) {
            best = Some(j);
        }
    }
    best
}

pub fn structure_with(g: &Graph, entry: u32, placement: Placement) -> Option<Jumps> {
    let dom = dominators(g, entry);
    let n = g.succ.len();
    let mut merge_preds = vec![0usize; n];
    let mut header = vec![false; n];
    for &u in &dom.order {
        for t in &g.succ[u as usize] {
            if let Tgt::N(v) = *t {
                if dom.is_retreating(u, v) {
                    if !dom.is_back(u, v) {
                        return None;
                    }
                    header[v as usize] = true;
                } else {
                    merge_preds[v as usize] += 1;
                }
            }
        }
    }
    let merge: Vec<bool> = merge_preds.iter().map(|&p| p > 1).collect();
    let mut children = vec![Vec::new(); n];
    for &x in dom.order.iter().skip(1) {
        children[dom.idom[x as usize] as usize].push(x);
    }
    let mut placed: Vec<Option<u32>> = vec![None; n];
    if placement != Placement::Inline {
        let mut info = loops(g, &dom).loops;
        // Innermost first, so the outermost loop a follower exits wins.
        info.sort_by_key(|l| l.body.len());
        let continuing = |c: u32| {
            dom.order.iter().any(|&u| {
                dom.dominates(c, u)
                    && g.succ[u as usize]
                        .iter()
                        .any(|t| matches!(*t, Tgt::N(y) if dom.is_retreating(u, y) && !dom.dominates(c, y)))
            })
        };
        let mut candidates: Vec<(u32, u32, bool)> = Vec::new();
        for l in &info {
            for &p in &l.body {
                for &c in &children[p as usize] {
                    if l.body.binary_search(&c).is_ok() {
                        continue;
                    }
                    if merge[c as usize] {
                        placed[c as usize] = Some(l.header);
                    } else if placement != Placement::Merges && continuing(c) {
                        candidates.push((c, l.header, true));
                        placed[c as usize] = Some(l.header);
                    }
                }
            }
        }
        if placement == Placement::ContinuingIfAlone {
            // Keep a continuing follower after its loop only if it is the only follower there.
            let mut count = vec![0usize; n];
            for h in placed.iter().flatten() {
                count[*h as usize] += 1;
            }
            for (c, _, _) in candidates {
                if let Some(h) = placed[c as usize]
                    && count[h as usize] > 1
                {
                    placed[c as usize] = None;
                    count[h as usize] -= 1;
                }
            }
        }
    }
    let mut after = vec![Vec::new(); n];
    for (c, p) in placed.iter().enumerate() {
        if let Some(h) = p {
            after[*h as usize].push(c as u32);
        }
    }
    let generator = Gen {
        g,
        dom: &dom,
        merge,
        header,
        children,
        placed,
        after,
    };
    let ast = generator.do_tree(entry);
    let mut jumps = Jumps::default();
    walk(&ast, Follow::Ret, &mut Vec::new(), &mut jumps);
    Some(jumps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(edges: &[&[Tgt]]) -> Graph {
        Graph {
            succ: edges.iter().map(|e| e.to_vec()).collect(),
        }
    }
    const T: Tgt = Tgt::X(0);
    use Tgt::N;

    #[test]
    fn diamond_is_structured() {
        // 0 → 1 | 2; 1 → 3; 2 → 3; 3 → T
        let j = structure(&g(&[&[N(1), N(2)], &[N(3)], &[N(3)], &[T]]), 0).unwrap();
        assert_eq!(j.gotos(), 0);
    }

    #[test]
    fn while_loop_is_structured() {
        // 0: loop header → 1 | 2; 1 → 0; 2 → T
        let j = structure(&g(&[&[N(1), N(2)], &[N(0)], &[T]]), 0).unwrap();
        assert_eq!(j.gotos(), 0);
    }

    #[test]
    fn loop_with_exit_to_join() {
        // 0 → 1 | 4 ; 1 (header) → 2 | 3 ; 2 → 1 ; 3 → 4 ; 4 → T  (loop exit joins with skip)
        let j = structure(&g(&[&[N(1), N(4)], &[N(2), N(3)], &[N(1)], &[N(4)], &[T]]), 0).unwrap();
        assert_eq!(j.gotos(), 0, "{j:?}");
    }

    #[test]
    fn and_condition_needs_goto_without_collapse() {
        // 0 → 1 | 3 ; 1 → 2 | 3 ; 2 → 4 ; 3 → 4 ; 4 → T
        let graph = g(&[&[N(1), N(3)], &[N(2), N(3)], &[N(4)], &[N(4)], &[T]]);
        let j = structure(&graph, 0).unwrap();
        assert_eq!(j.gotos(), 1);
        let dom = dominators(&graph, 0);
        let (c, merged) = collapse_short_circuit(&graph, &dom, 0);
        assert_eq!(merged, 1);
        assert_eq!(structure(&c, 0).unwrap().gotos(), 0);
    }

    #[test]
    fn crossing_join_needs_goto() {
        // 0 → 1 | 2 ; 1 → 3 | 4 ; 2 → 4 ; 3 → 5 ; 4 → 5 ; 5 → T
        let graph = g(&[&[N(1), N(2)], &[N(3), N(4)], &[N(4)], &[N(5)], &[N(5)], &[T]]);
        let j = structure(&graph, 0).unwrap();
        assert_eq!(j.gotos(), 1, "{j:?}");
        let (dup, copies) = duplicate_tails(&graph, 0, 3);
        assert!(copies > 0);
        assert_eq!(structure(&dup, 0).unwrap().gotos(), 0);
    }

    #[test]
    fn loop_with_two_exit_targets() {
        // 0 (header) → 1 | 2 ; 1 → 0 | 3 ; 2 → 4 ; 3 → 4 ; 4 → T: exits to 2 and 3 join at 4.
        let graph = g(&[&[N(1), N(2)], &[N(0), N(3)], &[N(4)], &[N(4)], &[T]]);
        let j = structure(&graph, 0).unwrap();
        assert_eq!(j.gotos(), 0, "{j:?}");
        let dom = dominators(&graph, 0);
        let l = loops(&graph, &dom);
        assert_eq!(l.loops[0].node_exits, 2);
    }

    #[test]
    fn self_loop_inside_loop() {
        // 0 (outer header) → 1 | T ; 1 (self-loop) → 1 | 2 ; 2 → 0
        let graph = g(&[&[N(1), T], &[N(1), N(2)], &[N(0)]]);
        let j = structure(&graph, 0).unwrap();
        assert_eq!(j.gotos(), 0, "{j:?}");
    }

    #[test]
    fn inner_loop_exit_continues_outer() {
        // 0 → 1 ; 1 (inner header) → 2 ; 2 → 1 | 0  (do { 1 } while 2, in an endless loop)
        let graph = g(&[&[N(1)], &[N(2)], &[N(1), N(0)]]);
        let j = structure(&graph, 0).unwrap();
        assert_eq!(j.gotos(), 0, "{j:?}");
    }

    #[test]
    fn loop_exit_into_sibling_loop() {
        // A Maxis main loop: 0 → 1 ; 1 → 3 | 0 ; 2 → 5 | 0 ; 3 → 4 ; 4 → 2 | 3 ; 5 → 2
        let graph = g(&[&[N(1)], &[N(3), N(0)], &[N(5), N(0)], &[N(4)], &[N(2), N(3)], &[N(2)]]);
        let j = structure(&graph, 0).unwrap();
        assert_eq!(j.gotos(), 0, "{j:?}");
    }

    #[test]
    fn irreducible() {
        // 0 → 1 | 2 ; 1 → 2 ; 2 → 1 | T
        let graph = g(&[&[N(1), N(2)], &[N(2)], &[N(1), T]]);
        assert!(structure(&graph, 0).is_none());
        let dom = dominators(&graph, 0);
        assert!(loops(&graph, &dom).irreducible);
    }
}
