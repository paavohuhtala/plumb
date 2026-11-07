//! Variables: the def–use webs of temps and locals (`docs/sima-design.md`, "Decompiler",
//! level 2). Every use joins the definitions that reach it, and a node that reads and writes a
//! slot (`x += 1`) joins the two, so each web is one variable. A web's address is its slot and
//! its lowest defining node, or entry when the caller's value or a local's zero reaches a use.

use std::collections::BTreeMap;

use sima::ast::DefSite;
use sima::print::SlotKind;
use simantics_ir::dataflow::{self, Flow, SlotSet};
use simantics_ir::{Effects, Push, Slot, Tree};

use crate::Program;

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

/// The webs of temps and locals at each node; `results` (a temp mask) are what the true exit
/// reads, at [`sima::print::EXIT`].
pub fn webs(tree: &Tree, fx: &[Effects], env: &dyn Program, results: u8) -> Webs {
    let flow = Flow::new(tree, fx, |i| match fx[i].push {
        Push::Tree(id) => env.callee_summary(id),
        _ => None,
    });
    let keep = |s: Slot| match s {
        Slot::Local(i) => i < u16::from(tree.locals),
        s => kind(s).is_some(),
    };
    let w = dataflow::webs_reading(tree, &flow, keep, SlotSet::temps(results));
    let site = |k: usize| match (w.entry[k], w.first[k]) {
        (false, Some(n)) => DefSite::Node(n as u16),
        _ => DefSite::Entry,
    };
    w.at.iter()
        .map(|(&(n, slot), &k)| {
            let (kind, index) = kind(slot).unwrap();
            let n = if n == dataflow::Webs::EXIT {
                sima::print::EXIT
            } else {
                n as u16
            };
            ((n, kind, index), site(k))
        })
        .collect()
}
