//! A SimAntics interpreter (`docs/sima-design.md`, "Interpreter"): threads and frames, calls
//! and their argument modes, exits and VM errors, iteration and depth limits, synchronous runs,
//! tree tables and call resolution, constants and Expression, as confirmed in
//! `docs/research/r3-vm-runtime.md`.
//!
//! The world is data only: objects with attributes, object data, arrays, person data and
//! motives, the simulator globals and the household's funds. The interpreter runs the
//! primitives over that data itself (Test Object Type, Array Operation, Alter Budget, Run
//! Functional Tree); every other primitive goes to an [`Engine`], and [`Stubs`] answers them
//! with configured results and records the calls. Behaviour the research hasn't confirmed
//! raises [`Error::Unmodelled`] rather than guessing, so a test that reaches it fails loudly.

mod check;
mod data;
mod engine;
mod error;
mod expr;
mod load;
mod prims;
mod program;
mod thread;
mod vm;
mod world;

pub use data::Cx;
pub use engine::{Engine, Outcome, Rule, StubCall, Stubs};
pub use error::{Error, Fault, Site};
pub use load::{LoadReport, Resource};
pub use program::{Def, DefId, EntryPoint, GLOBAL_GROUP, Program};
pub use thread::{Frame, Thread};
pub use vm::{ITERATION_LIMIT, MAX_DEPTH, Tick, Vm};
pub use world::{Object, ObjectId, Person, World};
