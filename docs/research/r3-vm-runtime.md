# R3: SimAntics VM runtime (Ultimate Collection executable)

Behaviour of the SimAntics interpreter in UC's `Sims2EP9.exe` (Mansion & Garden, built Oct 11 2008), from Ghidra headless analysis with the scripts in `tools/ghidra/`. Only behaviour is recorded here; addresses, names and decompiler output stay in the local Ghidra project. **Confirmed** means read directly from the interpreter code; **inferred** means a reading that still needs a test.

## The executable

- `Sims2EP9.exe` carries SecuROM section names (`Stext`, `Sdata`, `.securom`, …), but the game code in `.text` is not encrypted and analyses normally. The SecuROM sections are removed before analysis because Ghidra otherwise spends hours decompiling their data as code.
- The Sims2RPC build (`Sims2EP9RPC.exe`) differs from it in one byte: the PE header's large-address-aware flag. Findings apply to both.
- RTTI is almost entirely absent (32 classes, all library ones), so classes have to be recognised by behaviour. Many error strings and the Lua API names are intact.

## Executing a thread

A thread runs one node per interpreter step, on its top stack frame. **Confirmed:**

- **Exits.** When a node's chosen target is True (`0xFFFD`) or False (`0xFFFE`), the frame is popped and the caller's current node takes its own true or false branch with that result. Any other target at or above `0xFFFB`, which includes Error (`0xFFFC`), `0xFFFB` and `0xFFFF`, raises error 1100 "Undefined Transition." (the interpreter works on 16-bit targets; how 8-bit formats map onto them, e.g. `0xFC`, is not checked yet) A target that names no node in the tree raises 1104 "Transition to node that does not exist." So the Error exit is literally a runtime error: it shows the error dialog and doesn't return to the caller.
- **Iteration limit.** Each executed node increments a per-thread counter; reaching the limit raises 1101 "Too many iterations." The limit is 100,000 nodes, raised to 300,000 while bit 0 of simulator global `0x33` ("Object Error Flags") is set. Synchronous runs (below) reset the counter when they start. Where a normal thread's counter resets, presumably when it yields, is not confirmed yet.
- **Stack depth.** Pushing a frame beyond 1,000 frames raises 1106 "Max stack depth exceeded."; a push that fails otherwise raises 1000 "Stack overflow." Returning or stepping with no frame left below raises 1001 "Stack underflow."
- **Missing code.** A call whose BHAV can't be found raises 17 "Bad gosub tree number."; failing to resolve the running tree raises 1102/1103 ("Behavior not found" / "Tree not found. Probably a reset() problem.").
- Errors are thrown as C++ exceptions carrying the code. The full code → message table is in [vm-errors.md](vm-errors.md).

## Calls and arguments

For opcodes ≥ `0x100` the interpreter looks up the callee and builds its arguments from the calling node's operands, then pushes a frame. **Confirmed:**

| Mode | Selected by | Arguments |
|---|---|---|
| Temps | operand bytes 0–7 all `0xFF` | The caller's temps |
| Data-owner values | byte 12 bit 0 set (and byte 12 ≠ `0xFF`) | Up to 4 values read through data owners: owner byte 0 / value bytes 1–2, then 3/4–5, 6/7–8, 9/10–11. Further arguments are 0 |
| Caller's parameters | byte 12 bit 1 set, bit 0 clear | Parameter *i* of the caller, for *i* below both the callee's argument count and 8, and only if the caller has that parameter |
| Literals | otherwise | The operand bytes as signed 16-bit words |

