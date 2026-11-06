# In-game tests

Scripted checks that run inside the real game with no one at the keyboard. `plumb game test` builds a test package, starts the game on scratch user data with the package in its Downloads, runs each test through the debugger plugin's control channel, and quits. It builds on `plumb game` ([game-automation.md](research/game-automation.md)) and the plugin ([debugger.md](debugger.md#control-channel)).

## What it is for

- **Settling semantics** that the code and the interpreter can't, such as TTAB flag behaviour, primitive edge cases, string encodings and load order. These are the "needs an in-game test" items across `docs/research/`.
- **Regression tests for mods.** A Sima `test` block that the [interpreter](sima-design.md#interpreter) can't run, because it needs real engine primitives, runs here instead.
- **Differential checks for the interpreter.** The same tree runs in the interpreter and in the game, and the results are compared.

UI interaction (catalogue tiles, prices, dialogs) is out of scope, since posted input doesn't reach the game's UI ([game-automation.md](research/game-automation.md#input)). A run can still save what the game shows with the `screenshot` request, for visual comparisons.

## A suite

A suite is a folder with `suite.toml` and the test package's [source tree](formats/source-tree.md) in `source/`. The first suite, `tests/in-game/vm-basics`, checks known Expression, call and error semantics.

```toml
name = "vm-basics"            # the package is ts2test-vm-basics.package

[[test]]
tree = 0x0F05
name = "Division by zero raises 38"
expect = { error = 38 }       # "true" (the default), "false", or { error = <code> }
# guid = 0x…                  # run on the first object with this definition GUID
# args = [1, 2]               # the tree's parameters, at most 8
```

- **Tests are global trees** at instances `0x0F00`–`0x0FFF`. No tree in the install or the user's Downloads uses them (the highest global is `0x067B`), so the package only adds resources. A global runs against any object's tree table, so a test needs no object of its own.
- **Checks** call the reserved report tree `0x0FFF`, "Plumb Test - Report", with `(check, actual, expected)`. The tree itself only returns true. The plugin's step hook sees its frame start and records the three parameters. A test passes when its exit or error matches `expect` and every check has `actual == expected`.
- The source tree uses `names = "package"`, so it builds without the game's `objects.package`; a unit test builds the in-repo suites in the default gates.

## A run

```
plumb game test <suite> --hood N004 --lot "Alue 52" [--filter <text>] [--keep] [--reuse]
```

1. Build the package from `source/` in memory.
2. List every file under the documents folder (size and modification time).
3. Prepare a fresh scratch user-data folder under the user cache directory (`Plumb/game-test/<hood>`; [Isolation](research/game-automation.md#isolation)) and write `Downloads/ts2test-<suite>.package` into it. With `--reuse`, keep the folder a `--keep` run left, so tests can run on a scratch neighbourhood edited in between.
4. Launch into the lot in Live mode, as `plumb game run` does. The lot stays paused; tests don't need the clock.
5. Send one `run_test` request per test and print a line for each.
6. Quit the game and delete the scratch folder, unless `--keep` is given.
7. List the documents folder again and fail if any file was added, changed or removed.

The command exits non-zero when a test fails or the documents folder changed. **Confirmed** in Testilaakso: the vm-basics suite passes unattended, 8 tests in about 40 seconds from launch to exit, and the documents folder is unchanged.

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

## Control channel

| Request | Reply | Notes |
|---|---|---|
| `{"cmd":"objects"}` | `objects`: `[{id, guid}]` | The lot's objects |
| `{"cmd":"run_test","tree":N,"me":N,"guid":N,"args":[…]}` | `result` (`true`, `false`, `error`), `me`, `reports` (`[{check, actual, expected}]`), `error` (`{code, tree, node}`) | `me`, `guid` and `args` are optional |

## Safety

- Packages go only into the scratch user data's `Downloads/`, are always named `ts2test-…`, and are deleted with the scratch folder.
- The game never saves: `-propsNoSave`, and the harness never sends a save.
- Only the named neighbourhood is copied into the scratch folder, so no other neighbourhood can load.
- Nothing is installed into the game folder except the plugin's own `mods\plumb-debugger.asi`.

## Not yet

- **Timed tests** for routing, animation and the clock: push the tree onto a thread, run the clock, and end at the exit or a timeout in game minutes. It needs the clock running without the UI's pause holds getting in the way ([game-automation.md](research/game-automation.md#pause-and-speed)).
- **A test-controller object** for tests that need their own object: a bootstrap tree that creates it with Create New Object Instance, or object creation from the plugin.
- **Results in the daemon**, for the IDE's test view.
