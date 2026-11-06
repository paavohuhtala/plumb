//! Slots for variables (`docs/sima-reference.md`, "Lowering"): the function is lowered once
//! with a provisional slot per variable, which gives each variable's liveness. Variables that
//! are never live where the other is written share a slot; each takes the lowest slot free for
//! its whole life, in order of declaration. The same pass checks that no variable is read
//! before it's written and that only `mut` ones are written again.

use std::collections::{BTreeSet, HashMap};

use plumb_resources::bhav::{Bhav, FILENAME_LEN, Node};
use sima::ast::{Block, Function, Place, StmtKind};
use sima::print::Span;
use simantics_asm::owner::LOCAL;
use simantics_ir::dataflow::{Flow, Site, SlotSet, liveness, reaching};
use simantics_ir::{Effects, Slot, Tree, effects};

type Lower<'a> = &'a dyn Fn(&[u16]) -> Result<(Vec<Node>, Vec<Span>), String>;

/// The slot of each variable; `skip` marks the variables whose `let` emits no node, which
/// read the zero a local starts at.
pub fn allocate(f: &Function, skip: &[bool], lower: Lower) -> Result<Vec<u16>, String> {
    let n = f.vars.len();
    let name = |v: usize| &f.vars[v].name;
    // Raw slots stay the function's own.
    let mut raw = BTreeSet::new();
    f.body.clone().visit_places(&mut |_, p| {
        if let Place::Ref(r) = p
            && r.owner == LOCAL
        {
            raw.insert(r.value);
        }
    });
    wide_raw(&f.body, &mut raw);
    let mut init = vec![false; n];
    lets(&f.body, &mut init);
    if let Some(v) = wide_var(&f.body) {
        return Err(format!("`wide` takes two locals; `{}` is one", name(v as usize)));
    }
    if let Some(v) = (0..n).find(|&v| !f.vars[v].mutable && !init[v]) {
        return Err(format!("`let {}` without a value needs `mut`", name(v)));
    }

    // Provisional slots: the lowest no raw local uses.
    let provisional: Vec<u16> = (0..256).filter(|k| !raw.contains(k)).take(n).collect();
    if provisional.len() < n {
        return Err("too many variables".to_owned());
    }
    let var_of: HashMap<u16, usize> = provisional.iter().enumerate().map(|(v, &s)| (s, v)).collect();
    let count = provisional
        .iter()
        .map(|&s| s + 1)
        .max()
        .unwrap_or(0)
        .max(f.header.locals.into());
    let (nodes, _) = lower(&provisional)?;
    let bhav = Bhav {
        filename: [0; FILENAME_LEN],
        format: crate::FORMAT,
        tree_type: f.header.tree_type,
        arg_count: f.params.len() as u8,
        local_count: count as u8,
        header_flag: 0,
        tree_version: 0,
        cache_flags: None,
        nodes,
        trailing: Vec::new(),
    };
    let tree = Tree::from_bhav(&bhav);
    let fx: Vec<Effects> = tree.nodes.iter().map(|n| effects(n, None)).collect();
    // Calls can't reach the caller's locals, so their summaries don't matter here.
    let flow = Flow::new(&tree, &fx, |_| None);
    let live = liveness(&flow, SlotSet::EMPTY);
    let reach = reaching(&tree, &flow);
    let reachable = flow.reachable();
    let var = |s: Slot| match s {
        Slot::Local(i) => var_of.get(&i).copied(),
        _ => None,
    };

    let mut clash = vec![vec![false; n]; n];
    let mut writes = vec![0usize; n];
    for i in (0..tree.nodes.len()).filter(|&i| reachable[i]) {
        let node = &flow.nodes[i];
        let out = live.live_out(&flow, i);
        for d in (node.defs | node.defs_on_true).iter().filter_map(var) {
            writes[d] += 1;
            for s in out.iter().filter_map(var).filter(|&s| s != d) {
                clash[d][s] = true;
                clash[s][d] = true;
            }
        }
        for u in node.uses.iter().filter_map(var) {
            if !skip[u] && reach.of(i, Slot::Local(provisional[u])).any(|d| d.site == Site::Entry) {
                return Err(format!("`{}` may be read before it's written", name(u)));
            }
        }
    }
    let at_entry: Vec<usize> = live.entry().iter().filter_map(var).collect();
    for &a in &at_entry {
        for &b in &at_entry {
            clash[a][b] |= a != b;
        }
    }
    for v in 0..n {
        let again = writes[v] > usize::from(init[v] && !skip[v]);
        if !f.vars[v].mutable && again {
            return Err(format!("`{}` is written again; declare it `let mut`", name(v)));
        }
    }

    let mut slots: Vec<Option<u16>> = vec![None; n];
    for v in 0..n {
        if let Some(pin) = f.vars[v].slot {
            if raw.contains(&pin) {
                return Err(format!(
                    "`{}` is pinned to slot {pin}, which `local[{pin}]` uses",
                    name(v)
                ));
            }
            if let Some(u) = (0..v).find(|&u| clash[v][u] && slots[u] == Some(pin)) {
                return Err(format!("`{}` and `{}` are both pinned to slot {pin}", name(u), name(v)));
            }
            slots[v] = Some(pin);
        }
    }
    for v in 0..n {
        if slots[v].is_none() {
            let free = |k: u16| !raw.contains(&k) && !(0..n).any(|u| clash[v][u] && slots[u] == Some(k));
            slots[v] = (0..256).find(|&k| free(k));
        }
    }
    slots
        .into_iter()
        .collect::<Option<Vec<u16>>>()
        .ok_or_else(|| "too many variables".to_owned())
}

/// The second slot of each raw local a `wide(…)` assignment uses.
fn wide_raw(b: &Block, raw: &mut BTreeSet<u16>) {
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Assign(a) if a.op == 0x15 => {
                for p in [a.lhs, a.rhs] {
                    if let Place::Ref(r) = p
                        && r.owner == LOCAL
                    {
                        raw.insert(r.value.wrapping_add(1));
                    }
                }
            }
            StmtKind::If(_, a, b) => {
                wide_raw(a, raw);
                if let Some(b) = b {
                    wide_raw(b, raw);
                }
            }
            StmtKind::Loop(b) | StmtKind::While(_, b) => wide_raw(b, raw),
            _ => {}
        }
    }
}

/// A variable a `wide(…)` assignment uses.
fn wide_var(b: &Block) -> Option<u16> {
    b.stmts.iter().find_map(|s| match &s.kind {
        StmtKind::Assign(a) if a.op == 0x15 => [a.lhs, a.rhs].into_iter().find_map(|p| match p {
            Place::Var(v) => Some(v),
            Place::Ref(_) => None,
        }),
        StmtKind::If(_, a, b) => wide_var(a).or_else(|| b.as_ref().and_then(wide_var)),
        StmtKind::Loop(b) | StmtKind::While(_, b) => wide_var(b),
        _ => None,
    })
}

/// Which variables their `let` gives a value.
fn lets(b: &Block, init: &mut [bool]) {
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Let(v, a) => init[*v as usize] = a.is_some(),
            StmtKind::If(_, a, b) => {
                lets(a, init);
                if let Some(b) = b {
                    lets(b, init);
                }
            }
            StmtKind::Loop(b) | StmtKind::While(_, b) => lets(b, init),
            _ => {}
        }
    }
}
