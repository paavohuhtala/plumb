//! The shared model of SimAntics code that the compiler, the decompiler, the interpreter and
//! the analyses build on (`docs/sima-design.md`, "Shared infrastructure"): the node IR and the
//! primitive semantics table, control flow and data flow over them, and effect summaries over the call graph.

pub mod cfg;
pub mod dataflow;
pub mod generic;
pub mod ir;
pub mod semantics;
pub mod summary;

pub use ir::{Node, Op, Tree};
pub use semantics::{Effects, FalseExit, Push, Slot, World, Write, commute, effects};
pub use summary::{Summary, Unit, summarize};
