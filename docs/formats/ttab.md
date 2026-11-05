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

68 resources in the UC check are exactly 68 bytes long (filename plus `00 00 08 00`) and carry no header at all. Pass them through.

## Format versions

Formats seen in UC, with copy counts: `0x3F` 1973, `0x43` 17, `0x44` 119, `0x45` 139, `0x46` 1470, `0x47` 3780, `0x48` 828, `0x49` 34, `0x4A` 229, `0x4B` 1843, `0x4C` 1812, `0x4D` 433, `0x4E` 1208, `0x4F` 2639, `0x50` 1905, `0x51` 275, `0x53` 63, `0x54` 3989, `0x55` 1325. No `0x52`, nothing below `0x3F`, nothing above `0x55`.

Fields are added at these thresholds:

| Format | Change |
|---|---|
| < `0x44` | One motive group per item, with its entry count stored in the item header |
| ≥ `0x44` | Seven motive groups (human ages plus cat and dog), counts in the item header |
| ≥ `0x45` | Adds `ui display type` (u16) |
| ≥ `0x46` | Adds `model table id` (u32). The tree-table name trailer appears (u8 length, optional) |
| ≥ `0x4A` | Adds `facial animation id` (u32) |
| ≥ `0x4B` | Tree-table name prefix switches from u8 to u32 length (both occur at `0x4B`) |
| ≥ `0x4C` | Adds `memory iterative multiplier` (f32) and `object type` (u32). Name trailer always has a u32 length |
| `0x53` | **Eleven** motive groups in the header (UC; PJSE assumes seven and misparses these) |
| ≥ `0x54` | Fixed per-item counts disappear; motive data becomes a variable-size human table plus a separate animal table |
| `0x55` | No layout change found; parses exactly like `0x54` |

With this spec, every UC copy except the 68 headerless stubs and the 17-copy anomaly below parses to exactly its resource length.

