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
- Before that pass the loader scans the registered packages that carry a custom-content mark (a package interface query, **inferred** to mean user-data packages) for object resources: GLOB, OBJD, OBJf, TTAB, TTAs, BHAV, BCON, TPRP, SLOT, TREE and two more types. It indexes what it finds, per package, for the game's custom-content listing. With the config switch `disableCustomObjects` on, it also unregisters every such package, so no custom object or tree loads (**verified** in `objdef_ScanCustomContent`, apart from what the mark means). `customObjectsDisabled` and `displayCustomObjectInfo` were not traced.

## Lua scripts (OLUA, GLUA)

- Object Lua scripts (OLUA `0x9012468B`) and global Lua scripts (GLUA `0x9012468A`) don't load through the resource manager. The script manager opens `ObjectScripts.package` from the newest pack's `Res/ObjectScripts/` as a standalone segment, lists that package's OLUA and GLUA keys in index order and reads each one from the package. If the folder has no package, it reads loose `*.globalObjLua` and `*.objLua` files there instead. **Confirmed** (`lua_LoadObjectScripts`, `lua_LoadScriptsFromSegment`).
- So a Lua script in Downloads, or anywhere outside that package, never runs, even with the shipped key. Changing a script means replacing the newest pack's `ObjectScripts.package`. **Confirmed**; the in-game check is still to do.
- Keys only list the scripts. Each GLUA runs (under `pcall`) when it is read. Each OLUA is stored as a Lua global named by the script name inside the resource, and primitive `0x7E` calls it by that name. Of two scripts with the same name in the package, the later one in index order wins. **Confirmed.**
- Loading happens once per game start. The simulator service creates the Lua state at startup, and the scripts load when the startup sequence reaches the point where the neighbourhood manager exists (message `0xCD`). Loading a lot or neighbourhood doesn't reload them, so a changed script needs a restart. **Confirmed** for the trigger; **inferred** that nothing reloads them later, so globals a script changes keep their values until the game exits.
- Primitive `0x7E` with inline source (operand bit `0x01` clear) runs an STR# entry's description as Lua, under the global name `<entry string>_0x<group>`. The group is the one the operand resolved to: the object's private group, its semiglobal group, or `0x7FD46CD0`. **Confirmed** (`lua_ScriptManager_RunPrim7E`).

## Open questions

- What the naming setting `0` for packages in the `Sims3D`/`3D` path list changes, and how `.files` and `.sgfiles` folders, which get no group mappers, resolve local keys.
- Whether Groups.cache lets the game skip reading a package's index.
- What fills the per-file exclusion set, and which file holds the listing cache.
- In-game tests still to do: the same file name in two folders (shared local group); a `.files` folder overriding a package; two bonus bundles that share `OBJD FFFFFFFF 000041A7` both appearing in Buy mode and each running its own trees. The first two need packages with local-group resources or a loose-file layout, which the test generator doesn't make yet.
