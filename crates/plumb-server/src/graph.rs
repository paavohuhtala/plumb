//! A tree's control-flow graph as basic blocks, for the tree view's graph.

use anyhow::{Result, bail};
use plumb_api as api;
use plumb_core::TypeId;
use plumb_db::Index;
use plumb_resources::Bhav;
use simantics_ir::cfg::{Exit, Graph, Succ};
use simantics_ir::{Tree, effects};

use crate::workspace::{BadRequest, parse_key};

/// The basic blocks of the tree `key` (a BHAV key or `plumb:tree/<group>/<instance>`): runs of
/// nodes with one way in and one way out, over the edges each node can take.
pub fn graph(index: &Index, key: &str) -> Result<api::Graph> {
    let key = key.replacen("plumb:tree/", "plumb:BHAV/", 1);
    let query = parse_key(&key)?;
    if query.type_id != TypeId::BHAV {
        bail!(BadRequest(format!("{query} is not a tree")));
    }
    let Some(winner) = index.winner_of(&query)? else {
        bail!(BadRequest(format!("{query} is not loaded")));
    };
    let bhav = Bhav::parse(&index.contents(&winner)?)?;
    Ok(api::Graph {
        key: query.to_string(),
        blocks: blocks(&bhav),
    })
}

fn blocks(bhav: &Bhav) -> Vec<api::Block> {
    let tree = Tree::from_bhav(bhav);
    let n = tree.nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let fx: Vec<_> = tree.nodes.iter().map(|node| effects(node, None)).collect();
    let g = Graph::live(&tree, &fx);
    let mut preds = vec![0u32; n];
    for succ in &g.succ {
        for s in succ {
            if let Succ::Node(m) = s
                && (*m as usize) < n
            {
                preds[*m as usize] += 1;
            }
        }
    }
    let mut reachable = vec![false; n];
    let mut stack = vec![0usize];
    while let Some(i) = stack.pop() {
        if std::mem::replace(&mut reachable[i], true) {
            continue;
        }
        for s in &g.succ[i] {
            if let Succ::Node(m) = s
                && (*m as usize) < n
            {
                stack.push(*m as usize);
            }
        }
    }
    // The single node a node falls through to, when it continues the node's block.
    let next = |i: usize| match g.succ[i][..] {
        [Succ::Node(m)] if m != 0 && (m as usize) < n && preds[m as usize] == 1 => Some(m as usize),
        _ => None,
    };
    let mut continues = vec![false; n];
    for i in 0..n {
        if let Some(m) = next(i) {
            continues[m] = true;
        }
    }
    let mut block_of = vec![usize::MAX; n];
    let mut runs: Vec<Vec<usize>> = Vec::new();
    // Block heads first, then whatever cycles of fall-throughs have no head.
    for head in (0..n).filter(|&i| !continues[i]).chain(0..n) {
        if block_of[head] != usize::MAX {
            continue;
        }
        let mut run = vec![head];
        block_of[head] = runs.len();
        let mut at = head;
        while let Some(m) = next(at) {
            if block_of[m] != usize::MAX {
                break;
            }
            block_of[m] = runs.len();
            run.push(m);
            at = m;
        }
        runs.push(run);
    }
    // Number blocks in node order.
    let mut order: Vec<usize> = (0..runs.len()).collect();
    order.sort_by_key(|&b| runs[b][0]);
    let mut number = vec![0u32; runs.len()];
    for (k, &b) in order.iter().enumerate() {
        number[b] = k as u32;
    }
    order
        .iter()
        .map(|&b| {
            let run = &runs[b];
            let last = *run.last().unwrap();
            let succ = &g.succ[last];
            let exits = succ
                .iter()
                .enumerate()
                .map(|(k, s)| {
                    let kind = match (succ.len(), k) {
                        (1, _) => "single",
                        (_, 0) => "true",
                        _ => "false",
                    };
                    let (block, exit) = match s {
                        Succ::Node(m) if (*m as usize) < n => (Some(number[block_of[*m as usize]]), None),
                        Succ::Node(_) | Succ::Exit(Exit::Invalid) => (None, Some("invalid")),
                        Succ::Exit(Exit::True) => (None, Some("true")),
                        Succ::Exit(Exit::False) => (None, Some("false")),
                        Succ::Exit(Exit::Error) => (None, Some("error")),
                    };
                    api::BlockExit {
                        kind: kind.to_owned(),
                        block,
                        exit: exit.map(str::to_owned),
                    }
                })
                .collect();
            api::Block {
                nodes: run.iter().map(|&i| i as u16).collect(),
                reachable: reachable[run[0]],
                exits,
            }
        })
        .collect()
}
