# R3: what a VM error reports (Ultimate Collection executable)

What the game shows and writes when a SimAntics thread raises a VM error, from analysis of UC's `Sims2EP9.exe` and real `ObjectError_*.txt` files. Behaviour only. **Confirmed** means read from the code or seen in real logs; **inferred** means a reading that still needs a test. Error codes and messages are in [vm-errors.md](vm-errors.md); how the interpreter raises them is in [r3-vm-runtime.md](r3-vm-runtime.md).

## From exception to report

- **Confirmed:** the tick and synchronous-run entry points catch the VM exception, store its code on the thread and mark the object as having an error. They don't unwind the stack: every frame stays as it was when the error was raised, so the report shows the full stack at the point of failure.
- **Confirmed:** the simulator's per-tick object loop checks each object's thread before and after ticking it. If the thread has an error code, the loop hands the object to its error handler and ends the object loop for this tick.
- **Confirmed:** an error inside a synchronous run (check trees and the like) can also be reported at once, from inside the run, under conditions that depend on a simulator setting and on some object flags. Then the dialog offers only Cancel (below). **Inferred:** Sims meet the condition and ordinary objects don't. Two forced errors on ordinary objects logged the thread's own iteration count, one on a Sim logged the synchronous run's count (1). The error code stays on the thread after such a report, so the per-tick loop presumably reports it again in the normal way.
- **Confirmed:** only one report runs at a time. An error raised while a report is in progress is not reported.

## When there is a dialog and a log

