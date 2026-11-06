# OBJD — object definition

Resource type `0x4F424A44` ("OBJD"). One OBJD per object tile/variant: catalog data, GUIDs, cross-references to the object's other resources (TTAB, CTSS, SLOT, STR#), simulation sizing (stack size, attribute counts) and placement defaults. All integers are little-endian.

Sources: SimPE's two wrappers, `external/SimPE/fullsimpe/SimPe FileHandler/ObjdWrapper.cs` (field-by-name, labels loaded from the game) and `fullsimpe/SimPe Extended Filehandlers/ExtObjdWrapper.cs` (fixed array, what SimPE actually saves with); the property sheet `fullsimpe/__Data/objddefinition.xml`; PJSE's OBJD tool `external/SimPE/pjse/pjOBJDTool/pjOBJDTool/` (`pfOBJD.cs`, `cOBJDTool.cs`); field labels from STR# `0xCC` (Maxis' table in `objects.package`, group `0x7FE59FD0`, mirrored in PJSE's `GlobalStrings.package`). **UC** marks facts from a spot check of 115,051 OBJD copies in the Ultimate Collection `objects.package` files.

## Layout

| Offset | Size | Field |
|---|---|---|
| 0x000 | 64 | filename (NUL-padded) |
| 0x040 | 108 × 2 | data: 108 (`0x6C`) u16 fields, field *i* at offset `0x40 + 2·i` |
| 0x118 | 4 | name length *n* (u32) |
| 0x11C | *n* | name again, no terminator |

Total size `0x11C + n`. UC: every copy has at least `0x11C` bytes; 114,965 of 115,051 have a length field that matches the remaining bytes exactly, and in 114,956 the trailing name equals the filename. The 86–95 exceptions should be kept opaque (SimPE flags them as `UnmatchingFilenames` / `OverLength`).

How the SimPE tools differ:

- `ExtObjd` (used for saving) reads exactly `0x6C` words, then the u32 length and name. On failure it falls back to reading the whole remainder as words. On save it always writes `0x6C` words (zero-padded), then rebuilds the length and name **from the filename**, then patches the GUIDs back in. So saving drops any trailing difference and any non-matching second name.
- `Objd` (the older one) reads one word per label in Maxis' STR# `0xCC` and leaves the rest. Oddly, it picks the label language by **object type** (`OpcodeProvider.LoadObjdDescription(type)`: "The Type of the Object = Language Code"). Whether Maxis' STR# `0xCC` really stores per-type label sets in its language slots is unverified.
- `pjOBJDTool` reads words up to `remaining − filename length` and checks the tail against the filename, so it sees the u32 length as two extra pseudo-fields `0x6C`/`0x6D`.

Treat the 108 words, the length and the trailing name as separate fields and keep all of them verbatim.

## Versions

Field `0x00` (`version_1`) is the OBJD version; field `0x01` (`version_2`) is 0 in all UC copies.

| `version_1` | UC copies | Meaning (pjOBJDTool) |
|---|---|---|
| `0x8B` | 22,150 | No EP flags |
| `0x8C` | 87,436 | Field `0x40` "Valid EP Flags 1" is meaningful |
| `0x8D` | 5,465 | Fields `0x40` and `0x41` (Valid EP Flags 2) are meaningful |

The word count does not change with the version: in all three versions the length field lines up right after `0x6C` words (all but 86 UC copies).

## GUIDs

32-bit GUIDs are stored as two consecutive u16 fields, low word first, so each reads as one little-endian u32:

| GUID | Fields | Offset |
|---|---|---|
| Object GUID | `0x0E`, `0x0F` | `0x5C` |
| Diagonal selector GUID | `0x15`, `0x16` | `0x6A` |
| Grid-aligned selector GUID | `0x17`, `0x18` | `0x6E` |
| Proxy GUID | `0x1D`, `0x1E` | `0x7A` |
| Job object GUID | `0x34`, `0x35` | `0xA8` |
| Original GUID | `0x46`, `0x47` | `0xCC` |
| (formerly object model GUID) | `0x48`, `0x49` | `0xD0` |

The object GUID is the global identity of the object type: primitives refer to objects by GUID, save files store it, and two objects with the same GUID conflict. The original GUID records what the object was cloned from. The proxy GUID is a template link ("Proxy GUID" in the labels, `ProxyGuid`/"template" in SimPE).

