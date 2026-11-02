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
  - false: take the false branch
  - true: take the true branch
  - yield: suspend the thread until a later tick
  - continue: the handler has already moved the thread, e.g. by pushing a frame

  Anything else stops the step with a separate status, not yet identified.
- Dispatch has two levels. Registered primitive modules are offered the node first; if none handles it, a built-in table executes it. An opcode neither handles raises 5 "Primitive not supported for this type of object."
- The built-in table holds 46 primitives: `0x00`–`0x02`, `0x07`, `0x08`, `0x0A`–`0x10`, `0x12`, `0x14`, `0x17`, `0x19`, `0x1A`, `0x1C`, `0x1F`–`0x24`, `0x2A`, `0x2E`, `0x30`–`0x33`, `0x69`–`0x71`, `0x73`, `0x76`, `0x77`, `0x7A`–`0x7C`, `0x7E`. `0x69`–`0x6C`, `0x6E` and `0x6F` are handed to the object's 3D model; on an object without one they raise 71 (animation primitives) or 146 (`0x6F`, lights).
- 18 primitives used by Maxis code come from the registered modules: `0x03`, `0x11`, `0x13`, `0x16`, `0x18`, `0x1B`, `0x1D`, `0x1E`, `0x25`, `0x29`, `0x2C`, `0x2D`, `0x72`, `0x74`, `0x75`, `0x78`, `0x79`, `0x7D`.
- Sims register a chain of handlers, one per class level, each passing what it doesn't handle to the level below:
  - Age (`0x75`)
  - Assign Locomotion Animations (`0x72`)
  - animation: `0x69`–`0x6E` and Reach/Put (`0x74`)
  - model: `0x13`, `0x2E`, `0x6F`, `0x71`, RayTrace (`0x78`), Change Outfit (`0x79`), and some Expression (`0x02`) forms whose data owner needs the Sim's model
- A routing module handles `0x16`, `0x1B`, `0x2D` and `0x7D`.
- Sims also override the built-in table for `0x03`, `0x11`, `0x1D`, `0x1E` and `0x25`, then fall back to it.
- Before running `0x6A`, `0x74`, `0x16`, `0x1B` or `0x2D`, the animation and routing modules return "yield" until an engine-wide flag is set. These primitives therefore yield at least while the engine isn't ready, independent of what the handler itself does.
- Where `0x18`, `0x29` and `0x2C` are handled is not found yet; Maxis code uses them rarely (17, 63 and 84 nodes).
- A separate classifier reports whether a node writes a variable: Expression assignments do and comparisons don't; Sleep, Random, Distance, Direction and others do. It probably backs error 102 "Trying to modify variable in const type tree", which would make the tree type field meaningful at run time. Not traced yet.
- The executable also contains Edith's primitive disassembler: one display function per primitive, 61 in all. It can serve as a reference for operand meanings.

## Synchronous runs

A second entry point runs a tree to completion within one call, for check (guard) trees and the like. **Confirmed:** it resets the iteration counter, runs steps until the pushed frame returns, and raises 1105 "Check tree primitive blocked completion." if any primitive yields. So a guard must not reach a yielding primitive, directly or through calls. **Inferred:** Lua's `RunTree` uses the same path; to be checked through the Lua bindings.

## Lua surface (from strings)

Lua 5.0 is linked in. The names the game registers include frame access for scripts run by primitive `0x7E` (`GetPrimitiveParameter`, `GetTreeParameter`/`SetTreeParameter`, `GetTemp`/`SetTemp`, `GetLocal`/`SetLocal`, `SetScriptReturnValue`), calls back into SimAntics (`RunTree`, `RunTreeWithGuid`), result caching (`SetCacheable`, `SetCacheableTemps`), a persistent key-value store (`nDataTable`, with game-wide, neighbourhood, family, lot and global scopes), messaging (`SubscribeMessage`, `PostMessage`) and many object, world, Sim and business accessors. Which table each name is registered in, and the argument conventions, come from the registration code (next step).

## Next steps

- Find the registered primitive modules and their handlers for the 18 primitives above; then go through every primitive handler and record which ones can yield.
- Find where a normal thread's iteration counter resets.
- Map the Lua registration tables to the full API with argument counts.
- Tree type (`0x16` in 4,384 Maxis trees) and the format condition in argument passing.
