//! Lua 5.0 precompiled chunks as The Sims 2 ships them (`objLua` and `globalObjLua` scripts):
//! a byte-exact reader and writer for the prototype tree, instruction encoding, a
//! disassembler, and a decompiler whose source compiles back to the same bytes. The game's Lua
//! is the stock 5.0.3 virtual machine on 32-bit little-endian x86.
//!
//! [`Chunk::read`] followed by [`Chunk::write`] reproduces its input. The format follows
//! `ldump.c` and `lundump.c` of Lua 5.0.3 and the instruction set `lopcodes.h`.

pub mod chunk;
pub mod decompile;
pub mod disasm;
pub mod facts;
pub mod op;

pub use chunk::{Chunk, Constant, Error, ErrorKind, HEADER, LocVar, LuaStr, Proto};
pub use disasm::listing;
pub use facts::{Fact, Facts, SlotUse, facts};
pub use op::{Instruction, OpCode, OpMode, Rk};
