# Small coding resources: BCON, FWAV, GLOB, OBJf, SLOT, TPRP, TRCN, VERS, lighting scripts

All integers are little-endian. Every resource here except VERS starts with the usual 64-byte NUL-padded filename (same rules as BHAV: keep the raw bytes).

Sources: PJSE wrappers in `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/` (`BconWrapper.cs`, `ObjfWrapper.cs`, `TPRPWrapper.cs`, `TrcnWrapper.cs`, and the forms `BconForm.cs`, `TrcnForm.cs`); SimPE's `fullsimpe/SimPe FileHandler/GlobWrapper.cs` and `CpfWrapper.cs`/`CpfItem.cs`; the scope logic in `ExtendedWrapper.cs`; PJSE's test package `pjse/pjseCoderPlugin/pjseTestData.package` (2 BCON, 1 GLOB, 1 OBJf, 6 TPRP, 4 TRCN, all parsed by hand). **UC** marks facts from a spot check of the Ultimate Collection `objects.package` files. Those packages hold **no TPRP or TRCN**. UC carries 6,344 TPRP and 2,336 TRCN elsewhere (stuff-pack `SPObjects.package`, the `Overrides.package` files, objects embedded in template-neighbourhood lots); the largest label sets are PJSE's community packages ([r2-coding-resources.md](../research/r2-coding-resources.md)).

## BCON

Type `0x42434F4E`. A constant table that BHAV instructions read through the "constant" data owner (BCON instance + index).

| Offset | Size | Field |
|---|---|---|
| 0x00 | 64 | filename |
| 0x40 | 2 | count (bits 0–14) and flag (bit 15) |
| 0x42 | 2 × count | values, i16 each |

