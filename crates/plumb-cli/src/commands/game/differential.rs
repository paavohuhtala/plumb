//! `plumb game test --vm`: runs a suite's tests in the interpreter (`simantics-vm`) as well, so
//! its results can be compared with the game's (`docs/in-game-tests.md#the-vm-differential`).
//!
//! The interpreter loads the test package and runs each test synchronously, as the plugin does,
//! in a small world of its own: two plain objects, two Sims and the test controller. Its copy of
//! the report tree `0x0FFF` runs a primitive the interpreter hands to the engine here, which
//! records the checks. Timed tests aren't run: they need the clock and Sleep.

use anyhow::{Context as _, Result};
use plumb_core::Package;
use serde_json::{Value, json};
use simantics_vm::{Cx, Def, Engine, Error, Fault, GLOBAL_GROUP, ObjectId, Outcome, Program, Resource, Vm, World};

use super::{Suite, SuiteTest};

const REPORT_TREE: u16 = 0x0FFF;
const CONTROLLER_GUID: u32 = 0x50C2_FC01;
/// The report tree's node: Get Distance To, which the interpreter leaves to the engine and whose
/// result the game's table discards anyway.
const REPORT_OPCODE: u16 = 0x0B;
const REPORT_SASM: &str = r#"bhav 0x0FFF "Plumb Test - Report (VM)" {
    args check, actual, expected
    distance [] -> true else true
}"#;
/// Groups of the world's own definitions, outside the ranges the game uses.
const PLAIN_GROUP: u32 = 0x7F00_0001;
const SIM_GROUP: u32 = 0x7F00_0002;
/// Attributes of the world's own objects.
const ATTRIBUTES: usize = 8;

/// Records the report tree's checks; every other engine primitive is unmodelled.
#[derive(Default)]
struct Recorder {
    reports: Vec<Value>,
}

impl Engine for Recorder {
    fn primitive(&mut self, cx: &mut Cx, node: &simantics_ir::Node) -> Result<Outcome, Error> {
        let frame = cx.frame();
        if node.opcode == REPORT_OPCODE && frame.tree_id == REPORT_TREE && frame.params.len() >= 3 {
            self.reports.push(json!({
                "check": frame.params[0],
                "actual": frame.params[1],
                "expected": frame.params[2],
            }));
            return Ok(Outcome::True);
        }
        Err(Error::Unmodelled(format!(
            "primitive {:#04X} has no engine in the differential",
            node.opcode
        )))
    }
}

pub struct Differential {
    vm: Vm<Recorder>,
    controller: ObjectId,
}

impl Differential {
    /// Loads the built test package and sets up the world.
    pub fn new(package: Vec<u8>) -> Result<Self> {
        let package = Package::parse(package).context("reading the test package")?;
        let data: Vec<_> = package
            .entries
            .iter()
            .map(|e| Ok((e.key, package.read(e)?.into_owned())))
            .collect::<Result<_>>()?;
        let (mut program, report) = Program::load(data.iter().map(|(k, d)| Resource {
            type_id: k.type_id,
            group: k.group,
            instance: k.instance,
            data: d,
        }));
        anyhow::ensure!(
            report.unreadable.is_empty(),
            "the interpreter couldn't read {:?}",
            report.unreadable
        );
        program
            .add_sasm(GLOBAL_GROUP, REPORT_SASM)
            .map_err(|e| anyhow::anyhow!("the VM report tree: {e}"))?;
        let controller_def = program
            .def_by_guid(CONTROLLER_GUID)
            .context("the test package has no controller")?;
        let mut plain = Def::new(0x7F00_0001, PLAIN_GROUP, None);
        plain.attributes = ATTRIBUTES;
        let plain = program.add_def(plain);
        let mut sim = Def::new(0x7F00_0002, SIM_GROUP, None);
        sim.attributes = ATTRIBUTES;
        let sim = program.add_def(sim);

        let mut world = World::new();
        world.instantiate(&program, plain);
        world.instantiate(&program, plain);
        world.add_person(sim, ATTRIBUTES);
        world.add_person(sim, ATTRIBUTES);
        let controller = world.instantiate(&program, controller_def);
        Ok(Self {
            vm: Vm::new(program, world, Recorder::default()),
            controller,
        })
    }

