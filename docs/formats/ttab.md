# TTAB — tree table (pie-menu interactions)

Resource type `0x54544142` ("TTAB"). A TTAB lists an object's interactions: for each pie-menu entry, the guard BHAV ("can this run / show?"), the action BHAV, flags controlling who may use it, autonomy settings and the motive advertisements that drive autonomous choice. The menu text lives in the TTAs resource with the same group and instance (see [str.md](str.md)). All integers are little-endian.

Sources: PJSE's wrapper `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/TtabWrapper.cs` (the full SimPE build just subclasses it: `fullsimpe/__NonCore/SimPe BHAV/TtabWrapper.cs`), the editor `TtabForm.cs`/`TtabForm.resx` for flag names, `TtabItemMotiveTableUI.cs` and the label tables in `pjse/pjseCoderPlugin/GlobalStrings.package`. **UC** marks facts from a spot check of the 31 `objects.package` files of the local Ultimate Collection install (24,081 TTAB resources, counted per copy, so objects repeated across packs count several times). The UC check found two structures PJSE does not know: the trailing tree-table name and the 11-group layout of format `0x53`.

## Overall layout

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0x00 | 64 | filename | Display name, NUL-padded (same rules as BHAV) |
| 0x40 | 4 | magic | Always `0xFFFFFFFF`. PJSE refuses anything else. UC: 100% |
| 0x44 | 4 | format | Layout version, see below. SimPE shows `0xNN: name` in resource lists using byte 0x44 |
| 0x48 | 4 | unknown | PJSE calls it `Unknown`. UC: always 0 |
| 0x4C | 2 | item count | Number of interactions |
| 0x4E | … | items | `item count` × item, layout depends on format |
| … | … | tree-table name | Formats ≥ `0x46`, see below. PJSE keeps it as an opaque footer |

68 resources in the UC check are exactly 68 bytes long (filename plus `00 00 08 00`): four NPC and job controller tables per pack (`Controller - Light`, `- NPC`, `- Scenarios`, `Job Finder`, instance `0x81`). They use the game's legacy layout, which has no magic: i16 item count, i16 format, a u32 when the format is 9 or more, then the items. The game refuses formats below 8, so these read as empty tables of format 8 (`ttab_Read`, **RE**).

## Format versions

Formats seen in UC, with copy counts: `0x3F` 1973, `0x43` 17, `0x44` 119, `0x45` 139, `0x46` 1470, `0x47` 3780, `0x48` 828, `0x49` 34, `0x4A` 229, `0x4B` 1843, `0x4C` 1812, `0x4D` 433, `0x4E` 1208, `0x4F` 2639, `0x50` 1905, `0x51` 275, `0x53` 63, `0x54` 3989, `0x55` 1325. No `0x52`, nothing below `0x3F`, nothing above `0x55`.

Fields are added at these thresholds:

