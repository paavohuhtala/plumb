# R2: BHAV corpus survey (Ultimate Collection)

Produced by `plumb survey bhav` over every package of a UC install (all 17 packs). Counts are per stored resource: each pack ships its own full `objects.package`, so most trees are counted once per pack they appear in. Deduplicated counts need the override database (milestone 3). Statistics for the user's Downloads are kept out of the repo.

## Round trip

- **552,275 BHAVs, 0 parse errors, 0 byte mismatches** after `parse` → `to_bytes`. No BHAV has bytes after its last node. A sample of mods behaves the same.
- This satisfies the BHAV part of milestone 1's gate.

## Assembly round trip

`plumb survey sasm` disassembles every BHAV to [`.sasm`](../formats/sasm.md), assembles the text and compares bytes: **552,275 BHAVs (5.39M nodes), 0 assemble errors, 0 byte mismatches**, in about 2 seconds on 16 threads. Downloads behave the same. The text is about 2.4 times the size of the binary resources. Maxis node order rarely follows control flow: in the base `objects.package` 27% of nodes fall through to the next node on true, and about 60% of nodes are jump targets that need a label.

Operand forms the disassembler prints, by share of nodes:

| Form | Share | Notes |
|---|---:|---|
| Expression, decoded | 54.3% | 4.5% carry leftover bytes in unused positions; 0.5% have byte 4 set |
| Call, values | 11.6% | |
| Call, temps | 8.4% | 0.7% with leftover bytes in 8–15 |
| Call, literals | 3.1% | |
| Call, caller's params | 0.01% | All 638 carry leftover bytes |
| Call, raw | 0.03% | Byte 12 has flag bits besides bit 0 (e.g. `0xA9`, `0x0F`) |
| Primitives, decoded | 22.4% | 7.9% of nodes have operand bits outside every known field |
| Primitives, raw | 0.004% | Obsolete opcodes 0x2C, 0x29, 0x18; `alter_budget` with a short amount mode |

Leftover bytes are what an editor leaves behind when a node changes primitive or argument mode: the interpreter never reads them, and the assembly keeps them in an `unused(…)` clause.

## Header fields

| Field | Observed values | Notes |
|---|---|---|
| format | `0x8000`–`0x8009`, all ten | Mostly 0x8007 (279k) and 0x8009 (237k). Every pack carries the same small set of old trees (17 × 0x8000 … 1.7k × 0x8003). No value outside the known range. |
| tree type | 0 (547,891), **22** (4,384) | PJSE only knows 0–4. The interpreter treats 22 like 0 (R3); which trees carry it is still open. |
| header flag | 0x00–0xFF, wide spread (0: 72%, 6: 14%, 4: 4%, 1: 4%, 0x61: 2%) | Not a small flag set; looks like a bitfield or an unrelated counter. Unknown. |
| tree version | mostly `0xFFFF8006`–`0xFFFF800F`, 237 distinct values | High word `0xFFFF`, low word in the same range as format numbers. Possibly a signed per-tree revision counter maintained by Maxis's editor. Mods often have small values (0, 2, 3). |
| cache flags (0x8009 only) | 0 (236,881), 1 (272), 7 (59), 8 (15), 0xC (15) | |
| arg count | 0–10, then 13, 14, 15 | Max 15. 8+ args appear in ~1.2k trees; this matters for how calls pass more than 8 arguments. |
| local count | 0–36 | Max 36; p99 well under 20. |
| node count | 0–393; median 5, p90 23, p99 63 | 130 trees have more than 253 nodes (only possible in 16-bit-target formats). **2,811 trees have zero nodes** — to investigate (stubs? placeholders overridden by EPs?). |

## Targets

- Maxis data uses only node indices and the three special exits: 6.08M node targets, 3.05M Error, 1.10M True, 0.54M False.
- **No invalid targets** in Maxis data (no 8-bit `0xFC`, no 16-bit `0xFFFF`, no index past the last node). Invalid ("hanging") targets do occur in mods, so the assembler must still represent them.
- Error is the second most common target, consistent with "false branch = failure" for many primitives.

## Opcodes

- 63 distinct primitives used, highest 0x7E. Expression (0x02) is 2.93M of 5.39M nodes (54%).
- Calls: 638k global, 252k private, 361k semi-global.
- Primitives with node versions > 0 in the corpus:

