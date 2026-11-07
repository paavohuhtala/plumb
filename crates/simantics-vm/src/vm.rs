//! The interpreter loop (`docs/research/r3-vm-runtime.md`, "Executing a thread", "Calls and
//! arguments", "Synchronous runs").

use plumb_resources::bhav::Target;
use simantics_asm::operands::CallArgs;
use simantics_ir::{Node, Op, effects};

use crate::check::Before;
use crate::data::Cx;
use crate::engine::{Engine, Outcome};
use crate::error::{Error, Fault, Site};
use crate::program::{DefId, Program};
use crate::thread::{Frame, Thread};
use crate::world::{ObjectId, World};

/// Nodes a thread may run between two yields before error 1101.
pub const ITERATION_LIMIT: u32 = 100_000;
/// The limit while bit 0 of simulator global `0x33` ("Object Error Flags") is set.
const RAISED_ITERATION_LIMIT: u32 = 300_000;
const ERROR_FLAGS_GLOBAL: usize = 0x33;
/// Frames a thread may hold; pushing one more raises 1106.
pub const MAX_DEPTH: usize = 1000;

/// Primitives whose handler result the built-in table discards, always taking the true branch.
const DISCARDS_RESULT: [u8; 10] = [0x07, 0x08, 0x0B, 0x0C, 0x0F, 0x21, 0x30, 0x31, 0x73, 0x7A];
const TUTORIAL: u8 = 0x0A;

/// How a thread's tick ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// A primitive yielded; the thread continues next tick.
    Yielded,
    /// The bottom frame returned with this exit; the thread is idle.
    Returned(bool),
    /// The thread had no frames.
    Idle,
}

enum Step {
    Continue,
    Yield,
    /// The frame above the floor returned.
    Returned(bool),
}

pub struct Vm<E> {
    pub program: Program,
    pub world: World,
    pub engine: E,
    /// Whether each node is checked against its effects in the semantics table (on unless
    /// turned off); see [`crate::check`].
    pub check_effects: bool,
}

/// A thread taken out of its object while it runs.
struct Exec<'a, E> {
    cx: Cx<'a>,
    engine: &'a mut E,
    check_effects: bool,
}

impl<E: Engine> Vm<E> {
    pub fn new(program: Program, world: World, engine: E) -> Self {
        Self {
            program,
            world,
            engine,
            check_effects: true,
        }
    }

    fn with_thread<R>(&mut self, obj: ObjectId, f: impl FnOnce(&mut Exec<E>) -> R) -> R {
        let mut thread = std::mem::take(&mut self.world.object_mut(obj).thread);
        let r = f(&mut Exec {
            cx: Cx {
                program: &self.program,
                world: &mut self.world,
                me: obj,
                thread: &mut thread,
            },
            engine: &mut self.engine,
            check_effects: self.check_effects,
        });
        self.world.object_mut(obj).thread = thread;
        r
    }

    fn limit(&self) -> u32 {
        match self.world.globals.get(ERROR_FLAGS_GLOBAL) {
            Some(g) if g & 1 != 0 => RAISED_ITERATION_LIMIT,
            _ => ITERATION_LIMIT,
        }
    }

    /// Pushes tree `id` on `obj`'s thread, resolved through the object's own tree table.
    pub fn push(&mut self, obj: ObjectId, id: u16, args: &[i16], stack_object: ObjectId) -> Result<(), Fault> {
        let table = self.world.object(obj).def;
        self.with_thread(obj, |x| {
            let r = push_frame(&mut x.cx, table, id, args.to_vec(), stack_object);
            r.map_err(|e| x.fault(e))
        })
    }

    /// Runs `obj`'s thread for one tick: steps until a primitive yields or the bottom frame
    /// returns. An error resets the thread, as the game resets the object.
    pub fn run_tick(&mut self, obj: ObjectId) -> Result<Tick, Fault> {
        let limit = self.limit();
        self.with_thread(obj, |x| {
            if x.cx.thread.is_idle() {
                return Ok(Tick::Idle);
            }
            x.cx.thread.iterations = 0;
            loop {
                match x.step(0, limit) {
                    Ok(Step::Continue) => {}
                    Ok(Step::Yield) => return Ok(Tick::Yielded),
                    Ok(Step::Returned(r)) => return Ok(Tick::Returned(r)),
                    Err(e) => return Err(x.fault(e)),
                }
            }
        })
    }

