# Neighbourhood resources: SDSC, SREL, FAMI, FAMT, NGBH, LTXT, IDNO, POPS, SCID

The save resources Plumb decodes for browsing neighbourhoods (`crates/plumb-save`). All integers are little-endian, and every resource here has group `0xFFFFFFFF` in the neighbourhood package. Each parser keeps the bytes after its last decoded field as a tail, so parse → serialise gives back the input; `plumb survey saves` checks that over every template and the user's neighbourhoods (0 mismatches and 0 failures over 7,785 template and 20,886 user resources).

Sources: SimPE's wrappers (`external/SimPE/fullsimpe`, `SimPe FileHandler/` and `SimPe HGBH/`), UC's `Sims2EP9.exe` for `SDSC`, `SCID` and `POPS` ([r6](../research/r6-saves.md)). Tags as in [save-editing.md](../save-editing.md): **SimPE**, **Seen**, **Confirmed**, **Inferred**. Versions are in [save-editing.md](../save-editing.md#versions); the layout of the folder is in [save-editing.md](../save-editing.md#files).

## SDSC

Type `0xAACE2EFB`, instance = the sim's NID. A sim description (**Confirmed**, `sdsc_Read` `0x82F360`).

| Offset | Size | Field |
|---|---|---|
| 0x00 | 4 | format: `0x70` base-game templates, `0x71` the final game |
| 0x04 | 4 | person-data version |
| 0x08 | 4 | third word; person data is stored only when it is nonzero |
| 0x0C | 2 × *n* | person data, index *i* at `0x0C + 2i` |
| | 2 | NID |
| | 4 | sim ID: the character file's `OBJD` GUID |
| | 4 | relation-list version |
| | 4 + 4 × *k* | for versions 2 and 3: count *k*, then each NID as a u32 |
| | rest | tail: a byte from format `0x70`, two more words from `0x71` |

- *n* comes from the person-data version: `0x20` 170, `0x22` 179, `0x29` 195, `0x2A` 199, `0x2C` 200, `0x2D` 201, `0x2E`/`0x2F` 204, `0x33` 228, `0x36` 231. Words past *n* read as 0. Plumb reads formats from `0x6F`; older ones have a block before the person data that isn't traced.
- The person data is the sim's SimAntics person data, named as the Expression primitive's operands name it (`simantics_asm::fields::PERSON_DATA`): personality `0x02`–`0x07`, skills `0x09`–`0x12`, aspiration `0x2E`, genetic personality `0x2F`–`0x33`, age `0x3A`, family `0x3D`, gender `0x41`, career GUID `0x59`/`0x5A`, motive decay per day `0x5D`–`0x65`, school GUID `0x6B`/`0x6C`, interests `0x7C`–`0x8D`, NPC type `0x9B`, aspiration score `0xA0`, major GUID `0xAA`/`0xAB`, species `0xBA`, reputation `0xE4`.
- Ages (`0x3A`): 1 baby, 2 toddler, 3 child, `0x10` teen, `0x40` young adult, `0x13` adult, `0x33` elder. Gender (`0x41`): 0 male, 1 female. Species (`0xBA`): 0 human, 1 large dog, 2 small dog, 3 cat. Aspirations (`0x2E`, bits): 1 romance, 2 family, 4 fortune, `0x10` popularity, `0x20` knowledge, `0x40` grow up, `0x80` pleasure, `0x100` grilled cheese (**SimPE**).
- The packs' words sit past the base game's, grouped by the pack that added them (offsets from SimPE's `SDescWrapper.cs`, `SdscFreetime.cs` and `SdscApartment.cs`, which are the person-data index plus `0x0C`; **SimPE**). A description shows the blocks its version stores, and a block whose words all lie past them is left out.

  | Pack | Person-data words |
  |---|---|
  | University | `0x04`, `0x53`, `0xAA`–`0xB2` |
  | Nightlife | `0xB3`–`0xC2` |
  | Open for Business | `0xC3`–`0xC6` |
  | Pets | `0x6A`, `0xC7` |
  | Bon Voyage | `0xC8`–`0xCB` |
  | FreeTime | `0xCC`–`0xE3` |
  | Apartment Life | `0xE4`–`0xE6` |

- The tail starts with the end byte (from format `0x70`). From `0x71` the next eight bytes are the Bon Voyage collectibles, a bit per collectible, little-endian (**SimPE** `SdscVoyage`); SimPE's writer drops both. Parsing and writing keep every tail byte.
- No motive levels: those are on the sim's lot.
- Many sims' relation lists name their own NID, with no `SREL` for it (12 of 138 in the base-game template, **Seen**).

## SREL

Type `0xCC364C2A`, instance `(NID a << 16) | NID b`: what *a* thinks of *b* (**SimPE**).

| Offset | Size | Field |
|---|---|---|
| 0x00 | 4 | version, 2 |
| 0x04 | 4 | value count *c* |
| 0x08 | 4 × *c* | values, i32 |

- Value 0 daily, 1 flags, 2 lifetime, 3 family relation, 9 a second flag word (**SimPE**).
- Flags (value 1, bits): 0 crush, 1 love, 2 engaged, 3 married, 4 friend, 5 best friend, 6 going steady, 7 enemy, 15 known. SimPE calls bit 14 *family*, but it is set on 370 of the base-game template's 373 relationships (**Seen**), so Plumb shows it as *flag 14*. Value 9 bit 0: best friends forever.
- The family relation is what *a* is to *b*: 1 parent, 2 child, 3 sibling, 4 grandparent, 5 grandchild, 6 aunt or uncle, 7 niece or nephew, 8 cousin, 9 spouse (**SimPE** names; the direction **Seen**: a child's `SREL` towards its parent holds 2).
- 31 of 21,709 have 4 to 16 bytes after the values (**Seen**).

## FAMI

Type `0x46414D49`, instance = the family. A family (**SimPE**).

| Field | Size | From version |
|---|---|---|
| `FAMI` | 4 | |
| version | 4 | |
| unknown | 4 | |
| home lot, 0 for none | 4 | |
| business lot | 4 | `0x51` |
| vacation lot | 4 | `0x55` |
| SimPE's name `STR#` instance | 4 | |
| funds, i32 | 4 | |
| friends | 4 | |
| flags: bit 0 phone, 1 baby, 2 new lot, 3 computer | 4 | |
| member count *m*, then *m* sim IDs | 4 + 4*m* | |
| album GUID | 4 | |
| sub-hood | 4 | `0x4F` |
| business funds, i32 | 4 | `0x51` |

- The family's name and description are entries 0 and 1 of the hood `STR#` with the family's instance. The `STR#` instance field doesn't always match it (family 8 in the base-game template, **Seen**).
- Versions `0x4E`, `0x4F`, `0x51`, `0x54`, `0x55` are seen; `0x54` has the `0x51` layout. SimPE's `0x56` is a Stories version, which Plumb doesn't read.
- Families `0x7FFE` and `0x7FFF` hold the townies and the service NPCs.

## FAMT

Type `0x8C870743`, instance 0. Family ties keyed by NID (**SimPE**).

| Field | Size |
|---|---|
| version, 1 | 4 |
| sim count | 4 |
| per sim: NID | 2 |
| a word SimPE calls the block delimiter, 1 in every file seen | 4 |
| tie count, then each tie: kind (4), NID (2) | 4 + 6 × ties |

- A tie names what the other sim is to this one: 0 and 1 parents, 2 spouse, 3 sibling, 4 child. SimPE calls 0 *my mother is* and 1 *my father is*, but in the base-game template 23 of 30 kind-0 ties name a male sim and 22 of 30 kind-1 ties a female one (**Seen**), so Plumb shows both as *parent*.

## NGBH

Type `0x4E474248`, instance 1. The neighbourhood's item lists (**SimPE**).

| Field | Size | Note |
|---|---|---|
| `NGBH` | 4 | stored as `HBGN` |
| version | 4 | `0x6F` base, `0x70` University, `0xBE` Nightlife, `0xC2` Business, `0xCB` Seasons |
| header | 12 | |
| zone name: length, then bytes | 4 + *n* | `temperate` |
| reserved | `0x14`, or `0x18` before `0xBE` | |
| two neighbourhood-wide list pairs | | |
| lot slots, family slots, sim slots: each a count, then per slot its ID and list pair | | a sim slot's ID is the NID |
| tail | | 5 bytes in all but one file seen, which has 1 |

A list pair is a list version (u32, from `0xBE`), then two lists, each a u32 count and its items. An item:

| Field | Size | From version |
|---|---|---|
| object GUID | 4 | |
| flags: bit 0 visible, bit 1 clear for tokens | 2 | |
| second flag word | 2 | `0xC2` |
| inventory number | 4 | `0xBE` |
| unknown | 2 | `0xCB` |
| data word count *d*, then *d* words | 4 + 2*d* | |

- In a sim's slot, the second list holds memories, gossip and tokens and the first holds tokens kept out of the memory UI (**SimPE** *intern*).
- Data word 4 is the memory's owner NID, words 5 and 6 its subject's sim ID, word 12 its subject's NID (**SimPE**). A memory whose owner is another sim is gossip.
- Memories have inventory number 0; only inventory items have one ([r6](../research/r6-saves.md#ngbh-items), **Seen**).

## LTXT

Type `0x0BF999E7`, instance = the lot. A lot's description (**SimPE**).

| Field | Size | Note |
|---|---|---|
| version | 2 | `0x0D`, `0x0E` Business, `0x12` Apartment Life |
| sub-version | 2 | `6`, `7` Bon Voyage, `8` FreeTime, `0xB` Apartment Life |
| width, depth | 4 + 4 | in tiles of 10 |
| lot type | 1 | 0 residential, 1 community, 2 dorm, 3 greek house, 4 secret society, 5 hotel, 6 secret vacation, 7 hobby, 8 apartment, 9 apartment sub-lot, `0xA` witches |
| roads | 1 | bits: left, top, right, bottom |
| rotation | 1 | |
| unknown | 4 | |
| name, description | 4 + *n* each | |
| float count, floats | 4 + 4*n* | |
| float | 4 | sub-version 7 on |
| word | 4 | sub-version 8 on |
| 14 bytes | 14 | Apartment Life |
| y, x | 4 + 4 | |
| elevation | 4 | float |
| lot instance | 4 | |
| orientation | 1 | |
| texture name | 4 + *n* | |
| unknown | 1 | |
| owner NID | 4 | from `0x0E` |
| apartment block | | Apartment Life: base lot (4), 9 bytes, a sub-lot list (count, 16 bytes each), a word list |

- The name and description the game shows are entries 0 and 1 of the hood `STR#` `0x8000 | lot` in the game's language, when set ([r6](../research/r6-saves.md#live-checks), **Confirmed**); the `LTXT` name is the fallback.

## IDNO

Type `0xAC8A7A2E`. The neighbourhood's identity (**SimPE**).

| Field | Size | From version |
|---|---|---|
| version | 4 | `3` base, `5` University, … `0xA` Seasons |
| name: length, bytes | 4 + *n* | the folder ID, `N001` |
| UID | 4 | |
| type: 1 main, 2 university, 3 downtown, 4 suburb, 5 vacation, 6 lakes, 7 island | 4 | `5` |
| sub-hood name: length, bytes | 4 + *n* | `5`, sub-hood types |
| tail | 0–24 | |

The neighbourhood's display name and description are entries 0 and 1 of the hood `CTSS` instance 1.

## POPS

Type `0x2C310F46`, instance 0: version (1), count, the NIDs (u32 each) whose `SDNA` the game reads ([r6](../research/r6-saves.md#pops-and-sdna), **Confirmed**).

## SCID

Type `0xCC2A6A34`, instance 0, 14 bytes: the type ID, a version, 0, and the u16 next-NID hint ([r6](../research/r6-saves.md#scid-and-nid-allocation), **Confirmed**).

## Character files

A character file's `OBJD` is instance `0x80`, in some files `0x81` (**Seen**); its GUID is the sim ID. Its `CTSS` `0x7D0` holds the first name (0), description (1) and last name (2) per language (**SimPE**).
