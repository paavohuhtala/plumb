//! SimAntics assembly (`.sasm`): a lossless text form of BHAV resources. The syntax is
//! specified in `docs/formats/sasm.md`. [`forms`] holds the TOML forms of the other coding
//! resources.
//!
//! [`disassemble`] followed by [`assemble`] reproduces every stored byte of a BHAV. Operands
//! the disassembler decodes are printed in decoded form only when re-encoding them gives back
//! the same bytes; anything else is printed as raw bytes.

pub mod asm;
pub mod cursor;
pub mod disasm;
pub mod fields;
pub mod forms;
pub mod mnemonic;
pub mod names;
pub mod operands;
pub mod owner;
pub mod prim;
pub mod prims;
pub mod refs;
pub mod symbols;
pub mod upgrade;

pub use asm::{AsmError, Assembled, assemble, assemble_allocated, assemble_with, declared_trees};
pub use disasm::disassemble;
pub use symbols::{Context, Frame, Layer, Scope, Symbols, Table};
