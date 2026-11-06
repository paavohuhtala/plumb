# Cloning phase 2: work in progress

Temporary status of [object-cloning.md](../object-cloning.md) phase 2 ("Lineage and the API"). Delete this file when the phase is finished.

## Done (in `plumb-source`, unit tests pass)

- **Fork sidecars.** `meta::Sidecar` has `fork: Option<String>`, written as `[fork] base = "<32 hex>"` beside `[bhav]`; `parse`, `is_empty`, `to_toml` (header text depends on what it holds) and a round-trip test. `allocate` in `build.rs` keeps a sidecar's `fork` when it rewrites the allocated instances, and deletes a sidecar only when it records nothing.
- **Base copies.** `Inheritance::bases` maps every inherited key to `BaseCopy { key, hash }`: the game's key and its content hash (xxh3-128, little-endian, the same hash the indexes store). For a re-keyed colour option it is the source MMAT's key and hash, before re-keying, so changing the clone's GUID doesn't count as drift. Helpers `content_hash` and `fork_base` (one resource: its hash in hex; several: xxh3-128 of their hashes concatenated in key order).
- **`fork` writes sidecars.** Every file it writes, except a `group.toml` edit for a GLOB, gets `<file>.meta` with the `fork_base` of the inherited resources the file holds. `forked_from(tree, file)` reads it back.
- **Drift warnings.** `check_inherited` (now takes the tree) warns on a file whose sidecar's `base` no longer matches the current base copies: "the base's copy has changed since this was forked; `plumb resource lineage` lists the parts that moved". An unreadable sidecar is a warning too. So `plumb build` and `plumb check` show drift.
- **`to_sima`** (convert) carries a fork sidecar over to the `.sima` file, and back if the conversion is undone.
- **`[inherit] group = 0x…`.** `Inherit.base` is `Base::Object(guid)` or `Base::Group(group)`. `RawInherit` takes `object` or `group` (exactly one); `recolors` and `exclude` are refused with `group`. `inheritance()` for a group requires the folder to be in that same group (an override) and the game to hold something there; tiles are empty, nothing is copied. `Inherit::group()`, `to_toml` writes `group = 0x…` and no `recolors`.
- **Helpers for the next steps:** `parse_key` (`TYPE/GROUP/INSTANCE[/RESOURCE]`, optional `plumb:`); `Folder::resolve` takes a full key in the folder's group; `override_folder(game, group)` gives a new override folder's path (as unpack names it) and its `group.toml` (`object = <lead>` for an object group, else `group = …`); `guid_sites(bhav, guids)`, shared by the build's base-GUID warning; `Folder::diagnostics` holds the build's warnings (or problems) for the folder's files.

## Half-done

- `crates/plumb-source/src/inherit/lineage.rs` doesn't exist yet; the `mod lineage; pub use lineage::*;` line was taken out of `inherit.rs` so the crate compiles. Planned contents below.
- No unit tests yet for drift, `group` inherits, `override_folder` or `parse_key`.
- The CLI still uses its own copies of `colour_options`, `taken_guids`, `derive_guid`, `find_object` and the revert logic in `crates/plumb-cli/src/commands/clone.rs`; nothing was moved yet.

## Left of the phase 2 scope