    /// Runs one tick of every object's thread, in ID order, and returns the errors raised.
    pub fn tick(&mut self) -> Vec<(ObjectId, Fault)> {
        let ids: Vec<ObjectId> = self.world.objects.keys().copied().collect();
        ids.into_iter()
            .filter_map(|id| self.run_tick(id).err().map(|f| (id, f)))
            .collect()
    }

    /// Pushes tree `id` on `obj`'s thread and runs ticks until the thread returns, for at most
    /// `max_ticks`; `None` if it is still running.
    pub fn run(
        &mut self,
        obj: ObjectId,
        id: u16,
        args: &[i16],
        stack_object: ObjectId,
        max_ticks: u32,
    ) -> Result<Option<bool>, Fault> {
        self.push(obj, id, args, stack_object)?;
        for _ in 0..max_ticks {
            match self.run_tick(obj)? {
                Tick::Returned(r) => return Ok(Some(r)),
                Tick::Idle => return Ok(None),
                Tick::Yielded => {}
            }
        }
        Ok(None)
    }

    /// Runs tree `id` to completion within one call on `obj`'s thread, on top of its frames,
    /// with `table`'s tree table and `target` as its stack object: the path check trees take.
    /// It counts iterations from zero and restores the thread's count afterwards; a primitive
    /// that yields raises 1105. Temps are shared with the thread.
    pub fn run_sync(
        &mut self,
        obj: ObjectId,
        table: DefId,
        id: u16,
        args: &[i16],
        target: ObjectId,
    ) -> Result<bool, Fault> {
        let limit = self.limit();
        self.with_thread(obj, |x| {
            let saved = std::mem::replace(&mut x.cx.thread.iterations, 0);
            let floor = x.cx.thread.frames.len();
            let r = (|| {
                push_frame(&mut x.cx, table, id, args.to_vec(), target)?;
                loop {
                    match x.step(floor, limit)? {
                        Step::Continue => {}
                        Step::Yield => return Err(Error::Vm(1105)),
                        Step::Returned(r) => return Ok(r),
                    }
                }
            })();
            x.cx.thread.iterations = saved;
            r.map_err(|e| x.fault(e))
        })
    }
}

/// Pushes a frame for tree `id` through `table`, with `args` as its parameters.
pub(crate) fn push_frame(
    cx: &mut Cx,
    table: DefId,
    id: u16,
    mut args: Vec<i16>,
    stack_object: ObjectId,
) -> Result<(), Error> {
    let tree = cx.program.resolve(table, id)?;
    if tree.nodes.is_empty() {
        return Err(Error::Vm(1000));
    }
    if cx.thread.frames.len() >= MAX_DEPTH {
        return Err(Error::Vm(1106));
    }
    args.resize(tree.args as usize, 0);
    // A "Switch" tree starts at the node its first argument names, unsigned and clamped to the
    // last.
    let node = if tree.tree_type == 4 {
        match args.first() {
            Some(&a) => (a as u16 as usize).min(tree.nodes.len() - 1) as u16,
            None => return Err(Error::unmodelled("switch tree without arguments")),
        }
    } else {
        0
    };
    cx.thread.frames.push(Frame {
        tree_id: id,
        locals: vec![0; tree.locals as usize],
        tree,
        table,
        node,
        state: 0,
        stack_object,
        params: args,
        returned: None,
    });
    Ok(())
}

