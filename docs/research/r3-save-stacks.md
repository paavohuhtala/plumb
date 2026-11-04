# R3: saved SimAntics stacks in lot packages (Ultimate Collection executable)

How a lot save records running SimAntics threads, how each saved frame names its code and position, and what the interpreter does when that code has changed or gone. From UC's `Sims2EP9.exe` and lot packages of a played neighbourhood. **Confirmed** means read from the code or seen in real save data; **inferred** means a reading that still needs a test.

## Summary

- Lot saves store every object's full SimAntics stack, one frame per active call, Sims included. **Confirmed**, code and data.
- A frame names its code by **BHAV instance ID** (the tree number a call uses) plus a **lot-local object-type index**, which the lot's `objt` table maps to the **GUID** of the object definition whose tree table the frame uses. No BHAV group, resource key or checksum is saved. **Confirmed.**
- A frame names its position by **node index**, and stores its primitive state word and its own parameter and local arrays with their counts. **Confirmed.**
- Nothing is checked on load. The interpreter looks the BHAV up by (definition, instance ID) at every step ([r3-vm-runtime.md](r3-vm-runtime.md#finding-the-callee)) and resumes at the saved node index of whatever BHAV has that ID now.

So for any BHAV that can be on a stack when the game saves, its instance ID, node order and parameter and local counts are part of the save format.

## Where stacks are saved

**Confirmed** from the object save and load code and real lots:

- Each object on a lot is one resource whose instance is the object ID: `XOBJ` (`0x584F424A`) for ordinary objects, `XMTO` (`0x584D544F`) for objects selected by a definition test not traced yet, `PERS` (`0x50455253`) for Sims. All three start with a 64-byte zero block and all carry a stack.
- The stack sits partway through the object record, after the object's data fields and arrays and before further subsystem blocks, so its offset varies with data sizes and save version. A reader has to parse the whole object record.
- In played lots almost every object holds a non-empty stack, usually its main loop sleeping in a global idle BHAV (private `0x1000`/`0x1001` → global `0x0118`, for example). Sims' stacks run through the person semi-globals into the current interaction, with the interaction object's frames on top (8–11 frames for a social interaction).

## Record layout

Little-endian. Versions are the lot's save version.

Stack (**confirmed**; present when the version is above `0x19`):

| Field | Size | Notes |
|---|---|---|
| frame count | u32 | |
| reserved | u32 | written 0, ignored on read |
| frames | — | bottom (oldest) first, top (running) last |

Frame (**confirmed**):

| Field | Size | Notes |
|---|---|---|
| stack object | u16 | object ID, 0 for none; version above `0x19` |
| tree ID | u16 | BHAV instance ID. In memory bit 15 carries a flag, masked off when saving |
| node index | u16 | the current node; in a caller frame, the call node |
| local count | u8 | L |
| param count | u8 | P |
| running object | u16 | the thread's own object; version `0xA5` or later, otherwise the object's ID |
| running-on object | u16 | the object whose code the frame runs; same version rule |
| params | P × u16 | |
| locals | L × u16 | |
| primitive state | u32 | the per-node state word. Sim interaction frames in real saves hold float values here (e.g. 7.0) |
| code owner | u16 | lot-local object-type index (below) |

The two object fields are named after Lua's `GetRunningObjectId`/`GetRunningOnObjectId` (**inferred**); real data agrees, with the Sim and the interaction object in a Sim's interaction frames. Loading also clears a per-frame flag byte that a push sets (meaning not traced).

## The object-type table (`objt`)

Type `objt` (`0x6F626A74`), one per lot package. **Confirmed:**

- On save, every object definition in use on the lot is numbered 1, 2, 3, … in the definition manager's order; unused ones get 0. The numbering is rebuilt at every save.
- On load, each saved entry is looked up by GUID, the matching definition gets its saved index back, and saved type indices resolve through it.
- Layout: the 64-byte zero block, u32 `objt` marker, u32 version (`0x55` written by this build, `0x4E` seen in an older save), u32 0, then entries until a GUID of 0:

| Field | Size | Notes |
|---|---|---|
| GUID | u32 | OBJD GUID; 0 ends the table |
| two definition values | 2 × u32 | compared on load; meaning unknown (not OBJD fields or resource counts) |
| OBJD `0x3A`, `0x3B` | 2 × u32 | attribute count and object-array count |
| catalogue value | u32 | from a STR# associated with the definition; not traced |
| type index | u16 | what frames refer to |
| OBJD `0x09` | u16 | object type |
| name | string | |
| flags | u32 | 0, 1 or 3, from two definition booleans |
| OBJD `0xD0` | u32 | the "formerly object model" GUID field |

Older versions omit fields: the two definition values before version 1, the attribute and array counts before `0x46`, the catalogue value before `0x47`, the object type before 2, the name before `0x3F`, the flags and `0xD0` before `0x49`.

In real saves every code-owner index decodes to the definition whose code the frame runs, e.g. Sim interaction frames point at the social-interaction or controller object that owns the interaction.

## Load-time checks

**Confirmed** from the `objt` reader:

- A saved GUID that no installed definition has gets no index, so frames and objects that refer to it have no definition.
- An installed definition counts as changed when the two definition values, the catalogue value or (in newer versions) a flag differ from the saved ones. Different attribute or array counts are passed to the definition separately.
- Missing and changed definitions go on a list; a changed one's record carries the GUID of Maxis' "Placeholder" object, a missing one's its saved `0xD0` GUID. Who reads that list, and whether affected objects are deleted, reset or replaced, is not traced.
- The stack and frame readers look up no BHAV and check no node index. Parameter and local counts come from the save, not from the BHAV header.
- **Inferred:** nothing in the comparison covers BHAV contents, so editing a mod's BHAVs without touching its OBJD and catalogue strings goes unnoticed at load.

## Execution after load

**Confirmed** from the interpreter step:

- No definition behind the code owner: 1102 "Behavior not found. Probably a reset() problem." (**inferred** that a missing definition arrives here as a null code owner; the frame reader's resolver wasn't read.)
- No BHAV with the saved ID in the scope group: 1103 "Tree not found. Probably a reset() problem."
- A BHAV with no nodes: the frame is popped and the caller continues as if it returned true.
- Node index past the end: 1104 "Transition to node that does not exist."
- When a callee returns, the caller's saved node is fetched again and its true or false branch taken (or the node runs again if its state word is non-zero), so a caller frame's node index must still point at the same call node.

The "Probably a reset() problem" in 1102/1103 fits: these are the errors a save with changed code produces, shown on the affected thread's first tick (with testing cheats on; otherwise the object silently resets, see [r3-error-reports.md](r3-error-reports.md)).

**Inferred:** reading a local or parameter beyond the saved counts raises 51 "Local out of range." or 10, so a new version of a BHAV that needs more locals breaks frames saved under the old one; and a different primitive at the saved node misreads the saved state word.

## Consequences for the compiler

- A BHAV is **persistent** if it can be on a stack when the game saves: it yields (sleep, animate, route, idle, wait), calls something that can yield, or runs as a main loop or interaction action. Across builds of a mod, a persistent BHAV must keep:
  - its instance ID, in the same range (renumbering makes saved frames run whatever BHAV now has the old number, or raise 1103);
  - the node index of every node a frame can be stopped at: yielding primitives, calls that can lead to a yield, and nodes whose state word matters;
  - its parameter and local counts, or at least not grow them.
- BHAVs that never yield (guards, pure functions) are never on a saved stack and can be renumbered and relaid freely. The yield analysis that tells them apart is needed anyway ([primitives.md](primitives.md#catalogue)).
- The definition is found by GUID, so a mod must keep its OBJD GUIDs. The OBJD's group and instance don't matter to saved frames, but its group (private trees) and GLOB (semi-global trees) decide what the saved IDs resolve to.
- `plumb build` can enforce this with the `.meta` sidecars: record each persistent BHAV's instance ID and the node index of each stop point, and report a build that would move them. Otherwise release notes have to tell players to reset affected objects before updating.

## Open

- The frame reader's code-owner resolver: confirm a missing definition gives no tree table.
- Who consumes the missing/changed definition list, and what happens to those objects' stacks.
- The two compared definition values in `objt`.
- What selects `XMTO` over `XOBJ`.
- The per-frame flag cleared on load, and the stack-object field's meaning when non-zero.
- A live test: save with an object mid-BHAV, renumber or reorder that BHAV in a test mod, reload, and record what happens.
