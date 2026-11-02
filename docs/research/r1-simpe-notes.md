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