    /// Runs a test the way `run_test` does: synchronously, on Me's thread with its own tree
    /// table and stack object 0. The outcome has the shape the plugin replies with.
    pub fn run(&mut self, test: &SuiteTest) -> Value {
        if test.minutes.is_some() {
            return json!({ "result": "skipped", "message": "timed tests need the clock" });
        }
        let me = if test.controller {
            Some(self.controller)
        } else {
            let objects = &self.vm.world.objects;
            objects
                .iter()
                .find(|(_, o)| test.guid.is_none_or(|g| self.vm.program.def(o.def).guid == g))
                .map(|(&id, _)| id)
        };
        let Some(me) = me else {
            return json!({ "result": "failed", "message": "no matching object in the VM's world" });
        };
        let table = self.vm.world.object(me).def;
        self.vm.world.object_mut(me).thread.temps = [0; 8];
        self.vm.engine.reports.clear();
        let args: Vec<i16> = test.args.iter().map(|&a| a as i16).collect();
        let result = self.vm.run_sync(me, table, test.tree, &args, 0);
        let reports = Value::Array(std::mem::take(&mut self.vm.engine.reports));
        match result {
            Ok(exit) => json!({ "result": exit.to_string(), "me": me, "reports": reports }),
            Err(Fault { error, trace }) => {
                let site = trace
                    .last()
                    .map_or(json!(null), |s| json!({ "tree": s.tree, "node": s.node }));
                match error {
                    Error::Vm(code) => json!({
                        "result": "error",
                        "me": me,
                        "reports": reports,
                        "error": { "code": code, "tree": site["tree"], "node": site["node"] },
                    }),
                    Error::Unmodelled(what) => json!({
                        "result": "unmodelled",
                        "me": me,
                        "reports": reports,
                        "message": what,
                        "at": site,
                    }),
                }
            }
        }
    }
}

/// Where the interpreter's outcome differs from the game's: the exit, the error code and site,
/// or a check's actual value. `None` when they agree.
pub fn difference(game: &Value, vm: &Value) -> Option<String> {
    let describe = |o: &Value| match o["result"].as_str() {
        Some("error") => format!(
            "error {} at tree 0x{:04X} node {}",
            o["error"]["code"],
            o["error"]["tree"].as_u64().unwrap_or(0),
            o["error"]["node"]
        ),
        Some("unmodelled") => format!("unmodelled: {}", o["message"].as_str().unwrap_or("")),
        Some(r) => r.to_owned(),
        None => "?".to_owned(),
    };
    let (g, v) = (describe(game), describe(vm));
    if g != v {
        return Some(format!("game {g}, VM {v}"));
    }
    let checks = |o: &Value| -> Vec<(Value, Value)> {
        o["reports"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| (r["check"].clone(), r["actual"].clone()))
            .collect()
    };
    let (gc, vc) = (checks(game), checks(vm));
    if gc != vc {
        let show = |c: &[(Value, Value)]| {
            c.iter()
                .map(|(check, actual)| format!("{check}: {actual}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        return Some(format!("checks: game {}, VM {}", show(&gc), show(&vc)));
    }
    None
}

/// The suite's tests in the interpreter, in order, filtered like the game run.
pub fn run_suite(package: Vec<u8>, suite: &Suite, filter: Option<&str>) -> Result<Vec<(usize, Value)>> {
    let mut differential = Differential::new(package)?;
    Ok(suite
        .tests
        .iter()
        .enumerate()
        .filter(|(_, t)| filter.is_none_or(|f| t.name.contains(f)))
        .map(|(i, t)| (i, differential.run(t)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differences_name_the_exit_error_or_check() {
        let t = json!({ "result": "true", "reports": [{ "check": 1, "actual": 5, "expected": 5 }] });
        assert_eq!(difference(&t, &t), None);
        let f = json!({ "result": "false", "reports": [] });
        assert_eq!(difference(&t, &f).unwrap(), "game true, VM false");
        let e = json!({ "result": "error", "error": { "code": 13, "tree": 3844, "node": 1 } });
        assert_eq!(
            difference(&e, &t).unwrap(),
            "game error 13 at tree 0x0F04 node 1, VM true"
        );
        let other = json!({ "result": "true", "reports": [{ "check": 1, "actual": 4, "expected": 5 }] });
        assert_eq!(difference(&t, &other).unwrap(), "checks: game 1: 5, VM 1: 4");
    }
}
