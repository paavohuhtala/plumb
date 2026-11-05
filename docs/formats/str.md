# STR#, TTAs, CTSS — string tables

Three resource types share one binary format:

| Type | Short | Use |
|---|---|---|
| `0x53545223` | STR# | General string tables: animation and model name lists, dialog text, named-tree names, labels, Lua source (see below) |
| `0x54544173` | TTAs | Pie-menu strings for the TTAB with the same group and instance |
| `0x43545353` | CTSS | Catalog strings; instance from OBJD field `0x29` |

Sources: PJSE's wrapper `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/StrWrapper.cs` (handles all three types and several format codes), its lookup and fallback logic in `pjse/pjseCoderPlugin/SimPe BHAV/Str.cs`, SimPE's own wrapper `fullsimpe/SimPe Clst/StrWrapper.cs` + `StrItem.cs` (only reads `0xFFFD`), the language enum in `fullsimpe/SimPe Helper/MetaData.cs`, and PJSE's language list (STR# `0x1E6` in `pjse/pjseCoderPlugin/GlobalStrings.package`). **UC** marks facts from a spot check of the Ultimate Collection `objects.package` files (about 255,800 STR#, 25,500 TTAs and 40,700 CTSS copies). All integers are little-endian.

## Header

| Offset | Size | Field |
|---|---|---|
| 0x00 | 64 | filename (NUL-padded; same rules as BHAV) |
| 0x40 | 2 | format code |
| 0x42 | … | body, depends on the format code |

Exception: in format `0x0000` the "format code" is really one zero byte followed by a one-byte count (see below), so a reader must branch on byte 0x40 before reading a u16.

## Format codes

