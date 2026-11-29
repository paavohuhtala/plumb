# Plumb Launcher: MVP

The first slice of [Plumb Launcher](mod-manager-design.md): what PlumbEd needs from it before the launcher has a player UI. PlumbEd depends on the launcher's crate, never the reverse. The full design keeps going separately, and nothing here closes off a part of it.

The MVP is the `plumb-mods` crate and its `plumb mods` commands. PlumbEd calls the crate in-process, and agents use the commands. It needs no screen: installs come from Plumb's configuration (`plumb.local.toml`), and every operation is a call or a command.

## What PlumbEd needs

| Need | MVP answer |
|---|---|
| The game folders on this machine | [Installs](#installs) |
| Play in the default profile or a dev profile, and what each loads | [Profiles](#profiles) |
| Which packages are installed, by identity | [Inventory](#inventory) |
| Each package's load position, and placing one after others | [Load order](#load-order) |
| Installing built files and removing them safely | [Install records](#install-records) |
| Disabling a package a project supersedes, and enabling it again | [Disabling packages](#disabling-packages) |
| Starting the game and knowing whether it runs | [Launch and game state](#launch-and-game-state) |
| Knowing when an installed package changes or disappears | [Changes](#changes) |
| All of it without the daemon | [Shared files](#shared-files) |

## Installs

An **install** is a game folder: its path, edition (Ultimate Collection, Legacy Collection), packs, game executable and default user folder. `plumb.local.toml` lists a machine's installs, and the first is found automatically; most players have one. Every profile belongs to one install, and game state, launching and game-folder writes are per install.

The base-game and pack index is per install, and identical pack files across installs are indexed once.

## Profiles

A **profile** is an install, a user-data root and an ordered set of packages. Every profile loads all the packs its install has, so the MVP has no pack selection; Legacy Collection's missing IKEA and H&M packs are its install's set, not a profile's choice.

- **The default profile**: the install's default user folder, read in place and unmanaged. Its package set is whatever its `Downloads` holds, and its order is the folder's name order. Install records are its only writes. This is the full design's first-start state before *Manage mods*, so the takeover can come later without a migration. Play installs into the real `Downloads`, then launches.
- **A new profile** starts with the neighbourhoods the game creates from its templates, and shares `Config` and `Cameras` with the default profile through junctions. Nothing is copied back to the default profile.
- **Dev profiles**: profiles marked *dev*, kept between runs under `~/Plumb/Launcher/profiles/<profile id>/` and run with `-activeUserDataDir`. A project selects the dev profiles it uses (PlumbEd keeps that selection per machine in `.plumb/`), and several projects can share one. In the MVP each project gets one dev profile, created for it on its default install; dev profiles with their own mod sets (a CEP setup, the modder's usual mods) or on another install come with the full design's profiles. A dev profile's package set is the project's packages plus their required dependencies, each loading after what it depends on.
  - **Created by the first Play.**
  - **`Downloads`** is built by the launcher: the project's files in their own folder, and each dependency linked in under a name that sorts before it. A dependency is found in the default profile by digest; a dependency folder is a junction, and a single package from a mixed folder is a hard link, or a copy on another volume.
  - **Rebuilt** when the project's dependencies change (added, removed, or a new digest), so the profile always matches `mod.toml`. A required dependency the default profile doesn't have fails the rebuild and is named.
  - Optional dependencies aren't in the MVP; later they load when the player adds them to the profile. Bringing a neighbourhood in is the full design's *Copy to profile…*, with its content check.

```rust
pub struct ProfileId(String);           // "default@<install>" or a dev profile's id

pub struct DevProfileSpec {
    pub profile: ProfileId,             // in the MVP, created for the project on first Play
    pub project: ProjectId,
    pub files: FileSet,                 // the project's built files
    pub requires: Vec<PackageDigest>,   // required dependencies, resolved against the default profile
}

/// Creates the profile on first use; otherwise rebuilds its Downloads when the spec changed.
pub fn ensure_dev_profile(spec: &DevProfileSpec) -> Result<ProfileId, ProfileError>;

/// What PlumbEd checks a project against, for each profile it selects.
pub fn profile_info(profile: &ProfileId) -> ProfileInfo; // name, install, dev flag, packs, inventory in load order, generation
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
- **Placement.** `place(profile, files, after: &[PackageDigest])` returns where a file set goes so it loads after every listed package that is installed. Absent packages are ignored, which is what an optional dependency needs.
  - In the default profile the launcher chooses only the name of the set's own folder (the deploy folder): the first name, from the project's id, that sorts after every target's folder. It never renames another mod. When no name can sort late enough, placement fails, and the error names the package that blocks it.
  - In a dev profile the names in `Downloads` are the launcher's own, so any order is possible.
- PlumbEd's deploy folder name comes from `place`, which replaces the prefix PlumbEd derives from `load_after` today. PlumbEd's checks (patch before base, the conflict row) read positions from the inventory.

## Install records

`install(profile, files)` writes a **file set**, built files with an owner (a PlumbEd project id) and a target per file:

| Target | Where |
|---|---|
| `Downloads` | `Downloads/<deploy folder>/` in the profile |
| `GameFolder(path)` | A path in the profile's install, such as `TSData/Res/Catalog/Bins` |

Each written file's path and content hash go into the profile's install records, `installs.toml`, by owner. The launcher owns these records; PlumbEd's `.plumb/deploys.toml` keeps only the build fingerprint and the configuration.

- **Redeploy** replaces only recorded files whose hash still matches the record, and removes recorded files the new set no longer has.
- **Uninstall** removes recorded files whose hash matches, and enables the packages its owner disabled.
- **Foreign or changed files** are never touched. A file at a target that has no record, or whose hash differs from it, is reported and its file skipped: the outcome is *Installed with errors* (PlumbEd shows *Deployed with errors*), with "File already exists and doesn't match the last deploy:" and the full path.
- **Under a running game** the install checks its targets for locks. If any is locked it writes nothing and records the set as *pending*; whichever side sees the game exit applies it ([deploy-live](research/deploy-live.md)). Otherwise each file is written beside its target as `<name>.plumb-new` and renamed over it.

Writes into a game folder happen only through records, for PlumbEd's game-folder targets. The launcher's own player features use pack overlays instead.

The outcome lists each file with *written*, *removed*, *unchanged*, *skipped (foreign)*, *skipped (changed)* or *pending*, so PlumbEd's Output panel and an agent's result can show it as it is.

## Disabling packages

PlumbEd's import can disable the imported package in the profiles that load it, so the project's package, which keeps the original's file name in its own folder, doesn't load beside it. Plumb never edits or replaces a package it didn't write.

- `disable(profile, digest, owner)` and `enable(profile, digest, owner)` record who disabled a package, so uninstalling the owner enables it again in each profile where it was disabled. A package disabled by several owners stays disabled until the last one enables it.
- `profiles_loading(digest)` lists the profiles that load a package, for "Disable FairTV.package in all 3 profiles that load it".
- **In the default profile**, disabling has to happen on disk: the launcher renames the file in place to `<name>.package.disabled`, which the game skips since it opens only `*.package` ([r3](research/r3-resource-loading.md)), and records the rename with its hash in the install records. Enable renames it back, and refuses when the file has changed or the original name is taken. This is the only write to a package Plumb didn't place.
- **In a dev profile**, a disabled package is left out when the profile's `Downloads` is built.

## Launch and game state

- `launch(profile)` applies anything pending, then starts the profile's install through its `Sims2RPC.exe` when present, else its game executable, with `-activeUserDataDir` for a dev profile and any extra switches. The install's game must not be running.
- `game_state(install)` returns *not running* or *running* with the profile and the process id, read from the install's [state file](#shared-files).
- Exit is noticed by whichever side is watching; it applies pending sets.

## Changes

Each profile has an inventory **generation**, raised whenever a watched folder changes (`Downloads`, recorded game-folder targets) and the changed files' digests differ. It is kept in a file either side watches. `changes_since(profile, generation)` returns the packages added, removed or changed, each with its old and new digest. PlumbEd shows dependency drift and "CozyNights.package isn't installed" from it.

## Shared files

The launcher doesn't need the daemon. Both use `plumb-mods` and meet only in files; neither calls the other.

| File | Holds | Rules |
|---|---|---|
| `profile.toml` per profile | Install, dev flag, package set and order | Read directly and watched; writes take a short file lock |
| `installs.toml` per profile | Install records, disabled packages and pending sets | The same; pending sets are applied under the lock |
| `generation` per profile | The inventory generation | Watched by both |
| Game state per install | Process id and profile | Written by whichever side starts the game or sees it running; the other checks the process is alive |
| Package index | SQLite in WAL mode, keyed by digest | Opened by both; whoever needs a package first indexes it; rebuildable from the files |

The daemon, when running, is one per machine, serves every install and profile, and follows the same files. HTTP or MCP between the launcher and PlumbEd is a later convenience.

## Commands

| Command | Does |
|---|---|
| `plumb mods installs` | The installs on this machine |
| `plumb mods profiles [--install I]` | Profiles with their install and dev flag |
| `plumb mods list [--profile P]` | The inventory, in load order |
| `plumb mods place <files…> --after <digest…>` | Where a file set would go, without writing |
| `plumb mods install <manifest> [--profile P]` | Install a file set from a manifest (owner, files, targets) |
| `plumb mods uninstall <owner> [--profile P]` | Remove what an owner installed and enable what it disabled |
| `plumb mods disable <digest> --owner O [--profile P]` | Disable a package; `enable` undoes it |
| `plumb mods loading <digest>` | The profiles that load a package |
| `plumb mods dev <project dir> [--profile ID]` | Create or rebuild a project's dev profile |
| `plumb mods launch [--profile P]` | Start the game |
| `plumb mods status [--install I]` | Game state and pending sets |

`--profile` defaults to the default profile of the first install. Every command has `--json`, and the daemon exposes the read commands as MCP tools of the same names. PlumbEd's `plumb game run --project <dir> [--profile …]` is install and launch on that profile.

## Not in the MVP

The library, mods and parts, importing the default profile, saves beyond a dev profile's own neighbourhoods, *Copy to profile…*, dev profiles beyond one per project, rules beyond placement, conflicts, downloads, found files and grouping, and any player UI. All of these are in the [full design](mod-manager-design.md).

## Open questions

- Where the game's cached folder listings live, so a dev profile's junctions don't serve a stale listing ([research](research/mod-manager.md#load-order-by-junction-names)).
- Whether the game follows hard-linked packages in `Downloads` as it does junctions (expected, since a hard link is an ordinary file).
