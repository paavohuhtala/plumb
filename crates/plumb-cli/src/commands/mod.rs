//! One module per command or command group. Each owns its clap types and a `run`, so `main.rs`
//! only names the top-level commands. Design: `docs/cli-design.md`.

pub mod browse;
pub mod clone;
pub mod daemon;
pub mod fmt;
pub mod game;
pub mod index;
pub mod lsp;
pub mod lua;
pub mod package;
pub mod project;
pub mod resource;
pub mod saves;
pub mod sima;
pub mod survey;
pub mod workshop;

/// A `u32` in hex, with or without `0x`.
pub fn parse_hex(s: &str) -> Result<u32, std::num::ParseIntError> {
    u32::from_str_radix(s.trim_start_matches("0x"), 16)
}
