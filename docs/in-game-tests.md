# In-game tests

A proposal for running scripted checks inside the real game with no one at the keyboard. `plumb game` already starts the game on scratch user data, loads Testilaakso, switches modes and speed, and talks to the debugger plugin over its control channel ([game-automation.md](research/game-automation.md), [debugger.md](debugger.md#control-channel)). This adds the missing pieces: deploying a test package, starting the checks, and reading their results back.

Status: a proposal. Deploying packages needs the user's go-ahead, so nothing here is built yet.

## What it is for

- **Settling semantics** that the code and the interpreter can't, such as TTAB flag behaviour, primitive edge cases, string encodings and load order. These are the "needs an in-game test" items across `docs/research/`.
- **Regression tests for mods.** A Sima `test` block that the [interpreter](sima-design.md#interpreter) can't run, because it needs real engine primitives (routing, animation, the real lot), runs here instead.
- **Differential checks for the interpreter.** The same tree runs in the interpreter and in the game, and the results are compared.

UI interaction (catalogue tiles, prices, dialogs) is out of scope, since posted input doesn't reach the game's UI ([game-automation.md](research/game-automation.md#input)). A test can still save what the game shows with the `screenshot` request ([debugger.md](debugger.md#control-channel)), for visual comparisons.

## A run

```
plumb game test [--filter <name>] [--keep]
```

1. **Build** the test package from the project's test trees: `ts2test-<project>.package`. It holds the test trees plus one small test-controller object, and it only adds resources: it never overrides a Maxis resource.
2. **Prepare** a fresh scratch user-data folder (Isolation in [game-automation.md](research/game-automation.md#isolation)) and copy the package into its `Downloads/`. The user's Documents folder is never written, as now. The game reads packages only at startup, so one launch runs a whole batch.
3. **Launch** with the plugin into Testilaakso's lot in Live mode, paused (`plumb game run --hood N004 --lot "Alue 52" --mode live`). This takes about 40 seconds.
4. **Run** the tests: one `run_test` request per test (below). The plugin runs each test on the main thread and reports its result.
5. **Finish**: quit without saving and delete the scratch folder unless `--keep` is given. Compare a listing of Documents before and after the run, as the automation runs did, and fail the run if anything changed.

## How a test runs in the game

A test is a tree (BHAV) in the package's group, with a name the harness knows.

- **Synchronous tests** cover pure logic and anything that finishes in one go. The plugin runs the tree to completion on a chosen object (Me), using the same engine entry Run Tree by Name modes 0 and 1 use (`thread_RunTreeNow`, [r3-vm-runtime.md](research/r3-vm-runtime.md#run-tree-by-name)). The tree's true or false exit is the result. A tree that yields fails with error 1105, which is the right behaviour for a test that was meant to be synchronous.
- **Timed tests** need routing, animation or the clock. The plugin pushes the tree onto the controller object's thread and unpauses the game at the requested speed. The test ends at its exit, or fails at a timeout given in game minutes.
- **Me.** Me is the test-controller object when a test needs its own object; the plugin creates it when the lot loads. Otherwise Me is a Sim of the household, or an object found by GUID on the lot. Creating an object from the plugin still needs RE; until that is done, a synchronous bootstrap tree run on a Sim can create the controller with Create New Object Instance.
- **Asserts** are calls to a reserved report tree in the test package, `Plumb Test - Report(check, actual, expected)`. The report tree does nothing in the game. The plugin's step hook recognises its frame by group and instance and forwards the parameters, so one test can report many values, not just pass or fail.
- **Errors.** A VM error during a test is caught first-chance by the plugin's exception handler ([debugger.md](debugger.md#what-the-executable-offers)). The test fails with the error code, tree and node, and the plugin resets the thread the way the game's own error dialog does. No error dialog opens, so the run never waits for a click.

## Control channel additions

| Request | Reply | Notes |
|---|---|---|
| `{"cmd":"run_test","group":N,"tree":N,"me":"controller"\|"sim"\|GUID,"mode":"sync"\|"timed","timeout":N}` | `result` (`true`, `false`, `error`, `timeout`), `reports`, `error` with `code`, `tree`, `node` | Runs one test; the reply comes when the test ends |
| `{"cmd":"objects","guid":N}` | object IDs | Finds objects for `me` |

`plumb game test` prints one line per test and exits non-zero when any test fails. The same results go to the daemon, for the IDE's test view.

## Safety

- Packages go only into the scratch user data's `Downloads/`, are always named `ts2test-…`, and are deleted with the scratch folder.
- The game never saves: `-propsNoSave`, and the harness never sends a save.
- Only Testilaakso is copied into the scratch folder, so no other neighbourhood can load.
- Nothing is installed into the game folder except the plugin's own `mods\plumb-debugger.asi`, as now.

## Still to RE

- Calling `thread_RunTreeNow` from the plugin: which thread and stack object to pass, and what it needs from the lot.
- Creating an object from the plugin, or confirming that a bootstrap tree is enough.
- Resetting a thread after an error without the dialog: which call the dialog's "reset" button makes.
- Running the clock for timed tests without the UI pause holds getting in the way ([game-automation.md](research/game-automation.md#pause-and-speed)).