- Values are 16-bit. PJSE stores them signed and shows them signed or hex; the VM sees 16-bit words.
- **Flag (bit 15):** PJSE's editor shows it as a checkbox labelled just "Flag". Meaning unknown. UC: set in 69,987 of 195,669 BCONs (36%), so it is common and must round-trip.
- UC: every BCON is exactly `0x42 + 2 × count` bytes.
- Scope follows the BHAV instance rule: instance `< 0x1000` global (group `0x7FD46CD0`), `0x1000–0x1FFF` private, `0x2000–0x2710` semi-global ([resource-types.md](resource-types.md#scope-by-instance-range-bhav-bcon-tprp-trcn)).
- Labels for the values live in the TRCN with the same group and instance, matched **by position** (TRCN item *i* labels BCON value *i*).

## GLOB

Type `0x474C4F42`. Links an object group to its semi-global library.

| Offset | Size | Field |
|---|---|---|
| 0x00 | 64 | filename (empty in some UC copies) |
| 0x40 | 1 | name length *n* |
| 0x41 | *n* | semi-global name, e.g. `PersonGlobals` |

- The semi-global group is `GroupHash(name)` = CRC-24 of the lowercased name OR `0x7F000000` ([resource-types.md](resource-types.md#group-hash)). The game uses the first GLOB in the object definition's group (any instance) for that object's calls to `0x2000–0x2710` ([r3-vm-runtime.md](../research/r3-vm-runtime.md#finding-the-callee)).
- The game reads the name at `0x40` as length byte plus characters, unless the resource's last byte is zero, in which case as a NUL-terminated string.
- If a group has no GLOB, the object has no semi-global group and its semi-global calls fail (error 17). PJSE falls back to the object's own group instead.
- PJSE's test GLOB: instance 1, empty filename, name `FoobarBazGlobals` (`10 46 6F 6F …`).

UC has three layouts. In the two packs checked for this (base game, Apartment Life), each group has exactly one GLOB, either at instance 1 or at instance `0x80`, never both:

| Instance | UC copies | Filename | Name encoding |
|---|---|---|---|
| 1 | 40,063 | e.g. `semi global file` | u8 length + bytes, nothing after (the layout above) |
| `0x80` | 918 | e.g. `Semi-global file` | u8 length + bytes, then `0xA3` filler up to a 256-byte body (resource length 320) |
| `0x80` | 194 | empty | NUL-terminated C string, no length byte (e.g. `CurtainGlobals\0`) |

SimPE and PJSE only know the first layout. They read the padded layout's name correctly but drop the filler on save. On the C-string layout they misread the first character as the length (`C` = 67) and get a garbage name, so the group hash is wrong and PJSE can't resolve those objects' semi-global calls. Decode by checking whether the length byte matches (or matches after skipping `0xA3` filler) and fall back to the C-string reading. Keep the original layout on write.

## OBJf

Type `0x4F424A66`. The object's event-hook table: for each well-known event, the guard and action BHAV to run.

| Offset | Size | Field |
|---|---|---|
| 0x00 | 64 | filename (PJSE's sample: "Object Function Table") |
| 0x40 | 4 | unknown, 0 (UC: always 0) |
| 0x44 | 4 | unknown, 0 (UC: always 0) |
| 0x48 | 4 | magic `0x4F424A66` ("fJBO" on disk) |
| 0x4C | 4 | count |
| 0x50 | 4 × count | entries: **guard u16, then action u16** |

- Note the order: OBJf entries are guard first, TTAB items are action first.
- Entry *i* is the hook for event *i*; 0 means not defined. BHAV instances use the usual scope ranges.
- There is one OBJf per OBJD, with the same group and instance (UC: 3,289 of 3,314 OBJDs in the base-game `objects.package` have a matching OBJf).
- Event names (Maxis STR# `0xF5`, with descriptions from the Castaways-era table PJSE ships):

| # | Event | # | Event | # | Event |
|---|---|---|---|---|---|
| 0x00 | init | 0x14 | surface | 0x28 | reaction handler |
| 0x01 | main | 0x15 | dispose | 0x29 | along route callback |
| 0x02 | load | 0x16 | food | 0x2A | awareness |
| 0x03 | cleanup | 0x17 | pickup from slot | 0x2B | reset |
| 0x04 | queue skipped | 0x18 | wash dish | 0x2C | look-at target |
| 0x05 | allow intersection | 0x19 | eating surface | 0x2D | walk over |
| 0x06 | wall adjacency changed | 0x1A | sit | 0x2E | utility state change |
| 0x07 | room changed | 0x1B | stand | 0x2F | set model by type |
| 0x08 | dynamic multi-tile update | 0x1C | clean | 0x30 | get model type |
| 0x09 | placement | 0x1D | repair | 0x31 | delete |
| 0x0A | pickup | 0x1E | UI event | 0x32 | user delete |
| 0x0B | user placement | 0x1F | restock | 0x33 | just moved in |
| 0x0C | user pickup | 0x20 | wash clothes | 0x34 | prevent place in slot |
| 0x0D | level info request | 0x21 | start live mode | 0x35 | global awareness |
| 0x0E | serving surface | 0x22 | stop live mode | 0x36 | object updated by design mode |
| 0x0F | portal | 0x23 | link objects | 0x37 | add object info to inventory token |
| 0x10 | gardening | 0x24 | message handler | 0x38 | extract object info from inventory token |
| 0x11 | wash hands | 0x25 | pre-route | 0x39 | swimming change |
| 0x12 | prep | 0x26 | post-route | 0x3A | on click |
| 0x13 | cook | 0x27 | goal check | | |

  The descriptions give useful semantics, e.g. *load* "is only called if the object version instance variable is different from the corresponding variable in the object definition" (OBJD field `0x31`), *main* receives parameters from Create Object Instance, *allow intersection* gets the other object's ID in param 0, *link objects* gets previous/next object IDs in params 0/1, *sit* "if the tree is defined, the game considers the object to be a chair".
- UC counts: 57, 55, 54, 41, 49, 53, 37, 40, 31, 45, 47, 52, 35, 43, 39, 51, 36, 48, 42 entries, i.e. tables are cut after the last entry the object's era knew about. 114,713 of 114,945 copies are exactly `0x50 + 4 × count` bytes.
- **Odd variant:** 232 UC copies are 144 bytes of zeros after the filename (magic 0, count 0, 64 more zero bytes). PJSE stops parsing when the magic is wrong and would save them as an 80-byte table. Keep them verbatim.

## SLOT

Type `0x534C4F54`. An object's slots: the places Sims route to around it (routing slots) and the places objects go on it (containers). OBJD field `0x14` (`slots_id`) names the instance. Implementation: `crates/plumb-resources/src/slot.rs`.

| Offset | Size | Field |
|---|---|---|
| 0x00 | 64 | filename |
| 0x40 | 12 | header: magic `0x534C4F54` ("TOLS" on disk), version, 0; or, in the Sims 1 layout, 0, version, magic |
| 0x4C | 4 | count |
| 0x50 | count × size | items: u16 type, then 32-bit words |

The version decides the item size, exactly in every corpus copy:

| Version | Copies (UC and Downloads) | Words after the type | Item bytes | Layout |
|---|---|---|---|---|
| 4 | 897 | 8 | 34 | Sims 1 |
| 6 | 1,047 | 13 | 54 | Sims 1 |
| 8 | 167 | 15 | 62 | Sims 1 |
| 10 | 820 | 17 | 70 | Sims 1 |
| `0x43`–`0x47` | 34,671 | 19 | 78 | TS2 |

Fields in word order (FreeSO's names from its Sims 1 reader, `external/r4/FreeSO/TSOClient/tso.files/Formats/IFF/Chunks/SLOT.cs`; SimPE leaves them unnamed), with the version that adds each:

| Word | From | Field | TS2 values |
|---|---|---|---|
| 0–2 | 4 | offset x, y, z (float) | |
| 3–5 | 4 | standing, sitting, ground: score bonuses for standing, sitting and ground destinations | mostly 0 or 1 |
| 6 | 4 | routing flags: bits 0–7 the directions north … north-west, 8 allow any rotation, 9 absolute, 10 facing away from object, 11 ignore rooms, 12 snap to direction, 13 random scoring, 14 allow failure trees, 15 allow different altitudes, 16 use average object location | |
| 7 | 4 | snap target slot | always −1 |
| 8–10 | 6 | min, max and optimal proximity | **floats** in TS2 (mostly 1.0); integers in Sims 1 |
| 11 | 6 | max size | mostly 0 |
| 12 | 6 | unknown (FreeSO's `I10`) | `0x20000` or 0 |
| 13 | 7 | gradient (float) | mostly 0.1875 |
| 14 | 8 | height (FreeSO: 1-based index into floor, low table, table, counter, …) | |
| 15 | 9 | facing: −3 anywhere, −2 towards the object, −1 away from it | mostly −2; also 0–7 |
| 16 | 10 | resolution | mostly the float 1.0; some integers (16, 9, 11) |
| 17, 18 | `0x40` | unknown | mostly 0, and −1 |

Item types (SimPE's `SlotItemType`): 0 container, 1 location, 3 routing, 4 target; type 2 is unnamed. The TS2 meanings of the fields are unverified: the names are FreeSO's for Sims 1, and TS2 changed at least the proximities from integers to floats. SimPE reads the TS2 layout as 3 floats and 5 ints, then 3 floats and an int from version 5, 2 shorts from 6, a float from 7, ints from 8 and 9, a float from `0x10` (sic; the data shows 10) and 2 ints from `0x40`: the same sizes.

## FWAV

Type `0x46574156`. A sound reference: the 64-byte filename (empty in Maxis copies), then the sound's name as a NUL-terminated string (`lamp_turnon_click`). The trees play sounds through these by instance.

## TPRP

Type `0x54505250`. Names for a BHAV's parameters and locals (no types). Same group and instance as the BHAV.

| Field | Type | Notes |
|---|---|---|
| filename | 64 bytes | PJSE samples: `Labels for "…"` |
| magic | u32 | `0x54505250` ("PRPT" on disk). Anything else: PJSE marks the TPRP "text only" and refuses to edit or save it |
| version | u32 | see below; PJSE writes `0x4E` |
| zero | u32 | 0 |
| param count | i32 | |
| local count | i32 | |
| param labels | param count × (u8 length + bytes) | |
| local labels | local count × (u8 length + bytes) | |
| reserved | u32 | 0 (138 of 42,161 community copies: 1) |
| param data | param count × u8 | 1 (sometimes 0); meaning unknown, perhaps a per-parameter display type |
| trailer | u32, u32 | first word usually 5, also 0–4; PJSE's comment calls it a "display code". Second word 0 |

The best corpus is PJSE's community label packages (`external/SimPE/fullsimpe/__etc/__pjse/Data/Plugins/pjse.coder.plugin/Includes/{GLOBALS,SemiGlobals,Private}.package`, 42,185 TPRPs), which look like labels recovered from Maxis' originals. Versions there run `0x3F`–`0x56` (most common `0x54`, `0x4F`, `0x55`, `0x50`, `0x4C`, `0x4E`), the same numbers as TTAB formats: the version is apparently the version of Maxis' editor (Edith) that saved the resource, not a TPRP-specific layout number. **Every** copy with the modern header parses exactly with the layout above, whatever its version.

Legacy layout (24 copies, version 4): the header words are in the order **0, version, magic** (like OBJf), and labels are NUL-terminated strings padded to an even length with `0xA3` (Sims 1 IFF style, e.g. `adjustment\0\xA3`). Only partly decoded; PJSE treats these as text only.

- Labels have no terminator. PJSE writes the length as the character count but the bytes as UTF-8, so non-ASCII labels come out corrupted. Treat labels as raw bytes.
- PJSE trims trailing blank labels (lowering the counts) on save.
- Nothing in PJSE ties the counts to the BHAV header's arg/local counts. Whether mismatches occur in practice is for the R2 survey of custom content.

## TRCN

Type `0x5452434E`. Names, descriptions and ranges for a BCON's values. Same group and instance as the BCON.

| Field | Type | Notes |
|---|---|---|
| filename | 64 bytes | |
| magic | u32 | `0x5452434E` ("NCRT" on disk) |
| version | u32 | `0x4E` in every PJSE sample; layout changes above `0x53` (below) |
| zero | u32 | must be 0 |
| count | u32 | PJSE treats ≥ `0x8000` as corrupt |
| items | count × item | |

Item:

| Field | Type | Versions |
|---|---|---|
| used | u32 | all; 0/1 |
| const id | u32 | all. PJSE masks it to 4 bits for display when version is `0x3F` |
| name | u8 length + bytes | all |
| description | u8 length + bytes | version > `0x53` only |
| default value | u8 if version > `0x53`, else u16 | all. An 8-bit default for 16-bit constants is odd, but that is what PJSE reads |
| min value | u16 | all |
| max value | u16 | all |

- PJSE matches TRCN item *i* to BCON value *i* by position. `const id` is not the position: of 2,652 items in Downloads TRCNs, 1,917 have *i* + 1 and only 50 have *i* (PJSE's semi-global sample uses ids 1 and 2 for items 0 and 1). The same items mostly hold the editor defaults: used 1, default 0, range 0–100, empty description, and an empty TRCN filename.
- PJSE marks a TRCN "text only" (unparsed, read-only) when: version < `0x3F`; or version `0x41`–`0x45` in a global or semi-global (non-private) instance; or the magic or zero word is wrong; or count ≥ `0x8000`.
- PJSE trims trailing items with blank names on save.

Corpus check against PJSE's community label packages (19,466 TRCNs, see TPRP above): versions `0x3F`–`0x56` with the modern header all parse exactly with the table above, switching to description + u8 default above `0x53`, including the private `0x41`–`0x45` copies. A handful of non-private `0x43`–`0x45` and `0x54`/`0x55` copies fail, which may be what PJSE's special case is about.

Legacy layout (777 copies): header words **0, version, magic**. With versions 0 and 1 (772 copies), items hold used and const id as before, then a NUL-terminated name and description with `0xA3` filler bytes for even alignment (e.g. `unused 00 A3 00 A3`), then the value fields. The exact padding rule and the value layout are not worked out. A few legacy-header copies with version `0x50` use the modern pascal strings. Only partly decoded; pass through.

## CPF

A property set: named, typed values. MMAT, GZPS, VERS and other catalog resources are CPFs. Sources: SimPE's `fullsimpe/SimPe FileHandler/CpfWrapper.cs` and `CpfItem.cs`. Implementation: `crates/plumb-resources/src/cpf.rs`.

| Field | Type |
|---|---|
| signature | 6 bytes `E0 50 E7 CB 02 00` (u32 `0xCBE750E0` + u16 version 2) |
| count | u32 |
| items | count × { u32 data type, u32 name length, name, value } |

Data types (`MetaData.DataTypes`): `0x0B8BEA18` string (value = u32 length + bytes), `0xEB61E4F7` uint32, `0x0C264712` int32, `0xABC78708` float, `0xCBA908E1` bool (1 byte). SimPE reads four bytes for any other type code.

A resource that doesn't start with the signature is an XML property set (`<cGZPropertySetString>` with one element per property, e.g. `<AnyUint32 key="objectGUID" type="0xeb61e4f7">1311824700</AnyUint32>`, numbers in decimal). Corpus (`plumb survey resources`): every binary MMAT, GZPS and VERS round-trips byte-exact; 271 game and 770 Downloads MMATs, and 1,079 game GZPS, are XML and are kept as bytes. All but 40 binary MMATs in the corpus (those hold only `name`) have the same eleven properties (some add `copyright`), with the same types, in one of two orders: `flags`, `name`, `creator`, `type`, `objectGUID`, `modelName`, `materialStateFlags`, `objectStateIndex` (the one int32), `family`, `subsetName`, `defaultMaterial` (6,970 copies), or alphabetical (3,372).

### MMAT

Type `0x4C697E5A` (`Li~Z`). Material override: one colour option of one mesh subset of an object. Properties: `objectGUID` (the object, by OBJD GUID), `modelName` (the CRES), `subsetName`, `name` (the TXMT to use), `family` (a UUID string grouping the subsets of one colour option), `defaultMaterial`, `flags`, `materialStateFlags`, `objectStateIndex`, `creator`, `type` (`modelMaterial`). The game's MMATs are in each pack's `Res/Catalog/Materials/Materials.package` and `Res/Catalog/Bins/*.bundle.package`; CEP adds `Res/Sims3D/_EnableColorOptionsMMAT.package`. An object's colour options are the MMATs naming its GUID, so a clone with a new GUID needs copies of them. `objectStateIndex` is the 0-based index of the object's `STR#` 0x88 entry a state variant replaces (−1 for none) and `materialStateFlags` marks the variant (bit 0 lit, bit 1 dirty); the engine matches the entry by name instead ([r5](../research/r5-previews.md#mmat-at-run-time)).

The game keeps every MMAT it loads, catalog and Downloads alike, in one store keyed by `objectGUID`, then `modelName`. A later MMAT with the same `subsetName` and `name` (case-insensitive) as one already stored is dropped, so the first loaded wins; `family` is not part of the key. Two MMATs are the same swatch when their `name` or `family` matches. A `name` resolves to a TXMT like any scenegraph name, `##0x…!` prefix included, and an unresolved one renders black (**Confirmed** by RE and in game, [r7](../research/r7-cloning.md#colour-options)).

## Lighting scripts

Type `0xADEE8D84`, the same lighting script language as the game's `.txt` light files: `create <LightName>(<objectlight name>)` lines, `lightAttribOverride …` and `#` comments. The game runs the winning copy of every key ([r3-resource-loading.md](../research/r3-resource-loading.md#types-that-dont-override-by-key)). All 54 copies in the install (3) and Downloads (51) are ASCII with CRLF line endings, no NULs or byte order mark; 20 have no line ending after the last line.

## VERS

Type `0xEBFEE342`. Version stamp of the pack an object came from, as a [CPF](#cpf). SimPE has no real wrapper (only its example plugin claims the type).

UC VERS resources (152 copies, instance 1, in object groups) have three items: `"0"` = product name string (e.g. `The Sims 2 Pets`, `The Sims™ 2 Bon Voyage`), `"1"` = version string (e.g. `1.6.0.161`, `1.10.0.12`), `"2"` = uint32 1. Not code-relevant, but useful provenance for the analysis database (which pack and build an object was last touched in).
