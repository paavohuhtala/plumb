# R3: SimAntics VM runtime (Ultimate Collection executable)

Behaviour of the SimAntics interpreter in UC's `Sims2EP9.exe` (Mansion & Garden, built Oct 11 2008), from Ghidra headless analysis with the scripts in `tools/ghidra/`. Only behaviour is recorded here; addresses, names and decompiler output stay in the local Ghidra project. **Confirmed** means read directly from the interpreter code; **inferred** means a reading that still needs a test.

## The executable

- `Sims2EP9.exe` carries SecuROM section names (`Stext`, `Sdata`, `.securom`, …), but the game code in `.text` is not encrypted and analyses normally. The SecuROM sections are removed before analysis because Ghidra otherwise spends hours decompiling their data as code.
- The Sims2RPC build (`Sims2EP9RPC.exe`) differs from it in one byte: the PE header's large-address-aware flag. Findings apply to both.
- RTTI is almost entirely absent (32 classes, all library ones), so classes have to be recognised by behaviour. Many error strings and the Lua API names are intact.

## Executing a thread

A thread runs one node per interpreter step, on its top stack frame. **Confirmed:**

- **Exits.** When a node's chosen target is True (`0xFFFD`) or False (`0xFFFE`), the frame is popped and the caller's current node takes its own true or false branch with that result. Any other target at or above `0xFFFB`, which includes Error (`0xFFFC`), `0xFFFB` and `0xFFFF`, raises error 1100 "Undefined Transition." A target that names no node in the tree raises 1104 "Transition to node that does not exist." In the 8-bit formats only `0xFD`–`0xFF` are exits: `0xFB` and `0xFC` are node indices, so in a shorter tree they raise 1104 with the error at node 251 or 252 (**confirmed** in game, suite `calls`). So the Error exit is literally a runtime error: it shows the error dialog and doesn't return to the caller.
- **Ticks.** Each simulation tick runs a thread's steps in a loop until a step yields or ends with the third status (below).
- **Iteration limit.** Each executed node increments a per-thread counter; reaching the limit raises 1101 "Too many iterations." The counter is reset at the start of every tick, so the limit applies to the nodes run between two yields, not to the thread's lifetime: a long loop that sleeps now and then never reaches it. The limit is 100,000 nodes, raised to 300,000 while bit 0 of simulator global `0x33` ("Object Error Flags") is set. Synchronous runs (below) count separately.
- **Stack depth.** Pushing a frame beyond 1,000 frames raises 1106 "Max stack depth exceeded."; a push that fails otherwise raises 1000 "Stack overflow." Returning or stepping with no frame left below raises 1001 "Stack underflow."
- **Missing code.** A call whose BHAV can't be found raises 17 "Bad gosub tree number."; failing to resolve the running tree raises 1102/1103 ("Behavior not found" / "Tree not found. Probably a reset() problem.").
- **Threads and frames.** Every object has one thread. The thread owns the frame stack, the iteration counter, the pending error and **8 temps** (signed 16-bit), which every frame of the thread shares. A frame holds its tree ID, node index, primitive state word, **stack object**, running object, running-on object, tree table, and its param and local arrays. Primitives run against the thread's own object, so Me (owner `0x00` and the other "My" owners) is always the object whose thread runs, whoever's tree it is. The stack object, params and locals are read from the top frame.
- **Temps:** an index outside 0–7 raises 2 "Temporary reference out of range.", also for the temp-indexed owners `0x0B`, `0x11`, `0x1F` and for Lua `GetTemp`/`SetTemp`.
- **Params and locals:** reading or writing an index beyond the frame's count raises 8 "Stack number out of range." Error 51 "Local out of range." belongs to primitives that take a local index as an operand (Push Interaction, Find Location For). A missing stack object raises 10 for owners `0x01`, `0x04`, `0x05`, `0x0D`, `0x15`, `0x23`, `0x25` and 21 for `0x0F`, `0x10`, `0x11`, `0x13`, `0x1F`.
- Errors are thrown as C++ exceptions carrying the code. The full code → message table is in [vm-errors.md](vm-errors.md), and what the error dialog and log record is in [r3-error-reports.md](r3-error-reports.md).

## Values

**Confirmed** from Expression (`0x02`), the data-owner reader, Alter Budget (`0x19`) and Generic Sims Call (`0x01`):

