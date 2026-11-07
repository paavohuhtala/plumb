//! The Sima language (`docs/sima-reference.md`): its syntax tree, the parser and the formatter.
//! Name resolution and types join as the language grows.

pub mod ast;
pub mod library;
pub mod lower;
pub mod parse;
pub mod print;
pub mod program;
pub mod types;
pub mod wrapper;
