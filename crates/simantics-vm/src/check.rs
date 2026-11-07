//! A check that each node the interpreter runs stays within its effects in the semantics table
//! ([`simantics_ir::effects`]): the temps, params, locals and stack object it changes are ones
//! the table says it writes, it changes world data only if the table says it touches the world,
//! and it takes only the exits the table allows. A node that pushes a frame is checked
//! for its exit only, since the pushed tree's nodes are checked as they run. A difference is a
//! fault, so every interpreter run, the in-game suites' differential runs included, checks the
//! table too.

use simantics_ir::semantics::{FalseExit, Push, Slot, World as Reach, Write};
use simantics_ir::{Node, effects};

use crate::data::Cx;
use crate::engine::Outcome;
use crate::error::Error;
use crate::world::{ObjectId, World};

/// The state a node can change, from before it runs.
pub(crate) struct Before {
    depth: usize,
    temps: [i16; 8],
    params: Vec<i16>,
    locals: Vec<i16>,
    stack_object: ObjectId,
    world: WorldData,
}

/// World data a node can write, without the threads.
#[derive(PartialEq)]
struct WorldData {
    globals: Vec<i16>,
    funds: i32,
    objects: Vec<ObjectData>,
}

#[derive(PartialEq)]
struct ObjectData {
    id: ObjectId,
    attrs: Vec<i16>,
    data: Vec<i16>,
    arrays: Vec<Vec<i16>>,
    array_index: Vec<i16>,
    person: Option<(Vec<i16>, Vec<f32>)>,
    sleep_counter: i16,
}

impl WorldData {
    fn of(w: &World) -> Self {
        Self {
            globals: w.globals.clone(),
            funds: w.funds,
            objects: w
                .objects
                .iter()
                .map(|(&id, o)| ObjectData {
                    id,
                    attrs: o.attrs.clone(),
                    data: o.data.clone(),
                    arrays: o.arrays.clone(),
                    array_index: o.array_index.clone(),
                    person: o.person.as_ref().map(|p| (p.data.clone(), p.motives.clone())),
                    sleep_counter: o.sleep_counter,
                })
                .collect(),
        }
    }
}

impl Before {
    pub(crate) fn take(cx: &Cx) -> Self {
        let frame = cx.frame();
        Self {
            depth: cx.thread.frames.len(),
            temps: cx.thread.temps,
            params: frame.params.clone(),
            locals: frame.locals.clone(),
            stack_object: frame.stack_object,
            world: WorldData::of(cx.world),
        }
    }

    /// Checks what `node` did, which ended with `outcome` (`None` when it pushed a frame).
    pub(crate) fn check(&self, cx: &Cx, node: &Node, outcome: Option<Outcome>) -> Result<(), Error> {
        let fx = effects(node, None);
        let fail = |what: String| {
            Err(Error::unmodelled(format!(
                "opcode {:#06X} {what}, outside its effects in the semantics table",
                node.opcode
            )))
        };
        match outcome {
            Some(Outcome::False) if matches!(fx.false_exit, FalseExit::Never) => {
                return fail("took its false exit".to_owned());
            }
            Some(Outcome::True) if matches!(fx.false_exit, FalseExit::Always) => {
                return fail("took its true exit".to_owned());
            }
            Some(Outcome::Yield) if !fx.yields => return fail("yielded".to_owned()),
            None if fx.push == Push::None => return fail("pushed a frame".to_owned()),
            _ => {}
        }
        if fx.push != Push::None {
            return Ok(());
        }
        let writes = |slot: Slot, any: Slot| {
            [slot, any]
                .iter()
                .filter_map(|&s| fx.write_of(s))
                .any(|w| w != Write::OnTrue || outcome == Some(Outcome::True))
        };
        for (i, (a, b)) in self.temps.iter().zip(&cx.thread.temps).enumerate() {
            if a != b && !writes(Slot::Temp(i as u16), Slot::AnyTemp) {
                return fail(format!("wrote temp {i}"));
            }
        }
        // The node's frame, which is still on top: a node that returns is a transition after it.
        let frame = &cx.thread.frames[self.depth - 1];
        for (i, (a, b)) in self.params.iter().zip(&frame.params).enumerate() {
            if a != b && !writes(Slot::Param(i as u16), Slot::AnyParam) {
                return fail(format!("wrote param {i}"));
            }
        }
        for (i, (a, b)) in self.locals.iter().zip(&frame.locals).enumerate() {
            if a != b && !writes(Slot::Local(i as u16), Slot::AnyLocal) {
                return fail(format!("wrote local {i}"));
            }
        }
        if self.stack_object != frame.stack_object && !writes(Slot::StackObject, Slot::StackObject) {
            return fail("wrote the stack object".to_owned());
        }
        // World data includes state without a data reference, such as funds and arrays.
        let touches_world = fx.world != Reach::Pure;
        if !touches_world && self.world != WorldData::of(cx.world) {
            return fail("wrote world data".to_owned());
        }
        Ok(())
    }
}
