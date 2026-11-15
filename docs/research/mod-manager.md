# Profiles and a mod manager without touching the install

What it would take for Plumb to manage mod sets and save profiles the way Mod Organizer 2 does for Bethesda games. The goals:

- several profiles, each with its own mods and its own neighbourhoods;
- game-folder mods (CEP, TS2 Extender, file fixes) installed without changing the install folder;
- no writes to Documents;
- a load order that doesn't require renaming the mods.

Tags: **RE** means read in the Ultimate Collection executable (Binary Ninja); **Confirmed** means tested in the game; **Inferred** means neither. Loading behaviour is in [r3-resource-loading.md](r3-resource-loading.md), switches in [game-automation.md](game-automation.md#command-line-switches).

## Summary

The engine already has the redirection a mod manager needs, so no virtual file system is required:

- `-activeUserDataDir:<dir>` moves the whole user-data root (**Confirmed**), which covers saves, Downloads, Config and caches. One folder per profile gives separate neighbourhoods and mod sets. An empty root is seeded with the premade neighbourhoods of the enabled packs (**Confirmed**).
- `-ep<N>dir:<dir>` replaces pack slot N's root (**Confirmed**). A launcher can point a pack at an overlay folder that mirrors the install with junctions and adds the mod's files. Game-folder mods then never touch the install.
- `-TS2DownloadsDir:<dir>` moves the game-side downloads folder (**Confirmed**, also outside the install). It loads after game content and before the user-data root. No public reference to this switch was found.
- `-ep:<list>` limits which pack slots load (**Confirmed**), so a profile can also choose its packs.
- Load order is the NTFS name order of each folder. A profile's `Downloads` can be built from **directory junctions** named in load order (`0010 CEP`, `0020 Fixes`), each pointing at an untouched mod folder in a library. The game follows junctions (**Confirmed**). Neither junctions nor same-volume hard links need admin rights.
- The game runs from a copied `TSBin` outside the install, through Sims2RPC, with that copy's `mods\` plugin set (**Confirmed**).

## Test run

On 2026-11-15, three unattended runs on scratch folders, audio off (`-nosound -nomusic`). Observations came from the debugger plugin's file-open log (`PLUMB_GAME_PROFILE=1`, then the `profile` request).

The rig, all outside the install and Documents:

- `bin\TSBin`: copies of the newest pack's `TSBin` files, with only `plumb-debugger.asi` in `mods\`;
- `ep17\TSData`: junctions to each Mansion & Garden folder, except a real `Res\Catalog` (itself made of junctions) holding one extra package;
- `gdl\`: one package;
- `user\`: a copy of the test neighbourhood, with `Downloads\0010 modA` a junction to `lib\modA` holding one package.

Launch line:

```
<rig>\bin\TSBin\Sims2RPC.exe -activeUserDataDir:<rig>\user\ -propsNoSave -load:N004 -nosound -nomusic -ep17dir:<rig>\ep17 -TS2DownloadsDir:<rig>\gdl
```

Results:

- The game reached the neighbourhood. Sims2RPC started `Sims2EP9RPC.exe` from the copied `TSBin`; it needs its folder to be named `TSBin` and starts the executable next to itself.
- All three extra packages were opened: the overlay's, the game-side downloads', and the one behind the junction.
- No file under the real Mansion & Garden folder was opened, its `TSBin` included. Every other pack was read from the install as usual. So slot 17 is Mansion & Garden, and an overlay replaces the pack completely.
- Nothing in the install or Documents changed (modification times checked after all runs). The game's writes all went to the profile root, plus the plugin's logs in the copied `mods\`.
- A package added behind the junction between runs was loaded on the next start. Caveat: the `quit` cheat didn't end the game in these runs, so each run was ended by killing the process, and caches the game saves at shutdown were never written. Whether a cached folder listing goes stale behind a junction after a clean exit is still open.
- An empty profile root with `-ep:17` and no `-load`: only the base game and the slot 17 overlay were opened. The game created the user folders and installed N001–N003 and the tutorial, the base game's premades, and stopped at the main menu.

Hooks, as in usvfs, are needed only for what links can't express. Plumb already has an in-process plugin that hooks the file API ([load-times.md](load-times.md)), so that remains a fallback rather than the base.

## What the engine reads, and where it can be redirected

### User data

`TSPaths_RegisterStandardPaths` registers all user paths under one root (`0x2BCFCE83`):

`Neighborhoods/`, `Downloads/`, `Config/`, `Collections/`, `SavedSims/`, `Thumbnails/`, `LotCatalog/`, `Groups.cache`, `Accessory.cache`, `ContentRegistry`, `Logs/` and the rest.

`-activeUserDataDir` replaces that root, so a profile folder holds a complete, independent user-data tree. Since every `.package` anywhere under the root loads ([r3](r3-resource-loading.md#scanning-a-folder)), that includes the profile's whole mod set.

Two properties of the switch make profiles easy:

- The neighbourhood chooser lists only the profile's own neighbourhoods (**Confirmed**). "Re-experiencing" a neighbourhood is a new profile with a fresh copy of it.
- Lua mods that TS2 Extender loads from `GetUserDirectory()/Lua` ([extender-lua.md](extender-lua.md)) follow the profile (**Inferred**: `GetUserDirectory` should return the active root).

An empty profile root is set up by the game on first start: the user folders, the premade neighbourhoods of the enabled packs, pet breeds and the lot catalogue (**Confirmed**).

### Game data

All of the following are read from the game's command line through the framework's `CommandLine()` (vtable `+0x54`, the `IsSwitchPresent(name, value)` overload) (**RE**):

| Switch | Read in | Effect |
|---|---|---|
| `-ep:<n,n,…>` | `TSPaths_RegisterGameDataRoots` | Only the listed pack slots (1–31) are considered; slot 0, the base game, always is. Without it, all 32 slots are candidates |
| `-ep<N>dir:<dir>` | same | Root of pack slot N; `TSData` is appended. Without it the root comes from a `[Directories]` `ep<N>dir` entry in an ini (path ID `0x6C253729`, location not traced), then from the registry: `App Paths\Sims2.exe` `Path` for the base game, `Game Registry` keys for the packs |
| `-TS2DownloadsDir:<dir>` | `TSPaths_RegisterStandardPaths` | The game-side downloads folder, by default `TS2Downloads/` next to the base game's `TSData` |
| `-userDataMode:install` | same | User data inside the install instead of Documents |
| `-logDir:<dir>` | same | Log folder |

A slot whose `TSData` is missing is dropped ([r3](r3-resource-loading.md#roots-and-folders)), so an overlay has to contain a complete `TSData` for its slot. Slot 17 (**Inferred**: Mansion & Garden, the newest pack) is the one that matters most: `Objects/`, `ObjectScripts/`, `Overrides/`, `Text/`, `Wants/`, `Materials/`, `GlobalLots/`, `Config/` and `Sys/*.ini` are read only from it.

So the game-folder mods map to slots:

| Mod | Files | Overlay |
|---|---|---|
| CEP | `Sims3D/_EnableColorOptionsMMAT.package` (base game), `Catalog/CEP-EXTRA_*` | slot 0 |
| TS2 Extender | replacement `ObjectScripts.package` in the newest pack; `.asi` and loader DLL in `TSBin` | slot 17; `TSBin` below |
| Text, UI and lot-template fixes | replaced Maxis files in some pack's `Res/` | that slot |
| Graphics Rules (`Config/Graphics Rules.sgr`) | rewritten by Graphics Rules Maker | slot 17, as a copy |

### `TSBin`

The executable, Sims2RPC and the ASI loader (`dsound.dll`) with its plugins sit in the newest pack's `TSBin`. The executable takes its pack roots from the registry or the command line, not from its own location (**RE**, `TSPaths_RegisterGameDataRoots`). The exception is a framework flag (`sub_1032610(paths, 1)`) that makes it look for `../TSData` relative to itself instead; when that flag is set isn't traced.

So a launcher can run the game from a copied `TSBin` that holds the profile's plugin set (**Confirmed**, [test run](#test-run)). The alternative is to start the executable suspended and inject the plugin, which needs nothing in `TSBin` at all.

## Building the overlays

Windows offers four ways to place a file at a second path without admin rights:

| Method | Works for | Limits |
|---|---|---|
| Directory junction | folders | local volumes; the target can be on another volume |
| Hard link | files | same volume only; it *is* the file, so writing through it changes the original |
| File symbolic link | files | needs admin or Developer Mode |
| Copy | anything | disk space; the copy goes stale when the source changes |

A pack overlay is a real `TSData` folder that mirrors the pack:

- a junction for each folder the profile doesn't change;
- real folders down to each changed file;
- hard links (same volume) or copies for the unchanged files beside it;
- the mod's files, copied.

The packs are small enough for this to be cheap. Mansion & Garden's `TSData` holds about 300 files; the largest pack, the base game, about 1,500. Copy, rather than link, any file a tool writes in place (`Graphics Rules.sgr`).

The game doesn't write to `TSData` (**Inferred**). It needs a check with the plugin's file-API counters ([load-times.md](load-times.md)) before hard links are used in the overlays.

### Load order by junction names

A profile's `Downloads/` holds one junction per enabled mod, pointing into a mod library outside the profile:

```
<profile>/Downloads/0010 CEP extras  →  <library>/cep-extras/
<profile>/Downloads/0020 Mod B       →  <library>/mod-b/
<profile>/Downloads/0030 Fix for B   →  <library>/fix-for-b/
```

The scanner handles a subfolder in full where it appears in the listing, and packages registered later win ([r3](r3-resource-loading.md#scanning-a-folder)). So the junction names set the order between mods, and each mod keeps its own files and internal order. A conflict fix becomes a reorder in the manager, not a rename in someone's files. Plumb's load-order emulation (`plumb-core`) and the conflict view ([mod-conflicts.md](../mod-conflicts.md)) apply unchanged, given the profile root.

The scanner follows junctions like ordinary folders (**Confirmed**).

A package Plumb builds can carry a metadata record with its mod, package id, `requires`, choice and install target ([package-metadata.md](package-metadata.md#use-in-a-mod-manager)). The manager groups, orders and places such mods from the records; other mods need the user's order or a community list.

**Risk: the listing cache.** On NTFS the game caches each folder's listing as a resource (`DirListing_BuildWithCache`, type `0x8CF2E796`, instance a hash of the path). It reuses the cache while the folder's timestamp matches (`DirListing_CacheStampNtfsOnly`) (**RE**). A junction has its own timestamp, which doesn't change when the library folder behind it gains or loses files. After updating a mod, the launcher should set the junction's timestamp or drop the cached listings. Where that cache lives isn't traced; it is probably a cache under the profile root.

### Game-side downloads

`-TS2DownloadsDir` loads after all game content and before the user-data root, and the folder may lie outside the install (**Confirmed**). That makes it the natural place for "core" mods, such as fixes that other mods are meant to override. It can be one folder per profile, built the same way.

## Profiles

A profile is a folder Plumb owns:

```
<profiles>/<name>/
  profile.toml        mods in order, enabled packs, plugin set, launch switches
  user/               -activeUserDataDir: Neighborhoods/, Config/, caches, Downloads/ (junctions)
  game/ep0/TSData/    overlays, only for slots the profile changes
  game/ep17/TSData/
  downloads/          -TS2DownloadsDir (optional)
  bin/                mirrored TSBin with the profile's plugins (optional)
```

Launching it amounts to:

```
Sims2EP9.exe -activeUserDataDir:<p>/user/ -ep0dir:<p>/game/ep0 -ep17dir:<p>/game/ep17 [-TS2DownloadsDir:<p>/downloads/] [-ep:<list>]
```

Through Sims2RPC, which passes switches through, the switches stay the same.

Neighbourhoods are the profile's own files, not links: the game writes them. Starting a profile from someone's existing neighbourhood is a copy, which `plumb-save` already makes ([save-editing.md](../save-editing.md)). The Documents folder is read once, as an import source, and never written.

Settings worth carrying per profile include `Config/userStartup.cheat`, graphics and option files under `Config/`, and the custom-content dialog setting.

## Hooking, when links aren't enough

usvfs (MO2) hooks about 46 kernel32 and ntdll functions and injects itself into child processes. It is GPL-3.0, so linking it in-process carries that licence, and it is known for antivirus false positives and Windows-update breakage. TS2 needs much less:

- The game reads its files through a few ANSI calls (`CreateFileA`, `FindFirstFileA`/`FindNextFileA`, `GetFileAttributesA`), all already detoured by the profiling plugin.
- A small path-prefix map in Plumb's own plugin could redirect the cases links can't: a profile without a mirrored `TSBin`, or a listing order that differs from the names.
- The launcher can create the process suspended and load the plugin, so even the ASI loader stays out of the install.

This is a second step, not the base: links are inspectable in Explorer, keep working without Plumb running, and survive engine updates (there are none).

## Prior art

### General mod managers

| Tool | Method | Notes |
|---|---|---|
| Mod Organizer 2 | usvfs: in-process API hooks, injected into child processes | Profiles hold `modlist.txt`, plugin order, optional INIs and saves; one shared overwrite folder ([usvfs](https://github.com/ModOrganizer2/usvfs)) |
| Vortex | Hard links by default (same volume); symlinks with elevation or Developer Mode; experimental move | Writes a `vortex.deployment.json` manifest into the target; purge removes only files it still owns ([deployment methods](https://github.com/Nexus-Mods/Vortex/wiki/MODDINGWIKI-Users-General-Deployment-Methods)) |
| Vortex FBLO extensions | Folder-name prefixes in the deploy target | The same "order by names in the target, not in the mod" idea as the junction layout ([FBLO](https://nexus-mods.github.io/vortex-api/2021/02/04/FBLO-API-Non-File-Based-Games-Tutorial.html)) |
| Wabbajack "Stock Game" | Copies the game into the modlist folder | The real install is never touched; an overlay is the same idea without full copies ([wiki](https://wiki.wabbajack.org/modlist_author_documentation/Keeping%20the%20Game%20Folder%20clean.html)) |
| Kortex | Dokan-based VFS | Needs a driver install |
| Linux Mod Organizer, Limo | fuse-overlayfs; link deployment | Never writes to the game folder |

Windows has no unprivileged overlay. ProjFS has to be enabled from an elevated prompt. Bind links (`CreateBindLink`, Windows 11 24H2) need admin rights and apply system-wide.

### Sims tools

- **TS2 Extender** is installed by copying `TSBin`/`TSData` over the newest pack; it has no launcher or profiles ([GitHub](https://github.com/LazyDuchess/TS2-Extender)).
- **Sims2RPC** is a launcher in the newest pack's `TSBin`. It offers an experimental pack-disable option and a 4 GB patch, has no profiles, and passes switches through ([ModTheSims](https://db.modthesims.info/d/648220)).
- **AnyGameStarter** builds separate "AnyGames" from a chosen set of packs: full, mini (one small neighbourhood) or empty, each with an optional matching Body Shop ([disc version 2.1.3](https://modthesims.info/d/250555), [Ultimate Collection beta 2.2.0](https://direct.modthesims.info/d/604873/tester-needed-anygamestarter-v-2-2-0-uc-ultimate-collection-upd-25-dec-2017.html), last updated 2017).
  - It is a closed Inno Setup installer that needs an administrator account.
  - Each game starts from a batch file running the newest included pack's executable. On the Ultimate Collection, which has one executable, Mansion & Garden is always included.
  - It edits machine-wide registry keys for mini-games.
  - AnyGames share one user-data folder under Documents. Kept "PermaGames" get their own; how the folder is switched isn't documented.
  - It permanently renames three stuff-pack folders.
  - The UC version tells users to repair the game through Origin if something goes wrong. It has no mod sets or load order.
  - The pack choice a profile gets from `-ep:` and `-ep<N>dir` matches AnyGameStarter's purpose without registry or install changes, and any pack subset works, Mansion & Garden included.
- **Sims2Pack Clean Installer** and **Delphy's Download Organiser** organise Downloads; they have no profiles.
- **Neighbourhood switching** is done by hand in the community: renaming hood folders or the whole Documents folder. No public tool or guide found uses `-activeUserDataDir`.
- **The Sims 3** sets priority in `Mods/Resource.cfg`. Sims 3 Mod Organizer (alpha, unmaintained) keeps per-profile mod lists and merges packages ([ModTheSims](https://direct.modthesims.info/d/668610/)).
- **MO2's basic_games** has no plugin for any Sims game.

## Open questions

- A replaced `ObjectScripts.package` in the slot 17 overlay (TS2 Extender's install): does its extra GLUA run?
- Which product each of the other slot numbers is.
- Loading a neighbourhood saved with packs the profile's `-ep:` leaves out.
- Load order between several junctions in one `Downloads` (expected: name order, as for real folders).
- Whether a folder listing cached at a clean exit goes stale behind a junction, and where that cache is stored. This needs a clean quit, which `quit` didn't give in the test.
- Where the ini with the `[Directories]` section (`0x6C253729`) is read from.
