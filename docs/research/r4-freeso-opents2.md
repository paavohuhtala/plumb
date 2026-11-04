# R4 — prior art: FreeSO (SimAntics VM, Volcanic) and OpenTS2

What two reimplementations do, what to reuse or learn from them, and where they differ from the R3 findings. Read from shallow clones in `external/r4/` (gitignored), never built or run: [FreeSO](https://github.com/riperiperi/FreeSO) at `4c6b3e8` (2025-08-22) and [OpenTS2](https://github.com/LazyDuchess/OpenTS2) at `bdabb07` (2026-07-25). Paths are relative to the clone roots. **Source** means read from the code; **inferred** means a reading not checked.

## Recommendations

**Reuse**

- No code as a dependency or port. Both are C# under MPL-2.0, file-level copyleft, so a line-by-line port of a file would carry MPL obligations for it. Use them as references.
- OpenTS2's Lua 5.0 bytecode decompiler (`Assets/Scripts/OpenTS2/Lua/Disassembly/`, `LuaC50.cs` and one class per opcode): the only open objLua → Lua source path besides SimPE's disassembler. A reference for an objLua view.
- OpenTS2's small hand-made test packages (`TestAssets/SimAntics/bhav.package`, `lua.package`, `TestAssets/TestPackage.package`) as extra parser fixtures that aren't game data, with attribution.

**Learn from**

- FreeSO's frame model: the code owner travels with each call, as in UC.
- The FreeSO JIT's yield propagation and CFG structuring (`FSO.SimAntics.JIT`), for Sima's yield tracking and the decompiler.
- Volcanic's debugger feature set (breakpoints, step in/over/out, forced return true/false, live data grid, edit while running) and its one-line node summaries.

**Ignore**

- FreeSO's TSO-specific primitives and data owners, its Sims 1 hacks, scheduler and routing.
- OpenTS2's package discovery and local-group logic: a simplification that disagrees with R3 in several places.
- OpenTS2's VM beyond a sanity check: it implements 7 primitives.

**Compatibility:** none binding. OpenTS2 reads DBPF 1.x with index minor 1 or 2 and detects RefPack by signature, so `PackageWriter` output should load there (**inferred**). FreeSO reads Sims 1 IFF, not DBPF, and its BHAV reader stops at format `0x8003`.

## FreeSO

A reimplementation of The Sims Online that also runs Sims 1 content (`VM.TS1`). The VM is `TSOClient/tso.simantics`, the editor ("Volcanic") `TSOClient/FSO.IDE`, an experimental BHAV → C# translator `FSO.SimAntics.JIT` and `FSO.SimAntics.JIT.Roslyn`. Still active (commits through 2025).

### Primitives and data owners

**Source**, registrations in `tso.simantics/VMContext.cs` against our catalogue:

- `0x00`–`0x33` mostly share numbers and roles with TS2 (Sleep, Generic Sims Call, Expression, Find Best Interaction, Random, Run Functional Tree, Run Tree by Name, Gosub Found Action, Create Object Instance, Change Action String, Manage Inventory, …). Different: `0x16` (Look Towards vs Turn Body), `0x23` (Special Effect vs Camera Control), `0x26`/`0x27` (dialog variants, unused in TS2), `0x28` (online jobs), `0x2C` (Animate; no handler in UC); `0x04`–`0x06`, `0x09`, `0x2B`, `0x2F` are Sims 1 only; `0x3E`, `0x3F`, `0x41`, `0x43` are TSO additions. None of TS2's `0x69`–`0x7E`.
- Operand layouts are Sims 1's 8 bytes. Expression matches TS2 byte for byte (`w0` lhs value, `w2` rhs value, `b4`, `b5` operator, `b6`/`b7` owners, `Primitives/VMExpression.cs`); FreeSO reads `b4` as `IsSigned` and never uses it, which supports keeping it opaque.
- Data owners match TS2 up to `0x26` except `0x02` and `0x05` (deprecated "Target Object", TS2's semi-attribute owners) and `0x1B` (DynSpriteFlags). From `0x27` the numbering diverges completely (`Engine/Scopes/VMVariableScope.cs`). Never use FreeSO's owner table for TS2; OpenTS2's `VMDataSource.cs` matches ours exactly.
- BCON access (owner `0x1A`) matches our decoding (`Engine/VMMemory.cs` `GetTuningVariable`): table = value >> 7, private `+0x1000`, semi-global `+0x2000`, global `+0x100`, entry = low 7 bits. A missing constant returns 0, a missing semi-global table falls back to the private one. What UC does with a missing BCON is not in R3 yet.

### Execution model against R3

| Topic | FreeSO (**source**) | UC ([r3-vm-runtime.md](r3-vm-runtime.md)) |
|---|---|---|
| Call resolution | `≥0x2000` the code owner's semi-global, `≥0x1000` its private, else global; calls inherit the code owner (`VMThread.ExecuteSubRoutine`) | Same: relative to the running object |
| ID ceiling | none | above `0x2710` raises 17 |
| Missing callee | pops the calling frame with Error, silently | error 17 |
| Unknown primitive | true branch (`VMRoutine.Execute`) | error 5 |
| Error exit | follows the branch that isn't Error; pops with Error if both are | error 1100 |
| Iteration limit | 500,000 per entity tick, reset in `VMEntity.Tick` | 100,000 (300,000 with flag), also per tick |
| Stack depth | unbounded | 1,000 |
| Temps | 20 per thread plus 2 32-bit "TempXL" | count not yet recorded |
| Handler results | 11 codes, including goto-next-tick and interrupt (`VMPrimitiveExitCode.cs`) | 4 plus invalid |
| Check trees | `EvaluateCheck` runs a temporary thread sharing the entity's temps and keeps ticking, so a yield just spins | 1105 on yield |

- **Call arguments** are Sims 1 style (`Primitives/VMSubRoutine.cs`): four 16-bit literals, each −1 replaced by the temp at the same index when any of args 1–3 is non-zero. No data-owner or caller-parameter modes.
- **Run Tree by Name** (`Primitives/VMRunTreeByName.cs`, table in `tso.content/WorldObjectProvider.cs` `Recache`): names are BHAV file names cut at the first NUL; private BHAVs are indexed first, then semi-globals, first name wins; globals are not searched. Destination 2 pushes like a call, 0 and 1 run synchronously. Confirms that private shadows semi-global; UC also searches globals.

### Expression (`Primitives/VMExpression.cs`, **source**)

- Arithmetic in `int`, truncated to `short` on store (wraps), as in UC.
- `mod=` takes the sign of the right side, and mod by 0 leaves the left side unchanged; UC stores `|l| mod |r|` and raises 38. `/=` by 0 stores −1; UC raises 38. A failed assignment returns false; UC raises 19.
- Operator `0x14` is square root (`TS1AssignSqrtRHS`); disaSim, PJSE and OpenTS2 call it `abs`. To confirm in UC.
- No `0x15` and no float motives.

### Useful for the partial interpreter (Milestone 4)

- The split between a thread (stack, temps, queue) and frames carrying the code owner; our tree table maps onto FreeSO's `CodeOwner`.
- `RunInMyStack` and `EvaluateCheck` as the shape of a synchronous-run API, with UC's rules instead (own iteration counter, 1105 on yield).
- The JIT's analysis (`FSO.SimAntics.JIT/Translation/StructuredBHAV.cs`, `CSharp/CSTranslator.cs`): a CFG, a tree marked yielding if any node yields or calls a yielding tree (`PropagateYieldFromCalls`), non-yielding trees emitted as plain functions and yielding ones as a resumable `switch(instruction)` state machine, Expression `==` chains on one left side detected as `switch`. Loop structuring is left as TODO. It resolves private calls inside a module as "can only be us", which R3's resolution rules make unsound for semi-global and global trees (**inferred**); our analysis must resolve per object.
- Its debug stack format (`VMSimanticsException.cs`): `(caller:callee)` headers and `> TreeName:node (primitive)` lines, eliding the middle of long stacks.

## Volcanic (FSO.IDE)

**Source** unless noted:

- **Layout.** Node positions, comments and Label/Goto boxes live in a separate Sims 1 `TREE` chunk; a Goto box connected to a Label box stands for a long arrow. Nodes without a stored position get a layered layout (breadth-first rows from the entry, centred, disconnected parts side by side; `EditorComponent/UI/BHAVContainer.cs`). TS2 has no such layout resource (**inferred**), so layout must be computed or kept in our sidecar.
- **Nodes** (`UI/PrimitiveBox.cs`, `Model/PrimitiveGroup.cs`): a title and a one-sentence body from the primitive's descriptor (Expression renders `lhs op rhs` with labelled owners), coloured by primitive group. A descriptor declares true/false or "done"; done nodes draw one arrow.
- **Operand editing** (`EditorComponent/OperandForms/`): composable controls built from descriptors (combo, flags, owner + value with labels from STR#/TPRP, object/animation/sound pickers), falling back to a raw-byte editor.
- **Editing:** undo/redo through command objects, copy/paste, a searchable primitive palette.
- **Debugger:** an entity's stack (routing frames greyed), a live editable grid of stack object, params, locals, attributes, person data, motives, object data, temps and globals; break modes Pause, StepIn, StepOver, StepOut, ReturnTrue, ReturnFalse, Reset (ReturnFalse passes `RETURN_TRUE`, a bug); breakpoints ignored inside check trees.
- **Live editing:** an operand edit writes the BHAV back and the VM re-caches the routine table of objects running an outdated version on the next tick; running frames keep the old routine until re-entered (**inferred**).
- **Patches:** edits to shipped IFFs are stored as `PIFF` chunks, per-chunk binary diffs against a named source file. Prior art for patch-not-replace in `wrap`.

Learn: render the `.sasm` or Sima statement as each node's summary; group colours, single-arrow "done" nodes, and the debugger feature list for the partial interpreter. Avoid: making the graph the primary editor (pointer bookkeeping dominates its code), and layout that only exists in a side resource.

## OpenTS2

Unity/C#, MPL-2.0, active (last push 2026-07), focused on rendering, neighbourhoods and UI. Vendors DBPFSharp's QFS code (MIT) and MoonSharp.

### File formats (**source**)

- **DBPF reader** (`Assets/Scripts/OpenTS2/Files/Formats/DBPF/DBPFFile.cs`): versions 1.x and 2.0, index minor at `0x3C`, the instance-high word only when it is ≥ 2 (as in [dbpf.md](../formats/dbpf.md)); ignores holes; reads the DIR at load.
- **DBPF writer:** DBPF 1.2, index 7.2, index right after the header, then data. Changed resources are recompressed only if the DIR listed them; unchanged ones are copied raw, as ours are.
- **RefPack** (`OpenTS2/DBPFSharp/QfsCompression.cs`): detects the prefix by `10 FB` at offset 0 or 4; zlib-style compressor, returns nothing when compression doesn't shrink. With a prefix it writes the compressed length **excluding** the 4-byte field, whereas [refpack.md](../formats/refpack.md) says TS2 stores the total including it. Don't copy that; whether the game checks the field is open.
- **BHAV** (`SimAntics/BHAVCodec.cs`): all layouts `0x8000`–`0x8009` with our thresholds, but it maps `0xFD/0xFE/0xFF` to Error/True/False in every format, so 16-bit node indices 253–255 are misread (bug), and it doesn't apply UC's argument/local caps for `0x8000`/`0x8001`.
- **GLOB** (`SemiGlobalCodec.cs`): instance 1 only, length-prefixed name. UC takes the first GLOB in the group at any instance and also reads the NUL-terminated layout.
- No Groups.cache reader.

### Package loading against [r3-resource-loading.md](r3-resource-loading.md)

- Last registered wins: agrees (`Content/ContentManager.cs`). Group hash: agrees (`FileUtils.GroupHash`, CRC-24 OR `0x7F000000`).
- Local group: disagrees. Every package's `0xFFFFFFFF` resources get `GroupHash(file stem)`, `objects.package` included; UC assigns a per-session `0x6F000000 | n` by file stem and leaves `objects.package`, `SCObjects` and `*.bundle.package` at `0xFFFFFFFF`.
- Folders (`Files/Filesystem.cs`): every scan is recursive (UC doesn't recurse most graphics folders); `Text/`, `Overrides/`, `Sims3D/`, `LotTemplates/` are read from the wrong set of packs compared with UC; user data loads the root minus Downloads first and Downloads last, while UC scans the whole root once in file-system order. .NET's recursive enumeration lists a folder's files before descending (**inferred**), unlike UC's depth-first-where-it-appears order.

Conclusion: not a reference for override analysis.

### SimAntics (`Assets/Scripts/OpenTS2/SimAntics/`, **source**)

- Primitives: Expression, Generic Sims Call (partial), Lua, Notify Out Of Idle, Random, Remove Object Instance, Sleep. Unknown opcodes are treated as calls.
- Call resolution follows the running entity (`VMEntity.GetBHAV`), with no `0x2710` cap. Temps per entity (20). The Error exit throws, as in UC. Iteration cap 500,000 per tick. Threads that can't yield throw on yield, like UC's 1105.
- Call arguments (`VMStackFrame.CreateStackFrameForNode`): no format ≥ `0x8003` gate, whole-byte tests instead of bits 0/1, no `b12 == 0xFF` exception.
- Expression: short arithmetic (wraps), `%` with the sign of the left side, division by zero throws, `0x14` = abs, `0x15` copies two adjacent words (as UC). No float motives.
- Lua (`Primitives/VMLua.cs`): operand layout matches our `0x7E` row (flag `0x01` objLua file, else source in the STR# description; `0x02` private, `0x04` semi-global; `0x08` three data-owner args at bytes 6, 9, 12). Scripts are decompiled and run in MoonSharp (Lua 5.2 semantics), so it is not a Lua 5.0 reference.

## Differences from our findings

None overturns R3; they mark where neither project can serve as an oracle:

1. Error exit: FreeSO follows the non-error branch; UC raises 1100 (OpenTS2 agrees with UC).
2. Unknown primitive: FreeSO takes the true branch; UC raises 5.
3. Missing callee: FreeSO pops silently; UC raises 17. Neither caps IDs at `0x2710`.
4. Iteration limit: 500,000 in both; UC 100,000 (300,000 with the flag).
5. Check trees: FreeSO tolerates yields; UC raises 1105.
6. Expression: `mod=` sign and division or mod by zero differ in all three; FreeSO's failed assignment returns false; neither models float motives; `0x14` is sqrt in FreeSO, abs elsewhere.
7. Call arguments: FreeSO's per-argument −1 substitution, OpenTS2's loose byte tests; neither matches UC's format-gated bit tests.
8. Run Tree by Name: FreeSO skips globals; UC searches them last.
9. Data owners: FreeSO's `0x02`, `0x05`, `0x1B` and everything from `0x27` are not TS2's.
10. OpenTS2's local groups, folder set and order, single GLOB layout, BHAV target bug and RefPack prefix length, as above.

Confirmations: call resolution relative to the running object; BCON packing; Expression operand layout with `b4` unused; per-tick iteration reset (FreeSO); last registered wins and the CRC-24 group hash (OpenTS2); the `0x7E` operand layout; TS2 data-owner numbering (OpenTS2).

## Follow-ups for R3

Answered in [r3-vm-runtime.md](r3-vm-runtime.md): 8 temps per thread; operator `0x14` is abs; a missing BCON raises 46; check trees share the caller's temps. Still open:

- Whether the game checks the RefPack length field.