| Format | Change |
|---|---|
| < `0x44` | One motive group per item, with its entry count stored in the item header |
| ≥ `0x44` | Seven motive groups (human ages plus cat and dog), counts in the item header |
| ≥ `0x45` | Adds `ui display type` (u16) |
| `0x44`–`0x51` | Flag bits 4 and 6 are stored inverted; the game flips them on load ([Flags](#flags)) |
| ≥ `0x46` | Adds `facial anim type` (u32). The tree-table name trailer appears (u8 length, optional) |
| ≥ `0x4A` | Adds `mem iterative mult` (f32) |
| ≥ `0x4B` | Tree-table name prefix switches from u8 to u32 length (both occur at `0x4B`) |
| ≥ `0x4C` | Adds `icon GUID` (u32) and `icon table index` (u32). Name trailer always has a u32 length |
| `0x53` | **Eleven** motive groups in the header (UC; PJSE assumes seven and misparses these) |
| ≥ `0x54` | Fixed per-item counts disappear; motive data becomes a variable-size human table plus a separate animal table |
| `0x55` | No layout change found; parses exactly like `0x54` |

With this spec, every UC copy except the 17-copy anomaly below parses to exactly its resource length, the 68 legacy ones included.

The same version numbers (`0x3F`–`0x56`) show up as TPRP and TRCN versions ([small-resources.md](small-resources.md#tprp)), so the "format" is most likely the version of Maxis' editor (Edith) that saved the file. A version bump doesn't always mean a TTAB layout change (e.g. `0x47`–`0x49`, `0x4D`–`0x52`, `0x55`).

## Item layout

| Field | Type | Present | Notes |
|---|---|---|---|
| action | u16 | all | BHAV instance of the action tree. Scope by instance range ([resource-types.md](resource-types.md#scope-by-instance-range-bhav-bcon-tprp-trcn)) |
| guard | u16 | all | BHAV instance of the guard ("check") tree; 0 = none |
| motive counts | i32 × N | < `0x54` | N = 1 (< `0x44`), 7 (`0x44`–`0x52`), 11 (`0x53`). Entry count of each motive group, see below |
| flags | u16 | all | See [Flags](#flags). The game reads `flags` and `flags2` as one u32, `flags` in the low half |
| flags2 | u16 | all | See [Flags](#flags) |
| string index | u32 | all | Index into the TTAs strings (per language) for the menu text |
| attenuation code | u32 | all | 0 custom, 1 none, 2 low, 3 moderate, 4 high (labels from PJSE; Maxis' STR# `0xE9` "attenuations" has the same five). UC items mostly use 3 |
| attenuation value | f32 | all | Used when the code is 0 (custom) |
| autonomy | u32 | all | Autonomy threshold: chosen autonomously only by Sims whose autonomy level is at least this. UC items commonly 100 (`0x64`) |
| join index | u32 | all | Index of the interaction this one can join; `0xFFFFFFFF` = none (UC) |
| ui display type | u16 | ≥ `0x45` | "UI Display type"; meaning unknown |
| facial anim type | u32 | ≥ `0x46` | "Facial Anim Type"; the game takes 3 when absent (UC sample: 2) |
| mem iterative mult | f32 | ≥ `0x4A` | "Mem Iterative Mult"; the game takes 0.5 when absent (UC: 0.5) |
| icon GUID | u32 | ≥ `0x4C` | The pie menu icon, used only with the `custom icon` flag |
| icon table index | u32 | ≥ `0x4C` | "Icon table Index"; the game takes 1 when absent |
| motive data | … | all | Fixed groups (< `0x54`) or human + animal tables (≥ `0x54`) |

Byte sizes of the fixed part (everything before motive data): 32 (< `0x44`), 56 (`0x44`), 58 (`0x45`), 62 (`0x46`–`0x49`), 66 (`0x4A`, `0x4B`), 74 (`0x4C`–`0x52`), 90 (`0x53`), 46 (≥ `0x54`). Checked against UC items, e.g. a `0x48` item is 62 + 7 × 16 × 6 = 734 bytes.

### Motive entries

Every motive advertisement is three i16 values: **min**, **delta**, **type** (PJSE's names; 6 bytes). An entry whose three values are all zero is "unused"; the game keeps an entry only if min or delta is non-zero. Babies and young adults use the adult group. The position of an entry inside its group is the motive index. PJSE labels the 16 indices from STR# `0x86` ("Motive Data"): 0 shopping (?), 1 scratch/chew (Pets), 2 unused, 3 mood, 4 mood + memory, 5 energy, 6 comfort, 7 hunger, 8 hygiene, 9 bladder, 10 unused, 11 sleep state, 12 unused, 13 environment, 14 social, 15 fun. These labels are PJSE's and should be checked against the executable (R3). What "type" means is not explained anywhere in SimPE.

### Motive data before `0x54`

N groups follow back to back; group *i* contains `motive counts[i]` entries of 6 bytes. In UC the counts are almost always 0 or 16 (a few 1, 6, 7, 10, 14, 15). Group labels (PJSE STR# `0x1EA`, "Age (TTAB)"):

| Group | 1-group formats | 7-group formats | `0x53` (11 groups) |
|---|---|---|---|
| 0 | all | Adult | Adult |
| 1 | | Child | Child |
| 2 | | Toddler | Toddler |
| 3 | | Teen | Teen |
| 4 | | Elder | Elder |
| 5 | | Cat | Cat |
| 6 | | Dog | Dog |
| 7–10 | | | unknown. PJSE's age list continues 7 Baby, 8 "unknown08", 9 Young Adult, but nothing confirms these are the extra groups |

Example (UC, format `0x53`): counts `[16,0,0,0,0,0,0,16,16,16,16]`.

### Motive data from `0x54`

Two tables follow, human then animal.

**Human table**

| Field | Type |
|---|---|
| group count | i32 |
| per group: entry count | i32 |
| per group: entries | entry count × (i16 min, i16 delta, i16 type) |

PJSE creates 5 groups for new items (presumably Adult, Child, Toddler, Teen, Elder). UC group counts: 0 (26,992 items), 5 (11,383), 1, 2, 3, 4. Entry counts 0–16.

**Animal table**

| Field | Type |
|---|---|
| group count | i32 |
| per group: slot count | i32 |
| per slot: triplet count | i32 |
| per slot: triplets | triplet count × (i16 min, i16 delta, i16 type) |

PJSE creates 8 groups for new items and does not label them. UC group counts: 0 or 8 (rarely 2, 3, 5, 6); slot counts 0–16; triplet counts 0–5. PJSE's editor allows at most 16 triplets per slot. The meaning of the extra level (several advertisements per motive per animal group) is unknown. One guess is per-species or per-trait variants; unverified.

## Tree-table name (trailer)

After the last item, formats ≥ `0x46` usually carry a name for the whole table; the game reads it only from `0x47`. PJSE knows nothing about it and preserves it as raw "footer" bytes. UC findings:

| Format | Trailer |
|---|---|
| ≤ `0x45` | none |
| `0x46` | u8 length + bytes in 895 copies; absent in 575 |
| `0x47`–`0x4A` | u8 length + bytes |
| `0x4B` | u8 length (626) or u32 length (1217) + bytes |
| ≥ `0x4C` | u32 length + bytes |

Typical values: `untitled tree table`, `Interactions`, `semiglobal methods`, the object name. No NUL terminator. Since the prefix width is not fully determined by the format, read it like this: nothing left → no name; first u32 equals remaining − 4 → u32 form; first byte equals remaining − 1 → u8 form; otherwise keep the bytes opaque. Keep the original form for round-tripping.

The fields after `ui display type` follow the game's reader ([r3-ttab-flags.md](../research/r3-ttab-flags.md#item-layout)). PJSE reads the same bytes under other names: its "model table id" is the facial anim type at `0x46`–`0x49` and the mem iterative mult at `0x4A`/`0x4B`, and from `0x4C` its "object type" and "model table id" are the icon GUID and icon table index.

Anomaly: 17 copies of one format-`0x48` TTAB ("Reaction Interaction Table", e.g. group `0x7F9FC607` in Apartment Life) have counts `[16,0,0,0,0,0,0]` but 96 extra zero bytes before the u8 name, as if a second group of 16 entries were present. The game reads them by the counts: one item with 16 adult entries, then the name's length byte, which is the first of the zero bytes, so the table's name is empty. The 96 bytes after that byte and the stored name are never read (`ttab_Read`, **RE**). A source form keeps them as trailing bytes.

## Flags

The game reads `flags` and `flags2` as one 32-bit word and names its bits in Edith's TTAB export; behaviour is from the game's interaction code ([r3-ttab-flags.md](../research/r3-ttab-flags.md)). One label set covers every format.

| Bit | Mask | Name | What the game does |
|---|---|---|---|
| 0 | `0x0001` | visitor | Required when the Sim is a visitor |
| 1 | `0x0002` | can join | Other Sims get a join entry running the active item's join index |
| 2 | `0x0004` | run immediately | Push Interaction skips its queue limits |
| 3 | `0x0008` | | No reader found (PJSE: "consecutive?"); doesn't change availability (confirmed in game) |
| 4 | `0x0010` | children | Who may use it (below) |
| 5 | `0x0020` | | Set on the receiving halves of socials in UC; no reader found, and it doesn't change availability (confirmed in game; PJSE: "2-way?") |
| 6 | `0x0040` | adults | Adults and young adults |
| 7 | `0x0080` | debug only | Never offered autonomously; in the pie menu only in a debug mode |
| 8 | `0x0100` | auto first select | Copied onto the queue entry |
| 9 | `0x0200` | toddlers | |
| 10 | `0x0400` | elders | |
| 11 | `0x0800` | teens | |
| 12 | `0x1000` | adult big dogs | |
| 13 | `0x2000` | adult cats | |
| 14 | `0x4000` | allow subqueue | Nested interactions may run while this one is active |
| 15 | `0x8000` | subqueue | Offered only while the active interaction allows a subqueue with fewer than 5 entries; others need a main queue under 7 |

`flags2` (bits 16–31 of the word):

| Bit | Mask | Name | What the game does |
|---|---|---|---|
| 0 | `0x0001` | babies | |
| 1 | `0x0002` | parental control | Unavailable while parental control is on |
| 2 | `0x0004` | affects ownership | Raises the Sim's ownership of the target object |
| 3 | `0x0008` | reset motive decay | A sub-queue interaction clears the Sim's Set Motive Change deltas when it starts. Main-queue interactions always clear them |
| 4 | `0x0010` | allow on self | Autonomy considers an interaction whose target is the Sim itself only with this bit |
| 5 | `0x0020` | override disable | Has a getter that nothing was seen calling; doesn't change availability (confirmed in game) |
| 6 | `0x0040` | custom icon | The icon GUID and icon table index apply |
| 7 | `0x0080` | preferred by furious | Scores higher for a furious Sim |
| 8 | `0x0100` | puppies | |
| 9 | `0x0200` | kittens | |
| 10 | `0x0400` | elder big dogs | |
| 11 | `0x0800` | elder cats | |
| 12 | `0x1000` | adult small dogs | |
| 13 | `0x2000` | elder small dogs | |
| 14–15 | | | Unused |

**Who may use it:** the Sim's age and species pick exactly one of the age and species bits above (bits 4, 6, 9–13 and `flags2` bits 0, 8–13), and the interaction is available only if that bit is set.

**Inversion:** formats `0x44`–`0x51` store bits 4 and 6 inverted, and the game flips them on load; formats `0x3F`–`0x43`, `0x53` and later are read as stored. Bit 5 is never inverted, and bits 12 and 13 mean adult big dogs and adult cats in every format. Source forms of the inverting formats name the bits `not_children` and `not_adults`.

## Relationship to TTAs, OBJD and BHAV

- TTAs with the same group and instance holds the menu strings; `string index` indexes the strings of the wanted language (fallback to language 1). PJSE also uses the TTAs entry count to list available strings.
- The object's OBJD field `0x07` "Interaction Table ID" is the TTAB/TTAs instance. Field `0x08` "interaction group" is related but undocumented.
- Guard and action are BHAV instances resolved relative to the TTAB's group: `< 0x1000` global, `0x1000–0x1FFF` private (same group), `0x2000–0x2710` semi-global (via the group's GLOB); see [resource-types.md](resource-types.md#scope-by-instance-range-bhav-bcon-tprp-trcn).
- Pie-menu path syntax (`Sub/Item`) lives in the strings, not in the TTAB.

## Round-trip notes

PJSE's writer is **not** byte-exact:

- For formats below `0x54` it writes each group's count as "entries in use" (trailing all-zero triplets dropped). UC data is full of groups declared with 16 entries that are all zero (PJSE's own test TTAB "LampGlobals" is one), so PJSE would shrink them.
- For `0x54`+ it likewise trims trailing unused groups and entries.
- Format `0x53` is misread (7 counts instead of 11).
- It keeps the trailing name only because it keeps all unparsed bytes.

Our reader must store the declared counts verbatim, keep the trailer and its prefix form, and keep any unparsed tail. Writers for new content can pick a canonical form (format `0x54`, u32 name).
