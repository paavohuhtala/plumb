# In-game tests

Scripted checks that run inside the real game with no one at the keyboard. `plumb game test` builds a test package, starts the game on scratch user data with the package in its Downloads, runs each test through the debugger plugin's control channel, and quits. It builds on `plumb game` ([game-automation.md](research/game-automation.md)) and the plugin ([debugger.md](debugger.md#control-channel)).

## What it is for

- **Settling semantics** that the code and the interpreter can't, such as TTAB flag behaviour, primitive edge cases, string encodings and load order. These are the "needs an in-game test" items across `docs/research/`.
- **Regression tests for mods.** A Sima `test` block that the [interpreter](sima-design.md#interpreter) can't run, because it needs real engine primitives, runs here instead.
- **Differential checks for the interpreter.** The same tree runs in the interpreter and in the game, and the results are compared.

UI interaction (catalogue tiles, prices, dialogs) is out of scope, since posted input doesn't reach the game's UI ([game-automation.md](research/game-automation.md#input)). A run can still save what the game shows with the `screenshot` request, for visual comparisons.

## A suite

A suite is a folder with `suite.toml` and the test package's [source tree](formats/source-tree.md) in `source/`. The in-repo suites in `tests/in-game/` settle interpreter semantics, and [r3-vm-runtime.md](research/r3-vm-runtime.md) cites them by name:

| Suite | Covers |
|---|---|
| `vm-basics` | Expression wrap, `%=`, flags, shared temps, parameters, errors 38 and 2 |
| `expressions` | Expression operators and edge cases, motives |
| `data-owners` | Stack object owners, object data 11, attributes, semi-attributes, type attributes, constants |
| `set-to-next` | Set to Next searches, starts and ends |
| `calls` | Switch trees, argument reads, 8-bit targets, Run Functional Tree |
| `objects` | Test Object Type, Array Operation and the array owners |
| `ttab` | TTAB flags, through Push Interaction's availability check |
| `timed` | Timed tests, the controller, Sleep |
| `debugger` | What the plugin keeps of a VM error: the stack with params and locals, the temps and the nodes run before it |

```toml
name = "vm-basics"            # letters, digits, - and _; the package is ts2test-vm-basics.package

[[test]]
tree = 0x0F05
name = "Division by zero raises 38"
expect = { error = 38 }       # "true" (the default), "false", "timeout", or { error = <code> }
# guid = 0x…                  # run on the first object with this definition GUID
# controller = true           # run on the test controller
# minutes = 10                # a timed test, failing after 10 game minutes
# args = [1, 2]               # the tree's parameters, at most 8
# snapshot = { frames = [{ tree = 0x0F21, node = 2, params = [11, 22], locals = [3] }], temps = { 0 = 7 }, history_tail = [[0x0F21, 2, "error"]] }
```

- **A `snapshot`** checks what the plugin kept of the first VM error the test raised ([debugger.md](debugger.md#the-plugin)): the harness reads the plugin's error store before the test and after it. `frames` are the top frames of the stack, top first, as many as are listed, each with its tree and node and, when given, its params and locals; `temps` are the thread's temps by index; `history_tail` is the last nodes the thread ran, oldest first, as `[tree, node]`, `[tree, node, outcome]` or `[tree, node, outcome, result]`, where the outcome is `done`, `yielded`, `invalid` or `error` (the node that threw). A deeper stack or longer history still matches. The interpreter ignores `snapshot`.
- **Tests are global trees** at instances `0x0F00`–`0x0FFA`. No tree in the install or the user's Downloads uses them (the highest global is `0x067B`), so the package only adds resources. A global runs against any object's tree table, so a test needs no object of its own.
- **Checks** call the report tree `0x0FFF`, "Plumb Test - Report", with `(check, actual, expected)`. The tree itself only returns true. The plugin's step hook sees its frame start and records the three parameters. A test passes when its exit or error matches `expect` and every check has `actual == expected`.
- **The harness's own resources** are added to every test package: the report tree, `0x0FFB`–`0x0FFE` for timed tests and the controller, and the controller object. A suite's file for the same resource replaces the harness's. They live in `crates/plumb-cli/src/commands/game/harness/`.
- A synchronous test starts with stack object 0, so a test that needs one sets `stack.id` first; `me.data[11]` is Me's ID.
- A suite must not reach what ends or hangs the game, since the rest of the run is lost. Known cases: reading owner `0x16` (`stack.attr[param[i]]`) with no stack object hangs the main thread, and Array Operation setting a size of −1 ends the game ([r3-vm-runtime.md](research/r3-vm-runtime.md#data-owners)).
- The source tree uses `names = "package"`, so it builds without the game's `objects.package`; a unit test builds the in-repo suites, with the harness, in the default gates.

## A run

```
plumb game test <suite> --hood N001 --lot "<lot name>" [--filter <text>] [--keep] [--reuse] [--json] [--vm]
plumb game test <suite> --vm-only [--filter <text>] [--json]
```

1. Build the package from `source/` in memory.
2. List every file under the documents folder (size and modification time).
3. Prepare a fresh scratch user-data folder under the user cache directory (`Plumb/game-test/<hood>`, where the hood is a letter and three digits; [Isolation](research/game-automation.md#isolation)) and write `Downloads/ts2test-<suite>.package` into it. With `--reuse`, keep the folder a `--keep` run left, so tests can run on a scratch neighbourhood edited in between.
4. Launch into the lot in Live mode, as `plumb game run` does. The launcher and the game run in a job object that ends them if `plumb` itself ends, and Ctrl+C ends the game and goes on to the teardown. The lot stays paused; tests don't need the clock.
5. Run each test and print a line for it: a `run_test` request, or for a timed test `push_test` and `timed_status` polls with the clock at ultra speed. The clock is paused again after the last test.
6. Quit the game and delete the scratch folder, unless `--keep` is given, however the run ended. The folder is deleted only once it resolves to a folder inside `Plumb/game-test`. A game that had to be ended can hold its files for a few seconds, so the delete retries for up to 30.
7. List the documents folder again and fail if any file was added, changed or removed.

The command exits non-zero when a test fails or the documents folder changed. With `--json` it prints one JSON document on stdout instead of the lines (they go to stderr), the `plumb-api` type `GameTestReport`: the suite name, per test the tree, name, `passed`, `result` (`true`, `false`, `error`, `timeout`, or `failed` when the harness couldn't run it or read its outcome), `me`, `reports`, `error`, `minutes` for a timed test and `message`, `documents_changed`, `teardown`, the errors of the last two steps, and `vm_only`. The document is printed however the run ends, with the run's error in `error`. It is the format for the daemon and CI. The plugin is started with 256 nodes of execution history per thread (`PLUMB_DEBUG_HISTORY`), which the `snapshot` tests need. **Confirmed** in a test neighbourhood: the vm-basics suite passes unattended, 8 tests in about 40 seconds from launch to exit, and the documents folder is unchanged.

## How a test runs

**Confirmed** in the game unless marked:

- The plugin runs the test from the main-thread message pump, between frames, so it works while the game is paused. It calls `thread_RunTreeNow`, the entry Run Tree by Name's immediate modes use ([r3-vm-runtime.md](research/r3-vm-runtime.md#run-tree-by-name)). The arguments are the object's thread, its own tree table, stack object 0, the tree, Me's ID, and an 8-word argument block. The tree's exit is the result, and a tree that yields raises 1105.
- Me is the lot's lowest-numbered object, or the first one whose definition has `guid`. The object table comes from any object the step hook has seen run: object + `0x1B8` points to it, and its vector of objects by ID − 1 is at `+0x1060`. An object's definition GUID is its tree table's owner GUID.
- An object's thread is at object + 4. Every object class has its own thread vtable, so the plugin recognises a thread by its vtable's step slot (`0x34`), which is the step function for all of them.
- The test shares the object's thread, so the plugin saves the 8 temps before the run and restores them after.
- **VM errors** don't reach the game's error handler.
  - The error the tests raise (38, 2) is caught inside the synchronous run itself: the run returns false and leaves the code in the thread's pending-error word (thread + `0x34`).
  - An error that unwinds out of the run is caught by a C++ shim around the call (`catch (int)`, the type the game throws; **inferred**, since no test has raised one yet).
  - The plugin's first-chance exception handler records the code, tree and node either way.
  - After an error the plugin pops the frames the run left, restores the run's bookkeeping (iteration counter, synchronous-run depth and flag, clock lock), and clears the pending error. The object then carries on as if nothing happened: no dialog, no reset, no `ObjectError` log, and the lot runs normally at ultra speed afterwards.

## The VM differential

`--vm` also runs each test in the interpreter (`simantics-vm`) and prints the tests whose outcome differs from the game's: the exit, the error code with its tree and node, or a check's actual value. With `--json` each test carries the interpreter's outcome (`vm`) and the difference (`vm_difference`). Differences don't fail the run. `--vm-only` runs the interpreter alone, without the game, and a test passes when the interpreter meets the suite's expectation, so a suite with game-confirmed expectations is a regression suite for the interpreter; a unit test runs every in-repo suite this way in the default gates, without checking the outcomes.

The interpreter loads the test package (`crates/plumb-cli/src/commands/game/differential.rs`) and runs each test as the plugin does: synchronously, on Me's thread with Me's tree table and stack object 0, temps cleared. Its world has two plain objects with 8 attributes, two Sims and the test controller, so a test that depends on the lot's objects (how many, their GUIDs, the Sims' motives) can differ for that reason alone. Its report tree replaces the package's with one whose node the engine records. Engine primitives other than that one are unmodelled, and timed tests are skipped, since the interpreter has no clock or Sleep.

The interpreter checks every node it runs against the node's effects in the semantics table (`simantics_ir::effects`): the temps, params, locals and stack object it changes, whether it changes world data, and the exit it takes or whether it yields. A node outside them fails the test as unmodelled, so a suite run in the interpreter checks the table as well.

## The test controller

A test with `controller = true` runs on the harness's controller, "Plumb Test Controller" (GUID `0x50C2FC01`), an object with no model whose main tree idles a tick at a time. The first such test creates it out of the world by running `0x0FFE`, which reports the new object's ID. It stays on the scratch lot for the rest of the run. Its OBJD copies the fields of a Maxis controller (Controller - Age), type 7 (`sim_type`) and the global-Sim-object flag included, and gives it 4 attributes and 2 object arrays for tests to use. **Confirmed:** with a minimal OBJD of type 4 (`normal`), Create New Object Instance took its false exit; which field matters isn't narrowed down.

## Timed tests

A test with `minutes` runs with the clock instead of to completion between frames, for routing, animation, Sleep and anything else that yields. **Confirmed** in Testilaakso by the `timed` suite:

- The plugin first runs `0x0FFB` synchronously on the object: a Sleep of 0 ticks. Sleep keeps a per-object counter of the sleep in progress, and the first Sleep of a tree pushed onto a sleeping object reads the interrupted one's and ends at once. The reset clears it.
- It then pushes the host tree `0x0FFD` and the test tree onto the object's thread with `vm_PushFrame` (`0x92A360`), the push behind calls, as a call with stack object 0 and the test's arguments. The host's node 0 never runs. When the test returns, it takes the test's exit, so the step hook seeing node 1 or 2 run tells true or false. The host then returns to whatever the thread was doing; on the controller, that is its idle loop.
- While the test runs, the steps of its thread go through a C++ catch in the plugin's step hook. A VM error ends the test as `error` and never reaches the game: the step yields, and the next `timed_status` pops the frames the test left and puts the thread's bookkeeping back. The controller carries on afterwards.
- The CLI sets ultra speed, reads the game clock through `0x0FFC` (minute of the day, as a report) every 250 ms, and aborts the test once `minutes` game minutes have passed, or after `--timeout` seconds. An abort pops the test's frames like an error. The CLI then lets the clock run on for a game minute, so the interrupted Sleep resumes and clears the counter the aborted one left.
- Reports and the thread's temps work as for an immediate test; the temps are restored afterwards.
- A timed test on an object other than the controller interrupts whatever that object was doing: its interrupted Sleep or Idle restarts from the counter, and a Sim's interaction may not survive it.

## Control channel

| Request | Reply | Notes |
|---|---|---|
| `{"cmd":"objects"}` | `objects`: `[{id, guid}]` | The lot's objects |
| `{"cmd":"run_test","tree":N,"me":N,"guid":N,"args":[…]}` | `result` (`true`, `false`, `error`), `me`, `reports` (`[{check, actual, expected}]`), `error` (`{code, tree, node}`) | `me`, `guid` and `args` are optional |
| `{"cmd":"push_test","tree":N,"me":N,"guid":N,"args":[…]}` | `me` | Starts a timed test; one at a time |
| `{"cmd":"timed_status","abort":false}` | `result` (`running`, then `true`, `false`, `error` or `aborted`), `me`, `reports`, `error` | Cleans up once the test is over; `abort` ends it now |

These requests work only on a lot. The plugin forgets the lot's objects whenever the game state changes; a timed test running then is dropped without touching its thread, and the next `timed_status` says so (**unverified** in the game: leaving a lot opens the save prompt, which automation can't answer). Before restoring an object's thread after a test, the plugin checks that the object with that ID is still the same one, with the same definition GUID; if not, the request fails and nothing is written.

## Safety

- Packages go only into the scratch user data's `Downloads/`, are always named `ts2test-…`, and are deleted with the scratch folder.
- The game never saves: `-propsNoSave`, and the harness never sends a save.
- Only the named neighbourhood is copied into the scratch folder, so no other neighbourhood can load.
- Nothing is installed into the game folder except the plugin's own `mods\plumb-debugger.asi`.

## Not yet

- **Results in the daemon**, for the IDE's test view, from `--json`.
- **Several controllers**, or one placed in the world, for tests that route or need a tile.
