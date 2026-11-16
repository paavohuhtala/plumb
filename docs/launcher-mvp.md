# Plumb Launcher: MVP

The first slice of [Plumb Launcher](mod-manager-design.md): what PlumbEd needs from it before the launcher has a player UI. PlumbEd depends on the launcher's crate, never the reverse. The full design keeps going separately, and nothing here closes off a part of it.

The MVP is the `plumb-mods` crate and its `plumb mods` commands. PlumbEd calls the crate in-process, and agents use the commands. It needs no screen: the install and the user folder come from Plumb's existing configuration (`plumb.local.toml`), and every operation is a call or a command.

## What PlumbEd needs

| Need | MVP answer |
|---|---|
| Which packages are installed, by identity | [Inventory](#inventory) |
| Each package's load position, and placing one after others | [Load order](#load-order) |
| Installing built files and removing them safely | [Install records](#install-records) |
| Play with all mods, this project only, or without named mods | [Profiles](#profiles) |
| Starting the game and knowing whether it runs | [Launch and game state](#launch-and-game-state) |
| Knowing when an installed package changes or disappears | [Changes](#changes) |

## Profiles

A profile is a user-data root, a package set and a load order. The MVP has two kinds.

- **Your game**: the real user folder, read in place and unmanaged. Its package set is whatever its `Downloads` holds, and its order is the folder's name order. Install records are the only writes. This is the full design's first-start state before *Manage my mods*, so the takeover can come later without a migration.
- **Temporary profiles**, built from *Your game* for one launch. A temporary profile is a root under `~/Plumb/Launcher/temp/<name>/` that the game runs with `-activeUserDataDir`:
  - copies of `Neighborhoods`, `LotCatalog`, `SavedSims`, `Storytelling` and `Config` (with `userStartup.cheat`, which testers rely on), since the game writes them;
  - junctions to the shared media folders;
  - a `Downloads` of junctions, one per folder or package group, named in the computed order.

  The package set is given as *Your game*'s set with packages added or left out, which covers PlumbEd's three launches:

  | Launch | Package set |
  |---|---|
  | With all mods | *Your game* itself, no temporary profile |
  | With this project only | Only the project's packages and their required dependencies |
  | Without conflicting mods | *Your game*'s set minus the named packages |

  A temporary profile is kept until the next launch of the same name replaces it, so a session can be reopened and its saves inspected. The copies are made when the profile is built and never synced back.

```rust
pub struct ProfileRef(/* "game" or "temp:<name>" */);

pub struct TempProfileSpec {
    pub name: String,                    // "project-only", "without-conflicts"
    pub base: ProfileRef,                // Your game
    pub add: Vec<InstallSet>,            // the project's built files
    pub leave_out: Vec<PackageDigest>,   // by identity, not by path
    pub only: Option<Vec<PackageDigest>>,// "this project only": keep just these plus `add`
}
```

## Inventory

`inventory(profile)` lists every package the profile loads, in load order:

| Field | |
|---|---|
| `path` | Full path, through junctions to the real file |
| `file_name` | As installed |
| `digest` | The xxh3-128 package digest from `plumb-db` |
| `source` | `Downloads`, `GameFolder` (a non-Maxis package in the install, with its provenance), `Pack` |
| `position` | Its index in the load order |
| `installed_by` | The install record's owner, when Plumb placed it |

Digests are cached by path, size and modification time, so a repeated inventory reads only changed files. PlumbEd resolves `[dependencies.mod]` (name and digest) against it; a digest match is the identity, and the name is shown when nothing matches.

## Load order

- **Position** is the game's scan order for the profile: packs, then `Downloads` in name order with subfolders handled in place ([r3](research/r3-resource-loading.md#scanning-a-folder)). `plumb-core`'s load-order emulation computes it; the inventory reports it.
- **Placement.** `place(profile, install, after: &[PackageDigest])` returns where an install goes so it loads after every listed package that is installed. Absent packages are ignored, which is what an optional dependency needs.
  - In *Your game* the launcher chooses only the name of the install's own folder (the deploy folder): the first name, from the project's id, that sorts after every target's folder. It never renames another mod. When no name can sort late enough, placement fails, and the error names the package that blocks it.
  - In a temporary profile the junction names are the launcher's own, so any order is possible.
- PlumbEd's deploy folder name comes from `place`, which replaces the prefix PlumbEd derives from `load_after` today. PlumbEd's checks (patch before base, the conflict row) read positions from the inventory.

## Install records

An **install** is a set of built files with an owner (a PlumbEd project id) and a target per file:

| Target | Where |
|---|---|
| `Downloads` | `Downloads/<deploy folder>/` |
| `GameFolder(path)` | A path in the install, such as `TSData/Res/Catalog/Bins` |
| `Replace(path)` | An installed package the project took over by import |

`install(profile, set)` writes the files and records each one's path and content hash in `~/Plumb/Launcher/installs.toml`, keyed by profile and owner. The launcher owns this record; PlumbEd's `.plumb/deploys.toml` keeps only the build fingerprint and the configuration.

- **Redeploy** replaces only recorded files whose hash still matches the record, and removes recorded files the new set no longer has.
- **Uninstall** removes recorded files whose hash matches, and puts back any backup.
- **Foreign or changed files** are never touched. A file at a target that has no record, or whose hash differs from it, is reported and its file skipped: the outcome is *Installed with errors* (PlumbEd shows *Deployed with errors*), with "File already exists and doesn't match the last deploy:" and the full path.
- **Replace** renames the original in place to `<name>.package.backup`, recording its hash, then writes the build at the original path. It refuses when the original's digest no longer matches the one the import recorded. Uninstall deletes the build and renames the backup back.
- **Under a running game** the install checks its targets for locks. If any is locked it writes nothing and returns *Pending*, and the launcher applies it when the game exits ([deploy-live](research/deploy-live.md)). Otherwise each file is written beside its target as `<name>.plumb-new` and renamed over it.

Writes into the install happen only through records, for PlumbEd's game-folder targets. The launcher's own player features use pack overlays instead.

The outcome lists each file with *written*, *removed*, *unchanged*, *skipped (foreign)*, *skipped (changed)* or *pending*, so PlumbEd's Output panel and an agent's result can show it as it is.

## Launch and game state

- `launch(profile)` installs anything pending, then starts the game through the install's `Sims2RPC.exe` when present, else the EP9 executable, with `-activeUserDataDir` for a temporary profile and any extra switches. The game must not be running.
- `game_state()` returns *not running* or *running* with the profile and the process id. One watcher per machine tracks the process, so PlumbEd, the CLI and a later launcher UI agree.
- Exit is an event; pending installs run on it.

## Changes

The inventory has a **generation** counter per profile, raised whenever a watched folder changes (`Downloads`, recorded game-folder targets) and the changed files' digests differ. `changes_since(profile, generation)` returns the packages added, removed or changed, each with its old and new digest. PlumbEd polls it or subscribes to the daemon's `inventory_changed { profile, generation }` event, and shows dependency drift and "CozyNights.package isn't installed" from it.

## Commands

| Command | Does |
|---|---|
| `plumb mods list [--profile P]` | The inventory, in load order |
| `plumb mods place <files…> --after <digest…>` | Where an install would go, without writing |
| `plumb mods install <manifest> [--profile P]` | Install a set from a manifest (owner, files, targets) |
| `plumb mods uninstall <owner> [--profile P]` | Remove what an owner installed |
| `plumb mods temp <name> [--only …] [--leave-out …] [--add <manifest>]` | Build a temporary profile |
| `plumb mods launch [--profile P]` | Start the game |
| `plumb mods status` | Game state and pending installs |

Every command has `--json`, and the daemon exposes the read commands as MCP tools of the same names.

## Not in the MVP

The library, mods and parts, *Manage my mods*, saves beyond a temporary profile's copy, pack selection, rules beyond placement, conflicts, downloads, the Inbox and any player UI. All of these are in the [full design](mod-manager-design.md).

## Open questions

- Whether the neighbourhood copy for a temporary profile can use hard links: only if the game replaces save files rather than writing them in place.
- Where the game's cached folder listings live, so a temporary profile's junctions don't serve a stale listing ([research](research/mod-manager.md#load-order-by-junction-names)).
