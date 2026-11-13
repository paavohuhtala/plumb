# R3: package discovery, load order and overrides (Ultimate Collection executable)

How UC's `Sims2EP9.exe` finds package files, registers them with the resource manager, and which copy of a resource it returns when several packages hold the same key. Behaviour only. **Confirmed** means read from the code; **tested** means also seen in the game; **inferred** means a reading that still needs a test.

The in-game tests override the catalogue name of a base-game object with packages placed as described below and read which name the Buy catalogue shows. The registration order itself is logged without the UI: the game starts unattended on scratch user data ([game-automation.md](game-automation.md#isolation)), and a `cdb` breakpoint on the scanner's per-entry lookup of already registered paths prints every package path in scan order ([live-capture.md](live-capture.md)).

## Summary

- No config file lists the package folders. Folder names are fixed path IDs, resolved against one game-data root per installed pack and one user-data root. **Confirmed.**
- One copy of a resource wins; nothing is merged. Among packages the one registered **last** wins, and loose-file folders (`*.files`, `*.sgfiles`) beat every package. **Confirmed.**
- Registration order, oldest first: game content (base game, then packs in internal pack order), then everything under the user-data root, each folder in file-system order with subfolders read depth-first where they appear. **Confirmed**, with the details below.
- Downloads is not special. The whole user-data root is scanned recursively with **no depth limit**, skipping only folders named `Characters`, `Lots` and `LotCatalog`. **Confirmed**, and **tested**: a package eight folders deep in Downloads loads, and a package in a root folder named after `Downloads` (`zz_…`) overrides one in Downloads.
- When one package lists the same key twice, the **first** index entry wins. **Tested.**
- Lua scripts are the exception to all of this: they load only from the newest pack's `ObjectScripts.package`, once per game start ([Lua scripts](#lua-scripts-olua-glua)). **Confirmed.**
- Every package's local-group (`0xFFFFFFFF`) resources are moved to a group derived from the package's **file name**, bonus bundles included, so packages with the same file name share it. **Confirmed.**

## Roots and folders

**Confirmed:**

- A path table maps named path IDs to a relative path under a parent ID, plus a mask of the game-data roots it applies to. Resolving an ID returns one absolute path per matching root.
- The game-data root (`<pack>/TSData/`) exists for each of up to 32 pack slots: slot 0 is the base game, the others internal pack numbers. A slot is used if the registry lists the pack as installed; config `ep<N>dir` overrides its path, and a slot whose `TSData` is missing is dropped.
- The user-data root is the per-user `EA Games\<product>` folder (unless config `userDataMode` is `install`).
- `TSData/Sys/*.ini` only add a few segments (UI and Wants packages, a Wants XML folder) and resource factories.

Which packs each folder is read from (**confirmed** from the masks; what slot 17 is, **inferred**):

| Folder (under `TSData/Res/` unless noted) | Read from |
|---|---|
| `Catalog/` (recursive), `LotTemplates/`, `StuffPack/`, `Effects/`, `Lighting/`, `Terrain/`, `Lights/`, `Sound/`, `Movies/`, `UI/`, `Tutorial/` | every pack |
| `Sims3D/` | base game only |
| `3D/` (same path ID as `Sims3D/`), `NeighborhoodTemplate/` | every pack except the base game |
| `Objects/`, `ObjectScripts/`, `Overrides/`, `Text/`, `Wants/`, `Materials/`, `GlobalLots/`, `Config/`, `TSData/Sys/*.ini` | slot 17 only |

**Inferred:** slot 17 is the newest pack, Mansion & Garden. Each pack ships a nearly complete `objects.package`: in the UC install Mansion & Garden's (155,000 resources) contains every key of every older copy except at most 1,633 per pack, presumably resources Maxis removed later. So only the newest pack's `Objects`, `Text` and the other folders in the last row are read, and older copies are dead files. The analysis database should treat them as unused, not as lower override layers.

## Load sequence

**Confirmed:**

1. A background thread adds `Characters`, `LotCatalog` and `Lots` to the excluded folder names, then loads every content category except user content.
2. The user-content step waits for that thread to finish, so user content always registers after game content.

Game content visits folder IDs in a fixed order. Each is resolved across all roots, base game first, then packs in ascending slot order:

1. Objects: `StuffPack/`; `Objects/`; the user-side `Packed/Objects/`; `ObjectScripts/`; `Catalog/`; user `Packed/Skins/` and `Packed/Patterns/`; `LotTemplates/`; `GlobalLots/`; `StuffPack/` again.
2. Graphics: `Catalog/Bins/` and `Catalog/Skins/` (conditional), `Materials/`, `Terrain/`, `Effects/`, `Lighting/`, `Sims3D/`/`3D/`. Except for the two catalog folders these scans don't recurse. `Sims3D/`/`3D/` is read in two passes, all packs but one and then that one.
3. Text: `Text/`, then `UI/` (also loaded earlier during startup, and again when the language changes).
4. Sound: `Sound/`.
5. An extra folder, by default `TS2Downloads/` next to the base game's `TSData` (config `TS2DownloadsDir`), scanned recursively. It belongs to the background step, so it loads before the user-data root.

Several items have a localized variant under `Res/Locale/<language>/`, read first (**inferred**).

User content (**confirmed**): the whole user-data root, recursively, minus the excluded names. The `Neighborhoods` exclusion applies only with the developer switches `templatedev`/`nhdev`, so normally the root scan reaches `Neighborhoods/` too, skipping its `Characters` and `Lots` subfolders by name. A second path set can exclude individual files; what fills it is not traced.

## Scanning a folder

**Confirmed:**

- Entries are taken in the order the directory listing returns them; neither the scanner nor the listing helper sorts. On NTFS that is the volume's own name order: each name upper-cased through the volume's case table, compared by UTF-16 code unit, files and folders mixed. **Tested**: one folder registered as `10`, `9`, `a`, `B`, `c`, `m/k`, `M2`, `x.PACKAGE`, `z.bundle.package`, `_u`, `ä`, the raw NTFS listing order. A lower-cased or case-sensitive sort would put `_u` before `a`, and a natural sort `9` before `10`. So digits sort as text, `!` sorts before digits and letters, and `_` after the letters: an `_` prefix makes a package load late, not early. "Alphabetical" holds on NTFS, not necessarily on FAT or exFAT.
- A subfolder is scanned in full where it appears in the listing: `Downloads/aaa/x.package` loads before `Downloads/b.package`. **Tested** with a subfolder `m/` and a file `n.package` in one folder: the file, listed later, wins.
- There is no depth limit, only Windows' path length (**tested** to eight levels).
- Only files whose extension is `.package` are opened, compared case-insensitively over its full length (`_strnicmp`, **confirmed**); the extension is the part after the last dot. **Tested**: `x.PACKAGE` and `z.bundle.package` register, `y.package.off` doesn't. `.sims2pack` files are ignored.
- Folders:
  - `*.files` → a loose-file segment (each file is one resource);
  - `*.sgfiles` or `Thumbnails` → a scenegraph loose-file segment, not searched for packages;
  - in a non-recursive scan, `CASFace`, `LightRigs`, `Objects`, `Sims` and `Textures` also become loose-file segments;
  - any other folder is recursed into if the scan is recursive and its lower-cased name isn't excluded.
- A path already registered isn't registered again. Paths are stored with the roots replaced by `%UserDataDir%`, `%GameDataDir%` (base game) or `%GameDataDir<N>%`.
- On NTFS only, each folder's listing is cached as a resource (type `0x8CF2E796`, instance a hash of the path), stamped with the folder's timestamp and reused while the stamp matches.

So every `.package` anywhere under the user-data root loads: `Downloads`, `Collections`, `SavedSims`, `Teleport`, a mod folder in the root. A root folder whose name sorts after `Downloads` loads later and wins over it.

## Which copy wins

**Confirmed:**

- Registering a segment removes it if already registered, then puts it at the front of the segment list (newest first).
- Per group (per type for group `0x1C0532FA`) the game keeps the list of segments that contain the group, in segment-list order, stable-sorted so non-DBPF segments come first. The first segment holding the exact key supplies it. The only per-type exceptions are MP3 (`0x2026960B`) and `0x4D45F8E6`, handled by other managers.
- So a loose-file folder beats every package, and among packages the last registered wins. The modding rule "alphabetical, last wins, `zz` prefixes" is correct within a folder, extended by the depth-first and multi-pack order above.
- Within one package that lists a key twice, the first index entry wins (**tested**).
- Registering a segment invalidates the cached group lists for its groups. Resources already in the resource cache are returned from the cache first.
- There is no merging for any type, including global and semi-global BHAVs: a `(BHAV, group, instance)` key resolves like any other, and a Downloads package overrides a Maxis tree whenever the key matches. How a call picks the group is in [r3-vm-runtime.md](r3-vm-runtime.md#finding-the-callee).

## Local group `0xFFFFFFFF` and Groups.cache

**Confirmed** (`TSPersist_ConfigurePackageGroups`, `TSPersist_AddLocalGroupKeyMappers`, `GroupKeyMapper_Map`, `dbseg_BuildIndexMapped`):

- Every package gets a local group: the ID for its lower-cased file name without the last extension (`foo.bundle` for `foo.bundle.package`). A name seen for the first time in a session gets the next `0x6F000000 | n`. This holds for every `*.package`, including `*.bundle.package`, `objects.package` and `SCObjects`.
- The package's index is built through key mappers that rewrite group `0xFFFFFFFF` and `0xFFFFFFFE` to that local group (writing back maps the other way). So every lookup, key listing and Groups.cache group list sees the local group, never `0xFFFFFFFF`. Packages with the same file name in different folders share one local group, and their local resources override each other by load order.
- An object's private trees and constants use its OBJD's group and its semi-global library comes from the GLOB in that group ([r3-vm-runtime.md](r3-vm-runtime.md#finding-the-callee)). Since both are the package's local group, a local object resolves everything within its own package. EA's bonus bundles rely on this: several carry `OBJD FFFFFFFF 000041A7`, `BHAV FFFFFFFF 00001000` and `GLOB FFFFFFFF 00000001`, and each set stays separate.
- File names and group names share one name table. Group names come from three places: name-reference resources (`0x4E524546`), which register their name to the group they're stored in; GLOB names, which get `CRC24(name up to the first '.') | 0x7F000000` unless already registered; and `Global` and `PersonGlobals`, registered the same way. A semi-global library name resolves through this table.
- Group names are read only from `objects.package` in `Objects/`, `SCObjects` in `Packed/Objects/` and every `*.bundle.package`. The game reads them before the mappers are installed, so it sees the stored groups: a bundle's NREF in group `0x7F6F7E70` registers its name to `0x7F6F7E70`.
- `*.string.package` packages and `*.string.files` folders get a type filter for STR#, CTSS and TTAs (**inferred**: text only).
- **Groups.cache** (user-data root) is a DBPF with one `SPST` resource (`0x54535053`, group 1, instance 1), read during the first load and written at shutdown: version 5, count, then per package the normalized path (length-prefixed), a kind word, the local group and the groups the package's mapped keys use, plus the local group (SimPE's GroupCache reader matches). Stored `0x6F…` groups are replaced on reading by the ID the current session assigns to that file name, so they aren't stable across sessions. A cache the game wrote shows the mapping: Downloads packages whose files hold `0xFFFFFFFF` resources are listed with their `0x6F…` group and without `0xFFFFFFFF`, and the catalog bundles have `0x6F…` local groups too (**tested**, read from a game-written cache).

### Types that don't override by key

- **NmaP** (`0x4E6D6150`, group `0x52737256`, instance = the named type) is per package. The game reads a package's name maps from that package when asked for the name of one of its resources (`TSPersist_GetResourceName`), and writes them back into the same package. Its copies never meet. **Confirmed.**
- **`0xCDB467B8` group 3 instance 1** is a package's identity: `GUID`, `CRC` and `Version` strings for EA download content. Its readers and writers take a package and open the key in it, never through the resource manager (`creg_ReadPackageInfoValue`), so it's per package. **Confirmed** for the readers; who calls them was not traced.
- **`0xADEE8D84`** holds lighting script text (`lightAttribOverride …`, `create Five(…)`). After the light files from the config paths, the lighting setup lists every `0xADEE8D84` key in the effective view and runs the winning copy of each (`lighting_RunLightOverrideResources`). Different keys all run; for one key, the last-loaded copy wins. **Confirmed.** Store content shows why that matters: about 40 packages each carry their own version of a light config in `7FC1A1F1:FF49A060`, and only one of them runs.
- **GZPS and 3IDR in `0x2C17B74A`**: `0x2C17B74A` is the group the game gives property sets it creates itself (`cas_ConfigurePropertySetDB`). When it creates one, it counts the instance up until the key is unused in the effective view (`cas_AddPropertySet`), so keys are identities and resolve last-loaded-wins. **Confirmed** for the writer, **inferred** for the catalog reader.

### For the analysis database and the conflict view

- Key local resources (`0xFFFFFFFF` and `0xFFFFFFFE`) by the lower-cased file stem, for every package. Two packages conflict on them only when they share a file name, even in different folders.
- Don't count NmaP or `0xCDB467B8` group 3 instance 1.
- Count `0xADEE8D84`, GZPS and 3IDR like any other key.

## Other caches and special files

- **Accessory.cache** is opened as a segment with its local group mapped to `0x11DB5861` and only type `0x11DB585B` exposed. **Inferred:** a rebuildable CAS index, irrelevant to objects and BHAVs.
- **ContentRegistry** (`TSData/Res/ContentRegistry` in each pack, plus a user-side path) holds one `0xCDB467B8` resource listing `%GameDataDir<NNN>%/res/...` paths with 16-byte hashes, which the game checks registered files against. It is not a load list: most entries name files that aren't installed. **Inferred:** it tells shipped content from custom content.
- `Res/Overrides/` (newest pack only) holds packages that **replace existing object definitions**. A separate routine (`objdef_LoadOverrides`) lists `*.package` there without recursion and offers each OBJD to the definition loader in override mode: if a definition with the same identity (read through the OBJD accessor, presumably its GUID) is already loaded, it is reloaded from the override package into the same slot; if not, the OBJD is skipped, so Overrides can't add objects. A package with no accepted OBJD is closed again; one with any is kept registered, so its trees, strings and other resources resolve. **Verified** (`objdef_LoadOverrides`, `objdef_OfferDefinition`).
  - UC: Mansion & Garden's `Overrides.package` holds 82 OBJDs (with their BHAVs, strings, TTABs and so on), each replacing an existing object: IKEA Home (36), Teen Style (26), Kitchen & Bath Interior Design (10), Celebration! (8) and H&M Fashion (1), plus the teen computer (in a CEP package in the base game folder) and the New Year's party phone from a holiday bundle. Older packs' `Overrides/` folders, like their `Objects/`, are not read.
  - It runs right after the main definition pass, which loads every OBJD in the effective view, Downloads included. So an override replaces whatever definition the main pass built for that object, a Downloads mod's too; which copy of each of its resources then wins is the resource manager's usual rule. **Verified** for the order (`objdef_LoadAll`).
- Before that pass the loader scans the packages registered from the user-data root ([custom-content mark](#the-custom-content-mark)) for object resources: GLOB, OBJD, OBJf, TTAB, TTAs, BHAV, BCON, TPRP, SLOT, TREE and two more types. It indexes what it finds, per package, for the startup custom-content dialog. With the config switch `disableCustomObjects` on, it also unregisters every such package, so no custom object or tree loads. **Confirmed** (`objdef_ScanCustomContent`).

## Lua scripts (OLUA, GLUA)

- Object Lua scripts (OLUA `0x9012468B`) and global Lua scripts (GLUA `0x9012468A`) don't load through the resource manager. The script manager opens `ObjectScripts.package` from the newest pack's `Res/ObjectScripts/` as a standalone segment, lists that package's OLUA and GLUA keys in index order and reads each one from the package. If the folder has no package, it reads loose `*.globalObjLua` and `*.objLua` files there instead. **Confirmed** (`lua_LoadObjectScripts`, `lua_LoadScriptsFromSegment`).
- So a Lua script in Downloads, or anywhere outside that package, never runs, even with the shipped key. Changing a script means replacing the newest pack's `ObjectScripts.package`. **Confirmed**; the in-game check is still to do.
- Keys only list the scripts. Each GLUA runs (under `pcall`) when it is read. Each OLUA is stored as a Lua global named by the script name inside the resource, and primitive `0x7E` calls it by that name. Of two scripts with the same name in the package, the later one in index order wins. **Confirmed.**
- Loading happens once per game start. The simulator service creates the Lua state at startup, and the scripts load when the startup sequence reaches the point where the neighbourhood manager exists (message `0xCD`). Loading a lot or neighbourhood doesn't reload them, so a changed script needs a restart. **Confirmed** for the trigger; **inferred** that nothing reloads them later, so globals a script changes keep their values until the game exits.
- Primitive `0x7E` with inline source (operand bit `0x01` clear) runs an STR# entry's description as Lua, under the global name `<entry string>_0x<group>`. The group is the one the operand resolved to: the object's private group, its semiglobal group, or `0x7FD46CD0`. **Confirmed** (`lua_ScriptManager_RunPrim7E`).

## Game-folder mods

Why some mods ask for the install folder (CEP, the "buyable rewards" patches in `Res/Catalog/Bins`), and what a package kind needs to know to pick a deploy path. Sources: the engine, a live capture of package registration on scratch user data, the contents of CEP's files in the surveyed UC install ([r2-game-folder-mods.md](r2-game-folder-mods.md)) and the mods' public pages ([CEP v7.0d](https://db.modthesims.info/d/280365/outdated-the-quot-cep-quot-v-7-0d-31-dec-2007.html), [Buyable Aspiration & Career Rewards](https://modthesims.info/d/374017)). No in-game test of an install placement exists: the harness has no catalogue UI and Plumb never writes the install. **Confirmed** is RE, the load-order tests above or package contents; the mods' reasons are **inferred**.

### What the install has that Downloads doesn't

- **Position.** Install packages register before every user package, so a key that both hold resolves to the user copy. A key only one holds behaves the same from either. **Confirmed.**
- **Folders.** `Overrides/` and `ObjectScripts/` (Lua), the newest-pack-only folders, and under `Res/Catalog` the `Materials/` folder (each `materials.package` is opened by the material store at start-up), `Scripts/*.txt` (patterns, walls, fences as text), `Skins/`, `Patterns/` and the loose-file folders. The user root gets only the recursive package scan. Of these only Lua can't be had from Downloads at all, since the other resource kinds resolve by key. **Confirmed** from the path table and loaders above.
- **`Catalog/` order.** It is read recursively for every pack, after `Objects/`, and later pack slots register later. A package in any pack's `Catalog/`, `Bins/` included, beats every Maxis copy of an object resource (`objects.package` too) and loses to everything user-side. UC's Fun with Pets (SP9) is the last slot, which is why UC instructions point at `Fun with Pets\SP9\TSData\Res\Catalog\Bins`. **Confirmed** by order; `plumb resource overrides` shows CEP's `Catalog/` packages winning over SP9's `objects.package` for the OFB windows' OBJDs and the WitchesLamps trees.
- **Not different.** A Downloads OBJD loads and its object can be created, and a Downloads MMAT reaches the same material store ([r7-cloning.md](r7-cloning.md#colour-options)); both **confirmed in game**. The object definition loader takes every OBJD of the effective view (`objdef_LoadAll`) and the catalogue build step (`catalog_ObjdFilter`) filters loaded definitions by OBJD fields without testing which package holds them. **Confirmed** by reading.
- **The custom-content mark follows the folder.** Every package under the user-data root counts as custom content, and nothing in the install does; see [below](#the-custom-content-mark). **Confirmed.** (`TSPersist_RegisterDBSegment` sets a different per-segment flag, which a live capture showed set for install packages too.)
- **Capture pitfall.** Attaching `cdb` to a game that has `plumb-debugger.asi` loaded crashed it after `Catalog/Skins/FaceInfo.package` (a break instruction in memory the plugin loaded, then an access violation; the cause is **inferred**). Use the plugin's own channel, or ask before moving it out of `TSBin/mods`.

### CEP

The surveyed install holds four CEP parts:

| Part | Where | Holds | Behaviour |
|---|---|---|---|
| `_EnableColorOptionsGMND.package` | `Downloads/` | 787 GMND, 40 MMAT, a few TXMT and TXTR | overrides Maxis GMNDs |
| `zCEP-EXTRA/CEP-EXTRA_*.package` | user root | 25 files of scenegraph and code (GMND, GMDC, SHPE, TXMT, CRES, BHAV, STR#) | overrides |
| `_EnableColorOptionsMMAT.package` | `Res/Sims3D` | 771 MMATs, all in the package's local group | adds swatches |
| `CEP-EXTRA_*.package` | `Res/Catalog` | 14 files: MMATs plus whole fixed objects (OBJD, BHAV, STR#, GLOB, ...) | adds, and overrides OBJDs and trees |

Ten of the 14 game-folder files share a file name with a Downloads file, so they share a local group; none of the Downloads files read holds a local-group resource, so they don't collide. **Confirmed** (package contents).

Why the game-folder parts:

- **MMATs, ordering (inferred).** The material store keeps the first MMAT with a given objectGUID, model, subset and name, drops later ones, and keeps them in read order ([small-resources.md](../formats/small-resources.md#mmat)). CEP's 837 MMATs are new keys, 716 of them `defaultMaterial`, for 618 objects; 155 of those objects already have Maxis MMATs and 34 CEP MMATs repeat a Maxis one exactly. In the game folder they register before every user MMAT; in Downloads `_Enable...` sorts after the letters, so last. That is the only difference the engine has for them. The enumerator that reads all MMAT keys, and what read order decides (swatch order, the default), was not traced. In this install no Downloads MMAT names a CEP object (0 of 158), so the order has no visible effect here. A Downloads placement works: the CEP v7 and v8 pages tell users to put the `.package` files in Downloads, and the game-folder parts come from its installer and from repacks. **No engine reason that forces the install was found.**
- **Fixed objects (confirmed mechanism).** `CEP-EXTRA_2storyOFBColumn` carries an object (group `7F2ADA66`) that the newest pack's `objects.package` lacks, and the OFB windows and WitchesLamps files replace OBJDs, BHAVs and STR#s. In `Catalog/` they beat `objects.package`; from Downloads they would as well.
- **`Overrides/`.** Mansion & Garden's `Overrides.package` replaces the OBJD that `CEP-EXTRA_ComputerTeen` ships, since that stage runs after the main pass, so a CEP OBJD can lose to the install's own override stage whichever folder it is in.

### The Bins patches

They aren't installed here, so their contents come from the author's page: one patch per pack combination (University, no University, Seasons only, base game, Castaway), made after Bon Voyage broke custom collections for objects that aren't buyable. They add the aspiration and career reward objects to the catalogue (Miscellaneous or Hobbies, price zero or the aspiration cost, community and residential lots). The author says "DO NOT install the patch files in the Download directory" and that lots built with them can be uploaded "without the use of any custom content" and stay valid when the patch is removed. **Contents inferred:** OBJD edits (catalogue sort flags, price, placement) per object; the page names no resource types.

- **From Downloads?** Loading gives no reason they'd fail: OBJDs come from the effective view and a Downloads OBJD overrides an install one (**confirmed**), and the catalogue step doesn't look at the package. So they would very likely apply (**inferred**, untested in game). But from Downloads a patch is custom content: it is listed in the startup custom-content dialog and unregistered when the player disables custom content (**confirmed**). Whether a lot built with it is then flagged on packaging or upload is not traced. Position differs too: in `Bins/` a patch loads before every Downloads mod, which can then override it; from Downloads it beats mods sorted before it.
- **Per pack combination.** An OBJD for an object the installed packs lack makes an invisible, unavailable catalogue entry (the page's own bugfix note). That is true from either folder.

### For a deploy path

- Downloads is right for everything that overrides by key and for MMATs, and is where Plumb writes ([editor-design.md](../editor-design.md#guard-rails)).
- Only Lua (the newest pack's `ObjectScripts.package`) needs the install. A package kind that needs it can't deploy; it exports the file and says where it goes.
- "Load before the user's other mods", which is what CEP's and the Bins patches' placement buys, is available without the install: a user-root folder that sorts before `Downloads`, such as `Collections/`, registers earlier (**confirmed**, root folders register in listing order; tested with a folder that sorts after `Downloads`). Nothing was tested with non-collection resources in `Collections/`.
- A kind that must count as game content (the Bins patches) has no user-folder equivalent: any user-root folder gives the custom-content mark. Its only non-`Res` placement is the `TS2Downloads` folder, which sits in the install by default. Plumb can't deploy it; it exports the file and says where it goes.

### The custom-content mark

Every registered package or loose-file segment carries an origin value, set once at registration from the scan that found it (**confirmed**: `TSPersist_ScanFolder` passes its first argument to `TSPersist_ConfigurePackageGroups`, which stores it through the segment interface `0x3B2271BB`; `TSPersistDBSegment_GetOrigin` reads it):

| Origin | Set by |
|---|---|
| 2 | every game-content scan (all packs' `Res` folders, `Catalog/Bins` included) and the `TS2Downloads` folder |
| 1 | the user-data root scan, so `Downloads`, `Collections` and every other user folder; with `templatedev`/`nhdev`, also a second user-side folder (**inferred**: `Neighborhoods`) |
| 0 | a package registered on its own through the persistence API (caller not traced) |

Nothing in the resource is read: no OBJD field, GUID range or file name. It is the folder alone. **Confirmed.**

What reads it:

- **The startup custom-content dialog.** `objdef_ScanCustomContent` lists origin-1 packages that hold object resources (types above), one entry per package; the dialog shows them and writes `CustomContentObjects.txt`. With `disableCustomObjects` those packages are unregistered. A package without those types (a collection's COLL, BINX, 3IDR and strings, a pure MMAT or texture package) is not listed and not disabled. **Confirmed.**
- **A resource cache** bypasses origin-1 segments and reads them directly, and a writer of user data requires origin 1 on its target segment. **Confirmed**; the purposes are **inferred**.
- **A "not game content" test** (`res_IsFromNonGameSegment`, origin ≠ 2) in code that handles AGED Sim appearance data. What it changes is not traced.
- **Not found:** a catalogue indicator or filter (the catalogue build ignores the package, above), and the lot packaging, `.sims2pack` or upload path. Whether a lot counts as having custom content, and how, is still open; the origin is the obvious input but no reader in that code was found.

**In-game tests** (scratch user data, `ts2test-` packages):

1. A `ts2test-` package with one new object (OBJD, BHAV) in `Downloads/`: the startup dialog lists it, and with custom content disabled the object is gone from Buy mode.
2. The same package placed in a scratch `TS2DownloadsDir` (if the setting can point outside the install): not listed, never disabled.
3. A lot using an object whose OBJD is overridden from `Downloads/` (Bins-patch style), packaged from the lot bin: does the `.sims2pack` or the package dialog report custom content? Compare with no override.
4. A `Collections/` package alone: not listed in the dialog.

## Open questions

- What the naming setting `0` for packages in the `Sims3D`/`3D` path list changes, and how `.files` and `.sgfiles` folders, which get no group mappers, resolve local keys.
- Whether Groups.cache lets the game skip reading a package's index.
- What fills the per-file exclusion set, and which file holds the listing cache.
- Game-folder mods: how lot packaging and upload decide a lot has custom content (not traced; [tests](#the-custom-content-mark)); how `TS2DownloadsDir` is set and whether it may point outside the install; what the MMAT read order decides; whether a Bins patch from Downloads yields the same catalogue entries. They need a catalogue UI or lot-save check, and a way to place a package in game content without writing the install (a scratch `ep<N>dir` or `TS2DownloadsDir`).
- In-game tests still to do: the same file name in two folders (shared local group); a `.files` folder overriding a package; two bonus bundles that share `OBJD FFFFFFFF 000041A7` both appearing in Buy mode and each running its own trees. The first two need packages with local-group resources or a loose-file layout, which the test generator doesn't make yet.