- **Confirmed:** the error handler shows the dialog and writes the log only when a game-wide debug flag is set, or a tracer (Edith's debugger, absent in retail) is attached. Otherwise it writes and shows nothing: it clears the error detail text (below) and resets the object, the same reset as the dialog's Reset button.
- **Inferred:** that flag is `testingcheatsenabled`. The same flag adds "Force Error" (and "Dump Happy Log" for Sims) to the debug pie menu and controls whether some developer command-line switches are read. Its implementation sits in SecuROM-relocated code and was not read. All real logs seen end with `testingcheatsenabled = true`.
- So without testing cheats a broken object silently resets and leaves no trace.
- **Confirmed:** "Force Error" runs global BHAV `0x2DA` ("Interaction - Object Error"). Its check tree, global `0x2DC` ("CT - Object Error"), is a single disabled Break Point node whose operand owner word is `0xFFFF`; reading that owner raises error 91 "Hit Break Point Primitive." ([primitives.md](primitives.md#catalogue)), so a forced error always reports 91 at node 0 of `0x2DC`, also seen in the game. Players use it to get a log of an object's state on demand; such logs say nothing about a real fault.

## The dialog

**Confirmed:** a modal dialog titled "Object Error":

```
An error occurred in object "<object name>" #<object id>,
Error: <message>
 The stack trace is saved in "<full path of the log file>".
```

If the log file can't be created, the first line is followed by " The stack trace could not be saved." and the message is left out.

`<message>` is the message from the code table. If an error detail text is set, it follows on a new line; for codes 155 and 161 it replaces the table message. **Confirmed:** Lua's `ObjectError(message)` sets the detail text to its argument and raises 155, so the dialog shows the script's own message. Other Lua bindings raise specific codes (e.g. 20, 55, 104) without a detail text. Codes with no table entry give an empty message. The detail text is cleared after every report.

**Confirmed** in the game: the simulation is paused while the dialog is open; no node runs until it closes.

### Buttons

**Confirmed**, in retail (no tracer attached):

| Situation | Buttons |
|---|---|
| Error found by the per-tick loop | Cancel, Reset, Delete |
| Error reported at once from a synchronous run | Cancel |

- **Reset** reinitialises the object's data, stack and state, the same reset as the silent one.
- **Delete** removes the object from the lot.
- **Cancel** in the normal case clears the thread's error code and nothing else. The stack is kept, so the thread resumes at the failing node, which runs again next tick and, if nothing changed, fails again. Seen in the game with Force Error on an ordinary object: every Cancel reran node 0 of `0x2DC` (still on the object's stack, though it was a check tree) and raised 91 again; Reset ended it. In the synchronous case Cancel leaves the error code on the thread.
- With a tracer attached, a Trace button replaces Cancel. Not reachable in retail.
- **Confirmed:** a startup option `objecterror` (read like `edithDebug` and `noVisitors`, presumably a command-line switch) with the value `reset`, `delete` or `trace` applies that choice without showing the dialog; any other value counts as Cancel. The log is still written.

## The log file

- **Confirmed:** the file goes to the `Logs` folder in the game's user data folder, named `ObjectError_<neighbourhood>_t<number>.txt`. `<neighbourhood>` is the neighbourhood prefix (e.g. `N002`), or `NbhdUnknown` outside one. `<number>` comes from the simulator and is replaced by a random number when it is 0. **Inferred:** it is the simulator tick count (real values are around 400,000), so two reports in the same tick overwrite each other.
- A similar `LotState_<neighbourhood>_t<number>.txt` lot dump exists behind a cheat; not examined.

### Layout

**Confirmed** from the writer and from real logs. Sections, in order:

1. `Build: <version>` and `at <build date>` (`1.17.0.66`, `Oct 11 2008,15:12:07` for UC).
2. **Header and stack**:
   ```
   Object id: <id>
   name: <object name>
   Stack size: <frame count>
   Error: <message>            (only if the thread has an error code)
   Iterations: <nodes run>
     Frame <n-1>:              (top first, down to Frame 0, the thread's root)
       Stack Object id: <id>
       Stack Object name: <name>   (only if that id resolves to an object)
       Node: <node index>
       Tree: id <tree id> name '<tree name>' version <tree version>
       from <tree source>
       Prim state: <state>
       Params: <v0> <v1> …    Locals: <v0> <v1> …
   ```
   A `Node text:` line (Edith's disassembly of the node) is printed only with a tracer attached.
3. `Global Simulator Variables`: the 60 simulator globals as `<label> = <value>`. The label table is missing in retail, so real logs show ` = <value>`.
4. `Other Simulator Details`: `All Menus On` and `Move Objects On`.
5. `My Object:`: the erroring object's state (below).
6. `Inventory contents:`: global and lot inventories (token GUID, flags, count, category, properties).
7. `Current Stack Object:`: the same state dump for the top frame's stack object, if it exists.
8. `Lot Object Dump`: one line per object on the lot: `Object Name : <name> id : <id>`, containment (`Contained within object id <id> in slot <n>`), `Killed` or `Marked for delete when no longer in use`, and `Room: <n>`.
9. `Dumping all current cheats`: every game property as `<name> = <value>`.

The object state dump: for Sims, first the interaction queue (per entry: name, index, TreeID, initiating object, icon object, icon table index, icon GUID), then person data and motives (as floats). Then for every object: contained objects by slot, object data, attributes, semi-global attributes, object arrays, the 8 temps, object data tables and neighbour data tables, each value as `<index>, <label> = <value>`. Attribute labels come from the object's label tables; object data and person data labels are empty in retail.

### Per frame

**Confirmed:**

- **Frame number**: the depth, top of the stack first.
- **Stack Object id / name**: the frame's stack object, by its instance id on the lot. The frame's owner ("Me") is not printed; every frame is on the erroring object's thread.
- **Node**: the frame's current node index, unsigned. What it points at depends on the error:
  - A primitive that raises an error (most codes below 1000), and 1101 (iteration limit, checked before the node runs): the executing node.
  - 17 (bad call target), 1000 and 1106 (push failures): the calling node.
  - 1100 when the chosen branch is Error (`0xFFFC`): the node whose branch it is, also when a callee returns into the caller's Error branch (then the call node).
  - 1100 for targets `0xFFFB` or `0xFFFF`, and 1104 (target past the last node): the stored target itself (`65531`, `65535` or the bad index). The node that jumped there is not recorded.
  - Frames below the top: the call node, or a returned exit target (`65533`/`65534`) when a frame above was pushed before the return was processed.
- **Tree id**: the BHAV instance in call space (`0x0100`–`0x0FFF` global, `0x1000`–`0x1FFF` private, `0x2000`–`0x2710` semi-global), signed decimal. `-1` with name `'No behavior'`, version 0, empty source and prim state 1 is the placeholder frame a synchronous run pushes under its tree, so such frames mark where C++ code ran a tree to completion.
- **Tree name**: the BHAV's 64-byte file name.
- **Version**: the BHAV header's 32-bit tree-version field, signed. Maxis values print as about −32760 (`0xFFFF80xx`); values like −32706 (`0x803E` in the low word) exceed every format number, so this is not the format field.
- **from**: the tree's source: `global`, the semi-global group's name as in the GLOB (e.g. `PersonGlobals`), or for private trees a file name (`TemplatePerson` for a Sim's private trees, not the Sim's object name). **Inferred:** the name of the object file that owns the tree.
- **Prim state**: the frame's per-node state word.
- **Params / Locals**: every parameter and local by position, as signed 16-bit decimals. Temps are not per frame; the thread's 8 temps are in the object state dump.

Not reported anywhere: the object's GUID, its resource group or package, the failing node's opcode or operands, or which branch was taken. GUIDs appear only for inventory tokens and interaction icons.

### Names

**Confirmed:** `name:`, `Stack Object name:` and the lot dump all use the same per-object name: for objects the object definition's name, with a multi-tile suffix such as `(1,0)`; for Sims a character file name followed by the Sim's first name. **Inferred:** objects take it from their OBJD's file-name field.

## Example

Sanitised from a real log:

```
Build: 1.17.0.66
at Oct 11 2008,15:12:07

Object id: 261
name: N001_User00123 - Firstname
Stack size: 4
Error: Hit Break Point Primitive.
Iterations: 1
  Frame 3:
    Stack Object id: 261
    Stack Object name: N001_User00123 - Firstname
    Node: 0
    Tree: id 732 name 'CT - Object Error' version -32761
    from global
    Prim state: 0
    Params:    Locals:
  Frame 2:
    Stack Object id: 0
    Node: 0
    Tree: id -1 name 'No behavior' version 0
    from 
    Prim state: 1
    Params:    Locals:
  Frame 1:
    Stack Object id: 284
    Stack Object name: Sofa - Example (1,0)
    Node: 23
    Tree: id 8233 name 'Function - Main - Process Autonomy' version 61
    from PersonGlobals
    Prim state: 0
    Params:    Locals: 284 0
  Frame 0:
    Stack Object id: 261
    Stack Object name: N001_User00123 - Firstname
    Node: 1
    Tree: id 4096 name 'Function - Main' version 2
    from TemplatePerson
    Prim state: 0
    Params:    Locals:
```

## Consequences for source maps

- Every frame gives (source, tree id, tree name, tree version, node index) plus parameter and local values: enough to map the whole stack to source lines. The top frame shows where the error happened; the rest show call sites.
- The game identifies trees by source name and tree id, not GUID or package, so a map should be keyed the same way: (semi-global name or object file name, tree id) → node → source span. Tree name and version then check that the map matches the installed build.
- The compiler controls the BHAV name, the tree-version field and the OBJD name, and all three are printed. The version could carry a build stamp, if the game ignores the field otherwise (not checked).
- For 1104 and 1100 via `0xFFFB`/`0xFFFF` the log shows the target, not the node that jumped, so the tool should list the nodes whose branches hold that value. The compiler never emits such targets, so a hit means a compiler bug or a hand-edited tree.
- For 1100 through an Error branch the node itself is reported, so a construct that compiles to "branch to Error" (an assertion, an unreachable arm) maps straight to its line.
- Parameters and locals print by index; a map that names each tree's slots lets a tool print `count = 3` instead of `Locals: 3`.
- A Lua error shows only the message text and the `0x7E` node, so the compiler should put the chunk name and line into messages passed to `ObjectError`.
- Logs exist only with testing cheats on, so bug reports need `testingcheatsenabled`. Force Error logs (error 91 with the Object Error trees on top) are state snapshots, and a tool should say so.

## Open

- The flag that gates the dialog (read as `testingcheatsenabled`, not verified in code), and what the `fullObjectErrors` switch changes.
- When a synchronous-run error is reported at once, and whether the per-tick loop then reports it again.
- What `from` shows for private trees of ordinary objects, and where the name comes from.
- Whether the game reads the tree-version field for anything else.
- Whether `t<number>` is the tick count.
- Other code paths that set the detail text, and what a Lua runtime error (not `ObjectError`) shows.
