# SimAntics primitives (TS2) — catalogue

R1 output. Operand layouts started from PJSE's per-primitive decoders (`external/SimPE/pjse/pjseCoderPlugin/SimPe BHAV/BhavWizPrim.cs`, which PJSE converted from disaSim2's C source, plus the operand wizards `BhavOperandWiz0x00XX.cs`) and have since been checked against every primitive's handler in the UC executable, which corrected some and added fields PJSE lacks (shown in bold for the animation primitives). Names/enumerations from the string tables in PJSE's `GlobalStrings.package` (dumped with a throwaway DBPF reader; tables listed at the end). The "false exit" and "yields?" columns of the catalogue are read from the UC executable's primitive handlers ([r3-vm-runtime.md](r3-vm-runtime.md)); "world-dependent?" is **judgement**, not something SimPE records: see the legend before relying on it.

Companion: `docs/formats/bhav.md` (node encoding), `docs/research/r1-simpe-notes.md` (gaps and file index).

## Conventions

- Operand bytes are numbered `0..15` across both 8-byte blocks of a node (PJSE's `Operands` + `Reserved1`). Bytes 8–15 do not exist in formats below 0x8003.
- `bN` = byte N; `wN` = u16 LE at N..N+1; `dN` = u32 LE at N..N+3; `bN.x` or `bN&0x..` = bit(s) of byte N.
- `DO(o, v)` = a **data-owner reference**: owner byte at `o`, u16 value at `v`. Two physical shapes occur:
  - **owner-first triple** `[owner][lo][hi]` — e.g. `DO(b6,w7)`. Most primitives.
  - **value-first** `[lo][hi]…[owner]` — e.g. Expression `DO(b6,w0)`, Random `DO(b2,w0)`.
  - A few fields are 8-bit values with an owner (`DO(b5,b7)` in 0x1F).
- Fixed-owner fields: some bytes are always a param/local/temp index (shown as "param `w0`", "temp N").
- "STR# 0xNN" = string table of that instance. Tables ≤ 0x7F-ish are Maxis' behaviour-string tables (group `0x7FE59FD0` in `objects.package`; PJSE ships edited copies in group `0xFEEDF00D`). "Object STR#" tables (0x81 AdultAnims, 0x12D DialogString, 0x12F NamedTree, 0x130 LuaScript, …) live in the object's private, semi-global or global group, selected by a scope field.
- **Operand coverage.** Every handler's operand reads, including those of the operand classes that convert older node versions at load, have been traced. The operand column lists what the game reads; bits it doesn't mention are never read, except the few listed as read with an unknown meaning. `EXTRA_READS` in `crates/simantics-asm/src/prims.rs` records those, so a decompiler keeps exactly the bits the game can observe.
- **False exit**: disaSim annotates many primitives "(false = error)"; those only use the true exit normally, and the false target is taken on failure (Maxis routes it to Error). Other primitives return a meaningful true/false.

### Legend for the classification columns

**False exit** — when the handler takes the false branch. `never` means the handler only returns true (or yields); its failures raise a VM error instead, so a false target on such a node is dead code.

**Yields?** — whether executing the primitive can suspend the calling thread until a later tick.
`yes` / `no` / `maybe` (depends on operands) / `call` (pushes the callee's frame; yields iff the callee does).

**World-dependent?**
- `pure` — reads/writes only the stack frame (params, locals, temps), literals and constants. Testable with no mock.
- `data` — reads/writes object/Sim/global state that a mock world can model as plain data (attributes, object data fields, person data, motives, arrays, relationships, inventory tokens, funds). Testable with a data-only fake.
- `engine` — needs an engine subsystem (routing, animation, rendering, audio, UI, autonomy scoring, object lifecycle, scheduler, RNG). Needs a stub that returns configured results.
- `call` — transfers control to another tree; classify by the callee.

Note: Expression (0x02) and every primitive with `DO(...)` fields is only `pure` if its data owners are pure ones (see the data-owner table's "class" column). The R2 testability pass should classify per node, not per opcode.

**Confidence**: `B` read from the primitive's handler in the UC executable; `H` follows from code/strings/disaSim notes; `M` strong inference from names and Sims 1/FreeSO semantics; `L` guess.

## Data owners (scope encoding)

Shared by every `DO(...)` field. Names are PJSE's STR# 0x84 ("data owners (modified, 23b)", originally from disaSim). PJSE does not validate owner/value combinations; anything 0x34–0xFF is unnamed.

| ID | Name (STR# 0x84) | Value means | Label source | Class | Notes |
|---|---|---|---|---|---|
| 0x00 | My attribute | attribute index | object STR# 0x100 (private) | data | Per-object attribute array |
| 0x01 | Stack Object's attribute | attribute index | object STR# 0x100 (private) | data | |
| 0x02 | My [semi] attribute | attribute index | object STR# 0x100 (semi-global) | data | Exact difference from 0x00 unknown (M: attributes defined by the semi-global) |
| 0x03 | My | object data field | STR# 0x8D ObjectData (114 named) | data | Field 0x0B is the object's ID; many fields are engine-maintained (position, room, flags) |
| 0x04 | Stack Object's | object data field | STR# 0x8D | data | `04:000B` is displayed by PJSE as "Stack Object ID" (alias of 0x0A) |
| 0x05 | Stack Object's [semi] attribute | attribute index | object STR# 0x100 (semi-global) | data | |
| 0x06 | Global | simulator global index | STR# 0x81 Global (60 named) | data | Time of day, game edition flags, etc. Some are engine-driven |
| 0x07 | Literal | signed 16-bit immediate | — | pure | Flag operators use 1-based flag numbers |
| 0x08 | Temp | temp index | — | pure | Temps are per-thread, shared across calls (see calls) |
| 0x09 | Param | param index | TPRP of the BHAV | pure | |
| 0x0A | Stack Object ID | ignored (PJSE shows it only if non-zero) | — | pure | The thread's stack-object register |
| 0x0B | Temp [temp] | temp index *i*; operand is `temp[temp[i]]` | — | pure | Indirect |
| 0x0C | Check tree advert: Range | motive index | STR# 0x86 Motives | data | Check-tree-only advertisement data (L) |
| 0x0D | Stack Object's Temp | temp index | — | data | Another thread's temps (M) |
| 0x0E | My motive | motive index | STR# 0x86 | data | |
| 0x0F | Stack Object's motive | motive index | STR# 0x86 | data | |
| 0x10 | Stack Object's slot | slot index | — | data | Object in that slot (M) |
| 0x11 | Stack Object's motive [temp] | temp index holding motive index | STR# 0x86 | data | Indirect |
| 0x12 | My person data | person data field | STR# 0xC8 PersonData (231 named) | data | |
| 0x13 | Stack Object's person data | person data field | STR# 0xC8 | data | |
| 0x14 | My slot | slot index | — | data | |
| 0x15 | Stack Object's definition | OBJD field | STR# 0xCC ObjectDefinition (211 named) | data | Read-only (M) |
| 0x16 | Stack Obj attribute [param] | param index holding attribute index | — | data | Indirect |
| 0x17 | room [Temp 0] | room data field | STR# 0xDB Room Data | data | Room id in Temp 0 |
| 0x18 | Neighbor in stack object | neighbor data field | STR# 0xDD NeighborData | data | Neighbor ID in stack object register (M) |
| 0x19 | Local | local index | TPRP of the BHAV | pure | |
| 0x1A | Const | packed BCON reference (below) | BCON + TRCN | pure | Constant read; resolves through instance ranges |
| 0x1B | Unused | — | — | — | Sims 1: "Stack Object's Dynamic Sprite Flags [temp]" |
| 0x1C | Check tree advert: Personality variance | motive index | STR# 0x86 | data | (L) |
| 0x1D | Check tree advert: Minimum | motive index | STR# 0x86 | data | (L) |
| 0x1E | My person data [temp] | temp index holding person data field | STR# 0xC8 | data | Indirect |
| 0x1F | Stack Object's person data [temp] | temp index holding field | STR# 0xC8 | data | Indirect |
| 0x20 | Neighbor's person data | person data field | STR# 0xC8 | data | Which neighbor: presumably the one in the stack object (L) |
| 0x21 | Job data [Temp 0,1] | job data field | STR# 0xF3 Job Data | data | Job selected by Temp 0,1 (career GUID / level?) (L) |
| 0x22 | Neighborhood data | field | STR# 0xF9 | data | |
| 0x23 | Stack Object's function | OBJf entry index | STR# 0xF5 | data | (M: whether/which tree implements that object function) |
| 0x24 | My type attribute | attribute index | — | data | Shared by all instances of the type (Sims 1 semantics, M) |
| 0x25 | Stack Object's type attribute | attribute index | — | data | |
| 0x26 | Neighbor's object definition | OBJD field | STR# 0xCC | data | PJSE: "Appears in DisaSim. Not in base objects.package" |
| 0x27 | My temporary token | token data field | STR# 0xFC Inventory/Token Data | data | See 0x33 |
| 0x28 | Stack Object's temporary token | token data field | STR# 0xFC | data | |
| 0x29 | My object array [array] iterator Index | array ID | object STR# 0x118 ArrayName | data | |
| 0x2A | Stack Object's object array [array] iterator Index | array ID | STR# 0x118 | data | |
| 0x2B | My object array [array] iterator Data | array ID | STR# 0x118 | data | |
| 0x2C | Stack Object's object array [array] iterator Data | array ID | STR# 0x118 | data | |
| 0x2D | My object array [array] element at Temp0 | array ID | STR# 0x118 | data | Index in Temp 0 |
| 0x2E | Stack Object's object array [array] element at Temp0 | array ID | STR# 0x118 | data | |
| 0x2F | Const [temp] | packed BCON reference with temp-indexed entry (below) | BCON | pure | |
| 0x30 | My slot [temp] | temp index holding slot | — | data | |
| 0x31 | Stack Objects slot [temp] | temp index holding slot | — | data | |
| 0x32 | Stack Object's [semi] attribute [param] | param index holding attribute index | — | data | |
| 0x33 | Stack Object's master definition | OBJD field | STR# 0xCC | data | Master tile of a multi-tile object |

PJSE's short display aliases: `03:000B` and `04:000B` are "my ID" / "stack object ID"; owners 0x12/0x13 render as "My"/"Stack Object's" + person data label; 0x20/0x26 as "Neighbor's …".

Which fields are writable, what happens on out-of-range indices, and how many temps exist are not in SimPE (R3).

### Constant references (owners 0x1A and 0x2F)

The 16-bit value packs a BCON instance and an entry index. Bit layout (PJSE `ExpandBCON`, matching disaSim):

```
owner 0x1A:  x s s b b b b b  b c c c c c c c      x = instance bit 6 ("extended")
              15 14 13 ........ 7 6 ......... 0     s = scope, b = instance bits 5..0, c = entry 0..127
owner 0x2F:  x s s b b b b b  b b b b b t t t      x = instance bit 10
                                                     b = instance bits 9..0, t = temp holding the entry index
```

Scope `s`: 0 → private (instance += 0x1000), 1 → semi-global (+= 0x2000), 2 → global (+= 0x0100), 3 → no offset (disaSim calls it "FUBAR" and substitutes 0xF5BA; PJSE leaves the raw number). So owner 0x1A can address BCON instances 0x1000–0x107F, 0x2000–0x207F and 0x0100–0x017F with up to 128 entries each; owner 0x2F reaches 0x1000–0x17FF etc. with the entry index taken from temp 0–7. The BCON's group follows the same private/semi-global/global rules as BHAV calls.

### Expression operators (0x02, STR# 0x88)

| ID | Op | Kind |
|---|---|---|
| 0x00 | `>` | compare |
| 0x01 | `<` | compare |
| 0x02 | `==` | compare |
| 0x03 | `+=` | assign |
| 0x04 | `-=` | assign |
| 0x05 | `:=` | assign |
| 0x06 | `*=` | assign |
| 0x07 | `/=` | assign |
| 0x08 | Flag Set? | compare — tests bit `rhs` (1-based) of lhs |
| 0x09 | Set Flag | assign — sets bit `rhs` (1-based) |
| 0x0A | Clear Flag | assign |
| 0x0B | `++ and <` | lhs += 1, then compare lhs < rhs (M, loop counter idiom) |
| 0x0C | `mod=` | assign: lhs := \|lhs\| mod \|rhs\| (UC), never negative |
| 0x0D | `and=` | assign |
| 0x0E | `>=` | compare |
| 0x0F | `<=` | compare |
| 0x10 | `!=` | compare |
| 0x11 | `-- and >` | lhs -= 1, then compare lhs > rhs (M) |
| 0x12 | `or=` | assign |
| 0x13 | `xor=` | assign |
| 0x14 | `abs(rhs)` | lhs := abs(rhs) (disaSim) |
| 0x15 | Assign 32bit Value | copies two adjacent words to two adjacent words; error 19 or 120 if either side isn't two writable words (UC). No 32-bit arithmetic exists |

disaSim's note: "non-comparison operators return false if error". In UC, assignments always exit true and errors throw instead: results wrap to 16 bits (data-owner references always allow the full range, so error 20 does not occur), motive owners are floats clamped to ±100, division by zero raises 38, writes to read-only owners raise 19 ([r3-vm-runtime.md](r3-vm-runtime.md#values)). Operand byte 4 is never read, by the game, PJSE or disaSim (in Sims 1 it is believed to be a signedness flag). The disassembler keeps it for the round trip.

## Calling other BHAVs

A node whose opcode is ≥ 0x0100 calls the BHAV whose instance equals the opcode.

| Opcode range | Scope | Group searched (game) |
|---|---|---|
| 0x0100–0x0FFF | global | `0x7FD46CD0` (objects.package globals) |
| 0x1000–0x1FFF | private | the running object definition's group |
| 0x2000–0x2710 | semi-global | the group named by the running object's GLOB; none without one |
| 0x2711–0xFFFF | — | nothing; the call raises error 17 |

- Opcode 0x0000 in a tree-reference field (event trees etc.) means "none"; PJSE prints `---`.
- The groups belong to the object whose tree table the thread runs on, not to the calling BHAV, so a call inside a global or semi-global tree reaches the running object's private and semi-global trees. Call targets are therefore context-dependent ([r3-vm-runtime.md](r3-vm-runtime.md#finding-the-callee)). PJSE resolves relative to the calling BHAV's own group instead, so it can't resolve such calls.
- The same instance-range rule picks the group for BCON, TPRP and TRCN lookups.

### Parameter passing

The callee's arg count comes from the **callee's** header. The caller encodes values in the 16 operand bytes. PJSE (`BhavWizBhav.opFormat`) recognises four encodings, tested in this order (`nv` = node version, `b12` = operand byte 12):

| # | Condition | Mode | Meaning |
|---|---|---|---|
| 1 | `nv > 0` and `b12 & 3 == 2` | **caller's params** | Callee param *i* = caller's param *i*, for *i* < caller's arg count; remaining params 0 |
| 2 | `b12 & 1 == 1`, except `nv > 0 && b12 == 0xFF` | **data-owner args** ("new format") | Up to 4 args as owner-first triples at bytes 0–2, 3–5, 6–8, 9–11; args 4–7 are 0 |
| 3 | any of bytes 0–7 ≠ 0xFF | **literal args** ("old format") | Up to 8 literal u16 values at bytes 0,2,…,14. With `nv == 0` PJSE shows arg 6's low byte (byte 12, the flag byte) as 0 |
| 4 | bytes 0–7 all 0xFF | **temps** | Callee param *i* = caller's temp *i*, *i* < 8 |

Unresolved details:
- PJSE shows callees with ≥ 9 args as "all zeros" in modes 1 and 2 and "????" beyond the 8th arg otherwise. The VM doesn't zero-fill: it copies the callee's argument count of words from the mode's source and reads past it ([r3-vm-runtime.md](r3-vm-runtime.md#calls-and-arguments)).
- For formats < 0x8003 only bytes 0–7 exist, so literal mode carries at most 4 args and the flag byte doesn't exist (modes 1 and 2 impossible).
- "Temps" mode copies the temps into the callee's params. The temps themselves belong to the thread and are shared by caller and callee (callee writes temps, caller reads them back), which is how most Maxis trees return values.
- Return value: the callee's exit (true/false) selects the caller's branch. An Error exit raises VM error 1100 "Undefined Transition", which shows the in-game error dialog instead of taking a branch ([r3-vm-runtime.md](r3-vm-runtime.md)).

PJSE's wizard writes: mode 4 sets bytes 0–7 to 0xFF; mode 2 writes the triples and sets `b12 |= 1` (and clears bit 1 when `nv > 0`); mode 1 sets `b12 = (b12 & ~1) | 2`; mode 3 clears bit 0 (`nv == 0`) or bits 0–1 (`nv > 0`, keeping 0xFF if `b12 & 0xFC == 0xFC`).

Node-version usage in PJSE's test data: calls with `nv` 0 and 1, and all four modes occur.

### Other code references inside primitives (for xrefs)

| Primitive | Reference | Encoding |
|---|---|---|
| 0x1C Run Tree by Name | tree by name | STR# 0x12F index; scope/search flags (see row) — resolved at run time |
| 0x14 Run Functional Tree, 0x0E Find Best Object | object function | function ID (STR# 0xC9) → object's function table |
| 0x1E Gosub Action | found action | (M) the action chosen by an earlier find-best call |
| 0x0D Push Interaction | TTAB interaction | interaction index in the target's TTAB |
| 0x22 (types 4, 8), 0x69, 0x6A, 0x6B, 0x6E, 0x7A | event tree | u16 tree instance + scope byte (0 private, 1 semi-global, other = global). PJSE resolves the instance by range and only *displays* the scope byte; which one the game honours is unknown |
| 0x7E Lua | Lua script | STR# instance + index (+ objLua resource) |
| 0x1F (types 4, 7), 0x20, 0x2A, 0x32, 0x33, 0x79 | object GUID | `d0`/`d4`/`d5` |
| 0x7C | want GUID | `d3` |

String-table scope flags are encoded differently per primitive (e.g. 0x17 uses decimal offsets 10000/20000; 0x22 uses bits 0x04/0x08 and 0x01/0x02; 0x24 uses 0x01 semi / 0x40 global; 0x7E uses 0x02 private / 0x04 semi with global as default). The assembler should give each primitive a typed decoder instead of a generic one.

## Catalogue

Opcodes 0x00–0x7E have names in Maxis' primitive STR# (0x8B); 60 are live primitives with decoders, 67 are unused/obsolete. Nothing is known above 0x7E.

| Op | Name | Operands | False exit | Yields? | World-dependent? |
|---|---|---|---|---|---|
| 0x00 | Sleep | param `w0` holds tick count | never (B) | yes (B): while param `w0` ≠ 0 | engine: scheduler/clock (H) |
| 0x01 | Generic Sims Call | `w0` call ID, signed (STR# 0xDC names, 0x1F2 descriptions; 0x00–0x91 listed, some from the console game Castaways); IDs the game doesn't have, including any with a non-zero `b1`, raise 42; UC implements `0x00`–`0x54` except `0x07`–`0x09`, `0x0F`, `0x10` ([per call](#0x01-generic-sims-call-in-the-uc-handler)). Inputs/outputs in temps/stack object per call, tabulated from the descriptions in `crates/simantics-ir/src/generic.rs` | per call | maybe (B): only calls 4, 0x12 and 0x1D | engine (H); a few calls are data-only |
| 0x02 | Expression | `DO(b6,w0)` lhs, `b5` operator, `DO(b7,w2)` rhs, `b4` unread | compare → false; assign never (B) | no (B) | pure, or data via owners (H) |
| 0x03 | Find Best Interaction | `w0` motive bitmask (bit n = STR# 0x86 motive n); `b2` is never read (PJSE: worst-motive count and flag; the game takes the count from a global); `b3`: 0x01 after the first pass take the next worst motives, 0x02 only in room in Temp 0, 0x04 include out-of-world objects, 0x08 only nested, 0x10 only current interaction object, 0x20 use location of object in Temp 1 | none found (B) | no (B) | engine: autonomy (H) |
| 0x07 | Refresh | `w0` who (STR# 0xD3), `w2` what (STR# 0xD4) | never (B) | no (B) | engine: render/UI; no-op stub (M) |
| 0x08 | Random Number | `DO(b2,w0)` := random in [0, `DO(b6,w4)`); both owners are words, so a non-zero `b3` or `b7` raises 9; `b8`–`b15` are never read | never (B) | no (B) | engine: RNG; seeded stub (H) |
| 0x0B | Distance | result temp `w0`; from `DO(b3,w4)` if `b2.0` else Me; to Stack Object; `b6&0x02` units 1/100 tile | never (B) | no (B) | engine: positions (data if positions are mocked) (H) |
| 0x0C | Direction | result `DO(b2,w0)` (the owner is read as a word, so a non-zero `b3` raises 9); from `DO(b5,w6)` if `b4.0` else Me; to Stack Object; `b8&0x02` set = degrees, clear = eighth turns 0–7 | never (B) | no (B) | engine: positions (H) |
| 0x0D | Push Interaction | target Stack Object; TTAB owner = param/local `b1` (`b3&0x02` local); interaction = literal `b0`, or `DO(b5,w6)` if `b3&0x10`, or "from last Find Best Action" if `b14&0x02`; priority `b2` (STR# 0xE0; above 3 raises 45); `b3`: 0x01 icon object in local `b4`, 0x08 use name, 0x20 force run check tree, 0x40 link to interaction `DO(b8,w9)`, 0x80 return ID in `DO(b11,w12)`; `b14`: 0x01 pass caller's params 0–3, 0x04 icon object Temp 4,5, 0x08 icon index in Temp 6 else literal `b15`. `b3&0x04` marks the queued interaction as pushed to run immediately: Push Interaction skips the queue-length limits, and Idle for Input may start it at once (below); `b14&0x10` marks the queued interaction as not interruptible that way (RE: `prim_0D_Push_Interaction`, `prim_11_Idle_for_Input`) | queue rejected the push; reason in my object data 0x34 (B) | no (B) | engine: action queue (H) |
| 0x0E | Find Best Object for Function | `w0` function, signed (STR# 0xC9; unknown functions are false); `b2`: 0x01 outside only, 0x02 inside only, 0x04 in the reference's room only, 0x20 not in the reference's room, 0x08 reference `DO(b3,w4)` (else Me), 0x10 in line of sight, 0x40 only in the room in Temp 0, 0x80 ignore lockout (inferred); `b6&0x01` skips objects in object array Temp 1 of the object in Temp 0 (108 if that array is missing) | none found (B) | no (B) | engine: object search (H) |
| 0x0F | Break Point | reads `DO(w2,w0)` (the owner is a 16-bit word here), then raises 62 "Tree break encountered." if it is ≠ 0 and `b4.0` (disabled) is clear. The read comes first, so owner word `0xFFFF`, which the data-owner reader answers with error 91 "Hit Break Point Primitive.", raises 91 even when disabled (H) | never (B) | no (B) | pure (debug no-op) (M) |
| 0x10 | Find Location For | `b2&0x08`: object `DO(b4,w5)` relative to `DO(b7,w8)`; else object = Stack Object, relative to the object in local `b1` if `b2&0x01`, else Me; `b0` behaviour (STR# 0xEF; 5–8 take slot `w10`: 5 param, 6 local, 7 the reference's slot, 8 a second slot list); `b3` excluded facings (bit n skips direction n), read for every behaviour but 1; `b2`: 0x02 clear = prefer empty, 0x04 user editable, 0x10 level ground, 0x20 empty border, 0x40 begin in front of refobj, 0x80 line of sight to center | no location (B) | no (B) | engine: placement (H) |
| 0x11 | Idle for Input | param `w0` = ticks (signed index), counted down one per tick. When the Sim has input pending: with `w2` = 0 it returns true so the tree can end; with `w2` ≠ 0 and interactions queued it takes the head of the main queue and starts it itself (thread switches, result "continue"). Once it has started one (its node state word is then 1) it does so again only if that interaction was pushed with Push Interaction `b3&0x04`, person data 0x22 is 0, and the Sim's interaction at person +0x5DC wasn't pushed with `b14&0x10`. `b4.0` instead starts the head of the sub-queue after evaluating it, and then nothing else is read | never (B) | yes (B): while ticks remain; pushes the next queued interaction | engine: scheduler/queue (H) |
| 0x12 | Remove Object Instance | `w0` 0 Me, 1 Stack Object, 2 none (object ID 0), else raises 9; `b2.0` return immediately; `b2.1` clear = clean up all tiles | object missing or a protected GUID (B) | yes (B): removing Me, unless `b2.0` | engine: object lifecycle (H) |
| 0x13 | Make New Character | `b9.0` has parents: parent 1 `DO(b6,w7)` (`b9.1` = neighbor ID), parent 2 `DO(b3,w4)` (`b9.2` = NID), child count in Temp 0 (1–10, else 118), `b15.0` set = no birth message; otherwise age, gender and skin tone in locals `b1`, `b2`, `b14` (≤ 0 random; skin 0–3, else 158) and a further local `b0` passed to the new Sim; person data from GUID Temp 0,1 (`b9.3`) or temp token (`b9.4`); `b9.6` thumbnail: outfit GUID `d10`, or from Temp 2,3 (`b9.7`); `b9.5` (PJSE: from bin) is never read | creation failed (B) | maybe (B): while the children are created, if `b9.0` (has parents) | engine (H) |
| 0x14 | Run Functional Tree | `w0` function, signed (STR# 0xC9); `b2`: 0x01 change icon, 0x02 pass caller's params, 0x04 check tree only | callee's; also no tree for the function (B) | call (B) | call; function-table lookup (M) |
| 0x16 | Turn Body | `w0` mode (STR# 0xD8; above 0x1A raises 39); modes 0x13–0x18 face slot `b5` of `DO(b2,w3)` (0x16–0x18 face away); `b10&0x01` (nv 0: `b8`) goes to the turn controller, meaning unknown | turn towards an object failed (B) | yes (B): until the turn completes | engine: animation (H) |
| 0x17 | Play / Stop Sound Event | `w0` sound string in STR# 0x4132 (≥ 10000 global, ≥ 20000 semi-global — decimal offsets); negative: the scope by its magnitude and the entry from `DO(b6,w7)`; `b4`: 0x40 stop, 0x02 source Stack Object (else Me), and `b4` = 0xFF plays from Me; `w2` (rate), `b5` (volume) and `b4&0x10` (auto vary) are never read | never (B) | no (B) | engine: audio; no-op stub (H) |
| 0x19 | Alter Budget | `b6` expense type (STR# 0xF0); `b4`: 0x01 test only, 0x02 negate the amount (earn instead of spend), 0x04 multiplier from Temp 2, 0x08 (nv ≠ 0) amount is Temp 2 × 10,000 + Temp 3 (UC); amount owner `b0` (0 literal, 1 param, 2 local, else `b1` is the owner) value `w2`; multiplier `w7` (0 = 1) | a non-negative amount (after the negation) larger than the funds (B) | no (B) | data: family funds (M) |
| 0x1A | Relationship | nv 0: var `b0` (global STR# 0x102); value `DO(b4,w6)`; pair `b1` (0 Me → stack object, 1 stack object → Me, 2 stack object → object in local `b3`, 3 the reverse, other values as 0 without neighbor IDs); `b2`: 0x01 fail if too small, 0x02 use neighbor IDs, 0x04 write (set var from value, else read it). nv ≥ 1: var `b0`; objects `DO(b2,w3)` → `DO(b5,w6)`; value `DO(b8,w9)`; `b1`: 0x01 fail if too small (else grow), 0x02 neighbor IDs, 0x04 write, 0x08 don't check 2nd object | missing / too small | no (B) | data: relationships (H) |
| 0x1B | Go To Relative Position | target Stack Object; `b2` location, signed, STR# 0x82 index − 2 (−2 on top of, −1 anywhere near, 0 in front of, …); `b3` direction, signed, STR# 0x83 index − 2; `b6`: 0x02 no failure trees, 0x04 allow different altitudes | route failed (B) | yes (B): every tick until the route ends; failure trees run as calls | engine: routing (H) |
| 0x1C | Run Tree by Name | name = STR# 0x12F entry `(b4 \| b2.6<<8) − 1` (`b2.7` and `w0` are never read); string scope `b2.0` global / `b2.1` semi / else private; search private always, semi unless `b2.3`, global unless `b2.2`; `b5` how (STR# 0xDE: run in my stack, run in stack object's stack, push onto my stack, push onto my stack by GUID in Temp 0,1; above 3 raises 44); `b2.5` pass caller's params 0–3; `b2.4` (without `b2.5`) 3 args `DO(b6,w7)`, `DO(b9,w10)`, `DO(b12,w13)`; neither: the thread's temps ([r3-vm-runtime.md](r3-vm-runtime.md#run-tree-by-name)) | callee's / not found (B) | call (B) in push modes (`b5` 2, 3); modes 0, 1 return at once | call; dynamic target (H) |
| 0x1D | Set Motive Change | `b3.0` clear all; else my motive `b2` (STR# 0x86) changes by `DO(b0,w4)` per hour, stopping at `DO(b1,w6)`; `b3.1` auto clear | never (B) | no (B) | data: motive deltas (M) |
| 0x1E | Gosub Action | `w0` action, signed (STR# 0x1FE; above 3 raises 13) | no stack object (B) | call (B): action 0 pushes the last Find Best Action's tree; actions 1–3 return an invalid status, which stalls the thread on this node | call (M) |
| 0x1F | Set to Next | `b4&0x7F` search type (STR# 0xA4, 0x00–0x37); `b4.7` result into `DO(b5, b7)` (8-bit value) instead of Stack Object; GUID `d0` for types 0x04/0x07; local `b6` for types 0x09/0x22; Temp 0 for types 0x0C, 0x11, 0x16, 0x17, 0x19, 0x1C, 0x1F, 0x25 and 0x27, Temps 0 and 1 for types 0x12, 0x23, 0x24 and 0x26, param 0 for type 0x06 (B: `prim_1F_Set_to_Next`). Type 0x26 walks the object definitions instead of objects: the destination is an index cursor, the search takes the next definition at or after it whose selector category (OBJD `0x4B`) equals Temp 0 and sub-category (`0x4C`) equals Temp 1 (negative = any), writes the index + 1 to the destination and the definition's GUID to Temps 2 and 3, and is false when none is left (B); `b8.0` include disabled objects, `b8.1` require object data field `w9` (STR# 0x8D) == `w11`, `b8.2` skip the field 0x6B (tree_table_override_data) test. Node version 0 is converted when the BHAV loads: `b8` bits 0x01, 0x02 and `w9`, `w11` are cleared ([details](r3-vm-runtime.md#data-primitives)) | no next found | no (B) | data/engine: object & neighbor enumeration (H) |
| 0x20 | Test Object Type | object `DO(b6,w4)` is GUID `d0`; `b7`: 0x01 check original GUID, 0x02 incoming ID is neighbor ID, 0x04 replaces the test: true if some object definition has GUID `d0`, which is then written to Temp 0 (low word) and Temp 1, false (nothing written) if none; the object is evaluated but not used. GUID `0x4C7CAB2B` is replaced by a value from Me before either test, meaning not traced (B: `prim_20_Test_Object_Type`) | not that type, or no such definition (B) | no (B) | data: object registry (H) |
| 0x21 | Find 5 Worst Motives | Temp 0–4 := result; whose `w4` (STR# 0x99: my / stack object's / target object's); type `w6` (STR# 0xA5) | never (B) | no (B) | data: motives (M) |
| 0x22 | UI Effect | `b0` type (STR# 0x1F0); types ≠ 8: window ID `w1` (STR# 0x96, scope `b5` 0x01 global / 0x02 semi) and effect string `w3` (scope `b5` 0x04 global / 0x08 semi), both looked up for every such type (an empty string raises 125); type 8: TNS ID `DO(b13,w11)`; types 4/8: event tree `w8`; `w6` (PJSE: start) and `b10` (scope) are never read | never (B) | no (B) | engine: UI (H) |
| 0x23 | Camera Control | `b4`: 0x01 stack object visible, 0x08 center, 0x20 timeout from Temp 0 (else `w0`), 0x40 clear = slow down; `b3` zoom (1 far, 2 mid, 3 near) | never (B) | yes (B): two ticks, unless a camera action is already running | engine: camera (H) |
| 0x24 | Dialog | `b5` type (STR# 0xD9, descriptions 0xDA); strings from object STR# 0x12D, 1-based (0 = none), scope `b8` 0x01 semi / 0x40 global / else private: title `b6`, button 1 `b3`, button 2 `b4`, message `b2` (nv 0) or `w13` (nv ≥ 1), button 3/cancel `b0` (nv 0) or `b0 \| b2<<8` (nv ≥ 1); `b8` take index from temp: 0x02 message, 0x04 btn 1, 0x08 btn 2, 0x10 title, 0x20 btn 3; `b7`: bit 0 set = don't wait for user, bits 1–3 icon type (STR# 0xF4; 3 → BMP 5000+`b1`, 4 → string `b1`), bits 4–6 result/TNS-ID temp, bit 7 set = don't block simulation; TNS: style `b12` (STR# 0x1F3), priority `b9`+1, timeout `b10`; `b11` first local passed through | which button (B) | yes (B): until answered, unless `b7.0` | engine: UI; scripted-answer stub (H) |
| 0x25 | Test Sim Interacting With | none (Me vs Stack Object) | not interacting | no (B) | data: interaction state (M) |
| 0x2A | Create New Object Instance | what: GUID `d0`, or `b5`: 0x04 neighbor in stack object (a Sim), 0x40 GUID from my temp token, 0x80 GUID in Temp 0,1; where `b4` (STR# 0xA7; 0x04 stack object's slot `b9`, 0x08/0x09 relative to local `b6`, 0x0A slot `b9`; above 10 places nowhere); how `b5&3` (STR# 0xA8); `b5`: 0x08 fail if tile occupied, 0x10 pass Temp 0 to main, 0x20 take the stack object's facing; `b10`: 0x01 move in a new Sim, 0x02 copy design-mode materials from object in Temp 5. On success the new object becomes the caller's Stack Object, set just before the true return; a failure leaves it unchanged (B) | creation failed | no (B); whether the new object's init runs inline is open | engine: object lifecycle (H) |
| 0x2D | Go To Routing Slot | if `b4.1`: slot in temp `w0`; else by `w2`: 0 param `w0`, 1 literal `w0`, 2 global slot `w0`, 3 local `w0` (else 37); `b4`: 0x01 no failure trees, 0x08 allow different altitudes, 0x10 pass `w11` (else 0); `w9` and `w11` go into the route, meanings unknown; `b4&0x04` (PJSE: ignore destination footprint) is never read. Node version 0 is converted when the BHAV loads: `w9`, `w11`, `b13` := old `w7`, `w9`, `b11` | route failed (B) | yes (B): every tick until the route ends; failure trees run as calls | engine: routing (H) |
| 0x2E | Snap | `w2` snap type (STR# 0xCF; 5 and above raise 36); `w0` = param index (type 0) or slot (types 3/4), Temp 0 if `b4&0x08`; `w10` == 1 Me's own position from the stack object's slot in Temp 1; `b4`: 0x02 ask Sim to move, 0x10 test only. Node version 0 is converted when the BHAV loads: `w10` := old `w8` | failed (B) | no (B) | engine: placement (H) |
| 0x30 | Stop ALL Sounds | `w0` 0 = Me, else Stack Object | never (B) | no (B) | engine: audio; no-op stub (H) |
| 0x31 | Notify the Stack Object out of Idle | none | never (B) | no (B) | engine: wakes another thread (M) |
| 0x32 | Add/Change the Action String | `b9` == 0 → string mode: object STR# 0x12E entry `w14`−1, or Temp 0 if `b2&0x10`; scope `b2` 0x04 global / 0x08 semi; `b3`: 0x01 disabled (propagating), 0x02 disabled (non-propagating), 0x04/0x08 Temp 4/Temp 5 as parameters of the name, 0x10 to sub-queue. `b9` ≠ 0 → icon mode: icon index `b10` or Temp 1 (`b2&0x80`); `b2&0x20` thumbnail outfit GUID `d5` (or Temp 2,3 if `b2&0x40`), else icon object `DO(b11,w12)`; `b3&0x20` icon to sub-queue. Older node versions are converted when the BHAV loads: the index moves from `b4` to `w14` (nv < 2), and the flags a version lacks are cleared (`b3` 0x01 before 1, 0x10 before 3, 0x20 before 4) | never (B) | no (B) | engine: UI/queue (H) |
| 0x33 | Manage Inventory | see subsection below | not found / failed | no (B) | data: inventory tokens (M) |
| 0x69 | Animate Object | object `DO(b6,w7)`; anim `w0` in object STR# 0x86 ObjectAnims (or param `w0` if `b2&0x04`); **speed `b3`**, signed in 1/32 steps (0x20 = normal, negative = backwards, 0 is error 126); event tree `w4`; `b9` scope, not read by the game; `b2`: 0x01 flip, 0x02 speed Temp 2 (/32), 0x08 interruptible, 0x10 start at tag Temp 0, 0x20 loop count Temp 1 (error 112 if 0 or below −1), 0x40 set = no blend out, 0x80 set = no blend in; `b10`: 0x01 flip from Temp 3, **0x02 Temp 5 is a Sim whose age picks the animation variant**, 0x04 sync to caller, 0x08 align blend-out, **0x20 use the tree owner's animation list**, 0x80 not hurryable; 0x10 and 0x40 are read only in a rare path, meaning unknown. Priority and weight are fixed. Node version not read | never (B) | no (B): starts the animation and continues | engine: animation (H) |
| 0x6A | Animate Sim | anim `w0` in the object STR# named by `b6` (any *Anims table; 0x80 = global AdultAnims) or param `w0` if `b2&0x04` (error 8 out of range); **speed `b3`** as 0x69; event tree `w4`; `b7` scope, not read by the game; `b2` as 0x69 except 0x20, which the game doesn't read (PJSE/Edith: transition to idle); `b8`: 0x01 flip from Temp 3, 0x02 sync to last anim, **0x04 rotation Temp 4 × −45°**, **0x08 align to the second stored time (as 0x69's align blend-out)**, 0x10 controller is anim source, 0x20 not hurryable; 0x40/0x80 not read; IK object `DO(b9,w10)` (none if both 0); priority `b12` signed, clamped 0–3 (0 low, 1 medium, 2 high, 3 is valid too); **weight `b13`**, signed percent, 0/negative/above 100 = 100% (so 0xFF = default); `b14`, `b15` not read | interrupted, or the animation request was lost (B) | yes (B): until the animation completes | engine: animation (H) |
| 0x6B | Animate Overlay | object `DO(b6,w7)`; table `b9` (as 0x6A), anim `w0`/param; **speed `b3`** as 0x69; **weight `b10`** as 0x6A's `b13` (0xFF in every Maxis node); event tree `w4`; `b14` scope, not read; `b2` as 0x69; `b15`: 0x01 flip from Temp 3, **0x02 rotation Temp 4, 0x04 Temp 5 Sim for the age variant, 0x08 IK object from Temp 6**, 0x10 sync, 0x20 align blend, 0x40 tree owner's animation list, **0x80 controller is anim source**; priority `b11` clamped 0–4, `b12.0` not hurryable. Node version 0 is converted when the BHAV loads: `b11` := old `b12` (priority), `b12` and `b13` := 0 | never (B) | no (B) | engine: animation (H) |
| 0x6C | Animate Stop | object `DO(b3,w4)`; `b7` == 0: anim `w0` in table `b6` (or param), else stop type `b7` (STR# 0x1ED); `b2`: 0x02 blend out, 0x01 flip / 0x08 flip from Temp 3, **0x10 Temp 5 Sim for the age variant**, 0x20 short blend out (0.3 × blend time), 0x40 both normal and flipped; priority `b8`, 0 = any. Node version not read | never (B) | no (B) | engine: animation (H) |
| 0x6D | Change Material | target `DO(b5,w6)`; material `w0` in object STR# 0x88 (scope `b2` 0x02 global / 0x04 semi), Temp 0 if `b2&0x10`, from source object if `b2&0x08`; mesh group `w3` in STR# 0x87 (scope `b2` 0x40 global / 0x80 semi), Temp 1 if `b2&0x20`, −1 = whole model; `b2.0` mesh from source; source `DO(b8,w9)`; `b13`: 0x01 moving texture, 0x02 screenshot, 0x20 screenshot with success in Temp 2, and pictures from temps: 0x04 portrait (Temps 0–2), 0x08 painting (Temps 4,5), 0x10 composite (Temps 0–3); the screenshot and portrait modes skip the material. The screenshot, portrait and composite modes (`b13` 0x02, 0x20, 0x04, 0x10) write the new picture's ID to Temp 4 (low word) and Temp 5 (B). Node versions below 3 are converted when the BHAV loads by clearing the picture bits they lack (0x04 before 1, 0x08 before 2, 0x10 before 3) | never (B) | maybe (B): screenshot modes (`b13` 0x02, 0x20) until the capture finishes | engine: render (H) |
| 0x6E | Look At | target `DO(b1,w2)` unless `b0&0x80` (camera); slot type `b14`, slot `b8`; `b0.0` stop; duration `w6` (−1 no limit) or Temp 0 (`b0&0x10`); event tree `w9`; `b11` scope is never read; `b0`: 0x02 clear = allow early exit, 0x04 include spine, 0x08 toward speed from Temp 1, 0x20 ignore room, 0x40 ignore frustum; speeds toward 2×`b4`, away 2×`b5` (Temp 1 if `b15&0x02`, else Temp 2 if `b15&0x01`), `b15&0x04` not hurryable. Node version 0 is converted when the BHAV loads: its single speed `w4` is halved into both, and `b0&0x08` sets `b15&0x02` | other room, out of view or missing bone (B) | no (B) | engine: animation/IK (H) |
| 0x6F | Change Light | target `DO(b2,w3)`; light `b8` (object STR# 0x8E; 0xFF = all on object); fade ticks `w5` or Temp 1 (`b1&0x01`); intensity `b7`% or Temp 0 (`b1&0x02`) | never (B) | no (B) | engine: render (H) |
| 0x70 | Effect Stop/Start | `b0` type (STR# 0x1EC); target `DO(b1,w2)`; slot type `b9`, slot `b6`; effect `w4`, signed, in object STR# 0x8F (−1 = default), or Temp 0 if `b10&0x08`, scope `b10` 0x01 global / 0x02 semi; effect ID Temp 1 if `b10&0x40`; icon: `b10` 0x04/0x10/0x20 → `DO(b12,w13)` (object / neighbor ID / conversation, sheet `b15` in STR# 0x95), `b11` 0x04 GUID Temp 4,5, 0x10 Temp 6, 0x20 want/fear balloon of the Sim `DO(b12,w13)` from Temps 4,5; `b11` 0x01 and 0x02 also go to the icon, meanings unknown; `b10&0x80` priority; `b11&0x08` model Temp 6 | never (B) | no (B) | engine: effects (H) |
| 0x71 | Snap Into | object `DO(b0,w1)` into `DO(b3,w4)` slot `b6` (Temp 0 if `b11.0`); `b11`: 0x02 test only, 0x04 reset root bones. Node version 0 is converted when the BHAV loads: `b11` := old `b9` | failed (B) | no (B) | engine: slots (H) |
| 0x72 | Assign Locomotion Animations | `w0`: 0 pop all, 1 pop, else push object STR# 0x84 entry `w0`−2 (scope `b2` 0x04 global / 0x02 semi); `b2&0x01` marks the pushed set, meaning unknown | never (B) | no (B) | engine: animation state (H) |
| 0x73 | Debug | `b13` type (STR# 0x1EB); types 0 and 6: print object STR# 0x132 entry `b12` (type 6 to the cheat console, entry `b12`+1; scope `b14` 0x02 global / 0x01 semi) with args `DO(b0,w1)`, `DO(b3,w4)`, `DO(b6,w7)`, `DO(b9,w10)`; others toggle debug windows | never (B) | no (B) | pure (no-op stub); type 6 runs a cheat (L) |
| 0x74 | Reach/Put | `b10`: 0 pick up `DO(b3,w4)`, 1 put into slot `b6` (or Temp 0, `b9.0`) of `DO(b3,w4)`, else put on the floor; object anim `w13` (STR# 0x86, 0xFFFF none), or "o-generic-resettozero-pose" if `b9&0x10`; grasp anim `w11` (STR# 0x81, 0xFFFF none); `b9`: 0x02 handedness Temp 3, 0x04 age-specific object anim, 0x08 reach animation STR# 0x92 entry `b15` (else chosen by distance and height) | failed (B) | yes (B): until the reach/put completes | engine: animation/slots (H) |
| 0x75 | Age | new age `b0` (STR# 0x1F4); `b1` (PJSE: age from Temp 0) is never read | never (B) | no (B) | engine: Sim age change (M) |
| 0x76 | Array Operation | `b2` 0 my / non-zero stack object's array (PJSE writes 0x02); array ID `w3` (object STR# 0x118); `b1` op: 0 clear, 1 get size → V, 2 set size V, 3 set all V, 4 unshift V, 5 push V, 6 insert V at I, 7 shift, 8 pop, 9 remove at I (none of them write V), 0x0A find V from I on and write its position to I, 0x0B swap V, I, 0x0C sort high→low, 0x0D sort low→high; V = `DO(b5,w6)`, read for every operation; I = `DO(b8,w9)` | only op 0x0A, value not found; empty / out of range throw 109 (B) | no (B) | data: object arrays (H) |
| 0x77 | Message | message `DO(b15,w1)`; target `DO(b5,w6)` if `b4&0x02`, else group `b3` (0 selectable Sims, 1 +neighbors, 2 +NPCs, 3 neighbors, 4 NPCs, 5 all Sims, 6 objects, 7 everything); area `b0` (0 room: same or `DO(b5,w6)` if `b4&0x01`; 1 same level; 2 lot; 3 inside; 4 outside); priority `b8`; user data `DO(b9,w10)`, `DO(b12,w13)` | no recipient matched (without `b4&4`) (B) | no (B) | engine: runs other objects' message handlers (M) |
| 0x78 | RayTrace | from `DO(b1,w2)` slot type `b4` slot `b5`; `b0` 0: to `DO(b8,w9)` slot type `b11` slot `b12`, 1: straight up, above 1: false without tracing; `b15.0` ignore windows; result Temp 0 | blocked (B) | no (B) | engine: world geometry (H) |
| 0x79 | Change Outfit | target `DO(b9,w10)`; source `b0`: 0x01 stack object, 0x02 GUID `d4`, 0x40 GUID Temp 0,1, else own outfits; outfit `b8` (STR# 0xFA) or index `DO(b1,w2)` if `b0&0x04`; `b0`: 0x10 rebuild current, 0x20 clear GUID pointers in person data, 0x08 save | never (B) | no (B) | engine: render + Sim data (M) |
| 0x7A | On Timer | `b15` 0 start (writes the new timer's ID to Temp 0, B) / 1 modify / 2 delete; ticks `w0` or Temp 1 (`b5&0x08`); event tree `w3`; start: args `b5.0` caller's params, else `DO(b6,w7)`, `DO(b9,w10)`, `DO(b12,w13)`; `b5`: 0x02 looping, 0x04 reset ticks (modify). `b14` is no scope (PJSE): it is read only as part of the third argument | never (B) | no (B) | engine: timers (H) |
| 0x7B | Cinematic | scene `w0` in object STR# 0x97 (scope `b5` 0x20 global / 0x40 semi) or `DO(b6,w7)` if `b5&0x10`; array `DO(b9,w10)`; flip `b5.0` / Temp 0 if `b5&0x02`; `b5`: 0x04 start animations now, 0x08 show entire house, 0x80 a fourth flag, meaning unknown | start failed (B) | no (B): does not wait for the cinematic | engine: camera (H) |
| 0x7C | Want Satisfy | Sim `DO(b0,w1)` (a neighbor ID if `b13.0`); want GUID `d3`; argument `DO(b7,w8)` by want type: a parameter, a target Sim (neighbor ID if `b13.1`), an object, or a raw value; level `DO(b10,w11)` | want system says no (B) | no (B) | data: wants (M) |
| 0x7D | Follow Sim (PJSE/disaSim also call it "Influence (Uni)") | none: the handler reads no operand (PJSE: target `DO(b0,w1)`, result into my (`b5` = 0) / stack object's object array `w3`) | always (B): handler is a `return 0` stub | no (B) | engine (L) |
| 0x7E | Lua | `w0` STR# instance; `w2` entry + 1 (0 = none); `b4`: 0x01 the entry names an objLua script (else the entry's description holds the source), 0x02 private (wins over 0x04), 0x04 semi-global (neither = global), 0x08 pass 3 args `DO(b6,w7)`, `DO(b9,w10)`, `DO(b12,w13)`; nothing else is read | script result, default true; script errors throw (B) | no (B): runs synchronously | depends on the script; Lua API (H) |

### 0x33 Manage Inventory

The most irregular layout; PJSE has the only decoder.

- Option byte: `b0` for nv ≥ 1; for nv 0 PJSE remaps it as `((b0 & 0x3C) << 1) | (b0 & 0x83)` first.
  - bits 0–2: inventory type (STR# 0x1EF); types 1–3 take an ID `DO(b1,w2)`.
  - bit 3: counted (operation names from STR# 0x1E4) vs singular (STR# 0x1E5).
  - bits 4, 5: token-type modifiers (visible/memory) combined with category flags.
  - bit 7: reversed search.
- `b4`: operation. Counted 0x00–0x0B (add/remove/find… by GUID or index), singular 0x00–0x13 (find, add, remove, read into temp token, save temp token, get/set property, set-to-next, create object from token, …).
- `d5`: token GUID (0 = stack object's GUID) for GUID-based operations.
- `b9`: token category byte (nv ≥ 2; otherwise implied 0x0C), labels STR# 0x1EE.
- Index `DO(b10,w11)`; second index `DO(b6,w7)` (overlaps the GUID; only for ops that don't use a GUID); property number `DO(b10,w11)`; value/count `DO(b13,w14)`; "from inventory" type `b6&7` with ID `DO(b13,w14)` for copy ops.

Operand meaning depends on (`b0` bit 3, `b4`); the disassembler needs a per-operation table (see `WizPrim0x0033` and `BhavOperandWiz0x0033.cs`).

### 0x01 Generic Sims Call in the UC handler

The UC handler (`prim_01_Generic_Sims_Call`) switches on the call ID directly and implements `0x00`–`0x54` except `0x07`–`0x09`, `0x0F` and `0x10`; those and every ID above `0x54` raise 42, so the higher IDs Maxis' tables name (from the console game) never run on PC. `0x1A` and `0x50` share one implementation. Per call, from the handler's own code (B):

- **Temps read / written**: the temps the handler reads and writes itself. The helper functions it calls (last column) receive Me and may use more temps, so a temp missing here is not proof that the call ignores it.
- **Stack object**: the handler reads the frame's stack object.
- **False**: whether the call can take the false exit (`never`: it only returns true or yields, so its false target is dead).
- **Yields**: the call can return yield.

| Call | Name | Temps read | Temps written | Stack object | False | Yields | Helpers |
|---|---|---|---|---|---|---|---|
| `0x00` | exit lot | 0 | — |  | never |  | 6 |
| `0x01` | center view on stack object | — | — |  | never |  | 0 |
| `0x02` | set action icon to stack object | — | — | yes | never |  | 1 |
| `0x03` | uncenter view | — | — |  | never |  | 0 |
| `0x04` | add to family | 0, 1 | 0 | yes | yes | yes | 9 |
| `0x05` | combine assets of family in temp | 0 | — |  | yes |  | 0 |
| `0x06` | remove from family | — | — | yes | yes |  | 2 |
| `0x0A` | disable build and buy | — | — |  | never |  | 0 |
| `0x0B` | enable build and buy | — | — |  | never |  | 0 |
| `0x0C` | get distance to camera in temp | — | 0 | yes | never |  | 4 |
| `0x0D` | abort interactions | — | — | yes | never |  | 1 |
| `0x0E` | set house radio station | 0 | — |  | never |  | 0 |
| `0x11` | swap lot | 0 | 2 |  | never |  | 1 |
| `0x12` | set simulator speed | 0 | — |  | never | yes | 1 |
| `0x13` | swap lot to lot of family | 0 | 2 |  | never |  | 3 |
| `0x14` | swap lot via family in temp | 0 | 2 |  | never |  | 3 |
| `0x15` | add child to family relationship array | 0, 1 | — |  | never |  | 1 |
| `0x16` | add spouse to family relationship array | 0, 1 | — |  | never |  | 1 |
| `0x17` | remove from family relationship array | 0, 1 | — |  | never |  | 1 |
| `0x18` | preload new sim age | 0 | — |  | never |  | 2 |
| `0x19` | set selected sim | 0 | — |  | never |  | 5 |
| `0x1A` | start lot transition | 0, 1 | 2 |  | never |  | 4 |
| `0x1B` | get number of community lots in | — | 0 |  | never |  | 1 |
| `0x1C` | perform money effect | 0, 1, 2 | — |  | never |  | 6 |
| `0x1D` | preload visitor | 0, 1 | — |  | never | yes | 3 |
| `0x1E` | preload clothing | 0 | — |  | never |  | 2 |
| `0x1F` | preload object | 0, 1 | — |  | never |  | 9 |
| `0x20` | get outfits information | 0, 1, 2, 3 | 1 |  | never |  | 9 |
| `0x21` | update footprint | — | — | yes | never |  | 1 |
| `0x22` | get distance between lots | 0, 1 | 2 |  | never |  | 5 |
| `0x23` | get zoning type | 0 | 1 |  | never |  | 1 |
| `0x24` | get id of family in lot | 0 | 1 |  | never |  | 1 |
| `0x25` | lot transition done | — | — |  | never |  | 6 |
| `0x26` | unlink character | 0 | — |  | never |  | 1 |
| `0x27` | force recalc of wants | 0, 1, 2 | — |  | never |  | 9 |
| `0x28` | game state transition control | 0 | — |  | never |  | 6 |
| `0x29` | facial overlay zits toggle | 0 | — | yes | yes |  | 4 |
| `0x2A` | sim fitness update | — | — | yes | never |  | 9 |
| `0x2B` | is it ok to idle here | 0 | — |  | yes |  | 17 |
| `0x2C` | hide unhide puck | 0 | — |  | never |  | 6 |
| `0x2D` | copy last name | 0 | — | yes | never |  | 9 |
| `0x2E` | set sim hair override | 0, 1, 3 | — | yes | yes |  | 16 |
| `0x2F` | clear sim hair override | — | — |  | yes |  | 8 |
| `0x30` | get remapped neighbor id | 0 | 1 |  | never |  | 7 |
| `0x31` | can change footprint | 0 | — | yes | yes |  | 5 |
| `0x32` | extract money from other lot | 0, 1, 2, 5 | 3, 4 |  | never |  | 10 |
| `0x33` | show info on lot loading screen | 0 | — |  | never |  | 6 |
| `0x34` | wall in front | 0 | 1 |  | yes |  | 17 |
| `0x35` | set facial overlay state | 0, 1, 2, 3, 4 | — | yes | yes |  | 10 |
| `0x36` | add want slot | 0 | — |  | never |  | 2 |
| `0x37` | add fear slot | 0 | — |  | never |  | 2 |
| `0x38` | add want lock | 0 | — |  | never |  | 2 |
| `0x39` | reset num want and fear slots | 0 | — |  | never |  | 2 |
| `0x3A` | get num want and fear slots | 0 | 1, 2, 3 |  | never |  | 2 |
| `0x3B` | apply face geometry override | — | — |  | yes |  | 23 |
| `0x3C` | set skin tone | 0, 1, 3 | — | yes | yes |  | 26 |
| `0x3D` | add external outfit to family clothing | 0, 1, 2 | — |  | yes |  | 12 |
| `0x3E` | manipulate available family funds | 0, 1, 2, 3, 4 | 2, 3 |  | never |  | 2 |
| `0x3F` | disable screen rendering | 0 | — |  | never |  | 1 |
| `0x40` | set time | 0, 1, 2, 3, 4, 5 | — |  | never |  | 0 |
| `0x41` | node consolidation init object | — | — |  | never |  | 0 |
| `0x42` | node consolidation motive decay in range | — | — |  | never |  | 5 |
| `0x43` | pause router and call tree | 0, 1, 2, 3 | — |  | yes |  | 5 |
| `0x44` | check stack objects placement | — | — | yes | yes |  | 3 |
| `0x45` | vampirism | — | — |  | yes |  | 1 |
| `0x46` | add shopping clothing to family | 0, 1 | — | yes | yes |  | 18 |
| `0x47` | override tree table | 0, 1, 2 | — |  | yes |  | 1 |
| `0x48` | perform money div mod effect | 0, 1, 2 | — |  | never |  | 6 |
| `0x49` | update wall adjacency flags | 0 | — |  | never |  | 1 |
| `0x4A` | get remapped lot id | 0 | 1 |  | never |  | 6 |
| `0x4B` | get remapped family id | 0 | 1 |  | never |  | 7 |
| `0x4C` | is work outfit id valid | 0, 1 | — |  | yes |  | 8 |
| `0x4D` | lycanthropy | — | — |  | yes |  | 1 |
| `0x4E` | apply special outfit | 0, 1, 2 | — |  | yes |  | 7 |
| `0x4F` | reset object | 0 | — |  | never |  | 3 |
| `0x50` | save lot | 0, 1 | 2 |  | never |  | 4 |
| `0x51` | reload lot | 0, 1, 2 | — |  | always |  | 11 |
| `0x52` | unlock story reward object | 1, 2, 3, 4, 5, 6, 7 | — |  | yes |  | 2 |
| `0x53` | display splash screen | 1, 2, 3, 4, 5, 6, 7 | — |  | yes |  | 2 |
| `0x54` | swap lot no save | 2, 3, 4, 5, 6, 7 | — |  | yes |  | 5 |

The calls that write Temp 2 as a status (`0x11`, `0x13`, `0x14`, `0x1A`, `0x50`) first set it to −1 and then to 1 on success, so Temp 2 is always written. `0x51` (reload lot) always takes the false exit.

### Node-version-dependent primitives

Opcodes with their own operand class convert older node versions to the newest layout when the BHAV loads, in place; handlers never read the node version ([r3-vm-runtime.md](r3-vm-runtime.md#primitives)).

| Op | Conversion of older versions |
|---|---|
| 0x10 | nv 0: `b12`–`b15` := 0 |
| 0x16 | nv 0: `b10` := `b8`; `b6`–`b9` := 0 |
| 0x19 | nv 0: `b4&0x08` (amount in Temp 2,3) cleared |
| 0x1A | nv 0: pair, flags and value move to the nv 1 layout (row above) |
| 0x1F | nv 0: `b8` 0x01, 0x02 and `w9`, `w11` cleared |
| 0x24 | nv 0: message `w13` := `b2`, `b2` := 0 |
| 0x2D | nv 0: `w9`, `w11`, `b13` := `w7`, `w9`, `b11`; `b5`–`b8` := 0 |
| 0x2E | nv 0: `w10` := `w8`; `b6`–`b9` := 0 |
| 0x32 | nv < 2: `w14` := `b4`, `b4` := 0; `b3` 0x01 cleared before 1, 0x10 before 3, 0x20 before 4 |
| 0x33 | nv 0: option byte `(b0 & 0x83) \| ((b0 & 0x3C) << 1)`; nv < 2: `b9` := 0x0C unless counted |
| 0x6B | nv 0: `b11` := `b12`; `b12`, `b13` := 0 |
| 0x6D | `b13` 0x04 cleared before 1, 0x08 before 2, 0x10 before 3 |
| 0x6E | nv 0: speed `w4` halved into `b4` and `b5`; `b15` \|= 0x02 if `b0&0x08` |
| 0x71 | nv 0: `b11` := `b9`; `b7`–`b10` := 0 |
| ≥ 0x100 | calls: modes 2–4 for nv 0; mode 1 (caller's params) and `b12 == 0xFF` not mode 2 from nv 1 |

For BHAV formats 1 and 0x8000–0x8002 the loader reads 8 operand bytes and runs only the upgrade step, so the conversions of 0x19 and 0x24, which happen while reading, don't run there.

PJSE's animate wizard also branches on node version for 0x69–0x6B, but the game only distinguishes versions for 0x6B, and only when loading (above).

### Unused / obsolete opcodes

Names from STR# 0x8B; PJSE decodes none of them (`WizPrimUnused`, operands shown as "-").

| Op | Name |
|---|---|
| 0x04, 0x05, 0x06 | ~(old)Grab, ~(old)Drop, ~(old)Change Suit |
| 0x09 | ~(old)Burn |
| 0x0A | Tutorial (no "~" but treated as unused) |
| 0x15 | ~Show String (UNUSED) |
| 0x18 | ~UNUSED (was old relationship) |
| 0x26–0x28 | ~unused |
| 0x29 | ~(old)Set Balloon/Headline |
| 0x2B, 0x2C | ~(old)Drop Onto, ~(old)Animate Sim [old] |
| 0x2F | ~(old)Reach |
| 0x34–0x38 | ~unused (TSO) |
| 0x39–0x63, 0x65–0x68 | ~unused |
| 0x64 | ~reserved |
| 0x7F–0xFF | no name |

The UC executable has no handler for any of these except 0x0A, which the built-in table accepts and treats as true without doing anything. Executing any other one raises error 5 "Primitive not supported for this type of object." Maxis code still contains 0x18, 0x29 and 0x2C nodes (17, 63 and 84), presumably unreachable.

## Summary for the testability pass (R2)

- **Pure** opcodes (given pure operands): 0x02 Expression, 0x0F Break Point, 0x73 Debug (except type 6), and calls whose callees are pure.
- **Data-only** with a fake world: 0x19, 0x1A, 0x1D, 0x1F (object enumeration needs a fake object list), 0x20, 0x21, 0x25, 0x33, 0x76, 0x7C, plus Expression with data owners.
- **Engine stubs needed**: everything else. Cheap stubs (no-op, return true): 0x07, 0x17, 0x30, 0x6D, 0x6F, 0x70, 0x72, 0x22, 0x23. Configurable-result stubs: 0x08 (RNG), 0x0B/0x0C (geometry), 0x03/0x0E/0x10 (search), 0x24 (dialog answers), routing and animation (0x16, 0x1B, 0x2D, 0x69–0x6C, 0x74).
- **Yield points** (for the language's `await` tracking), from the handlers: 0x00, 0x11, 0x16, 0x1B, 0x23, 0x2D, 0x6A, 0x74 always may yield; 0x12 when removing Me, 0x24 unless "don't wait", 0x01 calls 4/0x12/0x1D, 0x13 with parents, 0x6D in screenshot modes. Calls (≥ 0x100), 0x14, 0x1C (push modes) and 0x1E (action 0) yield iff their callee does. Everything else never yields.

## String tables used for decoding

Instances in PJSE's `GlobalStrings.package` (group `0xFEEDF00D`, language 1). Maxis' originals sit in `objects.package` group `0x7FE59FD0`; PJSE added some ("PJSE: string number stolen"). Old SimPE's opcode provider reads primitive names from `objects.package` STR# 0x8B, data owners 0x84, operators 0x88, motives 0x86, OBJf names 0xF5 and OBJD field names 0xCC.

| STR# | Content |
|---|---|
| 0x81 | Simulator globals (60) |
| 0x82, 0x83 | Go To Relative Position locations / directions |
| 0x84 | Data owners (0x00–0x33) |
| 0x86 | Motives (16) |
| 0x88 | Expression operators (0x00–0x15) |
| 0x8B | Primitive names (0x00–0x7E) |
| 0x8D | Object data fields (114) |
| 0x8E, 0x8F, 0xB2, 0xCA, 0xCB, 0xCD, 0xCE, 0xD0, 0xD6, 0xE5, 0xFB, 0xFD, 0xFF, 0x10E, 0x200–0x206, 0x1DD–0x1E2 | Flag names for specific object/person/OBJD fields (bit = flag number − 1) |
| 0x99 | Short owner list (0x21) |
| 0x9D (in `UnusedBehaviourStrings.package`, group 0x7FE59FD0) | Tree types |
| 0xA4 | Set To Next search types (0x00–0x37) |
| 0xA5 | Motive search types (0x21) |
| 0xA7, 0xA8 | Create Object where / how |
| 0xAA | Relationship pair selector (0x1A nv 0) |
| 0xC8 | Person data fields (231) |
| 0xC9 | Function table (0x0E, 0x14) |
| 0xCC | OBJD fields (211) |
| 0xCF | Snap types |
| 0xD3, 0xD4 | Refresh who / what |
| 0xD8 | Turn Body modes |
| 0xD9, 0xDA | Dialog types / descriptions |
| 0xDB, 0xDD, 0xF3, 0xF9, 0xFC | Room, neighbor, job, neighborhood, token data fields |
| 0xDC, 0x1F2 | Generic Sims Call names / descriptions (0x00–0x91) |
| 0xDE | Run Tree By Name modes |
| 0xE0 | Push Interaction priorities |
| 0xEF | Find Location behaviours |
| 0xF0 | Expense types |
| 0xF4 | Dialog icon types |
| 0xF5 | OBJf entry points (59) |
| 0xFA | Outfit types |
| 0x1E4, 0x1E5, 0x1EE, 0x1EF | Manage Inventory operations / token types / inventory types |
| 0x1EB | Debug types |
| 0x1EC | Effect types |
| 0x1ED | Animate Stop types |
| 0x1F0 | UI Effect types |
| 0x1F1 | Find Best Object location flags |
| 0x1F3 | TNS styles |
| 0x1F4 | Ages for 0x75 (labelled "prim 0x74" in the package — a PJSE typo) |
| 0x1FE | Gosub Action actions |