The same version numbers (`0x3F`–`0x56`) show up as TPRP and TRCN versions ([small-resources.md](small-resources.md#tprp)), so the "format" is most likely the version of Maxis' editor (Edith) that saved the file. A version bump doesn't always mean a TTAB layout change (e.g. `0x47`–`0x49`, `0x4D`–`0x52`, `0x55`).

## Item layout

| Field | Type | Present | Notes |
|---|---|---|---|
| action | u16 | all | BHAV instance of the action tree. Scope by instance range ([resource-types.md](resource-types.md#scope-by-instance-range-bhav-bcon-tprp-trcn)) |
| guard | u16 | all | BHAV instance of the guard ("check") tree; 0 = none |
| motive counts | i32 × N | < `0x54` | N = 1 (< `0x44`), 7 (`0x44`–`0x52`), 11 (`0x53`). Entry count of each motive group, see below |
| flags | u16 | all | See [Flags](#flags) |
| flags2 | u16 | all | See [Flags](#flags) |
| string index | u32 | all | Index into the TTAs strings (per language) for the menu text |
| attenuation code | u32 | all | 0 custom, 1 none, 2 low, 3 moderate, 4 high (labels from PJSE; Maxis' STR# `0xE9` "attenuations" has the same five). UC items mostly use 3 |
| attenuation value | f32 | all | Used when the code is 0 (custom) |
| autonomy | u32 | all | Autonomy threshold. UC items commonly 100 (`0x64`); exact semantics unknown |
| join index | u32 | all | Index of the interaction this one can join; `0xFFFFFFFF` = none (UC) |
| ui display type | u16 | ≥ `0x45` | Meaning unknown |
| facial animation id | u32 | ≥ `0x4A` | Meaning unknown (UC sample: 2) |
| memory iterative multiplier | f32 | ≥ `0x4C` | Meaning unknown (UC sample: 0.5) |
| object type | u32 | ≥ `0x4C` | Meaning unknown |
| model table id | u32 | ≥ `0x46` | Written **after** the fields above even though it was introduced earlier |
| motive data | … | all | Fixed groups (< `0x54`) or human + animal tables (≥ `0x54`) |

Byte sizes of the fixed part (everything before motive data): 32 (< `0x44`), 56 (`0x44`), 58 (`0x45`), 62 (`0x46`–`0x49`), 66 (`0x4A`, `0x4B`), 74 (`0x4C`–`0x52`), 90 (`0x53`), 46 (≥ `0x54`). Checked against UC items, e.g. a `0x48` item is 62 + 7 × 16 × 6 = 734 bytes.

### Motive entries

Every motive advertisement is three i16 values: **min**, **delta**, **type** (PJSE's names; 6 bytes). An entry whose three values are all zero is "unused". The position of an entry inside its group is the motive index. PJSE labels the 16 indices from STR# `0x86` ("Motive Data"): 0 shopping (?), 1 scratch/chew (Pets), 2 unused, 3 mood, 4 mood + memory, 5 energy, 6 comfort, 7 hunger, 8 hygiene, 9 bladder, 10 unused, 11 sleep state, 12 unused, 13 environment, 14 social, 15 fun. These labels are PJSE's and should be checked against the executable (R3). What "type" means is not explained anywhere in SimPE.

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

After the last item, formats ≥ `0x46` usually carry a name for the whole table. PJSE knows nothing about it and preserves it as raw "footer" bytes. UC findings:

| Format | Trailer |
|---|---|
| ≤ `0x45` | none |
| `0x46` | u8 length + bytes in 895 copies; absent in 575 |
| `0x47`–`0x4A` | u8 length + bytes |
| `0x4B` | u8 length (626) or u32 length (1217) + bytes |
| ≥ `0x4C` | u32 length + bytes |

Typical values: `untitled tree table`, `Interactions`, `semiglobal methods`, the object name. No NUL terminator. Since the prefix width is not fully determined by the format, read it like this: nothing left → no name; first u32 equals remaining − 4 → u32 form; first byte equals remaining − 1 → u8 form; otherwise keep the bytes opaque. Keep the original form for round-tripping.

Open question: the order of the fields after `ui display type`. The table above is PJSE's order. In formats `0x46`–`0x49` the u32 read as `model table id` is 2 or 3, but in every `0x4A` and `0x4B` copy (UC and Downloads) it is `0x3F000000`, the f32 0.5 that later formats store as `memory iterative multiplier`; 81 format-`0x54` items in Downloads (mod-written) show the same pattern. So either the `0x4A`/`0x4B` layout differs from PJSE's or those fields are mislabelled. Byte round-trips are unaffected; the names need the game's TTAB reader (R3).

Anomaly: 17 copies of one format-`0x48` TTAB ("Reaction Interaction Table") have counts `[16,0,0,0,0,0,0]` but 96 extra zero bytes before the u8 name, as if a second group of 16 entries were present. Treat unparsed bytes as opaque until R3 shows how the game reads this format.

## Flags

`flags` (u16). Labels from PJSE's editor; PJSE uses one label set for formats below `0x54` and another for `0x54` and up. A trailing "?" is PJSE's own doubt.

| Bit | Mask | < `0x54` | ≥ `0x54` |
|---|---|---|---|
| 0 | `0x0001` | visitor | visitor |
| 1 | `0x0002` | joinable | joinable? |
| 2 | `0x0004` | run immediately | run immediately |
| 3 | `0x0008` | consecutive | consecutive? |
| 4 | `0x0010` | children (**inverted**) | children |
| 5 | `0x0020` | demo child (**inverted**) | 2-way? |
| 6 | `0x0040` | adults (**inverted**) | adults |
| 7 | `0x0080` | debug menu | debug menu? |
| 8 | `0x0100` | auto first | auto first? |
| 9 | `0x0200` | toddlers | toddlers |
| 10 | `0x0400` | elders | elders |
| 11 | `0x0800` | teens | teens |
| 12 | `0x1000` | dogs | adult big dogs |
| 13 | `0x2000` | cats | adult cats |
| 14 | `0x4000` | allow nested | allow nested |
| 15 | `0x8000` | nest | nest |

**Inversion:** for formats below `0x54`, PJSE shows bits 4, 5 and 6 inverted, so a set bit means "not available to children / demo child / adults". Its "no flags" button writes `0x0070` for old formats and `0x0000` for new ones, and changing the format across the `0x54` boundary flips those three bits on every item. So the meaning of bits 4–6 changed polarity at `0x54`. An old-format item with none of them set is therefore available to adults and children, and one from `0x54` with no age or species bit to nobody (**inferred** from PJSE; the game's reader is unchecked).

`flags2` (u16). Labelled only for formats ≥ `0x54`, plus bit 0:

| Bit | Mask | Label |
|---|---|---|
| 0 | `0x0001` | babies |
| 1–7 | | unknown |
| 8 | `0x0100` | puppies |
| 9 | `0x0200` | kittens |
| 10 | `0x0400` | elder big dogs |
| 11 | `0x0800` | elder cats |
| 12 | `0x1000` | adult small dogs |
| 13 | `0x2000` | elder small dogs |
| 14–15 | | unknown |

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
