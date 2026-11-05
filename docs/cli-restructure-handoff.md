# CLI restructure: handoff for replanning

A handoff note for agents with plans or branches that name `plumb` commands or touch `crates/plumb-cli`. The design itself is [cli-design.md](cli-design.md); this note says what changed, so existing plans can be brought in line. Delete it once the plans in flight are updated.

## What to do with a plan

1. Search the plan for `plumb <command>` and replace each old name using the table below.
2. Place every command the plan adds by the rules in [Where new commands go](#where-new-commands-go), not as a new top-level command.
3. If the plan adds an MCP read tool, add `plumb resource <tool>` with the same name in the same change. A test fails otherwise.
4. If the plan edits files under `crates/plumb-cli/src/`, rebase it onto the [new layout](#code-layout).
5. If the plan adds an option every command needs (a project folder, say), make it a global option on `Cli` in `main.rs` and read it through `Context`, not per command.

## Renamed commands

| Before | Now |
|---|---|
| `plumb ls <package>` | `plumb package ls <package>` |
| `plumb str <package> <group> <instance> [--language n]` | `plumb resource read STR#/<group>/<instance> --package <package>` (prints the TOML form with every language; no `--language`) |
| `plumb disasm <package> …` | `plumb package disasm <package> …` |
| `plumb asm <source> …` | `plumb package asm <source> …` |
| `plumb index` | `plumb index update` |
| `plumb read <key>` | `plumb resource read <key>` |
| `plumb refs <key>` | `plumb resource references <key>` (alias `refs`) |
| `plumb overrides <key>` | `plumb resource overrides <key>` |
| `plumb history <key>` | `plumb resource history <key>` |
| `plumb search <text>` | `plumb resource search <text>` |
| `plumb serve` | `plumb daemon run` (`serve` stays as a hidden alias) |
| `plumb stop` | `plumb daemon stop` (`stop` stays as a hidden alias) |
| `plumb inventory [--out d]` | `plumb survey inventory [--out d]` |
| `plumb browse …` | unchanged, hidden from help; retired once the web UI's object view replaces it |

`resource` has the alias `res` and `package` has `pkg`. Unchanged: `unpack`, `build`, `set`, `extract`, `clone`, `ide`, `mcp` and every `survey` kind.

## New and changed behaviour

- `--db` is a global option, like `--config`: it goes before or after the subcommand, and every command that opens the indexes or finds the daemon honours it.
- `plumb resource read <key> --package <file>` reads one resource from a package file, with names from that package alone. Keys take the same form as everywhere else (`BHAV/7F001234/1001`, `plumb:` prefix optional, `local:<stem>` for the local group).
- `plumb index status` prints each index file, its size, when it was last updated and its counts, without updating it.
- `plumb daemon status` prints the running daemon's address, process ID, version and log file, or that none is running.
- Report output (`survey *`, `browse`) defaults to `docs/local/<name>` next to the config file, not relative to the working directory. `survey inventory` writes to `docs/local/survey/` like the other surveys (it used to have its own `docs/local/inventory/`).
- MCP tool descriptions name the new commands (`Same as plumb resource overrides`), and the override-stack text points to `plumb resource history`.
- The daemon logs as `plumb daemon:` and is started in the background as `plumb --config <file> daemon run [--db <file>]`.

## Code layout

| Before | Now |
|---|---|
| `src/main.rs` (command definitions, dispatch, `ls`, `str`, `unpack`, `build`, `set`) | `src/main.rs` (top-level `Command` enum and dispatch only), `src/context.rs`, `src/commands/project.rs` (`unpack`, `build`, `set`) |
| `src/sasm.rs` | `src/commands/package.rs` (also `ls`) |
| `src/index.rs` | split into `src/commands/index.rs`, `src/commands/resource.rs`, `src/commands/daemon.rs` (`daemon *`, `ide`, `mcp`, `start_daemon`) |
| `src/workshop.rs` | `src/commands/workshop.rs` |
| `src/browse.rs` | `src/commands/browse.rs` |
| `src/inventory.rs` | `src/commands/survey/inventory.rs` |
| `src/survey/*` | `src/commands/survey/*` (contents unchanged apart from `mod.rs`) |

- Each module owns its clap types and a `run`. `Context` (`src/context.rs`) holds the global options and loads `Config` and the index `Setup` on first use; use `cx.config()?`, `cx.setup()?`, `cx.db()` and `cx.daemon_file()?` instead of calling `Config::load` or building a `Setup`.
- `parse_hex` lives in `src/commands/mod.rs`. `Config::local_dir(name)` gives the default report folder.
- `plumb-server` gained `mcp_tool_names()`, used by the parity test in `main.rs`.
- Rebasing a branch: edits to `src/survey/*`, `src/workshop.rs` and `src/browse.rs` follow the renames. A new top-level variant or match arm in the old `main.rs` becomes a module under `commands/` (or a variant in an existing group's enum) plus one variant in the new `main.rs`.

## Where new commands go

| Planned command | Place |
|---|---|
| new project, check, deploy, fmt, test | top-level verbs (`plumb new`, `plumb check`, `plumb deploy`, `plumb fmt`, `plumb test`) |
| LSP and DAP stdio proxies | top level, next to `mcp` (`plumb lsp`, `plumb dap`) |
| callers, callees, resolve, diff of two keys, annotate, decompile one tree | `plumb resource …` |
| diff of two package files | `plumb package diff` |
| read-only SQL over the index | `plumb index sql` |
| conflict report, merged-mod builder | `plumb mods conflicts`, `plumb mods merge` |
| in-game debugger plugin | `plumb live install`, `plumb live uninstall`, `plumb live status` |
| decompile round trip and other corpus gates | `plumb survey <kind>` (`survey decompile`) |
| generated Sima standard library | `plumb stdlib dump` |

The docs already use these names (`language-mockups.md`, `toolchain-plan.md`, `research/r4-extender-sims2tools-mermaid.md`). If a plan names a command not covered here, put it in the group of the thing it acts on, at most two levels deep, and add it to the tree in [cli-design.md](cli-design.md).