| Primitive | Node versions (count) | In PJSE's list? |
|---|---|---|
| 0x10 | 0: 18,070, 1: 694 | no |
| 0x16 | 0: 6,593, 1: 218 | no |
| 0x19 | 0: 413, 1: 1,463 | yes |
| 0x1A | 0: 124, 1: 34,071 | yes |
| 0x1F | 0: 34,825, 1: 59,889 | yes |
| 0x24 | 0: 4,210, 1: 37,455 | yes |
| 0x2D | 0: 31,125, 1: 1,023 | no |
| 0x2E | 0: 4,817, 1: 242 | no |
| 0x32 | 0–3, and **4**: 4,549 | partly (PJSE knows 0–3) |
| 0x33 | 0: 20,987, 1: 7,087, 2: 26,629 | yes |
| 0x6B | 0: 6,081, 1: 20,497 | yes |
| 0x6D | 0, 1, 2, 3 | no |
| 0x6E | 0: 922, 1: 8,306 | yes |
| 0x71 | 0: 20,967, 1: 435 | no |

Node versions on primitives PJSE doesn't version-check may change operand meaning without SimPE noticing: a target for R3 and for the operand decoders.

Per-opcode counts are in the local survey output (`docs/local/survey/bhav.md`); they will feed the primitive catalogue once the catalogue's "yields?" and "world-dependent?" columns are confirmed.

## Control and data flow

From `plumb survey flow` (`crates/plumb-cli/src/survey/flow.rs`), over **unique** trees. Each key counts once, taking the newest pack's `Res/Objects` plus Catalog, StuffPack and Overrides, with neighbourhood data left out: 48,926 trees, 466k nodes. False edges of nodes that never take them (never-false primitives, Expression assignments) are dropped before the CFG is built.

| Measure | Value |
|---|---|
| Node count | median 5, p90 23, p99 63, max 393 |
| Trees with unreachable nodes | 8.4% (3.8% of all nodes) |
| Irreducible trees | 151 (0.3%) |
| Trees with loops | 23.5%; 16,203 loops, max nesting 4; 15.7% of loops have two or more exit targets in the tree |
| Loops with no exit | 1,019 of them are `break_point(value: 1) -> self`, Maxis' assertion trap, which spins until error 1101 |
| Join points | in 37.7% of trees |
| Trees that need a `goto` | 6.5% with if/else, loops, break/continue and early return; 4.3% with short-circuit conditions; **2.3%** when exit tails of up to 3 nodes are also duplicated (p99 2 gotos per tree) |
| False → Error | primitives that never take it 99.6%; Expression assignments 100%; calls 50.3%, which is 99.8% where the callee never returns false and 0.15% where it can |
| Exits used | only true 54.7%, true and false 37.8%, only false 0.6%, neither 7.0% (main loops) |
| `==` chains on one value | 5,696 of length ≥2, 2,610 of ≥3, max 94 |
| Short-circuit shapes | 7,148 "and", 7,038 "or" over a shared node; 9,418 "and" into Error |
| Temps | highest index used anywhere is 7; 18.2% of calls to trees without dynamic or unresolved calls are followed by a read of a temp the callee may write (mostly temp 0); 23.2% of trees may read a temp before writing it, counting the temps dynamic and unresolved calls take as arguments |
| Temps-mode calls | 96% go to callees without parameters: all-`FF` is the "no arguments" default |
| Stack object | 38.5% of trees write it; 58.8% may read it before setting it (it is inherited from the caller) |
| Argument modes | values 51.9%, temps 36.2%, literals 11.8%, caller's params 0.1%; 1,043 trees take more than 4 parameters, 23 more than 8 |
| Locals | p99 7, max 36 |
| May yield | 29.6%; 8.2% reach a dynamic or unresolved call |
| Engine kinds reachable | none 28.5%, 1–2 47.9%, 3–5 12.5%, more 11.0%; only pure and data primitives 25.2% |

Goto counts are an upper bound for a smarter structurer: there's no node splitting, switch reconstruction or flag variables. Temp and stack-object counts use the primitive semantics table in `crates/simantics-ir`: Generic Sims Call temps come from Maxis' call descriptions, and Lua counts as reading and possibly writing every temp. Yields, engine kinds and testability come from the effect summaries in `simantics-ir`, which don't follow dynamic calls and assume the worst of them for temps and the stack object; calls resolve against the calling tree's own group and GLOB.

## Follow-ups

- Tree type 22 (no effect at run time, see R3) and zero-node trees (calling one raises VM error 1000): list examples by name and pack.
- Per-pack deltas through the override stack (the flow survey deduplicates by key, but doesn't report what each pack changes).