This matches the layout PJSE decodes ([primitives.md](primitives.md#calling-other-bhavs)). The interpreter also checks the tree format when choosing between the data-owner and caller-parameter modes. The exact format condition isn't pinned down yet.

## Primitives

**Confirmed:**

- A primitive handler returns one of four results:
  - 0 false: take the false branch
  - 1 true: take the true branch
  - 2 yield: suspend the thread; the same node runs again on a later tick
  - 3 continue: the handler has already moved the thread, by pushing a frame

  Any other value ends the step with a third status whose handling is not traced. The only handler seen to produce one is Gosub Action (`0x1E`), which returns −1 for actions 1–3.
- Each frame keeps a per-node state word, zero when a node starts. Handlers that run over several ticks use it to tell a first run from a resumed one. It also decides what happens when a pushed callee returns: if the caller's state is 0, the caller's node takes its true or false branch with the callee's result, like an ordinary call; if it is non-zero, the caller's node runs again and its handler reads the callee's result. Run Functional Tree (`0x14`) uses the first form, Run Tree by Name (`0x1C`) the second.
- Dispatch has two levels. Every registered primitive module is offered the node, and it counts as handled if any module accepts it; otherwise a built-in table executes it. An opcode neither handles raises 5 "Primitive not supported for this type of object."
- The built-in table holds 46 primitives: `0x00`–`0x02`, `0x07`, `0x08`, `0x0A`–`0x10`, `0x12`, `0x14`, `0x17`, `0x19`, `0x1A`, `0x1C`, `0x1F`–`0x24`, `0x2A`, `0x2E`, `0x30`–`0x33`, `0x69`–`0x71`, `0x73`, `0x76`, `0x77`, `0x7A`–`0x7C`, `0x7E`. It discards the handler result of `0x07`, `0x08`, `0x0B`, `0x0C`, `0x0F`, `0x21`, `0x30`, `0x31`, `0x73` and `0x7A` and always takes the true branch; `0x0A` (Tutorial) has no handler and is just true.
- On a non-Sim object the table hands `0x69`–`0x6C`, `0x6E` and `0x6F` to a related object (probably the lead tile of a multi-tile object) and runs that object's full dispatch; without one they raise 71 (animation primitives) or 146 (`0x6F`, lights).
- Only two kinds of module exist, both on Sims, plus a Sim override of the built-in table:
  - The person module, a chain of handlers, one per class level, each passing what it doesn't handle to the level below: Age (`0x75`); Assign Locomotion Animations (`0x72`); animation: `0x69`–`0x6E` and Reach/Put (`0x74`); model: `0x13`, `0x6F`, RayTrace (`0x78`), Change Outfit (`0x79`), plus side effects before the built-in `0x02`, `0x2E` and `0x71` run.
  - The routing module: `0x16`, `0x1B`, `0x2D` and `0x7D`.
  - The override handles `0x03`, `0x11`, `0x1D`, `0x1E` and `0x25`, then falls back to the built-in table.
- `0x18`, `0x29` and `0x2C` have no handler anywhere, so executing one raises error 5. (Modules were found by their constructors' vtable stores; a module built some other way would be missed.)
- Before running `0x6A`, `0x74`, `0x16`, `0x1B` or `0x2D`, the person and routing modules yield until an engine-wide flag is set.
- Which primitives yield and when each takes its false branch is listed per opcode in the catalogue of [primitives.md](primitives.md#catalogue). In short: only `0x00`, `0x01` (three calls), `0x11`, `0x12`, `0x13`, `0x16`, `0x1B`, `0x23`, `0x24`, `0x2D`, `0x6A`, `0x6D`, `0x74` can yield; only `0x11`, `0x14`, `0x16`, `0x1B`, `0x1C`, `0x1E` and `0x2D` push frames. Routing pushes its failure trees as calls. Animate Sim and Reach/Put wait on an animation request whose completion the animation engine sets; their event trees are not run by the handlers.
- 26 primitives never take their false branch: they return true (or yield) and raise a VM error on failure.
- A per-tree flag pass walks every node and merges callees' flags: Expression assignments and Lua (`0x7E`) set one bit, `0x32` another, Run Functional Tree and Run Tree by Name (`0x14`, `0x1C`) both. A separate classifier reports whether a node writes a variable: Expression assignments do and comparisons don't; Sleep, Random, Distance, Direction and others do. Together they probably back error 102 "Trying to modify variable in const type tree", which would make the tree type field meaningful at run time. Not traced yet.
- The executable also contains Edith's primitive disassembler: one display function per primitive, 61 in all. It can serve as a reference for operand meanings.

## Synchronous runs

A second entry point runs a tree to completion within one call, for check (guard) trees and the like. **Confirmed:** it resets the iteration counter, runs steps until the pushed frame returns, and raises 1105 "Check tree primitive blocked completion." if any primitive yields. So a guard must not reach a yielding primitive, directly or through calls. **Inferred:** Lua's `RunTree` uses the same path; to be checked through the Lua bindings.

## Lua surface

Lua 5.0 is linked in. **Confirmed** from the registration code:

- There are two Lua states. The one that runs primitive `0x7E` scripts gets the globals, the classes and frame access. A second one, set up in response to a message, gets only the globals and classes.
- Both states remove `debug`, `dofile`, `loadfile`, `loadlib`, `loadstring` and `require`; scripts cannot load code. `print`, `DebugPrint`, `DebugPrintIf`, `printif` and `DumpLuaStack` exist but do nothing in this build.
- Frame access (script state only): `SetScriptReturnValue`, `GetStackObjectId`, `GetRunningObjectId`, `GetRunningOnObjectId`, `SetCacheable`, `SetCacheableTemps`, `RunTree`, `RunTreeWithGuid`, `MultiplyAdValues`, `KissingPointsUnlock`, `KissingPointsNumLeft`, `Get`/`SetLocal`, `Get`/`SetTemp`, `Get`/`SetTreeParameter`, `GetPrimitiveParameter`, `IsFlagSet`/`SetFlag`/`ClearFlag` (aliases of `IsBitSet`/`SetBit`/`ClearBit`), `ObjectError`, `ObjectAssert`.
- Globals: string lookup (`GetString`, `GetStringBySelector`), GUID and bit helpers, Sim, neighbour and object data access (`Get`/`SetPersonData`, `Get`/`SetPersonMotive`, `Get`/`SetObjectData`, attributes, semi-attributes, object definition fields, object arrays), relationships, constants (`GetConstant`, `GetConstantWithGuid`, `GetConstantsTableByGuid`, …), simulator globals, catalogue names, `OverrideTreeTable`, `GetObjectGroupID`, `GetCustomStationNames`, `StartSound`. 54 names in all, counting the no-op print functions.
- Classes with methods: `CachedPerson` (16), `CachedNeighbor` (11), `CachedFamily` (13), `ObjectDefinition` (2), `ObjectManager` (17, with query and species constants), `Neighborhood` (27), `NeighborhoodManager` (9), `Inventory` (24, with scope constants), `BusinessInfo` (26), `WeatherInfo` (23), `ObjectDataTable` and `NeighborDataTable` (17 each), `LightingManager` (1), and namespaces `nWorld` (52), `nGameState` (8), `nMessaging` (3), `nBusiness` (3), `nDataTable` (2), plus a set of UI functions (`ShowTextNotification`, progress dialogs, `UpdateSimChooserUI`, …).
- A `0x7E` script runs synchronously. The primitive returns the value set with `SetScriptReturnValue`, true if the script sets none; a script error raises a VM error (default 155) instead of returning false.

Argument counts and conventions per function are not recorded yet.

## Next steps

- Find where a normal thread's iteration counter resets.
- Lua argument counts per function, and whether `RunTree` uses the synchronous-run path.
- Tree type (`0x16` in 4,384 Maxis trees), the per-tree flag pass and the format condition in argument passing.
- What the third step status (e.g. Gosub Action's −1) does to the thread.
- Where animation event trees run, and whether Create New Object Instance runs the new object's init inline.
