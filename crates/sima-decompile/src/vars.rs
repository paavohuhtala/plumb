//! Variables: the def–use webs of temps and locals (`docs/sima-design.md`, "Decompiler",
//! level 2). Every use joins the definitions that reach it, and a node that reads and writes a
//! slot (`x += 1`) joins the two, so each web is one variable. A web's address is its slot and
//! its lowest defining node, or entry when the caller's value or a local's zero reaches a use.

use std::collections::{BTreeMap, HashMap};

use sima::print::{DefSite, SlotKind};
use simantics_ir::dataflow::{Flow, Site, reaching};
use simantics_ir::{Effects, Push, Slot, Tree};

use crate::Env;

/// The web of each slot a node reads or writes: (node, slot kind, index) → where the web is
/// first defined.
pub type Webs = BTreeMap<(u16, SlotKind, u16), DefSite>;

fn kind(slot: Slot) -> Option<(SlotKind, u16)> {
    match slot {
        Slot::Temp(i) => Some((SlotKind::Temp, i)),
        Slot::Local(i) => Some((SlotKind::Local, i)),
        _ => None,
    }
}

pub fn webs(tree: &Tree, fx: &[Effects], env: &dyn Env) -> Webs {
    if tree.nodes.is_empty() {
        return Webs::new();
    }
    let flow = Flow::new(tree, fx, |i| match fx[i].push {
        Push::Tree(id) => env.callee_summary(id),
        _ => None,
    });
    let reach = reaching(tree, &flow);
    let reachable = flow.reachable();
    let index: HashMap<_, usize> = reach.defs.iter().enumerate().map(|(i, d)| (*d, i)).collect();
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
    // A use's web, by one of its reaching definitions.
    let mut uses: Vec<((u16, Slot), usize)> = Vec::new();
    for n in (0..tree.nodes.len()).filter(|&n| reachable[n]) {
        for slot in flow.nodes[n].uses.iter().filter(|&s| kind(s).is_some()) {
            let defs: Vec<usize> = reach.of(n, slot).map(|d| index[d]).collect();
            for w in defs.windows(2) {
                union(&mut parent, w[0], w[1]);
            }
            if let Some(&d) = defs.first() {
                uses.push(((n as u16, slot), d));
            }
        }
    }
    // A node's own definitions of a slot it reads belong to that use's web.
    let mut defs_at: Vec<((u16, Slot), usize)> = Vec::new();
    for (i, d) in reach.defs.iter().enumerate() {
        if let Site::Node(n) = d.site
            && kind(d.slot).is_some()
            && reachable[n as usize]
        {
            defs_at.push(((n as u16, d.slot), i));
        }
    }
    let use_of: HashMap<(u16, Slot), usize> = uses.iter().copied().collect();
    for &(at, d) in &defs_at {
        if let Some(&u) = use_of.get(&at) {
            union(&mut parent, d, u);
        }
    }
    // Each web's address: entry if an entry value reaches it, else its lowest defining node.
    let mut site: HashMap<usize, DefSite> = HashMap::new();
    for (i, d) in reach.defs.iter().enumerate() {
        let root = find(&mut parent, i);
        let s = match d.site {
            Site::Entry => DefSite::Entry,
            Site::Node(n) => DefSite::Node(n as u16),
        };
        site.entry(root).and_modify(|e| *e = (*e).min(s)).or_insert(s);
    }
    let mut out = Webs::new();
    for ((n, slot), d) in uses.into_iter().chain(defs_at) {
        let (k, i) = kind(slot).unwrap();
        let root = find(&mut parent, d);
        out.entry((n, k, i)).or_insert(site[&root]);
    }
    out
}