1. **Lineage in `plumb-source`** (`inherit/lineage.rs`): `Lineage { folder, group, base, base_group, is_override, tiles (with the clone's GUIDs), parts, base_guid_refs, library, builds, diagnostics }`, parts `{ key, status: Inherited | Forked | Added, file, base: Option<BaseCopy>, forked_from, fork_hash, drift, same }`. Drift is per file (the sidecar hash covers every resource the file holds), copied onto each of its parts. Built from `open_folder`'s `Folder`, `forked_from` and `guid_sites`.
2. **Shared query layer in `plumb-server`**: a new module `crates/plumb-server/src/cloning/` (`mod.rs`, `text.rs`, `mcp.rs`, `http.rs`, following `saves/`). Move the CLI's clone helpers there, taking `game_dir`/`user_dir` instead of `Config` (`Config::objects_package` can delegate). Plans: `plan_clone`, `plan_fork`, `plan_revert`, each computing an internal list of file writes/deletes under a root, converted to the API plan (text for UTF-8 files, a line diff for replaced files such as `group.toml`), applied unless `dry_run`, rolling back written files on error. `plumb-server` needs `sima-source` as a dependency (no cycle: `plumb-lsp` already depends on it). Cache the colour options (and maybe the opened `objects.package`) in a static keyed by the game folder, so `shared` files (`workspace.rs`) stay untouched.
3. **Fork with full keys, the first-class global-override path**: `plumb fork <dir> BHAV/7FD46CD0/105` where `<dir>` is a tree root or doesn't exist: make the tree if needed (manifest `names = "game"`, index format from the game), find or create the key's group folder with `override_folder`, fork. Then edit and `plumb build` gives a package with only the edited BHAV (the override path already omits unchanged resources).
4. **API types** in a new `crates/plumb-api/src/cloning.rs` (`mod cloning; pub use cloning::*;` in `lib.rs`): `Lineage`, `LineagePart`, `PartStatus`, `BaseGuidRef`, `CloneRequest`, `ClonePlan`, `ForkRequest`, `RevertRequest`, `Plan`, `FileChange`, `FileAction`. `ColourOptions` and `FieldChange` names are taken in the API already. Run `cargo test -p plumb-api` and commit `web/src/api/*`.
5. **HTTP**: `GET /api/lineage?folder=<path>`, `POST /api/clone`, `/api/fork`, `/api/revert`, merged in `http.rs` with one `.merge(crate::cloning::http::routes())` line.
6. **MCP**: read tool `lineage` (arg `folder`), write tools `clone`, `fork`, `revert` with `dry_run`; `mcp.rs` gets `tools.extend(crate::cloning::mcp::tools())` and a fallback to `crate::cloning::mcp::call` beside the saves one.
7. **CLI**: `plumb resource lineage <folder>` (one variant in `resource.rs`), `--dry-run` on clone/fork/revert, `clone.rs` thinned to call the shared layer. The test in `main.rs` requiring a `plumb resource <tool>` for every MCP tool must accept the top-level verbs `clone`, `fork`, `revert` for the write tools.
8. **Survey**: in `survey/clone.rs`, check that a fresh deep clone's lineage has every part forked and none drifted; `deep_files` now counts sidecars.
9. **Docs**: object-cloning.md (lineage takes a folder; the API request shapes as built; sidecar hash definition), source-tree.md (`[inherit] group`, fork sidecars and drift under Inheritance and Allocated instances, `plumb fork` with full keys), cli-design.md (lineage, `--dry-run`, the MCP/resource test rule).
10. **Gate and surveys**: `tools/gate.ps1` in full, `plumb survey clone` and `plumb survey unpack` with 0 mismatches.

## Decisions made in place of the user

- The sidecar hash is the index's content hash for a one-resource file, and a hash of the hashes for a file holding several (BCON with TRCN, OBJD with NREF), so a single `base` string covers every file.
- Identity forks (a clone's OBJD and catalog strings) get sidecars too, as the doc's example shows; a `group.toml` edit for a GLOB gets none.
- `[inherit] group` works for any game group, but only as an override (the folder in that group); forking a library into a new one stays phase 5. `recolors` and `exclude` are errors with `group`.
- An override folder `plumb fork` creates for an object's group names the lead object (`object = …`), other groups `group = …`; it leaves `semiglobal` out of `group.toml`, since the game supplies the GLOB.
- Planned: `lineage` takes a source-tree folder (`folder=`), not an object URI; reading installed clones from other tools stays later. `--private` (localize) is not implemented (phase 4). Clone requests take `out` (a new tree) until projects exist; no `variants`/`placement`. Revert plans cover one source tree. No undo or file-change events yet: there's no transaction layer.

## Known failures and gate status

- `cargo test -p plumb-source`: 26 pass. `cargo check -p plumb-cli`: clean.
- The gate (`tools/gate.ps1`) has not been run. Surveys not run.

## How to resume

Read first: this file; `crates/plumb-source/src/inherit.rs` (top: `Base`, `Inherit`, `RawInherit`; `inheritance`, `fork`, `open_folder`, `override_folder`); `check_inherited` and `allocate` in `crates/plumb-source/src/build.rs`; `crates/plumb-source/src/meta.rs`; `crates/plumb-cli/src/commands/clone.rs` (the logic to move); `crates/plumb-server/src/saves/{http,mcp}.rs` (the pattern to copy); `crates/plumb-server/src/mcp.rs`.

Next steps, in order: add unit tests for drift (fork, change the fixture game's copy, build warns), `group` inherits (fork a global BHAV of a fixture global group, build holds only the edit) and `override_folder`; write `inherit/lineage.rs`; then items 2–10 above.
