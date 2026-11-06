//! A tree's control-flow graph as basic blocks, for the tree view's graph.

use anyhow::Result;
use plumb_api as api;
use plumb_db::Index;
use plumb_resources::Bhav;
use plumb_resources::bhav::Target;
use plumb_source::PackageSymbols;
use simantics_ir::cfg::{Exit, Graph, Succ};
use simantics_ir::{FalseExit, Op, Tree, effects};

use crate::source::Reach;

/// The basic blocks of the tree `key` (a BHAV key or `plumb:tree/<group>/<instance>`) run by the
/// object in group `owner`: runs of nodes with one way in and one way out, over the edges each
/// node can take. A call's false edge is left out where every tree it can reach never returns
/// false. `copy` picks a copy other than the winning one by its content hash.
pub fn graph(
    index: &Index,
    groups: &plumb_db::Groups,
    key: &str,
    owner: Option<&str>,
    copy: Option<&str>,
) -> Result<api::Graph> {
    let mut reach = Reach::new(index, groups, key, owner)?;
    if let Some(want) = copy {
        let (_, _, data) = crate::workspace::copy_contents(index, &reach.query, want)?;
        reach.copy = Some(Bhav::parse(&data)?);
    }
    let view = index.group_view(&reach.scopes)?;
    let symbols = PackageSymbols::new(&view);
    let env = reach.env(&view, &symbols, None);
    let bhav = reach.bhav(&view)?;
    let never_false = |tree: u16| env.summary(tree).is_some_and(|s| !s.can_false);
    let frame = symbols.frame(u32::try_from(reach.tree_group).unwrap_or(u32::MAX), reach.instance);
    let cx = simantics_asm::Context {
        symbols: env.owner.names(),
        frame: &frame,
    };
    Ok(api::Graph {
        key: reach.query.to_string(),
        blocks: blocks(&bhav, &never_false),
        nodes: nodes(&bhav, cx),
    })
}

/// Every node as the node inspector shows it.
fn nodes(bhav: &Bhav, cx: simantics_asm::Context) -> Vec<api::GraphNode> {
    let target = |raw: u16| {
        let (node, exit) = match bhav.target(raw) {
            Target::Node(n) => (Some(n), None),
            Target::True => (None, Some("true")),
            Target::False => (None, Some("false")),
            Target::Error => (None, Some("error")),
            _ => (None, Some("invalid")),
        };
        api::NodeTarget {
            node,
            exit: exit.map(str::to_owned),
        }
    };
    bhav.nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let view = simantics_asm::disasm::node_view(bhav, node, cx);
            api::GraphNode {
                node: i as u16,
                opcode: node.opcode,
                runs: view.runs,
                version: node.node_version,
                true_target: target(node.true_target),
                false_target: target(node.false_target),
                operands: view
                    .fields
                    .into_iter()
                    .map(|(name, value)| api::OperandField { name, value })
                    .collect(),
                bytes: plumb_core::hash::to_hex(&node.operands),
            }
        })
        .collect()
}

fn blocks(bhav: &Bhav, never_false: &dyn Fn(u16) -> bool) -> Vec<api::Block> {
    let tree = Tree::from_bhav(bhav);
    let n = tree.nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let fx: Vec<_> = tree
        .nodes
        .iter()
        .map(|node| {
            let mut e = effects(node, None);
            if let Op::Call { tree, .. } = node.op
                && never_false(tree)
            {
                e.false_exit = FalseExit::Never;
            }
            e
        })
        .collect();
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
                        (1, _) => api::ExitKind::Single,
                        (_, 0) => api::ExitKind::True,
                        _ => api::ExitKind::False,
                    };
                    let (block, exit) = match s {
                        Succ::Node(m) if (*m as usize) < n => (Some(number[block_of[*m as usize]]), None),
                        Succ::Node(_) | Succ::Exit(Exit::Invalid) => (None, Some("invalid")),
                        Succ::Exit(Exit::True) => (None, Some("true")),
                        Succ::Exit(Exit::False) => (None, Some("false")),
                        Succ::Exit(Exit::Error) => (None, Some("error")),
                    };
                    api::BlockExit {
                        kind,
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
