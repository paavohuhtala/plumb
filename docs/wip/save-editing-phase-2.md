# Save editing phase 2: status (temporary)

Parked work on phase 2 of [save-editing.md](../save-editing.md#phases). Delete this file when the phase is finished. Scope as briefed: serialisers, the `SDSC` EP blocks, working copies, `edits.toml`, invariants, `plumb save copy|set|diff|check|rebase|discard`, `?copy=` reads, MCP write tools, daemon routes and API types. The in-game half (`plumb game run --copy`, `plumb save verify`, the plugin's person-data and save requests) is cut and belongs to research; `crates/plumb-debugger` and `commands/game.rs` stay untouched. Phase 3, the web UI and cloning are out of scope.

## Done (in `crates/plumb-save`, tested with the synthetic fixture and temp dirs)

- **`plumb-core`**: `PackageWriter::allow_duplicate_keys()`, additive, with a test. Needed because some packages (B001 template) list a key twice.
- **`sdsc.rs`**: `BLOCKS`, the person-data words each pack added (University, Nightlife, Open for Business, Pets, Bon Voyage, FreeTime, Apartment Life), mapped from SimPE's offsets (offset = `0x0C + 2 × index`) and named by `simantics_asm::fields::PERSON_DATA`; `Sdsc::blocks()` keeps the words the version stores. `end_byte()` and `collectibles()` decode the tail (Bon Voyage collectibles, a u64 after the end byte from format `0x71`, **SimPE**). The phase 1 parsers' `to_bytes` were already byte-identical (survey: 0 mismatches), so no serialiser change was needed.
- **`fields.rs`**: the safe fields: `skills.<7 core skills>`, `personality.<5>`, `interests.<18>` (0–1000) on a sim; `daily`, `lifetime` (−100–100) on a relationship; `funds` (0–999,999,999) on a family. Each has `verified: false`. `Field::write` sets the value through the parser and checks that the result reads the value back and, with the old value put back, equals the input. `personality_total` for the 2,500 warning (decision 10).
- **`rebuild.rs`**: `rebuild(package, changes)` keeps every other resource's stored bytes, compression and index order, recompresses a changed resource only if it was compressed, keeps duplicate keys; `check_same_except` is the scope invariant (no key added, removed or moved; only the edited contents differ).
- **`edit.rs`**: `Edit` / `Edits` (`edits.toml`, `[[edit]] target field old new`), `entry_of`, `read`, `changes` (checks each edit's `old` against the package).
- **`copy.rs`**: `Copies` (refuses a directory under the user-data root, case-insensitive), `WorkingCopy` with `base/`, `work/`, `edits.toml`, `manifest.toml` laid out relative to `Neighborhoods/` (`base/N001/…`, `base/NeighborhoodManager.package`). Consistent whole-folder snapshot (retries if any file changes meanwhile), xxh3-128 hashes, IDs `YYYY-MM-DD-HHMM` in UTC with `-2`… suffixes, unique across hoods. `edit` is a transaction recorded against the snapshot value; setting a field back drops its edit; `work/` is rebuilt from base + all edits and checked in memory before writing (temp file + rename). `changed_since` (freshness: stamps, then hash), `rebase` (new snapshot to `base.new`, replay edits whose old value still matches, list the rest as conflicts and drop them, swap dirs), `verify` (work/ is exactly what the edits build), `discard`.
- **`layout.rs`**: `Origin::Copy(id)` (Origin is no longer `Copy`) and `HoodFolder::overlay` + `resolve`, so a copy reads as base with work over it.
- **`plumb-server/src/saves/mod.rs`**: only the minimal match/borrow fixes for the `Origin` change; `href_of` gives `Source::Copy` for a copy folder.

## Half-done

Nothing is half-written in a file. The server, API, CLI and survey parts below are designed but not started. `Saves::folder` still answers `?copy=` with "working copies come with save editing's second phase" (`saves/mod.rs`, `Source::Copy` arm).

## Left of phase 2

1. **Setup and config**: `saves_dir: Option<PathBuf>` in `plumb-cli` `Config` (default `dirs::data_dir()/Plumb/saves`), a `saves_dir` field on `plumb_server::Setup` (update the literals in `context.rs`, `http.rs` tests ×2, `saves/tests.rs`), `plumb.example.toml` entry.
2. **`Saves`**: `with_copies(dir)`; `folder()` for `Source::Copy(id)` opens the copy and checks its hood ID; `check()` on a copy adds `WorkingCopy::verify`, range checks and personality-total warnings. Optionally `HoodOrigin::Copy` in the API.
3. **`plumb-server/src/saves/copies.rs`** (new): `copies()`, `copy(hood)`, `edit(copy, requests)`, `diff(copy)`, `rebase(copy)`, `discard(copy)` returning API types; wrap plumb-save errors as `NotFound` (unknown copy) or `BadRequest` (bad field, range, target).
4. **API types** in `plumb-api/src/saves.rs`: `CopySummary` (id, hood URI with `?copy=`, source URI, taken, edit count, changed files, freshness and changed-since paths), `SaveEditRequest`, `FieldDiff` (target, label, field, old, new, resource key URI, file, verified), `SaveDiff`, `SaveRebase`, `RebaseConflict`, request bodies. `SimSheet` gains `blocks` and `collectibles`. Then `cargo test -p plumb-api` and commit `web/src/api`. Values are `i32` (ts-rs maps `i64` to `bigint`).
5. **Routes** (`saves/http.rs`): `GET /api/save/copies`, `/api/save/diff`; `POST /api/save/copy`, `/api/save/edit`, `/api/save/rebase`, `/api/save/discard`.
6. **MCP** (`saves/mcp.rs`): read tools `save_copies`, `save_diff` with `plumb resource save-copies|save-diff`; write tools `save_copy`, `save_edit` (list of edits, one transaction), `save_rebase`, `save_discard`. Export a write-tool → `plumb save` verb table and change the `every_mcp_tool_has_a_resource_command` test in `main.rs` so write tools map to `plumb save` subcommands.
7. **CLI** `commands/save.rs` (new) + one `Save` variant in `main.rs`: `copy <hood>`, `ls`, `set <address> <field> <value>` (copy from `?copy=` or `--copy`), `diff <copy>`, `check <copy>` (every package of the copy), `rebase <copy>`, `discard <copy>`, all with `--json`; text renderers in `saves/text.rs`.
8. **Survey** (`commands/survey/saves.rs`): per package, `rebuild(package, {})` + `check_same_except`; per resource of each editable type, set each field to another in-range value and back and check byte identity; one full working-copy simulation per hood into a temp saves dir (copy, an edit per field kind, `verify`, check, discard). Run with the worktree's `target/release/plumb.exe` and `PLUMB_CONFIG=I:\koodia\ts2modtools\plumb.local.toml`; gate is 0 mismatches.
9. **Docs**: save-editing.md (phase 2 state, "7 core skills" not 8, each safe field marked not yet verified in game, what verify needs, copy IDs in UTC, conflicts dropped on rebase), neighbourhood.md (SDSC EP blocks and tail), cli-design.md (`save` group, write-tool mapping).
10. Full `tools/gate.ps1`.

Deferred beyond this: the `copy_changed` event (adding an `Event` variant breaks the exhaustive switch in `web/src/lib/events.ts`, and the web lane is paused), the daemon undo journal over copy edits, a lock between CLI and daemon editing the same copy, memory removal and name edits (phase 4).

## Needs for in-game verify (for research)

- `plumb game run --hood N001 --copy <id>`: build the scratch root's `Neighborhoods/` from the copy's `base/` with `work/` over it (paths in the manifest are already relative to `Neighborhoods/`), `NeighborhoodManager.package` included.
- Plugin requests: read a sim's person data by NID or sim ID (and motives later), read a family's funds and a relationship's daily and lifetime values, and trigger a save (the Save button's message, not yet traced).
- `plumb save verify <copy> [--lot] [--save]`: for each edit in `edits.toml`, read the value back in game and compare with `new`; watch for VM errors; with `--save`, parse the saved scratch neighbourhood and check the edited values survived the game's write. Each field becomes `verified: true` in `fields.rs` once verify passes on a template copy, including a sim with sub-hood copies (decision 6).

## Decisions made in place of the user

- Working copies of templates are allowed (verify runs on template copies); apply will refuse them.
- Copy IDs are UTC time to the minute, unique across all hoods, so commands take a bare ID.
- An edit's `old` is always the snapshot's value; repeated sets update `new`, and setting back to `old` removes the edit.
- Rebase drops conflicting edits and lists them in its result; nothing keeps them afterwards.
- Phase 2 fields are the seven core skills, personality, interests, relationship daily/lifetime and family funds; memory removal and names stay in phase 4 as the Phases section says.
- Edits are allowed on copies before verification; apply (phase 3) will require `verified`.

## Gate status

Not run in full. `cargo check --workspace --all-targets` passes; `cargo clippy -D warnings` is clean and `cargo test` passes for `plumb-save`, `plumb-core` and `plumb-server`. Web and VS Code checks weren't run (no change there). The survey wasn't extended or run.

## Resuming

Read first: this file, `docs/save-editing.md`, `crates/plumb-save/src/copy.rs` (and `copy/tests.rs`), `fields.rs`, `edit.rs`, `rebuild.rs`, then `crates/plumb-server/src/saves/mod.rs` and its `http.rs`, `mcp.rs`, `tests.rs`, `crates/plumb-cli/src/commands/saves.rs` and `survey/saves.rs`. Then work through "Left of phase 2" in order: 1 and 2 unblock `?copy=` reads, 3–7 are the surface, 8 is the survey gate, 9–10 finish.
