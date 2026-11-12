# Live debugging in the game

Source-level debugging of SimAntics running in the real game: breakpoints, stepping, the stack and values, and a break on VM errors, shown in the same debugger views as the [interpreter](sima-design.md#interpreter). A plugin DLL loaded into the game talks to the daemon; the IDE and VS Code see a live game as one more kind of debug session.

Companion documents: [r3-vm-runtime.md](research/r3-vm-runtime.md) (VM behaviour the hooks rely on), [r3-error-reports.md](research/r3-error-reports.md) (what an error does today), [ide-design.md](ide-design.md) (daemon, DAP, web UI). Addresses and the decompiled detail behind this plan are in the local reverse-engineering notes, not here.

## What the executable offers

Read in UC's `Sims2EP9.exe`. **Confirmed** means read in the code; **inferred** still needs a test in the running game.

- **One function runs every node.** A thread's step function executes one node of its top frame and returns 0 (node done, keep stepping), 1 (yielded: the tick ends normally and the same node runs again next tick) or 2 (a primitive returned an invalid result; the tick fails). Ordinary ticks and synchronous runs (check trees, Lua `RunTree`) both call it through the thread's vtable, and every thread class shares the same implementation. A hook on its entry sees each node before it runs, with the thread and its top frame. **Confirmed.**
- **The thread is plain data.** Frame stack as a vector of frame pointers, the iteration counter, the 8 temps, the last result; a frame holds tree ID, node index, state word, stack object, tree table, params and locals ([r3-vm-runtime.md](research/r3-vm-runtime.md#executing-a-thread)). Reading them needs no game calls, and the frame's own getters and setters (param and local counts, get and set by index, tree ID, node index, state, stack object) are there to call where a direct write would be fragile. **Confirmed.** Of the frame's three object IDs, the first is Me and the second the object whose code runs (a Sim running another object's semi-global interaction tree shows the Sim, then that object); the third's meaning is open.
- **A return is a step of its own.** When a frame's node index is an exit (True `0xFFFD`, False `0xFFFE`), the next step pops it and moves the caller on, so a debugger that steps per node shows "returns true" before the caller's next node. **Confirmed** in the game.
- **The game's own value reader is callable.** The thread's data-owner reader takes an (owner, value) pair and returns the value with the game's semantics and errors. The debugger can evaluate any operand a node could read, on any object, exactly as the game would. **Confirmed** as a thread virtual; its argument list beyond (owner, value) is not mapped yet.
- **VM errors are C++ exceptions of one type**, an `int` code thrown with a single throw descriptor. The catch sites don't unwind the frame stack ([r3-error-reports.md](research/r3-error-reports.md#from-exception-to-report)), and a vectored exception handler sees the throw first-chance, before any catch runs, with the code and the exact faulting node. **Confirmed** for the throw sites in the step function and the Break Point primitive.
- **Break Point (`0x0F`) is a natural `debugger` statement.** It evaluates its operand and, unless the node is disabled or the value is 0, raises 62 "Tree break encountered." A hook on it can stop in the debugger and return true instead. It must keep the operand read: Force Error's check tree is a disabled Break Point whose owner raises 91 when read, and that error is the feature. **Confirmed.**
- **Maxis' debugger hooks are compiled in but inert.** A node tracer (indented "Node … result true/false", "Exit Node", "Tree Errored Out.", Edith's node text) is called after every node, and the error handler changes its buttons when a tracer is attached. The tracer has no output in retail. Plumb doesn't depend on it, but its call sites mark the places Maxis hooked, and attaching to its interface is an alternative to patching if it turns out to be complete. **Confirmed** that the calls exist; the interface is not mapped.
- **Plugins load early.** Sims2RPC injects every `mods\*.asi` with `LoadLibraryA` from a thread of its own early in startup, well before the intro. The game's main thread is already running then: it has used processor time and isn't suspended (**confirmed** in the game). Without Sims2RPC, Ultimate-ASI-Loader loads plugins through a proxy DLL (what TS2 Extender uses).

The interpreter stays useful next to this: it runs without the game, on a mocked world, deterministically, and in CI. The live debugger answers what the interpreter can't: what the real engine primitives did, with the real lot, Sims and mods.

## Architecture

```
  game process (Sims2EP9RPC.exe)                     the daemon
 ┌──────────────────────────────────────┐          ┌──────────────────────────┐
 │ plumb-debugger.asi                   │          │ live session             │
 │  hooks ─► main-thread agent ◄─ queue ┼── named ►│  breakpoints, source maps│──► DAP (VS Code)
 │  (step, Break Point, VEH, pump)      │   pipe   │  same session model as   │──► web UI debugger
 │  control thread ─────────────────────┤          │  the interpreter         │──► MCP
 └──────────────────────────────────────┘          └──────────────────────────┘
```

### The plugin

- **A Rust `cdylib` for `i686-pc-windows-msvc`**, built with the static CRT, renamed `.asi`. `plumb game run` copies it into the loader's folder as `mods\plumb-debugger.asi` (for Sims2RPC), replacing earlier builds; deleting that file removes it. It is not part of any mod package.
- **Hooks:**
  - an inline detour (MinHook through the `minhook` crate, or `retour`) on the step function: one patch covers every thread class, where vtable patching would need each vtable that points at it;
  - a detour on the Break Point primitive;
  - a vectored exception handler for VM errors, which needs no patch at all.

  Vtable patching is for the cases where one class's slot is the target, such as a per-frame update to drive the agent while the game runs.
- **Exceptions pass through the hook.** VM errors are thrown inside the original step function and unwind through the detour into the game's catch. The detour is `extern "thiscall-unwind"`, holds no values with destructors across the call to the original, and does its own work in separate non-unwinding functions. Panics never cross into game code; a panic disables the plugin and logs.
- **Executable check.** Each hook site is found by a byte pattern with its expected UC address, as TS2 Extender does. The plugin installs nothing unless the image base and the game's state machine match; past that, each patch and hook checks its own sites and stays off on a mismatch, and the debugger needs the VM's step function and throw descriptor. Every failure goes to the log. The Sims2RPC executable differs from the original only in a header flag, so one table covers both; a Legacy table is added the same way when Legacy is in scope.
- **Startup.** The main thread runs alongside the plugin, so what must be in place before the game gets further goes in from DllMain itself, before the loader returns: the settings, the log, the load-time patches, the message pump hook and the intro hooks. DllMain then starts the plugin's thread, which installs the rest: the VM hooks, screenshots, the load profile and the control channel. Nothing in DllMain loads a library or waits for another thread, since the loader lock is held. **Confirmed**: the intro hook catches the intro's first movie.
- **Code writes are atomic.** A patch of code the game may be running at that moment is written in one store: an aligned 4-byte value, or bytes within one aligned 8-byte block through `lock cmpxchg8b`. A thread running the code sees either the old instruction or the new one.
- **The log** is `plumb-debugger.log` next to the plugin, each line stamped with the local time. At launch the previous session's log moves to `plumb-debugger.log.1`. A run of the same VM error is logged once, and its repeats are counted in the next statistics line, as are VM errors past 20 lines per 10 seconds.
- **All game state is touched on the main thread.** The control thread only moves messages. Requests to read or write state queue up and are served by the agent inside a hook on the main thread: while stopped, from the stop loop; while running, at the next step or in the message pump (`PeekMessageA`, called once per frame), which a request wakes with `WM_NULL`. Every node runs on the game's main thread (**confirmed** in the game).
- **Cost when idle.** With no session attached, the step hook does one load and one branch per node, and a lot runs a few thousand nodes a second, so the cost is negligible. Attached, a breakpoint check is a bit test on a 64 K-bit set indexed by tree ID, and the full key comparison only on a hit.

### Stopping

- **Hard stop (the default).** The hook blocks the simulation thread and serves requests until the IDE resumes. The game window freezes; Windows may mark it not responding, which is cosmetic. State can't change underneath the debugger. A synchronous run can only stop this way, because a yield inside it raises 1105.
- **Soft stop (later).** In an ordinary tick, the hook returns "yielded" without running the node, so only that thread waits and the game keeps rendering: the Sim stands still while the camera and UI work. Other objects see it as sleeping, so timing-dependent code can diverge; it is an option, not the default.
- **Freezing the world** while one thread steps (other objects don't tick, the clock doesn't advance) needs the simulator's per-object tick loop or its speed control. Not mapped yet.
- **Inferred:** after a long hard stop, the game's frame timer sees one long frame. Whether the simulator clamps it or catches up is to check.

### Breakpoints and stepping

- **Locations.** A breakpoint is (group, tree instance, node index). The plugin resolves a frame's tree ID through its tree table to the group the game used ([r3-vm-runtime.md](research/r3-vm-runtime.md#finding-the-callee)): private trees in the object definition's group, semi-globals in its GLOB group, globals in the global group. The daemon maps source lines to locations through the `.meta` source maps the compiler and assembler write, and game trees through their virtual `.sasm` files.
- **Stale builds.** On the first stop in a tree, the plugin reports the loaded tree's node count and opcodes. The daemon compares them with the project's build and with the resource the game index resolves, and warns when the deployed package is older than the files, since the game reads packages only at startup.
- **Stepping** is per node, on the stopped thread: *step in* stops at the next node of that thread, *step over* at the next one at the same or a shallower frame depth, *step out* at a shallower one. A call pushes the callee inside the step, so the callee's node 0 is the next step; synchronous runs push onto the same thread, so stepping into a check tree works. Sima stepping works by statement through the source map.
- **Conditions and filters**: hit counts, a condition as an (owner, value) comparison evaluated through the game's reader, and a filter to one object or one object definition, since many objects share semi-global trees.
- **Errors without a session.** The exception handler keeps a snapshot of every VM error in a store of 32, whether or not a client is attached (`errors` setting): the code, the game state and time, the thread's frames top first (at most 64, each with its tree, node, state word, stack object, object IDs, tree table owner GUID, params and locals), the 8 temps, the iteration counter and the thread's history. An error that repeats at once (same code, thread and top node) counts in the newest snapshot's `repeats`. Clients read the store with a cursor ([Control channel](#control-channel)); the daemon stores nothing. The snapshot is built inside the handler, on the throwing thread, before any catch has run.
- **Break on VM error**, first-chance from the exception handler, with the stack and values as they were at the throw. Filter by code; by default only errors the game would report, not ones a catch site swallows (to map: which catch sites swallow). Continue lets the game handle the error as usual.
- **Break Point nodes** stop in the debugger while a session is attached and return true; without one they keep the game's behaviour.

### Inspection and edits

- **Threads**: the objects on the lot, each with its stack. Enumerating objects needs the object manager the Lua `ObjectManager` class wraps; not mapped yet.
- **A frame**: tree, node, state word, stack object, params, locals; the thread's temps; Me and the stack object with their names and object definitions.
- **Any value** through the game's reader: attributes, semi-attributes, object data, person data, motives, globals, constants and arrays, with the game's errors shown as errors.
- **Execution history.** With `history` on ([Settings](#settings)), the step hook appends (tree, node, frame depth) to a ring buffer per thread before each node and completes the entry with the step's outcome and the node's result after it returns. The result is the thread's last result byte (thread word `0x2C`): **confirmed** for Expression nodes (an assignment leaves true, a false comparison false) and unchanged by a call node; other primitives aren't checked. A node that throws never completes, so its entry stays an error: the last entry marks the node that threw. The rings are 256 slots found by the thread's address, and a thread that finds its place taken replaces another's ring; they are cleared whenever the game state changes, since threads go with their objects. Only the simulation thread's nodes are recorded. The IDE shows the last few hundred nodes a thread ran on a stop or an error: how it got here, not only where it is.
- **Edits**, only on explicit commands: params, locals and temps written directly; other owners through the game's writer (to find); set next node; force return true or false from the current frame.

### Protocol

- **Transport:** the control channel below, a named pipe per game process. Its name carries the process ID, so clients find a game by listing `\\.\pipe\`, and pipes need no port, token or discovery file.
- **Messages:** one JSON object per line each way. The debugger adds its requests (attach, set breakpoints, resume and step modes, read frame, evaluate values, write values) and events (stopped, error, tree fingerprint, object list changes) to the same channel, with types shared through a small protocol crate once the daemon is a client.
- **State lives in the daemon.** On every connect it resends breakpoints; the plugin keeps none across connections and does nothing while no session is attached.

### Control channel

The plugin serves `\\.\pipe\plumb-game-<process ID>`: a JSON request per line and a JSON reply per line, up to 8 clients at once, each on its own thread. Every reply has `ok`; a failed request has `ok: false` and `error`. Requests run on the game's main thread; one it doesn't get to within 10 seconds is cancelled and fails.

Only the user the game runs as and the system can open the pipe, and only from this machine. The plugin creates the pipe's first instance itself, so another process can't claim the name first. A request line is at most 64 KiB; a longer one gets an error and the connection closes. The `control` setting turns the channel off for play ([Settings](#settings)); the launcher turns it on regardless.

| Request | Reply | Notes |
|---|---|---|
| `{"cmd":"ping"}` | `version`, `process`, `panics` | `panics` counts the plugin panics its detours caught. Each goes to the plugin log, and the game's call goes on without the plugin's part |
| `{"cmd":"state"}` | `state`, `lot_mode`, `paused`, `speed`, `intro_skipped`, `notice_skipped` | `state` is the game state ID; `lot_mode` the last mode the lot mode manager set; `paused` and `speed` (1–3) the sim clock's ([game-automation.md](research/game-automation.md#game-states)) |
| `{"cmd":"cheat","line":"…"}` | | Runs one cheat console line; errors go to the game's `Logs/AppErrors.log` |
| `{"cmd":"post","type":N,"data1":N,"data2":N}` | | Posts a framework message, as the UI's key bindings do |
| `{"cmd":"screenshot","name":"…"}` | `width`, `height`, `path` | Writes the next frame as a PNG to `path`, in `plumb-captures` in the temporary folder; the plugin writes screenshots nowhere else. The file name comes from `name` (letters, digits, `-` and `_`; anything else becomes `_`), or the plugin makes one up. `plumb game screenshot` moves the file where it was asked to. The plugin hooks `Direct3DCreate9`, the device's creation and its `Present`, and copies the back buffer just before the frame is presented, so the image is exactly what the game shows, UI included. It works while the window is covered or unfocused |
| `{"cmd":"objects"}`, `{"cmd":"run_test",…}` | | The lot's objects, and running a test tree on one: [in-game-tests.md](in-game-tests.md#control-channel) |
| `{"cmd":"errors","since":S,"limit":8,"history":64}` | `next`, `errors`, `dropped` | The snapshots from sequence number `S` on (default 0), at most the newest `limit` of them, oldest first, each with at most `history` steps (the `ErrorSnapshot` type of `plumb-debugger-protocol`). `next` is the `since` for the next request; `dropped` counts the snapshots from `S` on that are neither in the reply nor still kept. Served by the control thread, without the main thread |
| `{"cmd":"debug","history":N}` | `history` | Sets the history length per thread: rounded up to a power of two, at most 4096, 0 for off. Reallocates the rings on the main thread, dropping what the old ones held |
| `{"cmd":"profile","files":N}` | `timeline`, `files`, `dirs`, `total_files`, `patches` | The load profile, when the game was started with `plumb game run --profile`, and the counters of the load-time patches: [load-times.md](research/load-times.md#instruments) |

The launcher skips the intro movies, since they play before any client can connect, and the pack notice, which keeps the game paused ([game-automation.md](research/game-automation.md#pause-and-speed)).

### Settings

`plumb-debugger.toml` next to the plugin holds its settings, and an environment variable overrides each one: `PLUMB_GAME_<KEY>` for `[automation]`, `PLUMB_PATCH_<KEY>` for `[patches]`, `PLUMB_DEBUG_<KEY>` for `[debugger]`. `plumb game run` sets the variables for what it needs, so its choices win over the file. A setting that is missing, empty or doesn't parse keeps its default, and every problem goes to the log.

```toml
[automation]
control = false       # the control channel; on
skip_intro = true     # the intro movies; off
skip_notice = true    # the pack notice; off

[patches]
alloc = "off"         # mimalloc; on
loadscreen = 32       # the loading screens' speed-up, 2 to 1000; off
refpack = "verify"    # the RefPack decoder, "on" or "verify"; off
memory_log = 1        # minutes between memory log lines; off

[debugger]
errors = false        # snapshots of VM errors; on
history = 256         # nodes of history per thread, rounded to a power of two, up to 4096; off
```

| Setting | `plumb game run` |
|---|---|
| `control` | On |
| `skip_intro`, `skip_notice` | On, unless `--intro` or `--notice` |
| `profile`, `profile_functions` | `--profile`, `--profile-function`: the load profile and the functions it times |
| `history` | 256 nodes per thread, or `--history <n>`, so `plumb game errors` shows how a thread got to the error |

The patches are in [load-times.md](research/load-times.md#load-time-patches). They use only the plugin's shared layer (settings, log, code writes and the main thread's pump) and install even when the debugger's hooks don't, so they can move to a plugin of their own.

### In the daemon and clients

- A debug session has a backend, the interpreter or a live game, behind one session model: threads, frames, scopes, variables, breakpoints and stepping. The DAP adapter (`plumb dap`), the web UI's debugger view and MCP tools use the model, not the backend.
- DAP mapping: one DAP thread per object thread; stack frames with source locations from the source maps; scopes Params, Locals, Temps, Me, Stack object; variables fetched lazily, since reading object data costs a round trip each.
- **Games and errors over HTTP.** The daemon lists `\\.\pipe\` every 2 seconds for `plumb-game-<process ID>` pipes. `GET /api/game` returns the process IDs it last saw (`GameProcesses`), and the `game_changed` event on `/api/events` carries the new list whenever it changes, so a client asks for errors only while a game runs. `GET /api/game/errors` (the `game_errors` MCP tool, `plumb game errors`) answers 200 with `running: false`, `next` 0 and no errors when no game with the plugin runs, or none with the requested `process`; a client that kept a `since` starts over, since a new game counts its errors from 0.
- **Errors placed in the index.** Each frame and step carries a `GameLocation`: the tree's key, name and the node's line in its disassembly, and `owner`, the group of the object whose tree table the frame runs in, for private and semi-global trees. The tree route takes it as `owner`, so the frame opens as that object's tree. Each error carries `message`, the text the game's error dialog shows for its code, from a table in `crates/plumb-server/src/vm_errors.rs` that a test keeps equal to [vm-errors.md](research/vm-errors.md).
- Agents can attach too: "run until this tree errors and report the stack and history" is one MCP tool over the same session.

## Order of work

1. **Spike.** A Rust `.asi` that loads under Sims2RPC, logs to a file, verifies the hook sites, detours the step function with a counter and logs which threads call it. Read and log the top frame's tree and node on a hotkey. Proves the toolchain, exception pass-through and the cost of the hook.
2. **Errors and history**, read-only: the exception handler, a snapshot of the stack, params, locals and temps at the throw, and the per-thread history, sent to the daemon and shown in the IDE with source locations. Useful on its own, since retail shows nothing without testing cheats.
3. **Breakpoints and stepping** with hard stops; DAP and the web UI's debugger view over the live backend.
4. **Values and edits**: evaluation through the game's reader, the object list, writes, set next node, forced returns.
5. **Soft stops and world freeze.**
6. **Reloading changed trees** without restarting the game: replacing a BHAV in the resource manager's cache and the tree tables that hold it. Needs the cache mapped first; until then a changed build means a restart.

## Open questions

- The tree table's layout and its resolved group per frame; the data-owner reader's full signature; the writer counterpart.
- What the frame's third object ID means (0, 1, 3 and 4 seen; 4 in a check tree).
- Object enumeration, an object's name and definition from its thread, and how a thread relates to its object.
- Which catch sites swallow VM errors without a report.
- Whether attaching to Maxis' tracer interface would give stops without patching the step function.
- The simulator's per-object tick loop and speed control, for world freeze.
- Hard-stop effects: the frame timer, sound, and anything else that runs on its own thread.
