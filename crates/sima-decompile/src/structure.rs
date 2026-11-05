//! Places each vertex's code by the dominator tree, after Ramsey, "Beyond Relooper" (ICFP
//! 2022): merge vertices (more than one forward predecessor) follow the code that dominates
//! them, loop headers open a loop, and every edge becomes inline code, a jump to code placed
//! later (`Br`), a jump back to an enclosing loop's header (`Cont`) or an exit. Edges into an
//! irreducible region, which no loop can express, are `Goto`s.

use simantics_ir::cfg::{self, Dom, Succ};

use crate::graph::{Graph, Kind, To};

#[derive(Debug, Clone)]
pub enum S {
    /// A statement vertex.
    Stmt(u32),
    /// A branch vertex and the code for its true and false edges.
    If(u32, Vec<S>, Vec<S>),
    /// Code after which a merge vertex's code is placed.
    Block(Vec<S>),
    Loop(u32, Vec<S>),
    Br(u32),
    Cont(u32),
    Goto(u32),
    Exit(To),
}

/// Where loop exit followers (vertices outside a loop whose immediate dominator is inside it)
/// are placed. Inline is Ramsey's placement; the others put followers after the outermost loop
/// they exit, so exits become breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Inline,
    Merges,
    MergesAndContinuing,
    ContinuingIfAlone,
}

pub const PLACEMENTS: [Placement; 4] = [
    Placement::Inline,
    Placement::Merges,
    Placement::MergesAndContinuing,
    Placement::ContinuingIfAlone,
];

struct Gen<'a> {
    g: &'a Graph,
    dom: &'a Dom,
    merge: Vec<bool>,
    header: Vec<bool>,
    children: Vec<Vec<u32>>,
    placed: Vec<Option<u32>>,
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
        let mut outside = self.after[x as usize].clone();
        outside.sort_by_key(|&c| std::cmp::Reverse(self.dom.rpo[c as usize]));
        let lp = vec![S::Loop(x, self.node_within(x, &merges))];
        self.blocks(&outside, lp)
    }

    fn blocks(&self, ys: &[u32], inner: Vec<S>) -> Vec<S> {
        match ys.split_first() {
            None => inner,
            Some((&y, rest)) => {
                let mut v = vec![S::Block(self.blocks(rest, inner))];
                v.extend(self.do_tree(y));
                v
            }
        }
    }

    fn node_within(&self, x: u32, ys: &[u32]) -> Vec<S> {
        match ys.split_first() {
            None => {
                let v = &self.g.v[x as usize];
                match v.kind {
                    Kind::Stmt(..) => {
                        let mut s = vec![S::Stmt(x)];
                        s.extend(self.do_branch(x, v.succ[0]));
                        s
                    }
                    Kind::Branch(_) => vec![S::If(x, self.do_branch(x, v.succ[0]), self.do_branch(x, v.succ[1]))],
                }
            }
            Some((&y, rest)) => {
                let mut v = vec![S::Block(self.node_within(x, rest))];
                v.extend(self.do_tree(y));
                v
            }
        }
    }

    fn do_branch(&self, src: u32, t: To) -> Vec<S> {
        let To::V(v) = t else {
            return vec![S::Exit(t)];
        };
        if self.dom.is_retreating(src, v) {
            if self.dom.is_back(src, v) {
                vec![S::Cont(v)]
            } else {
                vec![S::Goto(v)]
            }
        } else if self.merge[v as usize] || self.placed[v as usize].is_some() {
            vec![S::Br(v)]
        } else {
            self.do_tree(v)
        }
    }
}

/// The structured code for the graph, from vertex 0.
pub fn structure(g: &Graph, placement: Placement) -> Vec<S> {
    let cg = g.cfg();
    let dom = cfg::dominators(&cg, 0);
    let n = cg.succ.len();
    let mut merge_preds = vec![0usize; n];
    let mut header = vec![false; n];
    for &u in &dom.order {
        for t in &cg.succ[u as usize] {
            if let Succ::Node(v) = *t {
                if dom.is_retreating(u, v) {
                    if dom.is_back(u, v) {
                        header[v as usize] = true;
                    }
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
        let mut info = cfg::loops(&cg, &dom).loops;
        // Innermost first, so the outermost loop a follower exits wins.
        info.sort_by_key(|l| l.body.len());
        let continuing = |c: u32| {
            dom.order.iter().any(|&u| {
                dom.dominates(c, u)
                    && cg.succ[u as usize]
                        .iter()
                        .any(|t| matches!(*t, Succ::Node(y) if dom.is_retreating(u, y) && !dom.dominates(c, y)))
            })
        };
        let mut candidates: Vec<u32> = Vec::new();
        for l in &info {
            for &p in &l.body {
                for &c in &children[p as usize] {
                    if l.body.binary_search(&c).is_ok() {
                        continue;
                    }
                    if merge[c as usize] {
                        placed[c as usize] = Some(l.header);
                    } else if placement != Placement::Merges && continuing(c) {
                        candidates.push(c);
                        placed[c as usize] = Some(l.header);
                    }
                }
            }
        }
        if placement == Placement::ContinuingIfAlone {
            let mut count = vec![0usize; n];
            for h in placed.iter().flatten() {
                count[*h as usize] += 1;
            }
            for c in candidates {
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
    Gen {
        g,
        dom: &dom,
        merge,
        header,
        children,
        placed,
        after,
    }
    .do_tree(0)
}
