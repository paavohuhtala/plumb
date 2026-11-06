# R3: package discovery, load order and overrides (Ultimate Collection executable)

How UC's `Sims2EP9.exe` finds package files, registers them with the resource manager, and which copy of a resource it returns when several packages hold the same key. Behaviour only. **Confirmed** means read from the code; **tested** means also seen in the game; **inferred** means a reading that still needs a test.

The in-game tests override the catalogue name of a base-game object with packages placed as described below and read which name the Buy catalogue shows; the packages come from `crates/plumb-cli/examples/ingame_tests.rs`. The registration order itself is logged without the UI: the game starts unattended on scratch user data ([game-automation.md](game-automation.md#isolation)), and a `cdb` breakpoint on the scanner's per-entry lookup of already registered paths prints every package path in scan order ([live-capture.md](live-capture.md)).

## Summary

- No config file lists the package folders. Folder names are fixed path IDs, resolved against one game-data root per installed pack and one user-data root. **Confirmed.**
- One copy of a resource wins; nothing is merged. Among packages the one registered **last** wins, and loose-file folders (`*.files`, `*.sgfiles`) beat every package. **Confirmed.**
- Registration order, oldest first: game content (base game, then packs in internal pack order), then everything under the user-data root, each folder in file-system order with subfolders read depth-first where they appear. **Confirmed**, with the details below.
- Downloads is not special. The whole user-data root is scanned recursively with **no depth limit**, skipping only folders named `Characters`, `Lots` and `LotCatalog`. **Confirmed**, and **tested**: a package eight folders deep in Downloads loads, and a package in a root folder named after `Downloads` (`zz_…`) overrides one in Downloads.
- When one package lists the same key twice, the **first** index entry wins. **Tested.**
- Most packages' local-group (`0xFFFFFFFF`) resources are moved to a group derived from the package's **file name**, so packages with the same file name share it. **Confirmed** for the assignment.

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

**Confirmed:**

- After a package opens, its local-group resources get a group:
  - Normally the ID for the package's lower-cased file name without extension (`foo.bundle` for `foo.bundle.package`). A name seen for the first time in a session gets the next `0x6F000000 | n`. Packages with the same file name in different folders share one local group, so their local resources override each other by load order.
  - `objects.package` in `Objects/`, `SCObjects` in `Packed/Objects/` and every `*.bundle.package` keep `0xFFFFFFFF`.
  - `Sims3D`/`3D` packages get a different setting, not resolved.
- Only for packages that keep `0xFFFFFFFF`, the game also reads their name-reference resources (`0x4E524546`) and GLOBs, registering each GLOB name with group `CRC24(name up to the first '.') | 0x7F000000`. `Global` and `PersonGlobals` are registered the same way.
- `*.string.package` packages and `*.string.files` folders get a type filter for STR#, CTSS and TTAs (**inferred**: text only).
- **Groups.cache** (user-data root) is a DBPF with one `SPST` resource (`0x54535053`, group 1, instance 1), read during the first load and written at shutdown: version 5, count, then per package the normalized path (length-prefixed), a kind word, the assigned local group and the list of groups the package contains (SimPE's GroupCache reader matches). Stored `0x6F…` groups are replaced on reading by the ID the current session assigns to that file name, so they aren't stable across sessions.

For the analysis database: key local-group resources by the lower-cased file stem, not the package path. Two packages with the same file name conflict on all their local resources, even in different folders.

## Other caches and special files

- **Accessory.cache** is opened as a segment with its local group mapped to `0x11DB5861` and only type `0x11DB585B` exposed. **Inferred:** a rebuildable CAS index, irrelevant to objects and BHAVs.
- **ContentRegistry** (`TSData/Res/ContentRegistry` in each pack, plus a user-side path) holds one `0xCDB467B8` resource listing `%GameDataDir<NNN>%/res/...` paths with 16-byte hashes, which the game checks registered files against. It is not a load list: most entries name files that aren't installed. **Inferred:** it tells shipped content from custom content.
- `Res/Overrides/` (newest pack only) holds packages that **replace existing object definitions**. A separate routine (`objdef_LoadOverrides`) lists `*.package` there without recursion and offers each OBJD to the definition loader in override mode: if a definition with the same identity (read through the OBJD accessor, presumably its GUID) is already loaded, it is reloaded from the override package into the same slot; if not, the OBJD is skipped, so Overrides can't add objects. A package with no accepted OBJD is closed again; one with any is kept registered, so its trees, strings and other resources resolve. **Verified** (`objdef_LoadOverrides`, `objdef_OfferDefinition`).
  - UC: Mansion & Garden's `Overrides.package` holds 82 OBJDs (with their BHAVs, strings, TTABs and so on), each replacing an existing object: IKEA Home (36), Teen Style (26), Kitchen & Bath Interior Design (10), Celebration! (8) and H&M Fashion (1), plus the teen computer (in a CEP package in the base game folder) and the New Year's party phone from a holiday bundle. Older packs' `Overrides/` folders, like their `Objects/`, are not read.
  - It runs right after the main definition pass, which loads every OBJD in the effective view, Downloads included. So an override replaces whatever definition the main pass built for that object, a Downloads mod's too; which copy of each of its resources then wins is the resource manager's usual rule. **Verified** for the order (`objdef_LoadAll`).
- Before that pass the loader scans the registered packages that carry a custom-content mark (a package interface query, **inferred** to mean user-data packages) for object resources: GLOB, OBJD, OBJf, TTAB, TTAs, BHAV, BCON, TPRP, SLOT, TREE and two more types. It indexes what it finds, per package, for the game's custom-content listing. With the config switch `disableCustomObjects` on, it also unregisters every such package, so no custom object or tree loads (**verified** in `objdef_ScanCustomContent`, apart from what the mark means). `customObjectsDisabled` and `displayCustomObjectInfo` were not traced.

## Open questions

- What a segment does with its local-group setting, and what the `Sims3D` setting means.
- Whether Groups.cache lets the game skip reading a package's index.
- What fills the per-file exclusion set, and which file holds the listing cache.
- In-game tests still to do: the same file name in two folders (shared local group); a `.files` folder overriding a package. Both need packages with local-group resources or a loose-file layout, which the test generator doesn't make yet.
