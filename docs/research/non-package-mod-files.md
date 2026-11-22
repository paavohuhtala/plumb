# Non-package files in mods

Which files The Sims 2 mods ship besides `.package` files, where they go, whether two mods can collide over them, and how common they are. The question comes from Plumb Launcher's load order model ([mod-manager-design.md](../mod-manager-design.md), [mod-manager.md](mod-manager.md)), which handles conflicts between resources inside packages.

Tags: **Confirmed** means measured on an install, read in a shipped file or the executable, or stated on the cited page; **Reported** means a mod author or guide says so and it wasn't tested; **Inferred** means neither. Package loading is in [r3-resource-loading.md](r3-resource-loading.md), install-folder mods in [r2-game-folder-mods.md](r2-game-folder-mods.md).

## Summary

- **Most mods are packages only.** In a random sample of ModTheSims (MTS) Sims 2 uploads, every upload with a visible file list in the object, Body Shop, Build and Careers categories held only `.package` files, plus the odd readme or swatch image. Those categories are about 60% of all TS2 uploads.
- **The largest non-package group is the Sims2Pack**, which is a container, not a kind of its own. About a third of MTS uploads (the Lots, Sims and Pets categories) ship as one. Inside are a lot (for `LotCatalog`) or a Sim or pet (for `SavedSims`), often with bundled custom-content packages.
- **Real file-level conflicts come from a small set of whole-file replacements:** camera files in the user folder's `Cameras`, `Config/userStartup.cheat`, the install's lighting scripts, `Graphics Rules.sgr`, replaced Maxis packages in the install (`CAS!.package`, `UIText`, lot and neighbourhood templates) and same-named `.asi` plugins. These are rare by file count but include some of the most downloaded mods.
- **Additive kinds collide only by name:** neighbourhood folders (by prefix), SC4 terrains, music tracks, `.asi` plugins, install-folder packages with distinct names.
- On a heavily modded install, non-package files are well under 1% of the user folder's mod files, but 4 of the 7 mods found in the install are not packages at all (tools, plugins, config, neighbourhood templates).

## Kinds

| Kind | Installs to | Adds or replaces | Can two mods collide? |
|---|---|---|---|
| Camera files (`.txt`) | user root `Cameras/` | replaces Maxis files by name; `userCameras.txt` is an optional add | **Yes**, two mods changing the same camera file |
| `userStartup.cheat` | user root `Config/` | one file, created or replaced | **Yes**, but the content is lines of commands and can be merged |
| Sims2Pack (lot) | lot to `LotCatalog/`, bundled CC to `Downloads/` (game installer) | adds | Lot: no (Inferred, numbered names). Bundled CC: duplicate packages across lots |
| Sims2Pack (Sim, pet) | Sim to `SavedSims/`, bundled CC to `Downloads/` | adds | as above |
| Bare Sim `.package` | `SavedSims/` (Inferred) | adds | only by name |
| Neighbourhood folder | user root `Neighborhoods/<prefix>/` | adds a folder; replaces when it reuses a prefix (`N001`) | **Yes**, same prefix |
| SC4 terrain (`.sc4` + `.png`) | user root `SC4Terrains/` | adds | only by file name |
| Music (`.mp3`, `.wav`) | user root `Music/<station>/` | adds | only by file name |
| `.asi` plugin | install `TSBin/` or `TSBin/mods/` | adds | by file name; ASI loaders (`dsound.dll` and others) collide with each other |
| Executable patches and launchers | install `TSBin/` | adds an exe or patches one in place | **Yes**: one executable per pack |
| `Graphics Rules.sgr`, `Video Cards.sgr` | newest pack's `TSData/Res/Config/` (and `CSConfig/`) | replaces, usually tool-written | **Yes** |
| Lighting scripts (`Lighting.txt`, `.nlo`) | every pack's `TSData/Res/Lights/` | replaces, or appends an include line | **Yes** |
| Catalogue scripts (`fireplaces.txt`, `walls.txt`, …) | newest pack's `TSData/Res/Catalog/Scripts/` | appends a `wildInclude` line, adds fragment folders | the edited file is shared; the lines merge |
| Packages placed in the install | a pack's `TSData/Res/UI`, `Catalog`, `Sims3D`, `Text`, `GlobalLots`, `LotTemplates` | adds (CEP, UI and loading-screen mods) or replaces a Maxis package by name | **Yes** when replacing the same Maxis file |
| Neighbourhood templates | install `Res/NeighborhoodTemplate`, `Res/UserData/Neighborhoods` | replaces Maxis templates | **Yes** |
| Readmes, previews | anywhere in the archive | not installed | no |
| Programs and SimPE data | anywhere; SimPE's `Data` folder | not game content | no |

### Cameras

