//! A decompiler for the game's Lua 5.0 chunks. The source it writes compiles, with `luac -s`, to
//! the bytes it was read from: `luac` is a one-pass compiler whose code follows a few fixed
//! shapes, so the decompiler reads those shapes back instead of analyzing a general control-flow
//! graph.
//!
//! The design follows the compiler. Registers hold the active locals first and the temporaries of
//! the statement being compiled above them, so a value written to the first free register is a
//! temporary until something proves it a local; `lift` keeps those temporaries on a virtual
//! stack and turns them into `local` statements when an instruction reads them out of stack
//! order, a later register use shows the slot is still occupied, or the block ends. `structure`
//! recognizes `if`, `while`, `repeat` and both `for` loops by the jump patterns `lparser.c`
//! emits. `cond` turns the test-and-jump runs of a condition (or of an `and`/`or` expression
//! computed into a register) into one expression by merging neighbours that share exits.
//!
//! Source forms that compile to the same bytes are interchangeable, and the decompiler picks
//! the plainer one: `not (a == b)` is `a ~= b`, `a > b` is `b < a` unless constant order says
//! otherwise, a closed call is only parenthesized where it would otherwise give all its values.
//! Locals are named `l1`, `l2`, parameters `a1`, `a2`; a nested function adds `_<depth>` to the
//! names it declares so they never shadow the upvalues it uses.

mod ast;
mod cond;
mod lift;
mod print;
mod structure;

use std::fmt;

use crate::chunk::Chunk;

/// Why a chunk can't be written as source: the function (named as in the disassembly), the
/// 1-based instruction number the decompiler stopped at, and what it didn't recognize.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecompileError {
    pub function: String,
    pub pc: usize,
    pub reason: &'static str,
}

impl fmt::Display for DecompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}: {}", self.function, self.pc, self.reason)
    }
}

impl std::error::Error for DecompileError {}

/// The source text of `chunk`.
pub fn decompile(chunk: &Chunk) -> Result<String, DecompileError> {
    decompile_with(chunk, None)
}

/// The source text of `chunk` with a comment line naming it: first, or last when a function
/// starts on the first line of the script and the header would move it.
pub fn decompile_with(chunk: &Chunk, header: Option<&str>) -> Result<String, DecompileError> {
    let mut infos = Vec::new();
    let main = lift::function(&chunk.main, "main", 0, &mut infos, Vec::new()).map_err(|f| DecompileError {
        function: f.func,
        pc: f.pc + 1,
        reason: f.reason,
    })?;
    // Functions carry the line they start on, and the printed text has to put them there; the
    // plain layout is tried first, then every statement on one line.
    for compact in 0..3 {
        let mut printer = print::Printer::new(&infos, compact);
        printer.chunk(&main.body);
        let text = printer.finish();
        if let Some(header) = header
            && let Some(placed) = print::place_lines(&text, 2)
        {
            return Ok(format!("-- {header}\n{placed}\n"));
        }
        if let Some(placed) = print::place_lines(&text, 1) {
            return Ok(match header {
                Some(header) => format!("{placed}\n-- {header}\n"),
                None => format!("{placed}\n"),
            });
        }
    }
    Err(DecompileError {
        function: "main".to_owned(),
        pc: 1,
        reason: "function start lines are out of order",
    })
}