### Objects sharing a GUID

The game finds objects by GUID, so of the OBJDs sharing one it uses the copy loaded last, as it does for copies of one key; the others are not in the catalog. The shipped game has a few dozen such objects, mostly a pack's object repeated, in another group, in the final pack's `Res/Overrides/Overrides.package`. Confirmed in game with the Big and Brown Dishwasher: §1100 in SP7, §1000 in the overrides copy, and §1000 in Buy mode. The game reads `Res/Overrides` in a pass of its own after every other object definition, Downloads included, and only replaces definitions that already exist: an overrides copy wins over a mod's object with the same GUID, and an overrides object with a GUID nothing else defines is not loaded ([r3-resource-loading.md](../research/r3-resource-loading.md)).

## Fields that matter for code

| Field | Name | Use |
|---|---|---|
| `0x00` | version | Layout/EP-flag version, see above |
| `0x02` | initial stack size | Initial SimAntics stack allocation for the object |
| `0x07` | Interaction Table ID | Instance of the object's TTAB and TTAs |
| `0x08` | interaction group | Undocumented |
| `0x09` | type | Object type. SimPE's `ObjectTypes`: 0 unknown, 2 person, 4 normal, 5 architectural support, 7 sim type, 8 door, 9 window, 10 stairs, 11 modular stairs, 12 modular stairs portal, 13 vehicle, 14 outfit, 15 memory, 16 template, 19 tiles. UC counts: 4 → 68,200; 13 → 12,396; 8 → 8,280; 19 → 6,224; 9 → 5,293; 15 → 4,635; 7 → 3,581; 14 → 2,129; 10 → 1,178; 16 → 816; 5 → 813; 11 → 566; 12 → 558; 0 → 213; 2 → 169. The 13 = "vehicle" label looks wrong given how common it is; check |
| `0x0A`, `0x0B` | multi-tile master id, sub index | Multi-tile grouping. pjOBJDTool treats `master id == 0` or `sub index < 0` (signed) as a lead object |
| `0x13` | body strings id | STR# instance used for body/mesh strings |
| `0x14` | slots id | SLOT instance |
| `0x1F` | slot group | Undocumented |
| `0x29` | catalog strings id | CTSS instance (same group) |
| `0x2A` | is global sim object | Undocumented |
| `0x31` | object version | Compared with the instance's saved version to decide whether the OBJf "load" hook runs (from the OBJf hook description) |
| `0x32` | default thumbnail id | Resource instance |
| `0x33` | motive effects id | Resource instance (type unknown) |
| `0x36` | catalog popup id | Resource instance (type unknown) |
| `0x3A` | num attributes | Number of per-object attributes (the "attributes" data owner) |
| `0x3B` | number of object arrays | Object array count |
| `0x5A` | num type attributes | Number of per-type attributes |
| `0x40`, `0x41` | valid EP flags 1/2 | Which packs the object needs, see below |

What is **not** in the OBJD:

- **Semi-global link.** Comes from the GLOB resource in the object's group, not from the OBJD. Private BHAVs (`0x1000–0x1FFF`) are found in the OBJD's group; semi-global ones (`0x2000–0x2710`) in the group named by the first GLOB in the group. These are the groups of the object that runs a tree, also when the tree itself is global or semi-global.
- **OBJf.** The event-hook table is a separate resource with the same group and instance.
- **Tree-table text.** In the TTAs.

## What the game reads

