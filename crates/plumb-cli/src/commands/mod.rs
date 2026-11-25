//! One module per command or command group. Each owns its clap types and a `run`, so `main.rs`
//! only names the top-level commands. Design: `docs/cli-design.md`.

pub mod clone;
pub mod daemon;
pub mod fmt;
pub mod game;
pub mod index;
pub mod lsp;
pub mod lua;
pub mod mods;
pub mod package;
pub mod project;
pub mod resource;
pub mod save;
pub mod saves;
pub mod sima;
pub mod survey;
pub mod workshop;

/// A `u32` in hex, with or without `0x`.
pub fn parse_hex(s: &str) -> Result<u32, std::num::ParseIntError> {
    u32::from_str_radix(s.trim_start_matches("0x"), 16)
}

/// How a query prints its answer: the text the MCP tool of the same name answers, or with `--json`
/// the `plumb-api` type the daemon's route returns.
#[derive(Clone, Copy)]
pub struct Out {
    pub json: bool,
}

impl Out {
    pub fn print<T: serde::Serialize>(self, value: &T, text: impl FnOnce(&T) -> String) -> anyhow::Result<()> {
        if self.json {
            println!("{}", serde_json::to_string_pretty(value)?);
        } else {
            print!("{}", text(value));
        }
        Ok(())
    }
}