impl<E: Engine> Exec<'_, E> {
    fn thread(&mut self) -> &mut Thread {
        self.cx.thread
    }

    /// Takes the error out with the stack it was raised on, and resets the thread.
    fn fault(&mut self, error: Error) -> Fault {
        let trace = self
            .cx
            .thread
            .frames
            .iter()
            .map(|f| Site {
                tree: f.tree_id,
                table: f.table,
                node: f.node,
            })
            .collect();
        self.thread().frames.clear();
        Fault { error, trace }
    }

    fn step(&mut self, floor: usize, limit: u32) -> Result<Step, Error> {
        let t = self.thread();
        t.iterations += 1;
        if t.iterations >= limit {
            return Err(Error::Vm(1101));
        }
        let frame = t.frames.last().expect("a running thread has a frame");
        let tree = frame.tree.clone();
        let node = &tree.nodes[frame.node as usize];
        let before = self.check_effects.then(|| Before::take(&self.cx));
        let outcome = match &node.op {
            Op::Expr(e) => Some(self.cx.expression(e)?.into()),
            Op::Call { tree: id, args } => {
                self.call(*id, args)?;
                None
            }
            Op::Other(TUTORIAL) => Some(Outcome::True),
            _ => self.primitive(node)?,
        };
        if let Some(before) = before {
            before.check(&self.cx, node, outcome)?;
        }
        let Some(outcome) = outcome else {
            return Ok(Step::Continue);
        };
        match outcome {
            Outcome::Yield => Ok(Step::Yield),
            Outcome::True => self.transition(true, floor),
            Outcome::False => self.transition(false, floor),
        }
    }

    /// Runs a primitive; `None` when it pushed a frame.
    fn primitive(&mut self, node: &Node) -> Result<Option<Outcome>, Error> {
        let fx = effects(node, None);
        if let Some(code) = fx.error {
            return Err(Error::Vm(code));
        }
        let outcome = match crate::prims::run(&mut self.cx, node) {
            Some(r) => r?,
            None => Some(self.engine.primitive(&mut self.cx, node)?),
        };
        let Some(outcome) = outcome else { return Ok(None) };
        Ok(Some(match outcome {
            Outcome::False if DISCARDS_RESULT.contains(&(node.opcode as u8)) => Outcome::True,
            o => o,
        }))
    }

    /// Pushes the callee of a call node, with the arguments its mode selects.
    fn call(&mut self, id: u16, args: &CallArgs) -> Result<(), Error> {
        let frame = self.cx.frame();
        let (table, stack_object) = (frame.table, frame.stack_object);
        let argc = self.cx.program.resolve(table, id)?.args as usize;
        // The words each mode copies from: the temps, an 8-word buffer, or the operands.
        let source: Vec<i16> = match args {
            CallArgs::Temps => self.cx.thread.temps.to_vec(),
            CallArgs::Params => (0..8).map(|i| frame.params.get(i).copied().unwrap_or(0)).collect(),
            // The decoded arguments leave out trailing zeros, which the callee still reads.
            CallArgs::Literals(words) => (0..8)
                .map(|i| words.get(i).copied().unwrap_or_default() as i16)
                .collect(),
            CallArgs::Values(refs) => {
                // Only the values the callee takes are read.
                let mut v = vec![0; 8];
                for (i, slot) in v.iter_mut().enumerate().take(argc.min(4)) {
                    *slot = self.cx.read(refs.get(i).copied().unwrap_or_default())?;
                }
                v
            }
        };
        if argc > source.len() {
            return Err(Error::unmodelled("a call to a tree with more than 8 parameters"));
        }
        push_frame(&mut self.cx, table, id, source[..argc].to_vec(), stack_object)
    }

    /// Follows the top frame's node's true or false edge: to a node, or out of the tree, where
    /// the caller's node takes its own edge with the result, or runs again if its state word
    /// is set.
    fn transition(&mut self, mut result: bool, floor: usize) -> Result<Step, Error> {
        loop {
            let t = self.thread();
            let frame = t.frames.last_mut().expect("a running thread has a frame");
            let node = &frame.tree.nodes[frame.node as usize];
            let target = if result { node.on_true } else { node.on_false };
            let exit = match target {
                Target::Node(n) => {
                    frame.node = n;
                    frame.state = 0;
                    frame.returned = None;
                    return Ok(Step::Continue);
                }
                Target::True => true,
                Target::False => false,
                Target::Error => return Err(Error::Vm(1100)),
                Target::Invalid(raw) if raw >= 0xFFFB => return Err(Error::Vm(1100)),
                // A node index past the end, 8-bit 0xFB and 0xFC included: the error is at
                // that node.
                Target::Invalid(raw) => {
                    frame.node = raw;
                    return Err(Error::Vm(1104));
                }
            };
            t.frames.pop();
            if t.frames.len() <= floor {
                return Ok(Step::Returned(exit));
            }
            let caller = t.frames.last_mut().expect("above the floor");
            if caller.state != 0 {
                caller.returned = Some(exit);
                return Ok(Step::Continue);
            }
            result = exit;
        }
    }
}
