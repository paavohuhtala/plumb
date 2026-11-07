# Save editing

Browsing and basic editing of neighbourhoods: sims, families, relationships, memories and lots. Every client (PlumbEd, the CLI, MCP) reads saves in place and edits a working copy; writing back to the user's neighbourhood is a separate apply step with a dry run, a backup and a check that the game isn't running. SimPE (`external/SimPE`, GPL, portable) is the reference for the formats; what Plumb decodes is in [formats/neighbourhood.md](formats/neighbourhood.md).

Tags: **SimPE** means read from SimPE's wrappers and not yet checked against the game; **Seen** means observed in a copy of a Maxis template neighbourhood; **Confirmed** means tested in game or read in the executable; **Inferred** means none of these.

## Save structure

### Files

Under the user-data root, `Neighborhoods/` holds one folder per neighbourhood, named by its ID (`N001`, `N002`, …), plus `NeighborhoodManager.package`. A neighbourhood folder (**Seen**, base game `N001`):

| File | Holds |
|---|---|
| `N001_Neighborhood.package` | the neighbourhood: sims' descriptions, relationships, families, memories, lot descriptions, terrain, wants and genetics |
| `N001_<Sub><nnn>.package` | a sub-neighbourhood (university, downtown, shopping district, vacation, hidden): its own neighbourhood package (file names **Inferred**; **SimPE**: `IDNO` type `University`, `Downtown`, `Suburb`, `Village`, `Lakes`, `Island`) |
| `Characters/N001_User<nnnnn>.package` | one per sim: the sim's object (`OBJD`, instance `0x80`, in some files `0x81`; GUID = the sim ID), names (`CTSS` `0x7D0`), age data, outfits, face meshes and a few trees (**Seen**) |
| `Lots/N001_Lot<n>.package` | one per lot: every object on it as a saved object with its SimAntics stack (`XOBJ`, `XMTO`, `PERS` for sims), the `objt` type table, terrain, walls, floors, the lot's name and thumbnail ([r3-save-stacks.md](research/r3-save-stacks.md)) |
| `N001_Neighborhood.png`, `.reia` | the neighbourhood's picture and animated preview |
| `N001_Neighborhood.bkp` | a DBPF copy of the neighbourhood package (**Seen**); when the game writes it is not traced |
| `Thumbnails/`, `Storytelling/` | thumbnails and story-mode snapshots |

`NeighborhoodManager.package` holds a string table per neighbourhood and two resources not yet decoded (`0x8CC0A14B`, `0xCC8A6A69`) (**Seen**).

The game's content scan reaches `Neighborhoods/` and loads every `.package` there except under `Characters` and `Lots` ([r3-resource-loading.md](research/r3-resource-loading.md#load-sequence), **Confirmed**). A backup or temporary file with the `.package` extension anywhere under the user-data root would load as content, so Plumb never writes one there.

### Identities

| Identity | What it is | Used by |
|---|---|---|
| **Sim ID** | 32-bit GUID, the character file's `OBJD` GUID | `SDSC` (sim ID field), `FAMI` member list, `NGBH` memory items, `objt`-style GUID references |
| **NID** | 16-bit instance of the sim's `SDSC`, local to the neighbourhood | `SREL` instances, `FAMT`, the `NGBH` sim slots, memory subject and owner, `SWAF`, `SDNA`, `BNFO` customers, `LTXT` owner, the `SDSC` relation list |
| **Family** | instance of a `FAMI` | `SDSC` family field (`0x86`), the family-name `STR#` (same instance) |
| **Lot** | lot instance: `N001_Lot<n>` ↔ `LTXT` instance `n` | `FAMI` home, business and vacation lot, `NGBH` lot slots, `BNFO`, the hood's lot-name `STR#` (instance `n \| 0x8000`, **Confirmed**) |
| **Neighbourhood UID** | `IDNO` UID, unique across every neighbourhood the game loads (**SimPE**) | the neighbourhood chooser; duplicates from copied folders hide neighbourhoods |

Every save resource in the neighbourhood package has group `0xFFFFFFFF` (**Seen**).

### Resource types

