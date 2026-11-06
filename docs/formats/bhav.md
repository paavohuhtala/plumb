# BHAV — SimAntics behaviour function

Resource type `0x42484156` ("BHAV"). One BHAV holds one compiled SimAntics function (a "tree"): a fixed header followed by a flat array of nodes ("instructions"). All multi-byte integers are little-endian.

Source of truth for this spec: PJSE's BHAV wrapper (`external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/BhavWrapper.cs`), cross-checked against PJSE's per-primitive decoders and the 43 test BHAVs in `pjseTestData.package` (formats 0x8001 and 0x8007; all parsed to the exact resource length with no trailing bytes). Everything marked **unverified** still has to be confirmed against the shipped corpus (R2) or the executable (R3). See also `docs/research/primitives.md` for operand layouts and `docs/research/r1-simpe-notes.md` for SimPE's known gaps.

## Overall layout

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0x00 | 64 | filename | Display name. NUL-padded; see below |
| 0x40 | 2 | format | Header/format version, `0x8000`–`0x8009` known |
| 0x42 | 2 | node count | Number of instructions that follow |
| 0x44 | 1 | tree type | 0 Generic, 1 Portal, 2 Check, 3 Container, 4 Switch (names from Maxis' "tree types" STR#, see below) |
| 0x45 | 1 | arg count | Number of parameters the tree declares |
| 0x46 | 1 | local count | Number of locals in the call frame |
| 0x47 | 1 | header flag | Meaning unknown |
| 0x48 | 4 | tree version | Meaning unknown (u32) |
| 0x4C | 1 | cache flags | **Only present when format ≥ 0x8009** (see quirk below). Meaning unknown |
| 0x4C / 0x4D | n × size | nodes | `node count` instructions; size depends on format |

Header size is therefore **76 bytes (0x4C)** for formats up to 0x8008 and **77 bytes (0x4D)** for 0x8009.

### Filename

- Exactly 64 bytes. PJSE keeps the raw bytes on load and only rewrites them when the user edits the name, so whatever follows the first NUL (garbage, old names) round-trips untouched.
- When PJSE does write a name, it encodes it as ASCII, truncated to 64 characters, and zero-fills the rest. A 64-character name has **no NUL terminator**.
- When reading, SimPE decodes characters until the first NUL (via .NET `BinaryReader.ReadChar`, i.e. UTF-8). Treat the field as opaque bytes with a best-effort Latin-1/UTF-8 display string.
- SimPE's resource list shows BHAVs as `0xFFFF: name`, reading the format from bytes 0x40–0x41.

### Tree type

Values seen in PJSE: 0–4 with the names Generic, Portal, Check, Container, Switch (STR# `0x9D` "tree types", group `0x7FE59FD0`, shipped in PJSE's `UnusedBehaviourStrings.package`). PJSE's help says it "doesn't seem to make any difference in how it runs". In UC's interpreter only type 4 (Switch) differs: a call into it starts at the node selected by its first argument instead of node 0 ([r3-vm-runtime.md](../research/r3-vm-runtime.md#calls-and-arguments)). All other values, including the 22 found in Maxis data, run the same.

### Header flag, tree version, cache flags

All three are unknown to SimPE. PJSE's help text: header flag "don't know", tree version "don't know", cache flags "do not touch (advice from MaxoidTom)" — MaxoidTom was a Maxis engineer. The assembler carries them verbatim (`header_flag`, `tree_version` and `cache_flags` in [sasm.md](sasm.md)).

## Format versions

The format field selects target width, operand block size and whether the node-version byte exists.

| Format | Node size | Targets | Node version byte | Operand bytes | Header size | PJSE editor node limit |
|---|---|---|---|---|---|---|
| 0x8000, 0x8001, 0x8002 | 12 | 8-bit | no | 8 | 76 | 128 |
| 0x8003, 0x8004 | 20 | 8-bit | no | 16 | 76 | 128 |
| 0x8005, 0x8006 | 21 | 8-bit | yes | 16 | 76 | 128 |
| 0x8007, 0x8008 | 23 | 16-bit | yes | 16 | 76 | 32768 |
| 0x8009 | 23 | 16-bit | yes | 16 | 77 (+cache flags) | 32768 |

PJSE treats the format as a number and compares with `<`, so it effectively defines behaviour for any value: `< 0x8003`, `< 0x8005`, `< 0x8007` and `> 0x8008` are the only thresholds. UC's interpreter does tell the oldest formats apart when reading the header counts: from 0x8002 on it uses the stored argument and local counts; 0x8001 caps both at 4; 0x8000 has 8 arguments and no locals, whatever is stored. Argument passing from data owners or the caller's parameters needs a calling BHAV of 0x8003 or later. No other difference between 0x8003/0x8004, 0x8005/0x8006 or 0x8007/0x8008 is known. PJSE defaults new BHAVs to 0x8007 and lists exactly 0x8000–0x8009 in its format drop-down.

R2 result: all ten formats occur in the UC install, overwhelmingly 0x8007 and 0x8009; tree type 22 occurs alongside 0, and Maxis data has no invalid targets. Every BHAV in the install round-trips byte-exactly with `crates/plumb-resources/src/bhav.rs`. See `docs/research/r2-bhav-corpus.md`.

## Node (instruction) layout

| Field | Formats < 0x8007 | Formats ≥ 0x8007 |
|---|---|---|
| opcode | u16 @0 | u16 @0 |
| true target | u8 @2 | u16 @2 |
| false target | u8 @3 | u16 @4 |
| node version | u8 @4 (only ≥ 0x8005) | u8 @6 |
| operands 0–7 | 8 bytes | 8 bytes |
| operands 8–15 | 8 bytes (only ≥ 0x8003) | 8 bytes |

So, by format:

```
0x8000–0x8002   op:u16 t:u8 f:u8 ops[8]                       = 12 bytes
0x8003–0x8004   op:u16 t:u8 f:u8 ops[8] ops2[8]               = 20 bytes
0x8005–0x8006   op:u16 t:u8 f:u8 nv:u8 ops[8] ops2[8]         = 21 bytes
0x8007–0x8009   op:u16 t:u16 f:u16 nv:u8 ops[8] ops2[8]       = 23 bytes
```

PJSE stores the first eight operand bytes as `Operands` and the second eight as `Reserved1` (its editor labels them "Unk0"–"Unk7"), but every primitive decoder concatenates them into one 16-byte array, and many primitives use bytes 8–15 for real operands. **Treat the operand block as 16 bytes** (`ops[0..15]`); for formats below 0x8003 bytes 8–15 do not exist and decoders must treat them as absent (PJSE substitutes zeros; that substitution must not be written back).

New nodes created in PJSE get operands `FF FF FF FF FF FF FF FF` and a zeroed second block. The all-`FF` first block matters for BHAV calls (it means "pass temps", see primitives.md).

### Opcode

- `0x0000`–`0x00FF`: primitive (see `docs/research/primitives.md`; known ones are 0x00–0x7E).
- `0x0100`–`0x0FFF`: call to a **global** BHAV (group `0x7FD46CD0`, `objects.package`).
- `0x1000`–`0x1FFF`: call to a **private** BHAV (the running object's group).
- `0x2000`–`0x2710`: call to a **semi-global** BHAV (group named by the running object's GLOB resource).
- `0x2711`–`0xFFFF`: never resolves; executing the node raises error 17. Maxis data has a few calls to `0x7FFF`.

The callee's instance number *is* the opcode. Details of call resolution and parameter passing are in primitives.md, "Calling other BHAVs".

### Targets

Targets are node indices (0-based) or one of three special exits:

| Meaning | 8-bit encoding (format < 0x8007) | 16-bit encoding (format ≥ 0x8007) |
|---|---|---|
| Error | `0xFD` | `0xFFFC` |
| Return true | `0xFE` | `0xFFFD` |
| Return false | `0xFF` | `0xFFFE` |

- PJSE normalises 8-bit targets to the 16-bit form in memory (`FD→FFFC`, `FE→FFFD`, `FF→FFFE`; everything else zero-extended) and maps them back on save. On save any non-special 16-bit value is masked with `& 0xFF`, which is lossy if a node index above 0xFF ends up in an old-format BHAV. Our model should keep the raw stored value plus a decoded view.
- `0xFC` in 8-bit format and `0xFFFF` in 16-bit format are **not** given any meaning by PJSE (shown as plain numbers). The VM raises error 1100 "Undefined Transition" for 16-bit `0xFFFF`, as for the Error exit; 8-bit `0xFB` and `0xFC` are node indices like any other ([r3-vm-runtime.md](../research/r3-vm-runtime.md#executing-a-thread)). Maxis data contains none ([r2-bhav-corpus.md](../research/r2-bhav-corpus.md)).
- Targets ≥ node count that are not special exits occur in real data (PJSE calls them "hanging"; PJSE's own test data contains two). They must round-trip. At run time the VM raises error 1104 "Transition to node that does not exist" when one is taken.
- In practice the false target of a primitive that "only returns true" is the error exit; disaSim annotates many primitives "(false = error)", meaning their false branch is taken only on failure. Code routes those false targets to Error: 786 of the 1572 targets in PJSE's 16-bit test BHAVs are `0xFFFC` (and 128 of 256 in its one 8-bit BHAV are `0xFD`).
- Node 0 is the entry point. There is no explicit "next" — every node's flow is fully described by its two targets.

### Node version

One byte per node, present from format 0x8005. It is a per-primitive operand-layout revision; PJSE's help: "It makes a difference to what the operands mean for some opcodes". PJSE knows node-version-dependent layouts for primitives 0x19, 0x1A, 0x1F, 0x24, 0x32, 0x33, 0x69–0x6B, 0x6E and for BHAV calls (≥ 0x100) — see primitives.md. For formats < 0x8005 the node version is implicitly 0. In PJSE's test data, node versions 0–3 occur (0x32 uses 0–3; 0x33 uses 0–2; 0x1F, 0x24 and calls use 0–1).

## Limits

| Quantity | Hard limit from encoding | What PJSE enforces / assumes | Status |
|---|---|---|---|
| Nodes, format < 0x8007 | 253 addressable (0x00–0xFC; 0xFD–0xFF are exits); count field is u16 | 128 (`Add` refuses more) | Origin of 128 unknown — possibly a game limit, possibly PJSE caution. **Unverified** |
| Nodes, format ≥ 0x8007 | 65532 addressable (0x0000–0xFFFB) | 32768 | The game reads the count as signed: 32,767 at most; `0x8000` or more loads no nodes |
| Args | 255 (u8) | — | Calls can only pass 8 values explicitly (4 with data-owner args); see primitives.md |
| Locals | 255 (u8) | — | No lower cap; all 255 work, start at 0, and access past the count raises VM error 8 ([r3-vm-runtime.md](../research/r3-vm-runtime.md)) |
| Temps | not in header | Decoders address temps 0–7 via 3-bit fields; some primitives use temps up to 6/7 | 8 per thread, shared by all frames; index 8 or more raises VM error 2 |
| Call stack depth | not in format | not handled | 1,000 frames; deeper raises VM error 1106 ([r3-vm-runtime.md](../research/r3-vm-runtime.md)) |
| Loop/iteration limit | not in format | not handled | 100,000 nodes per thread (300,000 with simulator global `0x33` bit 0); more raises VM error 1101 |

No per-format limits on args or locals appear anywhere in SimPE; all formats use u8 counts at the same offsets.

## Byte-exact round-tripping notes

- PJSE reads exactly `node count` nodes and ignores anything after them; on save the tail is lost. Our reader must preserve trailing bytes (none were found in the PJSE test data, but R2 must check the corpus).
- PJSE's header reader reads the cache-flags byte when `format > 0x8008` but its writer writes it only when `format == 0x8009`. Any hypothetical format > 0x8009 would lose a byte on save. We should key on `format >= 0x8009` for both directions and flag unknown formats (> 0x8009 or < 0x8000) as warnings while still parsing them by the nearest rule.
- PJSE always recomputes the node count from the node list on save; a resource whose count field disagrees with its payload cannot be represented by PJSE. If R2 finds such resources (e.g. truncated ones), we need a raw fallback.
- Format < 0x8003: no second operand block. Format < 0x8005: no node-version byte. Neither may be synthesised on write.

## Related resources

- **TPRP** (`0x54505250`, same group and instance as the BHAV): names for params and locals. PJSE uses it only for display and pads missing names with `(ParamN)` / `(LocalN)` up to the header counts.
- **BCON / TRCN**: constants and their names, addressed by data owners 0x1A and 0x2F (see primitives.md).
- **STR#** `0x012F` "NamedTree" (Run Tree By Name), `0x0130` "LuaScript" (primitive 0x7E, string index + 1), and many other per-primitive string tables, listed in primitives.md.
- **GLOB**: gives the semi-global group for an object's group; needed to resolve `0x2000+` calls and semi-global data.