The game keeps the OBJD as an object holding the 108 words (at `+4`) and pointers to the 32-bit fields. One getter serves every reader: index `0x00`–`0x6B` returns the word, and `0xC9`–`0xD2` returns a combined 32-bit field (`0xCA` GUID, `0xCB` original GUID, `0xCC` default graphic, `0xCE` diagonal selector, `0xCF` grid-aligned selector, `0xD0` proxy GUID, `0xD1` job object GUID, `0xD2` valid EP flags, the names in Maxis' label table). **Verified** (`objd_GetField`, `objd_GetFieldValue`). Three kinds of code read it:

- **Engine**: C++ code gets the definition's OBJD and asks for a field by constant index. Found by scanning every call of that shape (decompiles of 2,418 functions), plus the OBJD's own helpers: `objd_IsSingleTile` (`0x0A` is 0), `objd_IsMultiTileLead` (`0x0B` is `0xFFFF`), `objd_GetTileOffset` (`0x0B` as x in the high byte and y in the low byte), and two bits of `0x5B` (`objd_MiscFlagsBit0`, `objd_MiscFlagsBit1`).
- **SimAntics**: the data owners Stack Object's definition (`0x15`), Neighbor's object definition (`0x26`) and Stack Object's master definition (`0x33`) read any field by index ([primitives.md](../research/primitives.md)). The counts below are from the trees in the UC's newest `objects.package`.
- **Lua**: `GetObjectDefinitionField(guid, field)` and `ObjectDefinition:getField(field)` read any field. The shipped compiled object scripts name fields through the `ObjDef` table.

| Field | Name | Engine | Shipped trees | Shipped Lua |
|---|---|---|---|---|
| `0x02` | initial stack size | yes | | |
| `0x07` | interaction table ID | yes | 4 | |
| `0x08` | interaction group | | 2 | |
| `0x09` | type | 17 functions, e.g. object creation | 101 | yes |
| `0x0A`, `0x0B` | multi-tile master id, sub index | helpers above | 275 | yes |
| `0x0E`–`0x0F` (`0xCA`) | GUID | object definition loading | 428 | yes |
| `0x12` | price | 5 functions, including the catalog filter | 50 | yes |
| `0x13` | body strings ID | | 1 | |
| `0x14` | slots ID | | 5 | |
| `0x15`–`0x16` (`0xCE`) | diagonal selector GUID | yes | | |
| `0x19` | object ownership flags | yes ([r3-ttab-flags.md](../research/r3-ttab-flags.md)) | 4 | |
| `0x1A` | ignore GlobalSim field in CAS lot | yes | | |
| `0x1C` | hauntable | Set to Next (`0x1F`) | 8 | |
| `0x1D`–`0x1E` (`0xD0`) | proxy GUID | save table | 4 | |
| `0x20`, `0x21` | aspiration flags, memory nice/bad | read for memories (type 15) | | |
| `0x26` | depreciation limit | | 2 | |
| `0x27` | room sort flags | catalog | 1 | |
| `0x28` | function sort flags | catalog | 2 | yes |
| `0x29` | catalog strings ID | 4 functions | | |
| `0x2A` | is global sim object | yes | 1 | |
| `0x2B` | tooltip name type | yes | | |
| `0x2F` | want category | catalog filter, Set to Next | 12 | |
| `0x32` | default thumbnail ID | yes | 8 | |
| `0x38` | level offset | | 12 | |
| `0x3A`, `0x3B` | num attributes, number of object arrays | save table, one other function | 19 | |
| `0x3C` | for sale flags | | 6 | |
| `0x3D` | front direction | yes | | |
| `0x3F` | multi-tile lead object | | 11 | yes |
| `0x40`–`0x41` (`0xD2`) | valid EP flags | object definition loading | 1 | |
| `0x45` | build mode type | 11 functions | 3 | |
| `0x46`–`0x47` (`0xCB`) | original GUID | yes | 24 | yes |
| `0x48`–`0x49` (`0xCC`) | default graphic | yes | 45 | |
| `0x4A` | build mode subsort | 6 functions | | |
| `0x4B`, `0x4C` | selector category, sub-category | 8 and 4 functions | 28 | yes |
| `0x4F` | object size (quantity per shelf) | | 23 | |
| `0x59` | rating skill flags | | 2 | |
| `0x5A` | num type attributes | yes | | |
| `0x5B` | misc flags | bits 0 and 1, callers not traced | | |
| `0x5E` | function sub-sort | catalog | 1 | yes |
| `0x63` | 3D object type | | 3 | |
| `0x64` | community sort | catalog | 2 | |

Engine entries come from the scan: a value returned by a definition's slot `0x10` getter (the OBJD) whose field getter is then called with a constant. About a dozen of these functions were checked by hand, among them `objt_WriteEntry` (`0x09`, `0x3A`, `0x3B`, `0xD0`, matching [r3-save-stacks.md](../research/r3-save-stacks.md)), `catalog_ObjdFilter` and `memory_ReadDefinition`; the rest are **inferred** from the pattern. The grid-aligned selector GUID (`0xCF`), job object GUID (`0xD1`) and `0x37` (ignore current model index in icons) also appear at call sites of the same shape whose receiver wasn't checked.

The engine list is a lower bound. It covers only constant-index reads through the definition, and some fields that obviously matter have no such reader: the placement flags (`0x03`–`0x06`), the depreciation fields, footprint and tile width (`0x43`, `0x4D`, `0x4E`) and the catalog ratings (`0x52`–`0x58`), which Buy mode displays. They are read some other way, not yet traced. So a field with no reader in the table is not necessarily ignored by the game. The fields Maxis labels unused (`0x3E`, `0x50`, `0x51`, `0x5C`–`0x5D`, `0x69`, `0x6A`) have no reader anywhere, which is consistent with the labels. A mod's own trees or scripts can read any field.

The game also writes OBJDs (`objd_Write`), always as version `0x8D`.

## Catalog categories

Where Buy and Build mode list an object. Every catalog object in the UC install sets exactly one category bit and at most one subcategory bit. Multi-tile objects are listed by their master OBJD (`multi tile master id` nonzero, `sub index` 0xFFFF), which also holds the whole object's price; the tiles carry the category too and are left out. An object with neither field set (0 or 0xFFFF) is outside the catalog: controllers, tokens, memories, outfits, and parts other objects place, such as diagonal windows and counter variants.

**Buy mode**: `function sort flags` (`0x28`) has one bit per category, `function sub sort` (`0x5E`) one bit per subcategory. Names follow SimPE's `ObjFunctionSubSort`; `0x80` is Miscellaneous in every category that has subcategories.

| Bit | Category | Subcategory bits |
|---|---|---|
| `0x001` | Seating | 1 dining room chairs, 2 living room chairs, 4 sofas, 8 beds, 0x10 recreation |
| `0x002` | Surfaces | 1 counters, 2 tables, 4 end tables, 8 desks, 0x10 coffee tables, 0x20 business |
| `0x004` | Appliances | 1 cooking, 2 refrigerators, 4 small, 8 large |
| `0x008` | Electronics | 1 entertainment, 2 TVs and computers, 4 audio, 8 small |
| `0x010` | Plumbing | 1 toilets, 2 showers and tubs, 4 sinks, 8 hot tubs |
| `0x020` | Decorative | 1 wall, 2 sculptures, 4 rugs, 8 plants, 0x10 mirrors, 0x20 curtains |
| `0x040` | Miscellaneous | 2 dressers, 8 party, 0x10 children, 0x20 cars, 0x40 pets |
| `0x080` | Lighting | 1 table, 2 floor, 4 wall, 8 ceiling, 0x10 outdoor |
| `0x100` | Hobbies | 1 creative, 2 knowledge, 4 exercise, 8 recreation |
| `0x400` | Aspiration rewards | none |
| `0x800` | Career rewards | none |

**Build mode**: `build mode type` (`0x45`) and `build mode subsort` (`0x4A`). SimPE doesn't name them; the names below come from the objects that use each value.

| Type | Category | Subsort bits |
|---|---|---|
| `0x8` | Doors and windows | 1 doors, 2 multi-story windows, 4 windows, 8 gates, 0x10 arches, 0x100 multi-story doors |
| `0x4` | Garden | 1 trees, 2 shrubs, 4 flowers, 0x10 gardening |
| `0x1` | Architecture | 8 columns, 0x20 staircases, 0x40 pool, 0x100 multi-story columns, 0x200 connected columns, 0x400 garage, 0x800 elevators, 0x1000 architectural detail |

## All fields

Labels are Maxis' (STR# `0xCC`, as mirrored by PJSE, with a few PJSE notes). Offsets are relative to the start of the resource. Fields marked *bool* are flagged as booleans in SimPE's property sheet; sort fields are bitfields whose bit names are in the PJSE STR# given in parentheses.

| Field | Offset | Label | Notes |
|---|---|---|---|
| `0x00` | `0x040` | version_1 | read-only; `0x8B`/`0x8C`/`0x8D` |
| `0x01` | `0x042` | version_2 | read-only; 0 |
| `0x02` | `0x044` | initial stack size | |
| `0x03` | `0x046` | default wall adjacent flags | |
| `0x04` | `0x048` | default placement flags | |
| `0x05` | `0x04A` | default wall placement flags | |
| `0x06` | `0x04C` | default allowed height flags | |
| `0x07` | `0x04E` | interaction table ID | TTAB/TTAs instance |
| `0x08` | `0x050` | interaction group | |
| `0x09` | `0x052` | type | see above |
| `0x0A` | `0x054` | multi-tile master id | |
| `0x0B` | `0x056` | multi-tile sub index | |
| `0x0C` | `0x058` | use default placement flags | |
| `0x0D` | `0x05A` | look at score | |
| `0x0E` | `0x05C` | guid_1 | GUID low word |
| `0x0F` | `0x05E` | guid_2 | GUID high word |
| `0x10` | `0x060` | item is unlockable | |
| `0x11` | `0x062` | catalog use flags | |
| `0x12` | `0x064` | price | signed in `ExtObjd` |
| `0x13` | `0x066` | body strings id | |
| `0x14` | `0x068` | slots id | |
| `0x15`–`0x16` | `0x06A` | diagonal selector guid 1/2 | |
| `0x17`–`0x18` | `0x06E` | grid-aligned selector guid 1/2 | |
| `0x19` | `0x072` | object ownership flags | |
| `0x1A` | `0x074` | ignore GlobalSim field in CAS lot | |
| `0x1B` | `0x076` | cannot move out with | |
| `0x1C` | `0x078` | hauntable | bool |
| `0x1D`–`0x1E` | `0x07A` | proxy GUID 1/2 | |
| `0x1F` | `0x07E` | slot group | |
| `0x20` | `0x080` | aspiration flags | |
| `0x21` | `0x082` | memory nice/bad | |
| `0x22` | `0x084` | sale price | |
| `0x23` | `0x086` | initial depreciation | |
| `0x24` | `0x088` | daily depreciation | |
| `0x25` | `0x08A` | self depreciating | |
| `0x26` | `0x08C` | depreciation limit | |
| `0x27` | `0x08E` | room sort flags | bits: kitchen, bedroom, bathroom, lounge, outside, dining room, —, study, nursery (STR# `0xCD`) |
| `0x28` | `0x090` | function sort flags | bits: comfort, surfaces, appliances, electronics, plumbing, decorative, various, lighting, hobbies, —, aspiration rewards, career rewards (STR# `0xCE`) |
| `0x29` | `0x092` | catalog strings id | CTSS instance |
| `0x2A` | `0x094` | is global sim object | |
| `0x2B` | `0x096` | tooltip name type | 0 = default |
| `0x2C` | `0x098` | template version | |
| `0x2D` | `0x09A` | niceness multiplier | |
| `0x2E` | `0x09C` | no duplicate on placement | |
| `0x2F` | `0x09E` | want category | |
| `0x30` | `0x0A0` | no new name from template | |
| `0x31` | `0x0A2` | object version | |
| `0x32` | `0x0A4` | default thumbnail ID | |
| `0x33` | `0x0A6` | motive effects ID | |
| `0x34`–`0x35` | `0x0A8` | job object GUID 1/2 | |
| `0x36` | `0x0AC` | catalog popup ID | |
| `0x37` | `0x0AE` | ignore current model index in icons | |
| `0x38` | `0x0B0` | level offset | |
| `0x39` | `0x0B2` | shadow type | |
| `0x3A` | `0x0B4` | num attributes | |
| `0x3B` | `0x0B6` | number of object arrays | |
| `0x3C` | `0x0B8` | for sale flags | Business |
| `0x3D` | `0x0BA` | front direction | |
| `0x3E` | `0x0BC` | unused | |
| `0x3F` | `0x0BE` | multi-tile lead object | |
| `0x40` | `0x0C0` | valid EP flags 1 | bits: base game, University, Nightlife, Business, Family Fun, Glamour, Pets, Seasons, Celebrations, Fashion, Bon Voyage, Teen Style, Store Edition, Free Time, Kitchen & Bath, IKEA (STR# `0x130`) |
| `0x41` | `0x0C2` | valid EP flags 2 | bits: Apartment Life, Mansion & Garden, rest unknown (STR# `0x131`) |
| `0x42` | `0x0C4` | chair entry flags | |
| `0x43` | `0x0C6` | tile width | |
| `0x44` | `0x0C8` | inhibit suit copying | |
| `0x45` | `0x0CA` | build mode type | bits: various, —, gardening, doors & windows (STR# `0x10F`) |
| `0x46`–`0x47` | `0x0CC` | original GUID 1/2 | |
| `0x48`–`0x49` | `0x0D0` | (was object model GUID) / default graphic | label changed over time; SimPE: "Was: object model guid" |
| `0x4A` | `0x0D4` | build mode subsort | bit names per build-mode-type bit (STR# `0x120–0x12F`) |
| `0x4B` | `0x0D6` | selector category | |
| `0x4C` | `0x0D8` | selector sub-category | |
| `0x4D` | `0x0DA` | footprint mask | |
| `0x4E` | `0x0DC` | extend footprint | |
| `0x4F` | `0x0DE` | object size (quantity per shelf) | Business. SimPE's `ShelveDimension`: 0 big, 1 medium, 2 small, plus 100/150 seen; Sims 1 used this as shadow brightness |
| `0x50` | `0x0E0` | unused | |
| `0x51` | `0x0E2` | unused | Sims 1: wall style sprite id |
| `0x52` | `0x0E4` | rating hunger | catalog rating |
| `0x53` | `0x0E6` | rating comfort | |
| `0x54` | `0x0E8` | rating hygiene | |
| `0x55` | `0x0EA` | rating bladder | |
| `0x56` | `0x0EC` | rating energy | |
| `0x57` | `0x0EE` | rating fun | |
| `0x58` | `0x0F0` | rating room | |
| `0x59` | `0x0F2` | rating skill flags | |
| `0x5A` | `0x0F4` | num type attributes | |
| `0x5B` | `0x0F6` | misc flags | |
| `0x5C`–`0x5D` | `0x0F8` | unused | Sims 1: type attribute GUID |
| `0x5E` | `0x0FC` | function sub-sort | bit names per function-sort bit (STR# `0x110–0x11F`). SimPE's `ExtObjd.FunctionSubSort` packs this together with field `0x28` |
| `0x5F` | `0x0FE` | downtown sort | |
| `0x60` | `0x100` | keep buying | bool |
| `0x61` | `0x102` | vacation sort | |
| `0x62` | `0x104` | reset lot action | |
| `0x63` | `0x106` | 3D object type | |
| `0x64` | `0x108` | community sort | bit names in STR# `0x1DD` |
| `0x65` | `0x10A` | dream flags | |
| `0x66` | `0x10C` | thumbnail flags | |
| `0x67` | `0x10E` | rating scratch | Pets; "unused" in Maxis' Bon Voyage label table |
| `0x68` | `0x110` | rating chew | Pets; same note |
| `0x69` | `0x112` | unused | UC: non-zero in 43 copies |
| `0x6A` | `0x114` | unused | |
| `0x6B` | `0x116` | requirements | UC: non-zero in 16 copies |

Maxis' label table also has entries `0xC9–0xD2` (Version, GUID, Original GUID, Model GUID, Type Attr GUID, Diag/Non-diag selector GUID, Proxy GUID, Job Object GUID, Valid EP bit field). PJSE notes these were "found in Lua" and "may not be valid in OBJD table". They look like the names the Lua object API uses for combined 32-bit properties, not raw OBJD indices. Relevant to the Lua typings (R3).

## Instances and groups

- Instances: in the base-game `objects.package`, 3,287 of 3,314 OBJDs use instances in `0x4000–0x4FFF` (from `0x41A7` upward, one per tile or variant); 27 use `0x80`/`0x81`. A group holds one OBJD (1,183 groups) or several (multi-tile and multi-variant objects, up to dozens).
- The OBJf with the same group and instance holds the object's event hooks.
- Every resource the OBJD points at (TTAB, TTAs, CTSS, STR#, SLOT, OBJf, GLOB, private BHAVs) lives in the same group as the OBJD.

## Round-trip notes

- Keep all 108 words, the length field and the trailing name as read. Don't re-derive the trailing name from the filename (SimPE does), because the 95 UC copies where they differ would change.
- The GUID patching in `ExtObjd.Serialize` writes the same bytes as the word array, so it is harmless for unedited data.
