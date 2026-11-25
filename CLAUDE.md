# Plumb

A modern toolchain and IDE for The Sims 2 modding: text and asset sources for game resources that build into `.package` files, a high-level language (Sima) that compiles to SimAntics, a whole-game analysis database, and a "Ghidra for The Sims 2" on top of it.

Names: **Plumb** (toolchain, `plumb` CLI), **PlumbEd** (IDE), **Sima** (language). Don't use "ts2", "Sims" or "Sim" as product names; "TS2" as the game's abbreviation is fine. The repo folder stays `ts2modtools`.

## Goals

- **Version control.** Every mod lives in git as text and standard asset files and builds into a package from them.
- **Compatibility.** Conflicts between mods are visible, explainable and, where possible, mechanically resolvable.
- **Understanding the game.** The shipped SimAntics corpus is readable, searchable, cross-referenced and annotatable, for modders and agents.
- **Approachable scripting.** Sima for SimAntics, plus docs and typings for the game's Lua.

## Architecture

Every user-facing tool is a client of the same core:

```
core crates → analysis database → CLI / daemon (HTTP API, MCP, LSP) → web IDE, VS Code, agents
```

| Crate / folder | Role |
|---|---|
| `plumb-core` | RefPack, DBPF read/write, install locator, load-order emulation, resource keys |
| `plumb-resources` | Typed parse/serialize for coding resources (BHAV, OBJD, TTAB, STR#, …); unknown types pass through raw |
| `lua50` | Lua 5.0 precompiled chunks (the game's objLua/globalObjLua scripts): byte-exact read/write, instruction encoding, disassembler, decompiler to source `luac -s` compiles back to the same bytes |
| `simantics-asm` | `.sasm` assembler/disassembler, TOML text forms for supporting resources, refs |
| `simantics-ir` | Node IR, primitive semantics table, CFG, dataflow, effect summaries |
| `simantics-vm` | SimAntics interpreter over a data-only world, engine primitives behind stubs |
| `plumb-source` | Source trees: layout, per-resource files, diagnostics, field edits; object extract, clone and fork (`workshop`) |
| `plumb-db` | SQLite game and user indexes: override stacks, content hashes, history, field diffs, xrefs, search |
| `plumb-save` | Neighbourhood saves: layout, consistent reads, typed SDSC/SREL/FAMI/NGBH/… with raw tails; working copies and field edits |
| `plumb-server`, `plumb-api` | Daemon (axum HTTP + WebSocket + MCP); API types exported to TypeScript via ts-rs (`cargo test -p plumb-api`) |
| `plumb-mods` | Plumb Launcher's core: installs, profiles, inventory with package digests, grouping, launching ([mod-manager-design.md](docs/mod-manager-design.md)) |
| `plumb-launcher` | Plumb Launcher, the Slint app for players; UI in `ui/*.slint` |
| `plumb-cli` | The `plumb` binary; command tree in `docs/cli-design.md` |
| `plumb-debugger` | In-game debugger: a 32-bit `.asi` plugin hooking the SimAntics VM |
| `web/` | PlumbEd web UI (React, Vite, pnpm), embedded in and served by the daemon; conventions in `web/README.md` |
| `editors/vscode/` | VS Code extension: client for `plumb lsp`, grammars, daemon status (pnpm) |
| `docs/` | Plan (`toolchain-plan.md`), design docs, `formats/` specs, `research/` findings |
| `design/mockups/` | IDE mockups |

## Principles

- **Target the fully patched game** (final engine, in practice Ultimate/Legacy Collection). Engine features such as Lua prim `0x7E` are always available; the content baseline is the base game, and any EP/SP content is an explicit dependency.
- **Fidelity.** Unpack → build gives an object that behaves and looks the same in game. Coding resources round-trip to the same decompressed resources, since that is easy and the strongest test: corpus surveys must show 0 mismatches. The exception is trees written as Sima, which build to equivalent trees rather than identical ones; extraction writes `.sasm` by default and Sima is opt-in. Never recompress an already-compressed texture. Pipelines must be testable automatically and content-addressed, so caching works; make output deterministic where that is easy, not where it doesn't help. Keep default gates light, since full surveys are heavy.
- **Model what the game actually does.** Decode resources the way the game reads them; confirm semantics by RE or in-game tests, and mark inferred behaviour as such.
- **Don't assume the install is pure Maxis.** Some mods (e.g. CEP) live in the game folder; track provenance.
- **Sima is Rust-inspired, not a Rust subset.** Borrow Rust syntax where it means something in the 16-bit SimAntics model; drop ceremony that doesn't (`self`, not `&mut self`).
- **Docs and comments are living documents.** State the current design as if it had always been so; no "previously" or correction notes. Explain a platform constraint only when it forces a less obvious design.
- **Keep machine-specific details out of the repo.** Install paths, mod inventories and local RE notes go in gitignored `docs/local/` or `plumb.local.toml`; code takes paths from configuration.
- **UI.** The visual style is Pearl ([ui-visual-style.md](docs/ui-visual-style.md)). Designing a screen, flow or mockup follows the `ui-design` skill; writing user-facing text follows `ui-copy`.

## Working rules

- **Never write to the user's game Documents folder** (saves, Downloads). Read in place or copy to scratch. Deploying a test package needs the user's go-ahead and a `ts2test-` prefix.
- **Parallel agents** work in worktrees under `.claude/`. Leave it alone, stage commits by explicit path (never `git add -A`), and expect master to move.
- **Organize parallel work to avoid conflicts and duplicate work.** Split it by area of code rather than by feature, keep changes to shared crates additive, and put CLI commands in their own modules under `crates/plumb-cli/src/commands/` so `main.rs` changes stay small ([cli-design.md](docs/cli-design.md)).
- Every MCP read tool has a `plumb resource` command of the same name (a test enforces it). Options every command needs are global on `Cli` and read through `Context`.
- `tools/gate.ps1` runs the default gates (fmt, clippy, tests, generated API types, web checks; `-E2e` adds Playwright); work merges only when it passes.
- A running daemon locks `target/release/plumb.exe`: `plumb daemon stop` before `cargo build --release`.
- `external/` (gitignored) holds reference sources such as SimPE and PJSE (the primary source for primitive operand layouts).

## Agent skills

### Issue tracker

Issues live in GitHub Issues on `paavohuhtala/plumb`, via `gh`. See `docs/agents/issue-tracker.md`.

### Triage labels

The five default roles: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root, created when needed. See `docs/agents/domain.md`.
