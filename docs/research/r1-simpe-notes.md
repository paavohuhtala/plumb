# R1 — notes on SimPE / PJSE sources

Where SimPE and PJSE are uncertain, wrong or incomplete, and which source files later work relies on. Paths are relative to the repository root; `external/SimPE/` is a read-only, gitignored checkout of the GPL SimPE sources. Each R1 part adds its own section.

## BHAV and primitives

Findings are written up in `docs/formats/bhav.md` and `docs/research/primitives.md`. This section lists the gaps and the files behind them.

### Uncertain, unknown or wrong in SimPE/PJSE

Header and node encoding:
- **Header flag (0x47), tree version (0x48, u32), cache flags (0x4C, 0x8009 only)**: meaning unknown. PJSE help says "Don't know" for the first two and "Do not touch (advice from MaxoidTom)" for cache flags.
- **Tree type**: values 0–4 named Generic/Portal/Check/Container/Switch (STR# 0x9D in `UnusedBehaviourStrings.package`); PJSE help says it "doesn't seem to make any difference".
- **Format versions**: PJSE knows only thresholds (< 0x8003, < 0x8005, < 0x8007, > 0x8008). Differences inside the pairs 0x8000–0x8002, 0x8003/4, 0x8005/6, 0x8007/8 are unknown, if there are any.
- **Cache-flags read/write mismatch** (bug): `BhavHeader.Unserialize` reads the byte when `format > 0x8008`; `Serialize` writes it only when `format == 0x8009`.
- **Lossy 8-bit targets** (bug-ish): on save, non-special targets in formats < 0x8007 are masked with `& 0xFF`.
- **Trailing bytes dropped**: PJSE reads exactly `node count` nodes and loses anything after them on save.
- **Special targets**: only 0xFD–0xFF / 0xFFFC–0xFFFE are understood. Meaning of 0xFC (8-bit) and 0xFFFF (16-bit) unknown; behaviour of out-of-range ("hanging") targets unknown.
- **Node limits**: the editor caps nodes at 128 for formats < 0x8007 and 32768 otherwise. No source given; not known to be game limits.
- **No limits on args/locals/temps** anywhere in SimPE; temp count is implied as at least 8 by 3-bit temp fields.
- **Filename encoding**: read as UTF-8 chars up to NUL, written as ASCII truncated to 64 bytes (no terminator at 64 chars).
- PJSE calls operand bytes 8–15 `Reserved1` / "Unk0–Unk7" although many primitives use them.

Calls:
- **Parameter passing**: four modes inferred from bit patterns (`BhavWizBhav.opFormat`), with an MTS2 forum thread as the only cited source. Behaviour for callees with more than 8 args (or more than 4 in data-owner mode) is unknown ("????" in PJSE). Whether "temps" mode copies or aliases is unknown.
- **Context resolution**: PJSE gives global BHAVs no private/semi-global group and semi-globals no private group, so it can't resolve such calls; the game presumably resolves against the running object.
- **Event-tree fields** (0x22, 0x69–0x6B, 0x6E, 0x7A) carry both an instance and a scope byte; PJSE resolves by instance range and only displays the scope byte. Which wins in-game is unknown.

Primitives:
- **Operand decoders are a port of disaSim2** (comment at the top of `BhavWizPrim.cs`: "if you find something that this code gets wrong … please let us know"). The original C is kept inline in `#if DISASIM` blocks and sometimes disagrees in detail.
- **Expression byte 4** is never read; operator 0x15 ("Assign 32bit Value") pairing rules are unknown.
- **0x1C Run Tree By Name**: the display code builds the string index from `b4` plus `b2 >> 6` (two bits), the wizard from `b4` plus bit 6 only (and writes only bit 6). Bit 7 of `b2` is ambiguous.
- **0x24 Dialog (nv ≥ 1)**: the cancel-string index is split across `b0` (low) and `b2` (high) — odd but consistent between display code and wizard.
- **0x76 Array Operation**: the wizard writes 0x02 for "stack object's array" with the comment `Not sure why "0x02" at the game treats as 0 / !0`; shift/pop/remove show the target as "?into?" (unsure); op 0x0A wording unclear.
- **0x7D**: STR# 0x8B calls it "Follow Sim"; the PJSE class comment and disaSim call it "Influence (Uni)".
- **0x0A "Tutorial"** has a name without the "~" unused marker but PJSE treats it as unused.
- **Generic Sims Call list** (STR# 0xDC, 0x00–0x91) is labelled "(CastAways)": it merges in entries from the console game, so not every ID necessarily exists in PC TS2.
- **Data owners 0x0C, 0x1C, 0x1D** ("Check tree advert …"), **0x02/0x05** ("[semi] attribute") and **0x20, 0x21, 0x26** have names only; semantics are guesses. Owner 0x26 is commented "Appears in DisaSim. Not in base objects.package".
- **BCON scope 3** in owner 0x1A/0x2F values: disaSim substitutes 0xF5BA ("FUBAR"), PJSE leaves the raw instance.
- **Flag labels**: many object/person/OBJD flag fields have "UnknownFlags" placeholders and several are marked "guess same as …" in `BhavWiz.cs` (`flagInitaliser`).
- **STR# 0x1F4** (ages for primitive 0x75) is labelled "Age (prim 0x74)" in the package — a typo; entry 8 is "unknown08 — Don't know!".
- **Nothing in SimPE records which primitives yield or touch the world**; those columns in the catalogue are judgement.

### Data shipped with PJSE worth reusing

- `external/SimPE/pjse/pjseCoderPlugin/GlobalStrings.package` (group `0xFEEDF00D`) — all label tables used by the decoders (primitive names, data owners, operators, enumerations, flag names). Readable with a minimal DBPF + STR# parser (STR# format 0xFFFD: 64-byte name, u16 format, u16 count, then `lang:u8, title:cstr, desc:cstr`).
- `external/SimPE/pjse/pjseCoderPlugin/UnusedBehaviourStrings.package` (group `0x7FE59FD0`) — Maxis behaviour-string tables PJSE does not use (tree types, misc).
- `external/SimPE/pjse/pjseCoderPlugin/pjseTestData.package` — 43 test BHAVs (one 0x8001 with 128 nodes, 42 × 0x8007) covering every opcode 0x00–0x7F except 0x4D at least once, all four call-parameter modes and node versions 0–3. All parse to the exact resource length under the spec in `docs/formats/bhav.md`. Good first fixtures for the BHAV parser.
- `external/SimPE/fullsimpe/__etc/__pjse/Data/Plugins/pjse.coder.plugin/Includes/{GLOBALS,SemiGlobals,Private}.package` — community TPRP (≈42k) and TRCN (≈19k) label sets for Maxis globals, semi-globals and private trees. Candidate seed data for the annotation layer (plan: "read existing community metadata").

### Files relied on

- `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/BhavWrapper.cs` — BHAV header/node (de)serialisation, target mapping, node limits.
- `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/BhavWiz.cs` — data-owner rendering, BCON packing (`ExpandBCON`), string-table enums (`GS.BhavStr`, `GS.GlobalStr`), flag-field tables.
- `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/BhavWizPrim.cs` — per-primitive operand decoders (plus disaSim2 C in `#if DISASIM` blocks).
- `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/BhavWizBhav.cs`, `BhavOperandWizBhav.cs` — BHAV-call parameter modes.
- `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/BhavOperandWiz0x00XX.cs`, `BhavOperandWizAnimate.cs` — operand writers (confirm byte positions, node-version branches).
- `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/ExtendedWrapper.cs` — scope/group resolution (`Context`, `PrivateGroup`, `SemiGroup`, `ResourceByInstance`).
- `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/BhavForm.cs`, `BhavForm.resx` — known format list 0x8000–0x8009, target drop-downs.
- `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/CHANGES.txt` — history (e.g. "Better support for 0x8009 BHAVs", 2006-03-12; "Fix Unserialize Instruction for 0x8005 format", 2005-08-13).
- `external/SimPE/pjse/pjseCoderPlugin/pjse Localisation/Localization.resx` — English labels for operand fields (`bwpXX_*` keys).
- `external/SimPE/fullsimpe/SimPe Name Provider/OpcodeProvider.cs` — old SimPE's name lookups (objects.package STR# 0x8B/0x84/0x88/0x86/0xF5/0xCC, global BHAV group 0x7FD46CD0).
- `external/SimPE/fullsimpe/SimPe Helper/Helper.cs` — `ToString`/`ToBytes` used for the filename field.
- `external/SimPE/fullsimpe/__etc/__pjse/Plugins/pjse.coder.plugin/PJSE_help/BHAV.htm` — user-level header field descriptions.

## Supporting resources (TTAB, STR#/TTAs/CTSS, OBJD, BCON, GLOB, OBJf, TPRP, TRCN, VERS, objLua)

Findings are in `docs/formats/ttab.md`, `str.md`, `objd.md`, `small-resources.md`, `objlua.md` and `resource-types.md`. SimPE's coding wrappers are all PJSE's (`fullsimpe/__NonCore/SimPe BHAV/TtabWrapper.cs` and `BconWrapper.cs` just subclass PJSE), so PJSE is the reference. Each claim was spot-checked against the 31 `objects.package` files and the `ObjectScripts.package` files of the local Ultimate Collection install, using a throwaway Python DBPF reader kept outside the repo. Only counts are recorded; no game data is committed. That check found several layouts PJSE doesn't know, listed first.

### Wrong or missing in SimPE/PJSE (found by the UC check)

- **TTAB tree-table name**: formats ≥ `0x46` end with a table name (u8 length for `0x46`–`0x4A`, u8 or u32 for `0x4B`, u32 from `0x4C`). PJSE keeps it only as an opaque footer.
- **TTAB format `0x53`** has 11 motive groups in the item header, not 7. PJSE misparses all 63 UC copies.
- **TTAB anomaly**: one format-`0x48` table ("Reaction Interaction Table", 17 copies) has 96 unexplained zero bytes before its name.
- **STR# `0xFFFE`** is u16 count + (value, comment) C-string pairs with no language byte. PJSE reads a u8 count and a language byte per entry and only gets it right by accident. **`0xFFF6`** (a row/cell table, 141 copies) is unknown to both tools. **`0xFFFF`** appears only with zero entries. SimPE's own `Str` wrapper reads nothing but `0xFFFD`.
- **STR# encoding**: SimPE and PJSE decode as UTF-8; ~47k UC strings are in legacy code pages (CP1252, Shift-JIS, CP1250, GBK, Big5, TIS-620, CP949) and would be corrupted on save.
- **`0xA3` filler**: ~5,000 STR# copies have `0xA3` bytes after the last entry; 918 GLOBs pad the name to 256 bytes with `0xA3`; legacy TPRP/TRCN pad strings with `0xA3`. Maxis tool artefact; must round-trip.
- **GLOB C-string layout**: 194 UC GLOBs (instance `0x80`, empty filename) store the semi-global name as a NUL-terminated string with no length byte. SimPE reads the first character as a length, so PJSE resolves those objects' semi-global calls to the wrong group.
- **OBJf all-zero variant**: 232 UC copies are 80 zero bytes after the filename (magic 0). PJSE stops parsing and would write an 80-byte table instead of the original 144 bytes.
- **TPRP/TRCN legacy header**: some community copies store the header as (0, version, magic) with `0xA3`-padded C strings (Sims 1 IFF style). PJSE marks them text-only; layout only partly decoded.
- **VERS** is a CPF property set (keys "0" product, "1" version string, "2" uint). SimPE has no wrapper; only the example plugin claims the type and reads 10 chars at offset 0x17.
- **objLua keys**: group `0xFFFFFFFF`; instance has `0xFF` in the top byte but is not `InstanceHash(name)`; the resource ID is not the CRC-32 of the name. Algorithm unknown. SimPE's `ObjLuaLoader` invents its own keys for loose files and ignores `ObjectScripts.package`.
- **OBJD instances**: the main OBJD is not at instance `0x80`; 99% of base-game OBJDs use `0x41A7`+. OBJf shares the OBJD's instance.
- **SimPE `tgi.xml` "known" flag** is never applied: `TGILoader` checks for an element named `know`.
- **OBJD `type` 13 = "Vehicle"** in SimPE's enum, yet it is the second most common type (12k copies). Label probably wrong.

### Round-trip hazards in SimPE/PJSE writers

- TTAB (< `0x54`): writes each group's count as "entries in use", dropping declared-but-zero entries (very common in UC). For `0x54`+ it trims trailing unused groups and entries too.
- STR#: PJSE's `CleanUp` drops trailing blank entries per language on load and save. SimPE re-sorts by language.
- OBJD: `ExtObjd.Serialize` always writes `0x6C` words and rebuilds the trailing name from the filename (95 UC copies differ).
- TPRP/TRCN: trailing blank labels/items trimmed; TPRP label lengths are written as char counts while the bytes are UTF-8.
- objLua: SimPE writes empty strings as length 1 + NUL, while Lua 5.0 writes length 0.

### Unknown fields (no meaning in any source)

- TTAB: header word at 0x48 (always 0); item `autonomy` semantics, `join index`, `ui display type`, `facial animation id`, `memory iterative multiplier`, `object type`, `model table id`; motive triplet "type"; the animal table's third nesting level; motive groups 7–10 of format `0x53`; `flags2` bits 1–7 and 14–15; PJSE's own "?" on flags bits 1, 3, 5, 7, 8 for `0x54`+. The polarity flip of flags bits 4–6 at `0x54` comes from PJSE's editor behaviour, not from documentation.
- BCON: bit 15 of the count ("Flag"), set in 36% of UC BCONs.
- OBJf: the two header words before the magic (always 0).
- OBJD: field `0x08` interaction group, `0x1F` slot group, `0x2A` is global sim object, `0x33` motive effects id and `0x36` catalog popup id (which resource types?), `0x69`/`0x6B` (non-zero in a few UC copies); OBJD label entries `0xC9`–`0xD2` ("found in Lua, may not be valid in OBJD table").
- TPRP: per-parameter data byte, `reserved` word, trailer "display code" (0–5).
- TRCN: `used` word; the 8-bit default value for versions > `0x53`; why PJSE refuses non-private `0x41`–`0x45`.
- STR#: language IDs 31–44 (PJSE marks them all "Latvian?"); whether the game falls back to language 1 and from private to semi-global to global tables like PJSE does.
- Groups: whether the game's local-group assignment matches SimPE's `Groups.cache` emulation.

### TODOs for later phases

- R2: histogram TTAB formats and trailer forms per pack; confirm `0xFFFF` STR# entry layout if any non-empty copy exists outside `objects.package`; survey Downloads for TPRP/TRCN versions; check whether GLOB C-string objects actually work in-game.
- R3: TTAB field semantics (autonomy, attenuation, motive "type", animal tables, group meanings), how the game reads the tree-table name and the `0x48` anomaly, objLua instance hash, STR# fallback order, local-group assignment.

### Files relied on

- `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/TtabWrapper.cs`, `TtabForm.cs`, `TtabForm.resx`, `TtabItemMotiveTableUI.cs`, `TtabAnimalMotiveWiz.cs` — TTAB layout, flag labels, motive tables.
- `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/StrWrapper.cs`, `Str.cs` — STR#/TTAs/CTSS formats, language fallback, scope fallback.
- `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/BconWrapper.cs`, `BconForm.cs`, `ObjfWrapper.cs`, `TPRPWrapper.cs`, `TrcnWrapper.cs`, `TrcnForm.cs` — small resources.
- `external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/ExtendedWrapper.cs`, `BhavWiz.cs` (`GlobByGroup`, `GS.BhavStr`, `GS.GlobalStr`) — scope rules, string-table instance names.
- `external/SimPE/pjse/pjseCoderPlugin/pjse Localisation/Localization.resx` — TTAB format-change prompts.
- `external/SimPE/pjse/pjseCoderPlugin/GlobalStrings.package` — STR# `0xCC` (OBJD labels), `0xF5` (OBJf events), `0x86` (motives), `0x1EA` (TTAB ages), `0x1E6` (languages), `0xE9` (attenuations), sort-flag tables.
- `external/SimPE/pjse/pjseCoderPlugin/pjseTestData.package` — sample BCON, GLOB, OBJf, TPRP, TRCN and TTAB, parsed by hand.
- `external/SimPE/fullsimpe/__etc/__pjse/Data/Plugins/pjse.coder.plugin/Includes/*.package` — TPRP/TRCN version survey.
- `external/SimPE/pjse/pjOBJDTool/pjOBJDTool/pfOBJD.cs`, `cOBJDTool.cs`, `cOBJDTool.resx` — OBJD versions `0x8B`–`0x8D` and EP-flag fields.
- `external/SimPE/fullsimpe/SimPe FileHandler/ObjdWrapper.cs`, `GlobWrapper.cs`, `NrefWrapper.cs`, `CpfWrapper.cs`, `CpfItem.cs` — OBJD, GLOB, NREF, CPF (VERS).
- `external/SimPE/fullsimpe/SimPe Extended Filehandlers/ExtObjdWrapper.cs`, `OLuaWrapper.cs`, `ObjLuaLoader.cs` — OBJD as saved, objLua container and Lua 5.0 parser.
- `external/SimPE/fullsimpe/SimPe Clst/StrWrapper.cs`, `StrItem.cs` — SimPE's own STR# reader.
- `external/SimPE/fullsimpe/SimPe Helper/MetaData.cs`, `Hashes.cs`, `CRCParameters.cs`, `TGILoader.cs`, `StreamHelper.cs`, `ExpansionItem.cs` — type constants, group constants, hash functions, type registry loader, string helpers.
- `external/SimPE/fullsimpe/SimPe Scenegraph/FileIndex.cs`, `GroupCacheWrapper.cs`, `GroupCacheItem.cs`, `WrapperFactory.cs`, `SlotWrapper.cs` — local-group derivation from `Groups.cache`, SLOT.
- `external/SimPE/fullsimpe/SimPe Name Provider/OpcodeProvider.cs` — OBJD label lookup by object type, behaviour-string group `0x7FE59FD0`.
- `external/SimPE/fullsimpe/__Data/tgi.xml`, `semiglobals.xml`, `objddefinition.xml`, `expansions.xreg` — type registry, 163 semi-global names and groups (all match `GroupHash`), OBJD property sheet, Lua-folder pack flags.
- `external/SimPE/fullsimpe/SimPe ExamplePlugin/MyPackedFileWrapper.cs` — SimPE's only VERS handling.