| Type | ID | In | Holds | Keyed by | SimPE wrapper |
|---|---|---|---|---|---|
| SDSC Sim description | `0xAACE2EFB` | hood | person data: personality (current and genetic), skills, interests, aspiration and points, career, school, age, gender, motive decay rates, EP blocks (major, turn-ons, species, business job, hobbies, reputation), relation list, sim ID | NID | `SimPe FileHandler/SDescWrapper.cs`, `SimPe Sims/ExtSDesc.cs` |
| SREL Relationship | `0xCC364C2A` | hood | one direction of a pair: daily and lifetime values, flags (crush, love, friend, enemy, engaged, married …), family relation type | `(NID a << 16) \| NID b` | `SimPe FileHandler/SRelWrapper.cs`, `SimPe Sims/ExtSrel.cs` |
| FAMI Family | `0x46414D49` | hood | home lot, business and vacation lot, funds, business funds, friend count, flags, members (sim IDs), album GUID, sub-hood | family | `SimPe FileHandler/FamiWrapper.cs` |
| FAMT Family ties | `0x8C870743` | hood, one | per sim: ties (parent, child, sibling, spouse …) to other NIDs | instance 0 | `SimPe FileHandler/FamilyTiesWrapper.cs` |
| NGBH Neighbourhood | `0x4E474248` | hood, one | per lot, family and sim slot: two item lists; sim slots hold memories, gossip, inventory and tokens (badges, token skills, state tokens), each item a GUID, flags, an inventory number and data words | instance 1 | `SimPe HGBH/NgbhWrapper.cs`, `NgbhSlot.cs`, `NgbhItem.cs` |
| SWAF Wants and fears | `0xCD95548E` | hood | current wants, fears, lifetime wants, history; items may name a sim | NID | `SimPe Wants/SWAFWrapper.cs` |
| SDNA Sim DNA | `0xEBFEE33F` | hood | dominant and recessive genes (a CPF property set); only those `POPS` lists are read | NID | `SimPe Sims/SimDNA.cs` |
| POPS Genetics table | `0x2C310F46` | hood, one | version 1, a count and the NIDs whose `SDNA` the game loads ([r6](research/r6-saves.md#pops-and-sdna), **Confirmed**) | instance 0 | none |
| SCID Next NID | `0xCC2A6A34` | hood, one | the type ID, a version, 0, and the u16 hint where NID allocation starts ([r6](research/r6-saves.md#scid-and-nid-allocation), **Confirmed**) | instance 0 | none |
| LTXT Lot description | `0x0BF999E7` | hood | lot type, size, roads, position, name, description, owner NID, apartment sub-lots | lot | `SimPe HGBH/LtxtWrapper.cs` |
| BNFO Business | `0x104F6A6E` | hood | business level, employee count, customers (NID, loyalty) | lot | `SimPe HGBH/BnfoWrapper.cs` |
| IDNO Neighbourhood ID | `0xAC8A7A2E` | hood | name, UID, neighbourhood type, sub-hood name | — | `SimPe HGBH/IdnoWrapper.cs` |
| STR# | `0x53545223` | hood | family names (family instance), lot names (**SimPE**) | family, lot | `Str` |
| CTSS | `0x43545353` | character | first name (0), description (1), last name (2), per language (**SimPE**, pjse `pjHoodTool`) | `0x7D0` | `Str` |
| OBJD | `0x4F424A44` | character | the sim's object; GUID = sim ID | `0x80` | `ObjdWrapper.cs` |
| AGED, GZPS, 3IDR, meshes | | character | age data, outfits and face | | Scenegraph |
| XOBJ, XMTO, PERS, objt | | lot | saved objects and stacks | object ID | none ([r3-save-stacks.md](research/r3-save-stacks.md)) |
| NHTR, NHTG, WRLD, XNGB | | hood | terrain, roads, decorations | | `SimPe HGBH/Nhtr*.cs` |

Seen in the template but not yet decoded: COLL `0x6C4F359D`, TATT, `0xEC44BDDC`, and about 1,850 3IDR/BINX pairs.

The base-game template has 138 `SDSC`s but 272 `SDNA`s. The game reads only the 167 `SDNA`s that `POPS` lists, and it never deletes an `SDNA` resource, so the other 105 are orphans that nothing reads. Played neighbourhoods keep them (**Confirmed** in code, counts **Seen**, [r6](research/r6-saves.md#pops-and-sdna)).

### How they cross-reference

- A sim is its `SDSC` (NID) plus its character file, found by the `OBJD` GUID equal to the SDSC's sim ID. SimPE finds it by scanning `Characters/`; the file number is not the NID (**Inferred**).
- `SDSC.family` → `FAMI`; `FAMI.members` lists sim IDs back. `FAMI.lot` → `LTXT` and `Lots/N001_Lot<n>.package`.
- A relationship is two `SREL`s, one per direction, and each sim's `SDSC` relation list names the other's NID.
- `FAMT` ties and `NGBH` sim slots are keyed by NID; a memory names its owner and subject by NID and a sim by sim ID.
- A sim on a saved lot is also a `PERS` object in that lot's package, holding its motives (**Inferred**; the record isn't decoded). Person data comes from the `SDSC`: a cooking skill edited in the `SDSC` of a scratch copy showed in game on the household's own lot (**Confirmed**, [r6](research/r6-saves.md#live-checks)).
- A lot's name and description are entries 1 and 2 of the hood's `STR#` `0x8000 | n` in the game's language when they are set, and the game writes them back there (**Confirmed**, [r6](research/r6-saves.md#live-checks)). An empty entry leaves the name the lot already has, **Inferred** to be the `LTXT`'s.
- Each sub-neighbourhood package has its own `SDSC` set with its own NIDs. A sim with a description in both the main package and a sub-hood is the same sim ID under its own NID in each, and the two descriptions differ ([r6](research/r6-saves.md#sub-neighbourhoods), **Seen**). Copies are matched by sim ID, never by NID.

### Versions

Each resource carries its own version, the one the game wrote it in. The final game reads every PC version; templates mix older ones. SimPE's names for the "Castaway" versions refer to the Stories games, which the target doesn't write.

| Type | Versions (SimPE) |
|---|---|
| SDSC | `0x20` base, `0x22` University, `0x29` Nightlife, `0x2A` Business, `0x2C` Pets, `0x2D` (Bon Voyage templates, **Seen**), `0x2E`/`0x2F` Bon Voyage, `0x33` FreeTime, `0x36` Apartment Life. Each adds a block at a fixed offset and moves the relation list (`0x16A` base … `0x1E4` Apartment Life) |
| NGBH | `0x6F` base (**Seen**), `0x70` University, `0xBE` Nightlife (inventory numbers, slot versions), `0xC2` Business (second flag word), `0xCB` Seasons (extra item word) |
| FAMI | `0x4E` base, `0x4F` University (sub-hood), `0x51` Business (business lot and funds), `0x54` (**Seen**, the `0x51` layout), `0x55` Bon Voyage (vacation lot) |
| LTXT | `0x0D`, `0x0E` Business (owner), `0x12` Apartment Life; sub-version `6`, `7` Bon Voyage, `8` FreeTime, `0xB` Apartment Life (sub-lots) |
| IDNO | `3` base, `5` University (type, sub-hood name), `7`, `8`, `9`, `0xA` Seasons |
| SWAF | below `5` (no lifetime wants), `5` and later; items from `9` carry influence |

An `SDSC` is three header words, the sim's person-data array (index *i* at offset `0x0C + 2i`, with a count set by the person-data version: 170 words at `0x20`, 231 at `0x36`), the NID, the sim ID, the relation list and a short tail ([r6](research/r6-saves.md#sdsc), **Confirmed**). Its fields carry the same names the Expression primitive's person-data operands decode to. It holds no motive levels. The block SimPE calls *decay* is person data `0x5D`–`0x65`, the motive decay rates per day.

## Scope tiers

### 1. Browse (first deliverable)

Read-only: neighbourhoods and sub-neighbourhoods, families with funds and members, sims with their sheet, relationships both ways, family ties, memories and tokens, lots with type, owner and description. Reading has no corruption risk; it needs only that a read doesn't catch the game mid-save (see [Reading](#reading)).

### 2. Safe edits

Each edit changes values inside resources that already exist; none adds, removes or renumbers a resource, a sim, a family or a lot.

| Edit | Writes | Validation | Why it is safe |
|---|---|---|---|
| Skills (the 7 core skills) | `SDSC` | 0–1000 | plain person data; SimPE edits it routinely |
| Personality (current) | `SDSC` | 0–1000 each; total warned, not blocked | as above; genetic personality stays |
| Interests | `SDSC` | 0–1000 | as above |
| Relationship values | one `SREL` | −100–100, existing pair only | values only; flags stay |
| Memory removal | `NGBH` | memory and gossip items only | removes one item from one owner's list; tokens are never touched |
| Family funds | `FAMI` | 0–999,999,999 (**Inferred** cap) | one field |
| Sim names and description | character `CTSS`, every language entry | non-empty | as SimPE writes them |
| Family name | hood `STR#` | non-empty | one string |
| Lot name and description | `LTXT`, hood `STR#`, lot `STR#` | all copies at once | the game shows the hood `STR#`; the others are kept equal so no copy goes stale |

Every edit names the old value it replaces. A field is marked checked once an in-game check ([Verifying in game](#verifying-in-game)) shows the game reads it and keeps it through a save. Editing a working copy is allowed before that and lists the field as not checked; an apply requires every edited field to be checked. Values the game wrote past a field's range (a played sim's interest can exceed 1000, **Seen**) stay as they are until the field is edited.

### 3. Risky, out of scope

| Operation | Why |
|---|---|
| Deleting a sim or a family | A sim is referenced from a dozen places: other sims' `SREL`s and relation lists, `FAMT`, memories naming it in every other sim's slot, wants about it, `BNFO` customers, `LTXT` owner, lot `PERS` objects, sub-hood copies. Dangling references are the community's best-known cause of neighbourhood corruption (reported, not reproduced). SimPE's *Delete Sim* (`ActionDeleteSim.cs`) cleans `SREL`, relation lists, `SDNA`, `SWAF`, `FAMT`, memories and `FAMI` members, then deletes the character file, but misses lots, businesses, other sims' wants, the lot owner and sub-hoods |
| Deleting character files | the sim's object and names go; the hood keeps its `SDSC` and every reference |
| Adding sims, relationships or memories | needs NIDs as the game allocates them (free in the `SDSC` set, `SCID` kept consistent, [r6](research/r6-saves.md#scid-and-nid-allocation)), both `SREL`s and both relation lists, new inventory numbers; creating is where SimPE's editors go furthest beyond what the game does |
| Removing tokens | `NGBH` tokens carry badges, token skills and states (vampire, plant sim, career rewards); removing one changes game state other code reads |
| Relationship flags | married and engaged tie into `FAMT`, `FAMI` and wedding state |
| Moving or renumbering lots | the lot instance is in the file name, `LTXT`, `FAMI`, `NGBH`, `BNFO`, apartment sub-lots and terrain; lot packages also hold SimAntics stacks bound to the installed objects ([r3-save-stacks.md](research/r3-save-stacks.md)) |
| Motives | levels live with the sim's `PERS` object on its lot, which isn't decoded; the `SDSC` holds only decay rates |
| Genetics (`SDNA`, `POPS`) | genes must agree with the character file's face and outfits and with offspring generation |
| Age, gender, species | the character file's age data, outfits and meshes must match |
| Neighbourhood UIDs | SimPE's *Fix Neighborhood Uid's* rewrites every neighbourhood at once and warns it "can seriously mess up all of your Neighborhoods" |
| Careers, aspirations, wants | enumerations whose valid values come from installed objects; candidates for later, with validation against the game index |

SimPE's writers also show byte-level risks Plumb avoids (from reading the source): the `SDSC` writer drops bytes after the relation list, end byte and Bon Voyage collectibles; the `NGBH` writer appends a fixed 5-byte trailer and ignores trailing data; the `SREL` writer pads short value arrays to 3; the `FAMI` writer's order for version `0x56` differs from its reader's; renaming a sim writes the character file directly, outside the package being saved and without a backup.

## Safety model

### Reading

The daemon reads the user's neighbourhoods in place and never opens them for writing. A read records each file's size and modification time and reads again if they changed meanwhile, so a game saving at that moment gives a retry, not a torn view. Parsed hoods are cached by (path, size, modification time). A watcher on `Neighborhoods/` refreshes open views after the game saves.

Maxis templates in the install (`Res/UserData/Neighborhoods`, `Res/NeighborhoodTemplate` in every pack) are browsable the same way and never editable.

### Working copies

A working copy is a snapshot of one neighbourhood folder (sub-hoods, characters and lots included) and `NeighborhoodManager.package`, in Plumb's data directory (`saves/<hood>/<copy>/`), outside the user-data root:

```
saves/N001/2026-11-06-1915/
├── base/            # the snapshot, never changed
├── work/            # files the edits changed, the rest read from base/
├── edits.toml       # the edits, in order
└── manifest.toml    # every snapshot file's path, size, modification time and hash
```

- A copy's ID is the time of the snapshot in UTC to the minute (`2026-11-06-1915`, then `-2`, `-3` for a second one in the same minute), unique across neighbourhoods, so commands take the bare ID. Templates can be copied too, since verify runs on template copies; an apply refuses them.
- A whole-folder snapshot is one consistent save: the hood, its lots and its characters as of one moment, which a read-in-place view can't guarantee across files. It is retaken if any file changes while it is copied.
- `work/` holds only changed files, so a copy costs one snapshot (about 80 MB for a base-game hood).
- Edits apply to `work/` as they are made, so the copy is a complete neighbourhood that `plumb game run` can load. `work/` is rebuilt from `base/` and all the edits, checked in memory, and written through a temporary file, so a failed edit changes nothing.

### Edits

Edits are text: a list of field operations in `edits.toml`, each naming its target by address, the field by its path in the resource's TOML form ([ide-design.md](ide-design.md#fields-and-diffs)), and the old and new values.

```toml
[[edit]]
target = "plumb:sim/N001/0x0012"
field = "skills.cooking"
old = 300
new = 1000

[[edit]]
target = "plumb:relationship/N001/0x0012/0x0015"
field = "daily"
old = 12
new = 60

[[edit]]
target = "plumb:memory/N001/0x0012/57"     # the sim's NID, the item's index in its list
remove = true
guid = 0x4C2B1E07                          # the memory's object, checked before removal
```

- A git-friendly patch over the binary save, not a source tree: saves change every time the game plays, and most of a hood (terrain, lots, stacks) is opaque and never edited, so unpacking it into files would be a large, stale copy. The edit file is small, reviewable and diffable.
- Entity edits expand to resource edits: renaming a sim writes `CTSS` strings 0 and 2 in every language entry of its character file.
- An edit's `old` is always the snapshot's value. Setting a field again updates `new`, and setting it back to `old` removes the edit. A request with several edits is one transaction.
- Rebase: when the user plays after copying, a new snapshot is taken and every edit whose old value still matches is applied again; the rest are dropped and listed as conflicts, with the value the new save holds.
- The daemon's undo journal covers edits on a copy as it does project files.

### Invariants

`plumb save check` runs them over any neighbourhood, read-only, and every apply runs them over the result:

- **Parse**: every resource of a type Plumb decodes parses, and serialises back to the same bytes when unchanged.
- **References**: `SDSC.family` names a `FAMI`; `FAMI.members` name existing sim IDs; each relation-list entry has its `SREL` and vice versa; `FAMT`, `NGBH` sim slots and `SWAF` name existing NIDs; every `SDNA` a sim needs is listed in `POPS` (unlisted `SDNA`s are normal orphans); memory owners and subjects exist; every non-NPC `SDSC` has a character file with its GUID; `FAMI.lot` and `LTXT.owner` resolve; `IDNO` UIDs are unique across the user's neighbourhoods; inventory numbers are unique within a slot.
- **Ranges** per field, as in the tier table.
- **Scope**: the result replaces existing files only; no file is added or removed, and no resource key is added or removed.

Problems already in the save are reported as diagnostics (a source for the Problems panel, as [ide-design.md](ide-design.md#later) plans for save lints) and block an apply only when an edit touches them.

### Apply

Applying is the only path by which Plumb writes a save, and, beside deploy, the only write to the user-data root.

1. **Fresh**: every file of the original neighbourhood still matches the copy's manifest. Otherwise the copy is stale and the apply offers a rebase.
2. **Game not running**: see below.
3. **Dry run**: the plan lists the files to be replaced, the resources changed in each, the field diffs, the invariant results and the backup's location. Its hash covers the base hashes, the edits and the resulting file hashes.
4. **Confirm**: the person confirms that plan, by its hash. In PlumbEd that is a dialog; in the CLI a prompt, or `--yes` with `--plan <hash>` for scripts.
5. **Backup**: the whole neighbourhood folder and `NeighborhoodManager.package` are copied to `backups/<hood>/<time>/` in Plumb's data directory, outside the user-data root, and verified by hash.
6. **Write**: each changed file is written next to its target as `<name>.plumb-new` (not `.package`, so the game never loads it), flushed, and swapped in with `ReplaceFileW`. An apply journal records each step, so an interrupted apply is finished or rolled back from the backup on the next daemon start.
7. **Verify**: the written files are read back and match the planned hashes.

`plumb save restore <backup>` is an apply in reverse: the same checks, dry run and confirmation, and a backup of the current state first. The last 10 backups of each neighbourhood are kept (the count is configurable), and the first one ever taken of each neighbourhood is never pruned.

### Game running

An apply or restore refuses while:

- a game process runs (`Sims2*.exe`, the RPC launcher; the names are configurable), unless its command line sets `-activeUserDataDir` to another folder, as `plumb game run` does;
- the debugger plugin's control channel answers;
- any target file can't be opened for exclusive write.

The checks run at the dry run and again immediately before the first write.

### Agents

MCP agents can browse saves, make working copies, edit them, check them and verify them in game on scratch data. `save_apply` only files a pending apply: the person confirms it in PlumbEd or the CLI, and no agent message counts as that confirmation. Plumb's own tests and surveys never apply to the user's folder: they run on copies in temporary folders.

## Fidelity

- **Unchanged files are never rewritten.** An apply replaces only files with a changed resource; every other file stays byte-identical.
- **Unchanged resources stay byte-identical**: a changed package is rebuilt by `plumb_save::rebuild`, copying every other resource's stored bytes, compression and index order, and keeping a key the index lists twice (some templates do). The writer gains an option to keep the original header's version and date fields. Holes are dropped.
- **Edited resources round-trip**: each typed save resource keeps the bytes it doesn't decode (unknown blocks, tails, version-specific padding) and writes fields in place over the original bytes, as SimPE does for `SDSC` but without dropping anything. A resource is compressed again only if it was compressed. A type whose parse → serialise isn't byte-identical over the whole corpus stays read-only.
- **Corpus**: `plumb survey saves` (output under `docs/local/survey/`) parses every save resource, checks round trip and invariants, and histograms versions. It runs on (a) the Maxis template neighbourhoods of every pack in the install and (b) the user's neighbourhoods, both read in place and never written. For editing it rebuilds every package unchanged and checks that no resource was added, removed or moved, sets every editable field of every sim, relationship and family to both ends of its range and checks that putting the old value back gives the input's bytes, and takes each neighbourhood through a working copy in a temporary folder: an edit of every kind of field, the copy's reads and invariants against the neighbourhood's, a rebase onto the unchanged neighbourhood that replays every edit, setting the values back until no edit and no changed file is left, and discard. 0 mismatches is the gate; the survey is heavy, so it isn't in `tools/gate.ps1`. The default gates cover the formats with synthetic resources built in tests, since game data is never committed.

## Verifying in game

`plumb game run` already starts the game on scratch user data ([game-automation.md](research/game-automation.md)). Save editing adds:

- `plumb game run --hood N001 --copy <copy>`: the scratch root gets the working copy (base plus work) instead of the documents folder's neighbourhood.
- `plumb save verify <copy> [--lot <name>]`: loads the neighbourhood and, with `--lot`, the household's lot; then reads the edited values back through the debugger plugin (person data and motives of each edited sim, family funds, relationship values), watches for SimAntics errors ([vm-errors.md](research/vm-errors.md)), and quits without saving. With `--save`, it saves on scratch and parses the saved copy, so an edit is known to survive the game's own write.

This needs two plugin requests: reading an object's person data and motives (a sim by NID or sim ID; a family's funds; a relationship's daily and lifetime values), and saving the game (the message behind the Save button, not yet traced). The scratch root's `Neighborhoods/` is the copy's `base/` with `work/` over it (the manifest's paths are relative to it, `NeighborhoodManager.package` included). Each field is marked checked once its verify passes on a template copy, for a sim with sub-hood copies too ([decision 6](#decisions)); every field is unchecked until then, and `plumb save diff` and the API say so.

## Surface

### Addresses

Save entities have key URIs like the rest of the game ([ide-design.md](ide-design.md#addresses)); the neighbourhood is its folder ID, a sub-hood its file stem:

```
plumb:hood/N001                         plumb:hood/N001_University001
plumb:sim/N001/0x0012                   # NID
plumb:family/N001/3
plumb:relationship/N001/0x0012/0x0015   # one direction
plumb:memory/N001/0x0012/57             # the sim's NID, the item's index in its list
plumb:lot/N001/11
```

`?copy=<id>` pins an address to a working copy and `?template=<pack>` to a Maxis template; without either, it reads the user's neighbourhood. Numbers are decimal or hex with `0x`; NIDs print in hex. Memories have no inventory number (it is 0 for every memory in the templates, **Seen**), so a memory is addressed by its index in the sim's list and an edit to it also names the memory's GUID. Raw resources keep their key URIs with `--package` (`plumb:SDSC/FFFFFFFF/12`).

### PlumbEd

- **Neighbourhoods** in the explorer: the user's neighbourhoods with their sub-hoods, then the templates. Each opens as a view; a working copy shows under its neighbourhood with its edit count.
- **Neighbourhood view**: families (name, members, funds, home), sims (name, age, family, aspiration, career; a virtualised table), lots, and the check's problems.
- **Sim sheet**: name and description, family, age, gender, IDs (NID, sim ID, character file); personality with genetic values beside it; interests, skills, aspiration and points, career, wants and fears; one section per pack's block, shown when the sim's version has it; relationships and memories as tabs. In a working copy the sheet's fields are forms; a changed field shows its old value.
- **Relationship web**: the sim at the centre and its relationships around it, edges by daily and lifetime value, one click to recentre; family ties as a second mode. ELK layout drawn as SVG, as the call graph.
- **Memory list**: a sim's memories and gossip with the memory object's name from the game index, the subject sim and flags; tokens in a second, read-only list. Remove is a row action in a working copy.
- **Lot list**: name, type, owner family, size, thumbnail (the lot package's image) and description.
- **Changes**: the copy's edits as field diffs, with *Apply…*, which opens the dry run: files, field diffs, invariant results, the backup's location and whether the game is running, and confirms.
- The status bar shows a working copy's state (edits, fresh or stale) and whether the game is running.

### CLI

Reads are `plumb resource` commands, one per MCP read tool; the working-copy workflow is a `save` group in `commands/save.rs`.

```
resource
  hoods                              neighbourhoods and templates (--templates)
  hood <hood>                        families, lots, sub-hoods, counts
  sims <hood>                        its sims (--family, --lot)
  sim <sim>                          a sim sheet
  relationships (rels) <sim>         both directions, with family ties
  memories <sim>                     memories, gossip and tokens
  lots <hood>
  lot <lot>
  save-check <hood>                  invariants over a neighbourhood or a copy
  save-copies                        working copies (--hood)
  save-diff <copy>                   a copy's edits as field diffs

save                                 working copies of neighbourhoods
  copy <hood>                        a new working copy
  ls                                 working copies, with edit counts and freshness
  set <address> <field> <value>      one edit on a copy (--copy, or ?copy= in the address)
  diff <copy>                        its edits as field diffs
  check <copy>                       resource save-check over every package of the copy
  rebase <copy>                      onto the neighbourhood as it is now
  verify <copy>                      in game on scratch data (--lot, --save)
  apply <copy>                       dry run, confirmation, backup, write (--yes --plan <hash>)
  backups [<hood>]
  restore <backup>                   the same steps in reverse
  discard <copy>
```

Every read takes `--json` and an address with `?copy=` or `?template=`; so does every `save` command. A write tool is the `save` verb of the same operation (`save_edit` is `save set`), not a `resource` command. An address can drop `plumb:` and its kind (`plumb resource sim N001/0x12`). `plumb survey saves` (output under `docs/local/survey/`) parses and round-trips every save resource of the templates and the user's neighbourhoods, histograms versions and measures sub-hood copies.

### MCP

- Read tools, each with its `plumb resource` command: `hoods`, `hood`, `sims`, `sim`, `relationships`, `memories`, `lots`, `lot`, `save_check`, `save_copies`, `save_diff`.
- Write tools on working copies, each the `plumb save` verb of the same operation: `save_copy`, `save_edit` (a list of edits, applied as one transaction), `save_rebase`, `save_discard`, and with verify and apply `save_verify` and `save_apply`, which only files a pending apply for the person to confirm.

### Daemon API

- `GET /api/hoods`, `/api/hood`, `/api/sims`, `/api/sim`, `/api/relationships`, `/api/memories`, `/api/lots`, `/api/lot`, `/api/save/check`, with `copy` and `template` parameters and paging on lists.
- `GET /api/save/copies`, `/api/save/diff`, `/api/save/plan` (the dry run, with its hash), `/api/save/backups`.
- `POST /api/save/copy`, `/api/save/edit`, `/api/save/rebase`, `/api/save/verify`, `/api/save/discard`, `/api/save/apply` (takes the plan hash; refused if the plan no longer holds), `/api/save/restore`.
- Events: `hood_changed` (the game saved a neighbourhood), `copy_changed`, `apply` (pending, done, failed).

Types live in `plumb-api` with the rest.

## Phases

1. **Browse.** A new `plumb-save` crate: neighbourhood layout (user folder from the config, templates from the scan's template role), consistent reads, and read-only parsers for `IDNO`, `FAMI` with family names, `SDSC` base fields, `SREL`, `FAMT`, `NGBH`, `LTXT` and the character file's `OBJD` and `CTSS`. The format spec in `docs/formats/neighbourhood.md`. Routes, MCP read tools and `plumb resource` commands; PlumbEd's explorer, neighbourhood view, read-only sim sheet, relationships as a list, memory list and lot list. `plumb survey saves` with parse and version histograms. Names for memory objects and careers come from the game index. Crates: `plumb-save` (new), `plumb-api`, `plumb-server`, `plumb-cli` (resource and survey modules), `web/`.
2. **Working copies and edits.** Byte-identical serialisers for the phase 1 types, the EP blocks of `SDSC`, `edits.toml`, invariants, `plumb save copy|ls|set|diff|check|rebase|discard`, the daemon routes and MCP write tools, `?copy=` reads, and in PlumbEd forms on the sim sheet and the Changes panel. Crates: `plumb-save`, `plumb-cli` (save), `plumb-server`, `plumb-api`, `web/`.
   **Verify in game.** `plumb game run --copy`, `plumb save verify` and the plugin's person-data and save requests; each safe field marked checked once its verify passes. Crates: `plumb-cli` (save, game), `plumb-debugger`.
3. **Apply.** Freshness, game-running detection, plan hashes, backups, atomic replace with the apply journal, restore; the Apply dialog and status bar; the pending apply for agents. Crates: `plumb-save`, `plumb-core` (header-keeping writer option, additive), `plumb-cli`, `plumb-server`, `web/`.
4. **More.** Memory removal, names and descriptions with lot names, the relationship web and family-tree mode, wants and fears read-only, motives once `PERS` is decoded, save lints in the Problems panel. Risky operations stay out until each has a design of its own.

## Decisions

1. **Scope.** The tiers above stand, with motives in the risky tier.
2. **Names.** Reads are `plumb resource` commands with MCP tools of the same names; the working-copy workflow is `plumb save`. Neighbourhoods are addressed by folder ID (`N001`), sub-neighbourhoods by file stem.
3. **Where copies and backups live.** In Plumb's data directory (not the cache, which may be cleared), configurable in `plumb.local.toml`, never under the user-data root.
4. **Backup retention.** The last 10 per neighbourhood plus the first ever taken; a base-game hood is about 80 MB, played ones more.
5. **No one-time opt-in.** The dry run, the per-apply confirmation, the backup and the agent rule are the guard.
6. **Sub-hood copies of `SDSC`.** A sub-neighbourhood's description of a sim is its own record, matched to the main one by sim ID. A sim's address names one package's description, an edit writes that one, and the sim sheet lists the sim's other copies. Whether the game copies person data between them when a sim travels isn't traced, so each safe field is verified in game on a sim with copies.
7. **Sims saved on a lot.** `PERS` doesn't override `SDSC` person data, so person-data edits are allowed for every sim; motives stay out until `PERS` is decoded.
8. **Custom content in verify runs.** Verify runs leave out the user's Downloads (data checks hold, sims may look different); `--downloads` copies them into the scratch root. They are never linked.
9. **Rebase on a newer save.** Automatic: edits whose old values still match are replayed; the rest are dropped and listed, and nothing keeps them afterwards.
10. **Personality totals.** CAS gives adults 25 points; a total above it warns and doesn't block.
11. **NPCs and townies without a character file.** Browse only, with no name edits.
12. **Copies of templates.** Allowed, since verify runs on template copies; an apply refuses them.
13. **Edits before verify.** A working copy takes edits to any field; apply requires each edited field to be checked in game.
14. **Copy IDs.** UTC to the minute and unique across neighbourhoods, so a command takes a bare ID.
15. **The first fields.** The seven core skills, personality, interests, relationship daily and lifetime values and family funds. Memory removal and names stay in phase 4.