- Every value a tree reads through a data owner is a signed 16-bit word. Expression computes in 32 bits and truncates the result to 16 bits when it stores it, so overflow wraps.
- A reference carries a valid range: reads clamp to it and a write outside it raises 20 "Data value out of range." The data-owner reader gives every reference the full 16-bit range, so through Expression this never triggers and every writable destination wraps.
- Only the three motive owners (`0x0E` My motive, `0x0F` Stack Object's motive, `0x11` Stack Object's motive [temp]) are backed by floats, and only on Sims (otherwise error 28). Expression does the arithmetic on the float itself, so `/=` and other fractional results persist in the stored value, and the result is clamped to −100…100. Reads round to the nearest integer, halves away from zero. Exception: `++ and <` and `-- and >` compare the truncated value. Every other owner, person data included, is a plain word. **Confirmed** in game (suite `expressions`): 5 / 2 × 2 stays 5; 0.5 reads 1, −0.5 reads −1 and 1.25 reads 1; +50 from 90 is 100 and −50 from −90 is −100; `++ and <` from 0.5 compares 1 (true against 2); a motive of a non-Sim raises 28. `mod=`, `&=`, `|=`, `^=`, set flag and clear flag with a motive on the left raise 19, like absolute value.
- There is no 32-bit arithmetic. "Assign 32bit Value" (operator `0x15`) copies two adjacent words to two adjacent words. **Confirmed** in game (suite `expressions`): a literal on the left raises 19 and on the right 120; `temp[7]` on the left raises 19, not 2, so the second word is checked as part of the reference; motives on the left raise 19.
- `mod=` stores |lhs| mod |rhs|, never negative. `/=` and `mod=` by zero raise 38. Flag operators take bit numbers 1–16 and raise 13 beyond that.
- **Confirmed** in game (suite `expressions`): `/=` truncates toward zero (−7 / 2 and 7 / −2 are −3); `*=` wraps (300 × 300 is 24464); −32768 / −1 is −32768 without an error; `7 %= -3` is 1; comparisons are signed; `&=`, `|=` and `^=` are bitwise; `++ and <` and `-- and >` compare the new value; flag 16 is the sign bit; flag 17 raises 13 and operator `0x16` raises 1.
- Flag number 0 raises nothing (suite `expressions`): set flag 0 leaves 0 at 0, clear flag 0 leaves −1 at −1, and Flag Set? 0 of −1 is true. That fits a mask of `1 << (0 − 1)`, which x86 shifts by 31: bit 31 of the 32-bit value, outside the stored word, so set and clear change nothing and the test sees the sign extension (**inferred**; Flag Set? 0 of a non-negative value, presumably false, isn't tested).
- Operator `0x14` is absolute value: lhs = |rhs|, truncated to 16 bits, so |−32768| stays −32768. A motive on the left raises 19. Operators above `0x15` raise 1 "Bad operator."
- A constant reference (owner `0x1A`) that doesn't decode, names a BCON that doesn't exist in the scope group, or an entry at or past the BCON's count raises 46 "Invalid constant." It never reads as 0.

Money is a 32-bit engine value outside the variable space. Trees see it in a decimal split, ten-thousands and units, in two words:

- Alter Budget changes the current household's funds by an amount that is either a value times a multiplier (in 32 bits), or Temp 2 × 10,000 + Temp 3. Operand flag `0x02` negates the amount. The handler then takes the false exit when the amount is non-negative and larger than the funds, so a positive amount is spending and `0x02` turns it into earning; the engine call that applies the amount isn't traced, so the direction is **inferred** from that check. `.sasm` calls the flag `earn`.
- Generic Sims Call `0x3E` "Manipulate Available Family Funds" reads or sets any family's funds: Temp 0 family, Temp 1 0 get / 1 set, amount in Temp 2 (ten-thousands) and Temp 3 (units). Maxis' description leaves out that the amount is also scaled by Temp 4 percent (rounded, through a float), so Temp 4 must be 100; with Temp 4 = 0 a get returns 0 and a set empties the account. The float also loses precision above about 16.7 million. Calls `0x32`, `0x46` and `0x48` pass other money amounts in the same split.
- Maxis' global names include `0x0D` "Budget Mod 10000" and `0x0E` "Budget Div 10000", presumably the current household's funds; who writes them is not traced.

## Calls and arguments

For opcodes ≥ `0x100` the interpreter looks up the callee and builds its arguments from the calling node's operands, then pushes a frame. **Confirmed:**

| Mode | Selected by | Arguments |
|---|---|---|
| Temps | operand bytes 0–7 all `0xFF` | The caller's temps |
| Data-owner values | byte 12 bit 0 set (and byte 12 ≠ `0xFF`) | Up to 4 values read through data owners: owner byte 0 / value bytes 1–2, then 3/4–5, 6/7–8, 9/10–11. Further arguments are 0 |
| Caller's parameters | byte 12 bit 1 set, bit 0 clear | Parameter *i* of the caller, for *i* below both the callee's argument count and 8, and only if the caller has that parameter |
| Literals | otherwise | The operand bytes as signed 16-bit words |

Values mode reads only the values the callee takes: a second value naming temp 8 raises nothing when the callee has one argument (**confirmed** in game, suite `calls`). This matches the layout PJSE decodes ([primitives.md](primitives.md#calling-other-bhavs)). The data-owner and caller-parameter modes apply only when the **calling** BHAV's format is `0x8003` or later; in older formats byte 12 is ignored and the arguments are literals (or temps).

**Confirmed** for the pushed frame:

- Its param count is the callee's argument count and its local count the callee's local count; both arrays start at 0, and then the callee's argument count of words is copied from the source the mode selects. A callee with more than 8 arguments reads past the source: thread fields after the temps, operand bytes past the node, or past an 8-word buffer for values and caller's-parameters modes. In data-owner mode with operand bytes 0–7 all `0xFF` every argument is 0. Nothing else is checked at push, so generated code must keep to 8 arguments (4 in data-owner mode).
- It copies the caller's stack object, running object and running-on object. A return copies nothing back, so **the caller keeps its own stack object** whatever the callee did with its own.
- It starts at node 0, except in a tree of type 4 ("Switch" in Maxis' tree-type names): there the first argument selects the start node, clamped to the last node. The argument is unsigned: −1 starts at the last node (**confirmed** in game, suite `calls`, with 1, 99 and −1). With temps as arguments, that is Temp 0. Type 4 is the only tree type the interpreter tests, and no Maxis BHAV in the install has it (they have 0 or 22; see [r2-bhav-corpus.md](r2-bhav-corpus.md)), so type 22 behaves like 0.
- Calling a BHAV with no nodes fails the push and raises 1000 "Stack overflow.", the same error as a failed push for other reasons.

## Finding the callee

**Confirmed:**

- Every frame carries a tree table, which belongs to an object definition (one per OBJD, built when the definition loads). A call opcode pushes its callee with the caller's table, so the whole call chain resolves against the same object. Primitives that run another object's code push with that object's table instead: Run Functional Tree uses the stack object's, and Run Tree by Name uses the table of the definition it searched.
- The table turns a tree ID into a resource key (BHAV, group, ID) and fetches it from the resource manager. The ID selects the group:

  | ID | Group |
  |---|---|
  | `0x0100`–`0x0FFF` | the global group `0x7FD46CD0` |
  | `0x1000`–`0x1FFF` | the group the object definition was loaded from |
  | `0x2000`–`0x2710` | the object's semi-global group |
  | anything else | none |

  No call can reach an ID above `0x2710` (10,000), even though the BHAV format allows them; the call raises 17 "Bad gosub tree number." No BHAV in the install or the Downloads checked has an instance outside `0x0100`–`0x2710`. Maxis trees contain 138 calls to `0x7FFF`, which can't resolve; the groups seen include a family-editing debug object and Open for Business's salon chair. Whether those nodes are reachable is not checked.
- Run Functional Tree pushes onto the same thread with the caller's stack object's tree table and makes that object the callee frame's stack object. The caller's stack object is unchanged on return. Run Tree by Name works per operand mode ([below](#run-tree-by-name)).
- So "private" and "semi-global" are relative to the running object, not to the tree that makes the call. A semi-global tree that calls a private ID calls the running object's own private tree; Maxis semi-globals do this 243 times. A global tree can do the same.
- The semi-global group comes from the first GLOB resource in the object definition's group (any instance). Its name is read from offset `0x40`: as a length byte and that many characters, unless the resource's last byte is zero, in which case as a NUL-terminated string. That covers all three GLOB layouts in [small-resources.md](../formats/small-resources.md#glob). The name becomes a group through the resource manager; the executable's group-name hash is the CRC-24 `GroupHash` of [resource-types.md](../formats/resource-types.md#group-hash), and that's presumably what it uses (**inferred**). An object with no GLOB has no semi-global group, so its semi-global calls raise 17 (**confirmed** in game, suite `data-owners`).
- A frame stores its tree's ID, not the tree. The interpreter looks the tree up again through the frame's table at every step and raises 1103 "Tree not found." if it's gone.
- Which copy of a (BHAV, group, ID) key wins when several packages contain one is up to the resource manager: the last-registered package, with no merging ([r3-resource-loading.md](r3-resource-loading.md#which-copy-wins)).
- **Private and semi-global strings** follow the same rule as private calls and constants: they belong to the definition that owns the running frame's tree table, not to Me and not to the BHAV's own group. Run Tree by Name's name and Dialog's strings look up that definition (frame → tree table → owner GUID → definition) and read STR# from its OBJD group (private) or its GLOB's group (semi-global). **Verified** (`prim_1C_Run_Tree_by_Name`, `prim_24_Dialog`). Animate Object (`0x69`) differs: its animation list is the animated object's own definition, and the running tree's owner only with `b10&0x20`; it falls back from the private table to the semi-global one when the private entry is missing. **Verified** (`prim_69_Animate_Object`).

### Run Tree by Name

`0x1C` reads the tree's name from STR# `0x12F` (scope as above; global with `b2.0`, semi-global with `b2.1`), then searches one definition's trees by BHAV file name: private first, then semi-global, then global, skipping the semi-global trees with `b2.3` and the global ones with `b2.2` ([primitives.md](primitives.md#catalogue)). A private tree with the same name shadows a semi-global or global one. Per `b5` (**verified**, `prim_1C_Run_Tree_by_Name`; **confirmed** in game for modes 0, 2 and 3):

| `b5` | STR# 0xDE | Definition searched | Runs on | Callee's Me | Callee's stack object |
|---|---|---|---|---|---|
| 0 | run in my stack | the stack object's | Me's thread, at once | Me | the caller's stack object |
| 1 | run in stack object's stack | the stack object's | the stack object's thread, at once | the stack object | the stack object (**RE**) |
| 2 | push onto my stack | the stack object's | Me's thread, pushed as a call | Me | the caller's stack object |
| 3 | push onto my stack by GUID | the definition whose GUID is Temp 0 (low) and Temp 1 (high); error 122 if none | Me's thread, pushed as a call | Me | the stack object, or Me when there is none |

The tree runs with the searched definition's tree table, so its private and semi-global calls, constants and strings resolve against that definition. Modes 0–2 need a stack object (error 21 without one); `b5` above 3 raises 44.

**Arguments** (**verified**; **confirmed** in game for each source). The callee's param count is its own argument count, filled from one of three sources:

| Operand | Source |
|---|---|
| `b2.5` | a 4-word block holding the caller's params 0–3; words past the caller's param count are 0 |
| `b2.4` without `b2.5` | a 4-word block holding `DO(b6,w7)`, `DO(b9,w10)`, `DO(b12,w13)` and 0 |
| neither | the running thread's temps, as for a call in temps mode ([above](#calls-and-arguments)) |

A callee with more than 4 arguments reads past the block into the primitive's stack (seen in game: the words after the block are leftovers of the name string). Without either flag the source is the temps of the thread the tree runs on, which in mode 1 is the stack object's (**RE**).

**Temps.** No mode saves or restores temps. The callee shares the temps of the thread it runs on, so in modes 0, 2 and 3 its writes are the caller's temps afterwards (**confirmed**: pushed trees changed Temp 0 and Temp 1 before the node resumed). A mode 1 run writes the stack object's temps and leaves the caller's alone (**RE**).

**Exits** (**verified**):

- A name that isn't found, or an empty name string, takes the false exit at once.
- Modes 0 and 1 run the tree synchronously ([below](#synchronous-runs)): a sentinel frame, then the tree, stepped to completion inside the primitive with their own iteration counter. The node takes the true or false exit the tree returned with. A tree that yields raises 1105 "Check tree primitive blocked completion." on the caller's thread, so a tree meant for these modes must not reach a yielding primitive (Animate, Idle, routing and the like). An error raised inside the tree unwinds through the primitive as the caller thread's error (**inferred**: the run has only cleanup handlers).
- Modes 2 and 3 push the tree, set the node's state word to 1 and return "continue". When the callee returns, the node runs again, sees state 1 and takes the callee's exit (**confirmed**). An error in the callee is the thread's error, as for any call; the node never resumes.
- A push that fails raises 1106 (depth) or 1000, as for a call.
- Frame field `+0x1C` holds 4 in a synchronous run's frame and 1 in a pushed one; what reads it is not traced.

## Primitives

**Confirmed:**

- A primitive handler returns one of four results:
  - 0 false: take the false branch
  - 1 true: take the true branch
  - 2 yield: suspend the thread; the same node runs again on a later tick
  - 3 continue: the handler has already moved the thread, by pushing a frame

  Any other value ends the thread's tick without moving the thread, so the same node runs again next tick, like a yield. Unlike a yield, the tick reports failure to the object; for a Sim that skips the per-tick update that follows a successful tick (motive changes and similar; **inferred**, from the Sim's handler for that report). In a synchronous run it raises 1105 like a yield. The only handler seen to return such a value is Gosub Action (`0x1E`), which returns −1 for actions 1–3, so those actions stall the thread for good.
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
- A per-tree flag pass walks every node, computing callees' flags on demand and merging them in. One bit marks trees that write check-tree advertisement data: an Expression whose operator writes its left side (every operator except the pure comparisons and Flag Set?) with a left owner of `0x0C`, `0x1C` or `0x1D`, and also any Lua (`0x7E`) node. The other bit marks Add/Change the Action String (`0x32`). Run Functional Tree and Run Tree by Name (`0x14`, `0x1C`) set both, since their callee isn't known in advance. This presumably tells interaction code whether a check tree has to run to produce advertisements or an action string; the code that reads the bits hasn't been found.
- Error 102 "Trying to modify variable in const type tree" has no raise site: no code in the executable loads that code as a constant. The message is presumably a leftover, and tree type carries no "const" meaning.
- A separate classifier reports whether a node writes a variable: Expression assignments do and comparisons don't; Sleep, Random, Distance, Direction and others do. Its users are not traced.
- Nodes get their operand object when the BHAV loads, from a per-opcode factory (`node_CreateOperandsForOpcode`). It holds the 16 operand bytes and the node version; the version byte is read only for formats 0x8005 and up, and bytes 8–15 only from 0x8003. Most opcodes get a generic class whose bytes the handlers read in place. 0x10, 0x16, 0x19, 0x1A, 0x1F, 0x24, 0x2D, 0x2E, 0x32, 0x33, 0x6B, 0x6D, 0x6E and 0x71 get their own, which converts older node versions to the newest layout in place, once, while loading; the conversions are tabulated in [primitives.md](primitives.md#node-version-dependent-primitives). No handler reads the node version, so a node's version matters only through that conversion. For formats 1 and 0x8000–0x8002 the loader runs only the upgrade step, which skips the conversions of 0x19 and 0x24 (they happen while reading).
- Every handler's operand reads are traced (catalogue in [primitives.md](primitives.md#catalogue)). Expression never reads byte 4 or bytes 8–15, so byte 4 is no signedness flag.
- The executable also contains Edith's primitive disassembler: one display function per primitive, 61 in all. It can serve as a reference for operand meanings.

## Sleep

**Confirmed** in game by the `timed` suite ([in-game tests](../in-game-tests.md#timed-tests)) unless marked; handler `prim_00_Sleep` (`0x92FF70`):

- Sleep's tick count is a parameter of the running frame, and Sleep counts that parameter down in place, one per tick, yielding until it reaches 0; then it takes the true exit. Afterwards the parameter is 0, so a loop that sleeps on the same parameter has to reload it each round. The global Idle tree (`0x0118`) sleeps on its own parameter, so it takes a fresh count each call.
- A game minute is 30 ticks: 300 ticks of Sleep took 10 game minutes and 600 ticks of Idle 20.
- An object also has a sleep counter in the simulator. Notify Stack Object out of Idle (`0x31`) sets it to 0 when the stack object's current node is a Sleep or Idle, and a Sleep that reads 0 there zeroes its parameter and ends at once; this is how a notify wakes a sleeper (RE). Sleep writes the counter itself only for objects for which a virtual check, not identified, is true (RE).
- A tree pushed onto an object in the middle of a sleep shares that counter: its first Sleep can end at once, and a Sleep of 0 ticks clears the counter first. After a pushed tree is abandoned mid-sleep, the interrupted Sleep clears the counter when it resumes.
- While a simulation flag (bits `0x06` of a simulator state word) is clear, Sleep yields without counting (RE; presumably while the clock is paused).
- A parameter index past the frame's parameters raises error 8. While the flag is clear, a parameter of 0 still exits true. A negative count reads as 0. Notify Stack Object out of Idle raises error 21 without a stack object; on a stack object at an Idle for Input it wakes the idle through the thread, without the counter (RE).
- `simantics-vm` runs Sleep and Notify Stack Object out of Idle natively, as above, counting for every object; waking an Idle for Input is unmodelled.

## Data owners

**Confirmed** in game (suite `data-owners`) unless marked:

- Object data 11 reads as the object's ID. Writing it (as `stack.data[11]` or `me.data[11]`) changes what it reads afterwards and nothing else: the stack object stays where it was, and the object is still found under its old ID and not under the new one.
- An object has as many attributes as its OBJD's count (`0x3A`), but at least 8: with a count of 4 attributes 4–7 read 0 and keep writes and 8 raises 6 "Attribute number out of range."; with a count of 12 the first out of range is 12. Attributes 1000 and 65535 raise 6.
- `stack.attr[param[i]]` (owner `0x16`) reads the stack object's attribute that parameter *i* names. With no stack object it hangs the game: the main thread stops answering and the event log records no crash (seen twice). `stack.attr[i]` raises 10 there.
- A semi-attribute of an object without a GLOB raises 6; a type attribute past the count (0) raises 64, a code with no message.
- A missing private BCON raises 46.

## Data primitives

**Confirmed** from the handlers of the primitives that only touch object data, for the interpreter's native implementations:

- **Test Object Type (`0x20`)** reads the object ID first. With flag `0x04` it doesn't look at the object: it takes the false exit unless some object definition has the GUID, and otherwise writes the operand's GUID (not the object's) to Temp 0 (low word) and Temp 1 (high word). Without it, a missing object or definition is false; the object's definition GUID (or, with flag `0x01`, another GUID of the definition, presumably the original) is compared, and when it differs a second definition's GUID, not identified yet. GUID `0x4C7CAB2B` is replaced by a value taken from Me before any of this: the 32-bit word at `+0xA` of what Me's virtual method at vtable offset `0x484` returns, not identified yet. Flag `0x02` looks the ID up as a neighbour. **Confirmed** in game (suite `objects`): an object's own GUID is true; `0x4C7CAB2B` is false on Me and on another object, so the value from Me isn't Me's GUID; with flag `0x01` the object's own GUID is true and another false (the test object's OBJD has original GUID 0, so the second comparison decides); flag `0x04` writes the GUID's words to Temps 0 and 1, and is false for a GUID no definition has.
- **Array Operation (`0x76`)**: byte 2 non-zero selects the stack object's arrays (no stack object raises 8, not 10 or 21); an array ID outside the object's arrays raises 108. The value operand is read whatever the operation. Operations: 0 clear; 1 write the size into the value (19 if it isn't writable); 2 resize to the value, new elements 0; 3 set every element; 4 insert at the front; 5 append; 6 insert before the index; 7 remove the first; 8 remove the last; 9 remove at the index; `0x0A` search for the value from the index on and write its position into the index, false when the index is out of range or the value isn't found; `0x0B` swap the elements at the value and the index; `0x0C`/`0x0D` sort descending/ascending; anything else raises 1. Indices must be inside the array (6 included: it can't append), and 7 and 8 need a non-empty array; otherwise 109. Every operation except `0x0A` exits true.
  **Confirmed** in game (suite `objects`): an object has as many arrays as its OBJD's count (`0x3B`; with 2, array 2 raises 108), and clear, set size, set all, append and get size behave as above. An array's iterator (`me.array[a].index`, owner `0x29`) is −1 in a new array; after it is written, `.data` (owner `0x2B`) reads and writes the element it names; `.data` with the iterator at −1 raises 109, and so does `me.array[a][temp[0]]` (owner `0x2D`) past the end. Setting a size of −1 ends the game (the control channel closed; seen once).
- **Set to Next (`0x1F`)** reads its start from the destination (the stack object, or with byte 4 bit `0x80` the owner in byte 5 with the 8-bit value in byte 7); a destination without storage raises 19. Byte 8 is read whatever the node version, but loading clears its bits `0x01` and `0x02` and words 9 and 11 in version 0 nodes: `0x01` includes disabled objects (otherwise object data field `0x38` must have neither bit `0x01` nor `0x04`), `0x02` requires object data field `w9` to equal `w11`, `0x04` drops the requirement that object data field `0x6B` is 0. Objects with either of two internal state flags (unidentified) are always skipped. By search type:
  - all objects (0), non-persons (2), category = param 0 (6) or temp 0 (`0x0C`, both against object data field `0x3B`): walk the lot's object list from the object after the current one, from the start when the current value is 0 or not in the list; not found leaves the destination alone.
  - person searches (1 Sims of species 0, `0x28` any, `0x29` pets, `0x2A`–`0x2D` dogs, large dogs, small dogs, cats by person data field `0xBA`) and the GUID searches (4 with `d0`, `0x12` with Temp 1 : Temp 0) walk the Sims or the definition's instances from after the current one, and fail when the current one isn't among them; they write the result, or 0 when nothing is found, and exit true when it's non-zero. A GUID no definition has takes the false exit and writes nothing.
  - "verify stack object" (`0x1A`) is true when the stack object exists and isn't flagged, "verify Sim" (`0x1E`) when it is moreover a person, "verify neighbour" (`0x1D`) when the stack object's value names a neighbour; none of them touches the destination. Career (`0x0A`) is always false; types `0x34` and above raise 30.
  - "same tile" (`0x08`) needs a current object (0, a missing, flagged, filtered-out or disabled one is false); with object data field `0x2A` bit `0x2000` set it raises 23. It then walks the objects on the current object's tile from the one after it, wrapping around, and writes the first that passes the filters (not the field `0x6B` test); finding none, it writes the current object back, so once started it is always true.
  - **Confirmed** in game (suite `set-to-next`): from a missing object the object search starts over and the person search is false and writes 0; at the end the object search leaves the destination and the person search writes 0; search type `0x34` raises 30; an unknown GUID is false and writes nothing; "verify stack object" of a missing object is false and writes nothing.
  - The person search visits the Sims in ascending ID order (suite `set-to-next`). The object search doesn't follow IDs: on the Testilaakso lot, 266 of its steps went to a lower ID and 18 to a higher one. Its order is the game's object list, presumably in an order objects joined it (**inferred**); the other lists' orders aren't known. The other types (neighbours, rooms, slots, families, relationships, …) raise their own errors (8, 23, 28, 55, 104, 119) and aren't recorded here.
- **Run Functional Tree (`0x14`)** needs a stack object. The function number selects an OBJf entry (0 → `0x12` … 9 → `0x1B`, 10 → `0x0E`, 11 → `0x1C`, 12 → `0x10`, 13 → `0x11`, 14 → `0x1D`, 15 → `0x1F`, 16 → `0x20`, 17–23 → `0x24`–`0x2A`, 25 → `0x2C`, 26 → `0x2E`, 27 → `0x35`); function 24 and numbers above 27 take the false exit. The tree is that entry's action in the OBJf with the same group and instance as the object's OBJD, or with flag `0x04` its guard (so a check-only call with no guard is false even when there is an action); an entry past the table's end, or a definition without an OBJf, has neither. The OBJD's own fields play no part, the table is per definition, and Sims behave like other objects. Flag `0x02` passes the caller's params; without it the handler passes no parameter array, and the callee's params are the thread's temps, as for a call in temps mode. Tree 0, a tree that doesn't exist, or a failed push takes the false exit; otherwise the callee runs with the stack object's tree table and the caller takes its exit. **Confirmed** in game (suite `calls`): without flag `0x02` the params are the temps; with it, a caller's params are passed, and a caller with no params passes the temps (one case: a callee of 2 arguments); a missing tree, a check-only call without a guard and function 24 are false.

## Synchronous runs

A second entry point runs a tree to completion within one call, for check (guard) trees and the like. **Confirmed:** it saves the thread's iteration counter and starts its own from zero, restoring the thread's afterwards; it runs steps until the pushed frame returns, and raises 1105 "Check tree primitive blocked completion." if any primitive yields or returns an invalid result. So a guard must not reach a yielding primitive, directly or through calls. **Inferred:** Lua's `RunTree` uses the same path; to be checked through the Lua bindings.

**Confirmed:** a synchronous run uses the caller thread's stack: it pushes a sentinel frame (tree `0xFFFF`, stack object 0), then the tree, whose stack object is set to the run's target object rather than inherited. It shares the thread's temps, so a check tree's temp writes are visible afterwards. The object-level wrapper can save and restore the 8 temps around the run; the callers seen (timer callbacks, Lua `RunTree`) don't ask for it, and whether the TTAB guard path does is open.

**Confirmed** in the game (the [in-game tests](../in-game-tests.md)): an error raised inside a synchronous run on an ordinary lot object (38 from a division by zero, 2 from a temp index of 8) doesn't unwind out of `thread_RunTreeNow`. The run returns false and leaves the code in the thread's pending-error word, so the per-tick loop would report it afterwards. A run started while that word is set does nothing and returns false.

## Interaction trees

- **Action tree, confirmed:** Idle for Input on a Sim pushes it on the Sim's thread, so Me is the Sim. The stack object is the interaction's target object, the tree table is the target's (private and semi-global IDs and constants resolve against the target's OBJD group and GLOB), and the params are the interaction's 4 argument words.
- **Guard tree, partly inferred.** **Confirmed:**
  - The guard's ID comes from the TTAB entry. It runs synchronously with the target's tree table.
  - It gets a 4-word argument block: arg 0 is 1 in a mode the caller flags (presumably autonomous), arg 1 is 1 for one kind of interaction, arg 2 is a value from the caller, arg 3 is 0. Maxis guards read param 0 as "autonomous".
  - The evaluator clears object data fields `0x06`, `0x32`, `0x65` and `0x68` before the run and reads them back afterwards as the interaction's outputs.

  **Not confirmed:** that Me is the Sim and the stack object is the target, as for actions.

## Loading BHAVs

**Confirmed** from the BHAV reader:

- No check on argument count, local count or node count. The node count is read as signed, so `0x8000` or more loads no nodes, and calling the tree raises 1000. The practical limit is 32,767 nodes.
- The header flag byte is forced to 0 below format `0x8008`, and its bit 0 is always cleared on load.
- A format word below `0x8000` is taken as a headerless legacy tree: the word is the node count, with 4 arguments and 4 locals.

## Lua surface

Lua 5.0 is linked in. **Confirmed** from the registration code:

- There are two Lua states. The one that runs primitive `0x7E` scripts gets the globals, the classes and frame access. A second one, set up in response to a message, gets only the globals and classes.
- Both states remove `debug`, `dofile`, `loadfile`, `loadlib`, `loadstring` and `require`; scripts cannot load code. `print`, `DebugPrint`, `DebugPrintIf`, `printif` and `DumpLuaStack` exist but do nothing in this build.
- Frame access (script state only): `SetScriptReturnValue`, `GetStackObjectId`, `GetRunningObjectId`, `GetRunningOnObjectId`, `SetCacheable`, `SetCacheableTemps`, `RunTree`, `RunTreeWithGuid`, `MultiplyAdValues`, `KissingPointsUnlock`, `KissingPointsNumLeft`, `Get`/`SetLocal`, `Get`/`SetTemp`, `Get`/`SetTreeParameter`, `GetPrimitiveParameter`, `IsFlagSet`/`SetFlag`/`ClearFlag` (aliases of `IsBitSet`/`SetBit`/`ClearBit`), `ObjectError`, `ObjectAssert`.
- Globals: string lookup (`GetString`, `GetStringBySelector`), GUID and bit helpers, Sim, neighbour and object data access (`Get`/`SetPersonData`, `Get`/`SetPersonMotive`, `Get`/`SetObjectData`, attributes, semi-attributes, object definition fields, object arrays), relationships, constants (`GetConstant`, `GetConstantWithGuid`, `GetConstantsTableByGuid`, …), simulator globals, catalogue names, `OverrideTreeTable`, `GetObjectGroupID`, `GetCustomStationNames`, `StartSound`. 54 names in all, counting the no-op print functions.
- Classes with methods: `CachedPerson` (16), `CachedNeighbor` (11), `CachedFamily` (13), `ObjectDefinition` (2), `ObjectManager` (17, with query and species constants), `Neighborhood` (27), `NeighborhoodManager` (9), `Inventory` (24, with scope constants), `BusinessInfo` (26), `WeatherInfo` (23), `ObjectDataTable` and `NeighborDataTable` (17 each), `LightingManager` (1), and namespaces `nWorld` (52), `nGameState` (8), `nMessaging` (3), `nBusiness` (3), `nDataTable` (2), plus a set of UI functions (`ShowTextNotification`, progress dialogs, `UpdateSimChooserUI`, …).
- A `0x7E` script runs synchronously. The primitive returns the value set with `SetScriptReturnValue`, true if the script sets none; a script error raises a VM error (default 155) instead of returning false.

Every function's parameters, results and effects are in [r3-lua-api.md](r3-lua-api.md) and its data file.

## Next steps

- Whether a tree run from Lua (`RunTree`) raises 1105 when it reaches a yielding primitive.
- Who reads the per-tree flag bits and the write classifier.
- Alter Budget's direction flag, and who writes globals `0x0D`/`0x0E` ("Budget Mod/Div 10000").
- Where animation event trees run, and whether Create New Object Instance runs the new object's init inline.
- Guards: Me and stack object binding, and whether the guard path saves and restores temps.
- Run Tree by Name mode 1 in game: the stack object's thread and temps.