- The game reads its camera configuration from `Cameras/` under the user-data root, not from the install. **Confirmed**: the debugger plugin's file-open log of profiled runs shows `cameras.txt`, `CASCamera.txt`, `LiveCamera.txt` and `BuildCamera.txt` opened from the profile root, and no camera file opened from the install.
- Each pack ships the files in `TSData/Res/UserData/Cameras` (13 files), and the game copies them into the user root when it sets the folder up. On the surveyed install, the user root's unmodded camera files match the newest pack's copies byte for byte, and `cameras.txt` and `CASCamera.txt` differ between packs. **Confirmed** (hashes). Which pack's copy is used when packs differ is **inferred** to be the newest, from that match.
- Installing a pack rewrites the user's camera files, so camera mods must be reinstalled afterwards. **Reported** ([Enhanced Gameplay Cameras](https://modthesims.info/d/312294)). Whether the game also restores a single missing file on a normal start isn't tested.
- `cameras.txt` is a script: `include "LiveCamera.txt"` and so on for each camera, plus `sinclude "userCameras.txt"` ("any locally-supplied cameras") for an optional user file. **Confirmed** (shipped file). So a mod can add cameras in `userCameras.txt` without replacing anything, but only one such file exists.
- Camera mods replace whole files: `LiveCamera.txt`, `NeighborhoodCamera.txt`, `BuildCamera.txt`, `CASCamera.txt`, `FirstPersonCameras.txt`. Authors say mods combine as long as they don't change the same camera. **Reported** ([Personal Cameras](https://modthesims.info/d/690044): "They should work with other camera mods – as long as those mods don't modify the same cameras"; [GunMod's Camera Mod 3.1](https://modthesims.info/d/97642)). Authors tell users to back up by renaming the original (`_LiveCamera.txt`). Whether the game reads such leftover files is **inferred** no, since `cameras.txt` names its includes.
- Camera mods are few but heavily downloaded: the widescreen CAS camera fix has about 100,000 downloads over its two files ([page](https://modthesims.info/d/292745)), Enhanced Gameplay Cameras about 72,000. **Confirmed** (page counts).

### Config

- At startup the cheat system runs `Config/globalStartup.cheat` from the game, then `Config/userStartup.cheat` from the user root ([game-automation.md](game-automation.md)). **RE.** Only one user file is read, so two mods shipping their own `userStartup.cheat` replace each other. The file is lines of commands, so a launcher can merge them by concatenation (**Inferred**).
- Mods that create or edit it: Radiance lighting ([Sims Wiki](https://www.thesimswiki.com/wiki/Game_guide:Userstartup.cheat): "Some mods, like the Radiance Lighting mod, automatically create a userstartup.cheat file"). **Reported.**
- `Graphics Rules.sgr` and `Video Cards.sgr` are read from the newest pack's `Res/Config` only ([mod-manager.md](mod-manager.md)). **RE.** Graphics Rules Maker rewrites them in place, as do hand edits from forum guides. They are tool output more than downloads; one copy per profile is enough.
- The user root's `Config/` also holds game-written files (`userProps.xml`) and two ini files seeded from the install; mods don't ship those (**Confirmed** on the surveyed install, **Inferred** in general).

### Sims2Packs

The game's installer unpacks a `.sims2pack` into the user folder; the game itself ignores `.sims2pack` files in `Downloads` ([r3](r3-resource-loading.md)). MTS file lists expand the Sims2Pack's contents, and the listed sizes add up to the Sims2Pack's size, which shows the files are inside it. What the sample found inside:

| Contents | Seen | Goes to |
|---|---|---|
| Lot: `lotSegmentForUpload.sims`, no CC | 3 of 5 lot uploads | `LotCatalog/` |
| Lot plus bundled CC packages | 2 of 5 (13 and 20 packages); one also offers the CC loose beside the Sims2Pack | lot to `LotCatalog/`, CC to `Downloads/` |
| Sim (`<hex>_<hex>.package`) plus bundled CC (4 and 8 packages) | 2 of 2 Sim uploads with a file list | Sim to `SavedSims/` (**Inferred**), CC to `Downloads/` |
| Pet, no CC | 1 of 1 | `SavedSims/` (**Inferred**) |

**Confirmed** (MTS file lists) for the contents; the destination folders are **inferred** from the user folder layout and from the game skipping `LotCatalog` in its package scan. Lot files in `LotCatalog` are numbered `cx_<n>.package`, so two installed lots don't overwrite each other (**Inferred**: numbered by the installer). The conflict that matters is bundled CC: the same package arrives inside many lots, which is why Clean Installer exists. That is a duplicate-package problem the package model already covers.

Sims2Packs are common as a distribution format and nowhere else: none appeared outside the Lots, Sims and Pets categories, and old Lots and Sims pages (2007–2008, 2017) show the Sims2Pack install text without file lists. One Sim upload shipped bare `.package` Sim files instead.

### Neighbourhoods and terrains

- A downloadable neighbourhood is a whole folder: `<prefix>_Neighborhood.package` with `.png`, `.reia` (the flyby, up to 174 MB) and `.bkp` backups, `<prefix>_Lot*.package`, `<prefix>_User*.package`, `FamilyThumbnails.package`, snapshot and thumbnail `.jpg`, `webentry_*.xml`. 200 to 660 files each. **Confirmed** (4 MTS file lists).
- Creators pick their own prefix (`N781`, `DP15`, `MB16`, `L55R`), so two downloads collide only if they share one. Replacements of the premade neighbourhoods (clean templates) target `N001`–`N003` and the install's templates on purpose, so those always collide with each other. **Inferred.**
- Uploads are split into parts when the site's size limit is hit, and the user merges the folders by hand ("put the Lots folder from Part 2 into the N781 folder"). **Reported.**
- MTS pages for neighbourhoods often show the site's generic "paste the .package files into Downloads" step, which is wrong for them. Only creator text is reliable. **Confirmed** (3 of 4 pages).
- A terrain is one `.sc4` plus `.png` images (the map and four variants such as `_lush`, `_desert`) for `SC4Terrains/`. **Confirmed** ([Fair Isle](https://modthesims.info/d/700557)). Names are the terrain's own; collisions need the same name.

### Plugins, executables and tools

- `.asi` plugins go into the newest pack's `TSBin` or, with Sims2RPC, `TSBin/mods`, and need an ASI loader (Ultimate ASI Loader, TS2 Extender or Sims2RPC). **Reported** ([Don't Rename](https://modthesims.info/d/701504)). They are new on MTS: both seen are 2026 uploads, each with a dummy `empty.package` because the site requires a package in every upload. A launcher should drop such placeholders.
- TS2 Extender adds an `.asi` and a loader DLL in `TSBin` and replaces the newest pack's `ObjectScripts.package` ([mod-manager.md](mod-manager.md)). Two ASI loaders under the same DLL name collide (**Inferred**).
- Sims2RPC adds a patched executable and its own launcher next to the original; the 4GB patch and similar fixes patch the executable in place. One executable per pack, so these exclude each other (**Inferred**).
- Programs (Graphics Rules Maker, HoodReplace, Clean Installer, family tree exporters) are not game content. Some edit game or save files in place: HoodReplace rewrites a neighbourhood's terrain, a CAS screen switcher renames packages in `Downloads`. **Reported** (MTS pages). SimPE templates go into SimPE's own folder.

### Game-folder files

- Lighting: Radiance replaces `Lighting.txt`, `downtown_lot.txt` and `.nlo` files in each pack's `Res/Lights` and edits `userStartup.cheat` ([scriptorium.md](scriptorium.md)). Its MTS download (173,000 downloads) also ships a "BACKUP Maxis lighting" archive ([page](https://modthesims.info/d/290746)), so restoring means copying files back. **Reported.**
- The Scriptorium appends `wildInclude` lines to the newest pack's catalogue scripts and `Lighting.txt`, and adds fragment folders ([scriptorium.md](scriptorium.md)). An append is a merge, not a replacement.
- Packages placed in the install: loading screens into the base game's `Res/UI` ([UC loading screen](https://modthesims.info/d/528947), which says "base game's UI folder, not an expansion or stuff pack folder"), UI font fixes into `Res/UI` or `Downloads` ([UI Text Fonts Fix](https://modthesims.info/d/563540)), CAS screens replacing `CAS!.package` in `Res/GlobalLots` by renaming the original ([2 in 1 CAS screens](https://modthesims.info/d/236225)), UI text replacements in `Res/Text`. **Reported.** These are packages, but the conflict between two of them is a file replacement in the install, not a resource override, when they use the Maxis file name.
- Neighbourhood templates and lot templates replaced in the install ([r2](r2-game-folder-mods.md)).

### Readmes and previews

Readmes (`.txt`, `.rtf`, `.md`, an extensionless `ReadMe`) and swatch or thank-you images ship in about a quarter of the uploads with a file list. They are not content; a launcher keeps them with the mod and doesn't install them.

## How common

### A heavily modded install

A read-only count of one Ultimate Collection install made with a community repack, and its user folder:

- **User folder.** Of the mod files (the downloads folder and the CEP extras folder), 99.7% are `.package`; the rest are two readmes. Outside them, the only mod file is one replaced camera file (the widescreen CAS camera), with a renamed backup of the original beside it. `Collections`, `SC4Terrains`, `PetBreeds`, `PetCoats` and `LotCatalog` hold only files the game seeded from the install; `Music` holds only the station folders' settings files; `Neighborhoods`, `Thumbnails`, `Paintings`, `Storytelling` and `Logs` are written by the game.
- **Install.** Outside the neighbourhood templates, 21 non-Maxis packages (CEP, a pie-menu text fix, replaced Maxis packages), 4 rewritten `.sgr` files, Sims2RPC (3 executables, a patched game executable, a DLL, config and text files), 2 `.asi` plugins with a config file, Graphics Rules Maker (about 60 files) and 22 language `.reg` files. The replaced neighbourhood templates are 2,088 files, 31% of them not packages (`.jpg`, `.xml`, `.png`, `.reia`, `.bak`, `.bkp`).
- **By mod rather than by file**, non-package kinds weigh more: of 7 mods or tools in the install, 3 are packages only (CEP, the text fix, the repack's file fixes); the neighbourhood templates, Graphics Rules Maker, Sims2RPC and an `.asi` plugin are not.

**Confirmed** (measured). Raw counts are kept locally, not in the repo.

### ModTheSims

80 Sims 2 uploads from 11 categories, taken in listing order from page 1 (recent) and one deep page (2005–2011, 2017) of each, without choosing by title. 40 of them show a file list; MTS lists archive contents only for recent uploads, so the 2005–2017 items count by archive names and page text only.

| Category (uploads on MTS) | Sampled | With file list | Packages only | Non-package content |
|---|---|---|---|---|
| Body Shop (23,064) | 8 | 4 | 4 | — |
| Buy Mode (17,235) | 8 | 4 | 4 | — |
| Build Mode (5,637) | 6 | 3 | 3 | — |
| Themed Sets (156) | 6 | 0 | — | — |
| Lots & Housing (20,728) | 8 | 5 | 0 | 5 Sims2Pack lots |
| Sims (6,484) | 6 | 3 | 1 (bare Sim files) | 2 Sims2Pack Sims |
| Pets (987) | 4 | 2 | 1 | 1 Sims2Pack pet |
| Careers (780) | 4 | 2 | 2 | — |
| Game Mods (2,201) | 12 | 6 | 4 | 2 `.asi` plugins |
| Miscellaneous (1,705) | 10 | 6 | 1 | 4 neighbourhood folders, 1 SC4 terrain |
| Programs and Utilities (102) | 8 | 5 | 0 | 5 programs or tool data |

Weighting the sample by category size gives a rough picture of all 79,000 Sims 2 uploads (**Inferred**, small samples):

- about 60% packages only (Body Shop, Buy, Build, Careers, most Game Mods);
- about 30–35% Sims2Packs (Lots, most Sims and Pets), which unpack to packages plus a lot or Sim file;
- 1–2% neighbourhoods and terrains (a subcategory of Miscellaneous);
- well under 1% each for `.asi` plugins, camera files, config and game-folder files, and programs.

No camera file, `userStartup.cheat`, `.sgr`, `.ini` or music file turned up in the random sample. They were found by searching instead, and their download counts (70,000–170,000 for the best-known camera and lighting mods) are far above a typical upload's, so their share of installs is higher than their share of uploads (**Inferred**).

## What a mod manager has to handle

In order of how often a user will meet it:

1. **Sims2Packs**: unpack, put bundled CC through the package model (deduplicated), and place the lot or Sim file in `LotCatalog` or `SavedSims` with a fresh number.
2. **Readmes, previews and placeholder packages**: keep with the mod, don't install.
3. **Neighbourhood folders and terrains**: per-profile folders keyed by prefix or file name; warn when two mods use the same prefix, and treat premade replacements as replacing.
4. **Whole-file replacements in the user folder**: `Cameras/*.txt` and `Config/userStartup.cheat`. Per-file winner by load order, with a merge for the cheat file. Pack installs overwrite camera files, so the launcher should own the profile's `Cameras` and reapply.
5. **Game-folder files**: replaced Maxis packages, lighting and catalogue scripts, `.sgr`, templates. These need the pack overlays from [mod-manager.md](mod-manager.md), a per-file winner, and line merges for the include-style scripts.
6. **Plugins and executables in `TSBin`**: per-profile `TSBin` copy, one loader and one executable, plugins by file name.

## Open questions

- Whether the game restores a missing or deleted camera file from the install on an ordinary start, or only when it sets up a new user folder. It decides whether a profile can carry only the changed camera files.
- Where the Sims2Pack installer puts a Sim and a pet, and how it names lot and Sim files; the destinations above are inferred.
- How many installed mods, rather than uploads, are camera, lighting and config mods; download counts suggest they are common among long-time players, but no survey exists.
- Archive contents of older MTS uploads, which the site doesn't list. Getting them would need downloading the archives.
