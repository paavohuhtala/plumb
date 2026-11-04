//! The shared model of SimAntics code that the compiler, the decompiler, the interpreter and
//! the analyses build on (`docs/sima-design.md`, "Shared infrastructure"): the node IR and the
//! primitive semantics table, and control flow over them.

pub mod cfg;
pub mod dataflow;
pub mod generic;
pub mod ir;
pub mod semantics;

pub use ir::{Node, Op, Tree};
pub use semantics::{Effects, FalseExit, Push, Slot, World, Write, effects};
