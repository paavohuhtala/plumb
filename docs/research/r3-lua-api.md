# R3: the game's Lua API

What the UC executable gives Lua scripts: the states, the libraries, how primitive `0x7E` runs a script and exchanges values with SimAntics, and every function and constant the game registers. The full list, with parameters, result counts and effects, is machine-readable in [data/lua-api.json](data/lua-api.json) for generating LuaLS stubs and Sima extern declarations. Function names in backticks after a fact are the Binary Ninja database's. **Verified** means read from the code, **inferred** a reading not yet checked.

## States and libraries

There are two Lua 5.0 states (**verified**):

- **VM state** (`lua_CreateVmScriptState`): runs primitive `0x7E` scripts. It gets the globals, the classes and the frame functions (`lua_RegisterGlobals`, `lua_RegisterFrameAccess`).
- **UI state**: the UI system's own state. When the UI creates it, it posts a message on which the script manager registers the globals and classes into it (`lua_ScriptManagerOnMessage`), but not the frame functions. The UI adds a `Window` class of its own.

The VM state is opened with the base library (which in Lua 5.0 includes `coroutine`), `string`, `math` and `table`, plus GZ's thread library. `io` and the Lua 4 compatibility layer are not opened, and `debug` is opened and then removed. Both states also remove `dofile`, `loadfile`, `loadlib`, `loadstring` and `require`, so scripts can't load code. `print`, `DebugPrint`, `DebugPrintIf`, `printif` and `DumpLuaStack` do nothing. (**Verified**: the open flags are `0x3C` in `lua_CreateVmScriptState`.)

## Primitive 0x7E

The operands are in the [catalogue](primitives.md#catalogue): which STR# entry names the script or holds its source, and whether to pass three arguments. A script runs **synchronously** inside the primitive, and the primitive never yields (**verified**). While it runs, a context holds Me, the running frame, the operands and the three evaluated arguments, and the frame functions work on these:

| Need | Functions |
|---|---|
| Arguments | `GetPrimitiveParameter(i)`, `i` 0–2: the values `DO(b6,w7)`, `DO(b9,w10)`, `DO(b12,w13)` evaluated before the run. Asking without operand bit `0x08`, or for another index, is an error (**verified**) |
| Temps | `GetTemp(i)`, `SetTemp(i, v)`: the thread's 8 temps, shared with the calling tree (index outside 0–7 raises 2) |
| Params and locals | `GetTreeParameter(i)`, `SetTreeParameter(i, v)`, `GetLocal(i)`, `SetLocal(i, v)`: the calling frame's |
| Objects | `GetStackObjectId()`, `GetRunningObjectId()`, `GetRunningOnObjectId()` |
| Result | `SetScriptReturnValue(b)`: the primitive's branch; true when the script sets none |
| Errors | `ObjectError()`, `ObjectAssert(b)`; a Lua error raises a VM error, by default 155, or the code a failing engine function set (e.g. 122 from `RunTreeWithGuid` when the GUID has no definition) |
| Trees | `RunTree(name, [stackObjectId], args...)` runs Me's tree of that name with Me's tree table and up to 8 arguments, the stack object defaulting to the frame's; `RunTreeWithGuid(guid, name, ...)` uses the definition with that GUID. Both return the tree's boolean result |

Because the result comes back to the script, a tree run from Lua finishes before the call returns (**verified**). What happens when such a tree reaches a primitive that yields is not traced; the synchronous runner described in [r3-vm-runtime.md](r3-vm-runtime.md#primitives) raises 1105 in that case (**inferred**).

`SetCacheable` and `SetCacheableTemps` mark the script's result as cacheable; their consumer was not traced. `MultiplyAdValues` and the `KissingPoints…` pair are frame functions too; by their names they concern check-tree advertisements and the romance reward (**inferred**).

## Calling conventions

- **Globals**: plain functions, e.g. `GetPersonData(id, field)`.
- **Namespaces** `nWorld`, `nGameState`, `nMessaging`, `nBusiness`, `nDataTable`, `nUI`: tables of functions, called as `nWorld.GetLotSizeX()`.
- **Classes** (`CachedPerson`, `CachedNeighbor`, `CachedFamily`, `ObjectDefinition`, `ObjectManager`, `Neighborhood`, `NeighborhoodManager`, `Inventory`, `InventoryToken`, `BusinessInfo`, `ProfitAndLossData`, `CustomerData`, `EmployeeData`, `WeatherInfo`, `ObjectDataTable`, `NeighborDataTable`, `LightingManager`; `Window` in the UI state): userdata wrapping a C++ object. `Class.new()` makes an instance, `__tostring` and `__gc` are set, and every method is called with `:`. The method thunk checks that `self` is an instance ("Attempted function call on C++ class instead of C++ class instance.") and removes it, so the method's own arguments start at index 1 (**verified**, `lua_RegisterClass`). Some methods return instances of other classes, e.g. `Inventory` returns `InventoryToken`s and `BusinessInfo` returns `ProfitAndLossData`, `CustomerData` and `EmployeeData`.
- **Constants** sit in the class tables: `ObjectManager.kQuery_*` and `kSpeciesFlag_*`/`kSpeciesMask_All`, `Inventory.kType*` and others (22 in all).
- **Arguments** are read by position as 32-bit integers in most functions. Objects and Sims are passed as object IDs and GUIDs as numbers; strings appear only where named (tree names, table names, sound names). Functions don't check argument counts: a missing argument reads as 0.
- **Errors**: invalid IDs raise a VM error with messages such as "Could not find object: %d" or "Lot with id %d does not exist!"; the messages are in the data file.

## Effects

Each function in the data file has an `effect`:

| Effect | Count | Meaning |
|---|---|---|
| `pure` | 19 | no game or VM state: GUID and bit helpers, `RoundFloat`, the no-op prints |
| `frame_read` | 8 | reads the running frame or thread |
| `frame_write` | 6 | writes temps, params, locals or the primitive's result |
| `error` | 2 | raises a VM error |
| `runs_tree` | 2 | runs a SimAntics tree to completion |
| `world_read` | 241 | reads game state |
| `world_write` | 111 | changes game state |
| `ui` | 15 | drives the game UI |

No function yields: none of the handlers calls `lua_yield` (its only callers are inside the Lua library, for `coroutine.yield`), and the primitive runs scripts to completion. So for Sima every Lua extern is non-yielding; `runs_tree` functions take on the called tree's world effects but can't make the caller wait. The split between `world_read` and `world_write` comes from the function names (`get`, `is`, `has`, `count`, `find` and the like read), not from tracing each body (**inferred**), and `world_write` errs on the side of writes.

## How the list was extracted

The registration functions fill their tables at run time, so the list comes from their code (decompiled with Ghidra, rebuilt by address), and each handler's use of `cIGZLua5Thread` gives its parameters: which stack indices it reads, as which type, whether it reads the argument count, and what it returns. TS2's `cIGZLua5Thread` vtable is gzcom-dll's with three extra slots (`AbsIndex` at `0x5C`, `ToPointer` at `0xC4`, an inspector at `0x140`). The data file records 426 entries: 404 functions and 22 constants.

Limits of the data:

- Parameter types are the conversions the handler applies (`ToSint32` gives `integer`, `ToNumber` gives `number`); a handler that reads through a helper function shows no parameters there.
- `results` is the count the handler returns; `result_types` is filled only when the handler pushes directly (about 60 push through helpers).
- `variadic` means the handler looks at the argument count, usually for optional trailing arguments.
