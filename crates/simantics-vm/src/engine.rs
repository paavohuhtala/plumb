//! Engine primitives: everything the interpreter doesn't run itself goes to an [`Engine`].

use std::collections::HashMap;

use simantics_ir::Node;

use crate::data::Cx;
use crate::error::Error;
use crate::world::ObjectId;

/// What a primitive did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    True,
    False,
    /// Suspend the thread; the same node runs again on a later tick, with the frame's state
    /// word as the primitive left it.
    Yield,
}

impl From<bool> for Outcome {
    fn from(b: bool) -> Self {
        if b { Self::True } else { Self::False }
    }
}

pub trait Engine {
    /// Runs primitive `node` on `cx`'s thread. The frame's state word is zero on a node's
    /// first run.
    fn primitive(&mut self, cx: &mut Cx, node: &Node) -> Result<Outcome, Error>;
}

/// How a stub answers a primitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    Exit(bool),
    /// Yield for this many ticks, then exit.
    Wait {
        ticks: u16,
        then: bool,
    },
    /// Raise this VM error.
    Raise(u16),
}

/// A primitive a stub answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StubCall {
    pub object: ObjectId,
    pub opcode: u8,
    pub operands: [u8; 16],
    pub stack_object: ObjectId,
    pub temps: [i16; 8],
}

/// An [`Engine`] that answers primitives by opcode with configured [`Rule`]s and records each
/// call once, on its first run. Primitives without a rule are unmodelled.
#[derive(Debug, Default, Clone)]
pub struct Stubs {
    pub rules: HashMap<u8, Rule>,
    pub calls: Vec<StubCall>,
}

impl Stubs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stub(mut self, opcode: u8, rule: Rule) -> Self {
        self.rules.insert(opcode, rule);
        self
    }
}

impl Engine for Stubs {
    fn primitive(&mut self, cx: &mut Cx, node: &Node) -> Result<Outcome, Error> {
        let opcode = node.opcode as u8;
        let Some(&rule) = self.rules.get(&opcode) else {
            return Err(Error::unmodelled(format!("primitive {opcode:#04X} has no stub")));
        };
        let state = cx.frame().state;
        if state == 0 {
            self.calls.push(StubCall {
                object: cx.me,
                opcode,
                operands: node.operands,
                stack_object: cx.stack_object(),
                temps: cx.thread.temps,
            });
        }
        Ok(match rule {
            Rule::Exit(b) => b.into(),
            Rule::Raise(code) => return Err(Error::Vm(code)),
            Rule::Wait { ticks, then } => {
                // The state word counts the ticks left, plus one so it isn't zero.
                let left = if state == 0 { ticks + 1 } else { state };
                if left <= 1 {
                    then.into()
                } else {
                    cx.frame_mut().state = left - 1;
                    Outcome::Yield
                }
            }
        })
    }
}
