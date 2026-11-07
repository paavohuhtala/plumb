//! In-game debugger plugin, loaded into The Sims 2 as an `.asi` ([docs/debugger.md]).
//!
//! The spike: hooks the VM's per-node step function and VM error exceptions and writes what it sees
//! to `plumb-debugger.log` next to the plugin. Automation ([`automation`]) runs cheats, posts
//! framework messages and reports the game state for clients of the control channel ([`control`]),
//! which also takes screenshots ([`capture`]).
//!
//! The plugin builds only for `i686-pc-windows-msvc` (`cfg(plugin)`); on other targets the crate
//! holds just the code that can be tested on the host: the RefPack decoder and settings parsing.

#[cfg_attr(not(plugin), allow(dead_code))]
mod decode;
#[cfg_attr(not(plugin), allow(dead_code))]
mod settings;

#[cfg(plugin)]
mod automation;
#[cfg(plugin)]
mod capture;
#[cfg(plugin)]
mod control;
#[cfg(plugin)]
mod detour;
#[cfg(plugin)]
mod entry;
#[cfg(plugin)]
mod game;
#[cfg(plugin)]
mod hooks;
#[cfg(plugin)]
mod log;
#[cfg(plugin)]
mod patches;
#[cfg(plugin)]
mod profile;
#[cfg(plugin)]
mod testing;
#[cfg(plugin)]
mod timers;