| Code (u16) | UC copies (STR#) | Name | Body |
|---|---|---|---|
| `0xFFFD` | 253,379 (+ all TTAs and CTSS) | language-coded | u16 count, then `count` × { u8 language, value (C string), description (C string) } |
| `0xFFFF` | 2,038 | plain C strings | u16 count, then `count` × value (C string). All UC copies have count 0, so the entry layout is unconfirmed. This layout comes from the Sims 1 format; PJSE parses it like `0xFFFD` |
| `0xFFFE` | 193 | value/comment pairs | u16 count, then `count` × { value (C string), comment (C string) }; no language byte. UC examples: `PedPortal relationship labels`, `Suit primitive strings`, `named trees` |
| `0xFFF6` | 141 | table | Rows of short Pascal strings, see below. Unknown to SimPE and PJSE |
| `0x0000` (byte) | 83 | Pascal strings | byte 0x40 = `0x00`, byte 0x41 = count (u8), then `count` × { u8 length, bytes }. UC: 51 empty, 32 with two entries (`Behavior editor string set`, instance `0x12C`) |

"C string" means bytes up to a NUL terminator. Formats without a language byte implicitly hold language 1 (US English).

`0xFFF6` layout (worked out from UC; all 9 copies checked in one pack parse exactly): u16 row count; each row is u8 row index, u8 cell count, u8 `0x00`; each cell is u8 `0x05`, u8 flag (`0xFF` in the first row, `0x00` after), u8 length, bytes, `0x00`. Seen only at instance `0x130` ("Suit primitive strings") of a few urn/tombstone objects; the rows look like outfit/skin names per state. Pass through.

### How PJSE and SimPE get it wrong

- SimPE's own `Str` wrapper returns an empty table for anything other than `0xFFFD` (and saving would then write an empty table).
- PJSE reads `0xFFFE` as "u8 count, then for each entry u8 (language − 1) and one C string". That only works by accident: the high byte of the real u16 count is read as the first entry's language byte, and each empty comment's NUL is read as the next entry's language byte. It breaks for counts ≥ 256 or non-empty comments, and PJSE writes the table back in its own layout.
- PJSE parses `0xFFF6` like `0xFFFD`, which produces garbage.

## Entries, languages and indices

- A table holds entries for several languages in one list. The *n*th string of language L is the *n*th entry whose language byte is L. Indices are per language, not positions in the list.
- UC tables are almost always grouped by ascending language (38,243 vs 270 interleaved in a two-pack sample), and 4,233 of 38,513 tables have different entry counts per language. Keep the original order and per-language counts.
- **Fallback:** both SimPE and PJSE fall back to language 1 when the wanted language lacks the index or its value is blank. PJSE then falls back from a private table to the semi-global table with the same instance, then to the global group (`0x7FD46CD0`). Whether the game does the same for text it shows is an R3 question; the tables that name resources it reads in language 1 only ([below](#english-only-tables)).
- **Value vs description.** SimPE and PJSE call the two strings Title and Description. The value is what the game shows. The description is a comment in most tables, but it carries data in some (e.g. the plan's assumption that primitive 0x7E reads Lua source from a STR# description; see [bhav.md](bhav.md) and the primitive catalogue for the operand side).
- CTSS: string 0 is the catalog name, string 1 the catalog description (SimPE's community-pack code; it also reads string 2 as a tag).
- TTAs: the TTAB item's `string index` picks the string. PJSE lists the available indices from the language-1 entry count.

### Language codes

UC tables use language IDs 1–44 (each with about 1.1–1.4 million entries across the spot check; ID 1 has twice as many) and ID 45 in 124 entries. The names are the game's own (`lang_GetEnglishName` in the executable, which knows IDs 1–44); PJSE's list (STR# `0x1E6`) and SimPE's `MetaData.Languages` enum agree where they overlap. How the game picks one is in [r3-game-language.md](../research/r3-game-language.md).

| ID | Language | ID | Language | ID | Language |
|---|---|---|---|---|---|
| 0 | unknown | 15 | Japanese | 30 | Romanian |
| 1 | English (US), the default | 16 | Polish | 31 | Latin |
| 2 | English (UK) | 17 | Simplified Chinese | 32 | Slovak |
| 3 | French | 18 | Traditional Chinese | 33 | Albanian |
| 4 | German | 19 | Thai | 34 | Turkish |
| 5 | Italian | 20 | Korean | 35 | Brazilian Portuguese |
| 6 | Spanish | 21 | Hindi | 36 | Swiss French |
| 7 | Dutch | 22 | Arabic | 37 | Canadian French |
| 8 | Danish | 23 | Bulgarian | 38 | Belgian French |
| 9 | Swedish | 24 | Cyrillic | 39 | Swiss German |
| 10 | Norwegian | 25 | Ukrainian | 40 | Swiss Italian |
| 11 | Finnish | 26 | Czech | 41 | Belgian Dutch |
| 12 | Hebrew | 27 | Greek | 42 | Mexican Spanish |
| 13 | Russian | 28 | Hungarian | 43 | Tagalog |
| 14 | Portuguese | 29 | Icelandic | 44 | Vietnamese |

In UC, IDs 21–25, 27 and 29–34 all have exactly 1,188,736 entries and 36–42 exactly 1,132,143, which suggests filler copies rather than real translations; IDs 1–20, 26, 28 and 35 have about 1.4 million each. The game can only be set to the 22 languages its installer numbers map to.

### Text encoding

SimPE and PJSE decode strings as UTF-8 (the .NET `BinaryReader` default). Most UC strings are valid UTF-8, but about 47,000 STR# and 208 TTAs entries are not: they are in legacy code pages, e.g. CP1252 in Western languages (`G\xe5 hit` in Swedish, `\x85` for an ellipsis even in English comments), Shift-JIS in Japanese (15), CP1250 in Polish (16), GBK and Big5 in Chinese (17, 18), TIS-620 in Thai (19), CP949 in Korean (20). Consequences:

- Store strings as raw bytes; decode for display as UTF-8 with a per-language code-page fallback.
- Never re-encode on write unless the text was edited. SimPE and PJSE both re-encode, which corrupts these strings.

### Trailing padding

About 5,000 UC STR# copies (and a few TTAs and CTSS) have extra bytes after the last entry, always the value `0xA3` (1–84 bytes, most often 6, 2 or 12). The same `0xA3` fill appears in padded GLOBs ([small-resources.md](small-resources.md#glob)). It looks like uninitialised buffer fill from Maxis' tools. The game ignores it; keep it for byte-exact round-trips.

## Behaviour string tables

The game's built-in label and enum tables are STR#s in group `0x7FE59FD0` of `objects.package` (SimPE reads them; PJSE ships its own extended copies in group `0xFEEDF00D` of `GlobalStrings.package`, and the Maxis originals it doesn't use in `UnusedBehaviourStrings.package`). Selected instances (PJSE's `GS.BhavStr` names):

| Instance | Content |
|---|---|
| `0x81` | Simulator global labels |
| `0x82`, `0x83` | Relative locations / directions (Go To Relative Position) |
| `0x84` | Data owner names |
| `0x86` | Motive names |
| `0x87` | Miscellaneous strings |
| `0x88` | Expression operators |
| `0x8B` | Primitive names (SimPE uses this for opcode names) |
| `0x8D` | Object data labels |
| `0x8E`, `0xD6`, `0x205` | Object flag field 1 / 2 / 3 bit names |
| `0x9C` | Kill object options |
| `0x9D` | Tree types |
| `0xC8` | Person data labels |
| `0xC9` | Function table (Find Best Object / Run Tree) |
| `0xCC` | OBJD field labels ([objd.md](objd.md)) |
| `0xCD`, `0xCE` | OBJD room / function sort bits |
| `0xDE` | Run Tree By Name types |
| `0xE0` | Push Interaction priorities |
| `0xE9` | Attenuations (TTAB) |
| `0xF5` | OBJf function names with descriptions ([small-resources.md](small-resources.md#objf)) |
| `0x1FE` | Gosub action |

PJSE also borrows unused numbers (`0x1DD–0x1F4`) for its own tables, e.g. `0x1E6` languages and `0x1EA` TTAB ages. Those are not game data.

## Well-known STR# instances in object groups

See [resource-types.md](resource-types.md#other-instance-conventions). Of note for code: `0x12F` named trees (Run Tree By Name), `0x130` Lua scripts and `0x133` Lua properties (PJSE names). Instance numbers are not reserved globally, though: in UC, instance `0x130` in some groups is a Maxis table called "Suit primitive strings" (formats `0xFFFE` and `0xFFF6`). What a STR# means depends on which primitive reads it.

## English-only tables

In an object's group (one with an OBJD), the game reads the tables that name other resources in US English only, whatever the game's language: a translation would break them. These are the model and animation name lists `0x81`–`0x92`, `0x94`–`0x97`, `0x99`–`0x9E` and `0x190`–`0x199` ([resource-types.md](resource-types.md#other-instance-conventions)): animations per age and species, 3D object, mesh group and material names, light sources, effects, bones and slots, reach animations, sound info, balloon icons, UI effects and cinematic cameras. Of that range, `0x93` (career levels) and `0x98` ("cannot place" messages) are translated text. The evidence:

- Maxis made objects by copying existing ones and updated only the US English strings of these tables. 1,811 of the 2,199 differing name tables in UC object groups have the correct names in US English only and a stale copy of the template's in every other language: Sculpture - Cornucopia names its mesh `Flamingo`, the Menorah's materials are `Material Name 1`–`4`, holiday windows name `WallGeomWindowSingleHung`. Some translators even translated the names (`book` → `kirja` in Finnish in Controller - Dorm). The Cornucopia and the Menorah's lit candles were checked in a Finnish game: both work.
- Pets and the stuff packs from Kitchen & Bath on ship nearly all these tables in US English only (Pets: 1,819 of 1,820 `0x85` tables), and so do nearly half of the base game's and those in 106 Downloads packages (mostly EA store content), all working in localized games.
- About 50 of these tables per pack hold no strings at all.
- In the other name tables, the languages that differ from US English hold stale lists (other objects' animations, `Towncar` where US English has `vehicleOWN-sedan`) or annotations (`thinkingHelmetGlow_1   (brightest)`). Only sound info (`0x94`) has translations, and only by the Russian and Hungarian translators (`wood` → `Древесина`), like the `kirja` above. Career levels (`0x93`) are the one table in the range translated throughout.

The same instances in groups without an OBJD (UI tables in `Build.package` and `CAS.package`) are translated text.

Source trees keep only the US English strings of these tables ([source-tree.md](source-tree.md#string-tables)).

## Round-trip notes

- PJSE's `CleanUp` drops trailing entries whose value and description are blank, per language, on both load and save. SimPE's own wrapper re-sorts entries by language on save. Neither is byte-exact.
- Keep: the format code, the entry order, blank trailing entries, raw string bytes, and any trailing bytes.
- Writers for new content should emit `0xFFFD` with UTF-8 text. Whether the game renders UTF-8 correctly in every language, given the legacy-encoded originals, needs an in-game test.
