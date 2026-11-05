//! Runs against the game's `objects.package`, named by `PLUMB_OBJECTS_PACKAGE`; skipped when
//! it isn't set. Run with `cargo test -p simantics-vm --test game -- --nocapture`.

use std::collections::BTreeMap;

use plumb_core::Package;
use simantics_vm::{Error, GLOBAL_GROUP, Program, Resource, Stubs, Tick, Vm, World};

#[test]
fn every_global_tree_runs_or_stops_on_something_named() {
    let Ok(path) = std::env::var("PLUMB_OBJECTS_PACKAGE") else {
        eprintln!("PLUMB_OBJECTS_PACKAGE not set; skipped");
        return;
    };
    let package = Package::open(&path).expect("package opens");
    let data: Vec<_> = package
        .entries
        .iter()
        .map(|e| (e.key, package.read(e).expect("entry reads").into_owned()))
        .collect();
    let (program, report) = Program::load(data.iter().map(|(k, d)| Resource {
        type_id: k.type_id,
        group: k.group,
        instance: k.instance,
        data: d,
    }));
    println!(
        "{} definitions, {} trees, {} constant tables, {} unreadable",
        report.defs,
        report.trees,
        report.constants,
        report.unreadable.len()
    );
    assert!(report.defs > 100 && report.trees > 1000);

    let globals: Vec<u16> = data
        .iter()
        .filter(|(k, _)| k.type_id == plumb_core::TypeId::BHAV && k.group == GLOBAL_GROUP)
        .map(|(k, _)| k.instance as u16)
        .collect();
    let mut vm = Vm::new(program, World::new(), Stubs::new());
    let mut outcomes: BTreeMap<String, usize> = BTreeMap::new();
    for id in globals {
        let me = vm.world.instantiate(&vm.program, 0);
        let outcome = match vm.push(me, id, &[], 0).and_then(|_| vm.run_tick(me)) {
            Ok(Tick::Returned(r)) => format!("returned {r}"),
            Ok(t) => format!("{t:?}"),
            Err(f) => match f.error {
                Error::Vm(code) => format!("VM error {code}"),
                Error::Unmodelled(what) => {
                    let what = what.split(" past").next().unwrap_or(&what).to_string();
                    format!("unmodelled: {what}")
                }
            },
        };
        *outcomes.entry(outcome).or_default() += 1;
        vm.world.objects.remove(&me);
    }
    let mut sorted: Vec<_> = outcomes.into_iter().collect();
    sorted.sort_by_key(|o| std::cmp::Reverse(o.1));
    for (outcome, n) in sorted.iter().take(25) {
        println!("{n:6}  {outcome}");
    }
}
