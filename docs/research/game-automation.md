# Driving the game unattended

How Plumb can start The Sims 2, load a neighbourhood and a lot, switch between Live, Buy and Build mode and change the game speed without anyone clicking, for tests and research. `plumb game` launches the game with command-line switches, then drives it through the [debugger plugin](../debugger.md)'s control channel.

Tags: **Confirmed** means tested in the running game (Ultimate Collection, started through Sims2RPC); **RE** means read in the executable; **Inferred** means neither.

## What the engine offers

### Command-line switches

The game reads switches through the framework's command-line object, either as present or absent (`-name`) or with a value (`-name:value`). Sims2RPC passes its own arguments through to the game and adds `-w` (**Confirmed**). Switches useful for automation:

| Switch | Effect | Status |
|---|---|---|
| `-activeUserDataDir:<dir>` | Replaces the user data root, normally `Documents\EA Games\The Sims 2 …`. Saves, logs, thumbnails, caches, `Config` and `Downloads` all move under it | **Confirmed**: with a scratch folder, the neighbourhood chooser lists only the neighbourhoods copied there, and the user's Documents folder is untouched |
| `-load:<neighbourhood>` | Skips the main menu and loads the neighbourhood, e.g. `-load:N004` | **Confirmed** |
| `-load:<a>;<b>` | A value containing `;` is sent as a lot-transition request instead | **RE**. `N004;13` and `N004;N004_Lot13` both stop at the neighbourhood, so the format of the lot part is still open |
| `-propsNoSave` | Doesn't write `userProps.xml` on exit | **RE** |
| `-installUserData` | Starts with the user-data install step | **RE** |
| `-logDir:<dir>` | Moves the log folder | **RE** |
| `-autoTimeoutDialogs` | Closes dialogs that already have a timeout | **RE**; the expansion-area notice shown on loading a neighbourhood has no timeout and stays open (**Confirmed**) |
| `-nosound`, `-nomusic`, `-noShaders` | As named | **RE** |
| `-l:<language>` | Language ([r3-game-language.md](r3-game-language.md)) | **RE** |

A developer set is read only when a framework condition holds (probably `testingCheatsEnabled`, **Inferred**): `noVisitors`, `noStrays`, `noNPCs`, `nofreewill`, `nolottutorial`, `edithDebug`, `personalitydemo`, `fullObjectErrors:off`, `objecterror:<reset|delete|trace>`, plus `startPaused`, `nowelcome`, `dev`, `nhdev` and `templatedev` elsewhere.

**No switch skips the intro movies.** `-skipintro` (which SimPE passes) and `-nointro` are not in the executable, and with either the intro still plays for about 20 seconds (**Confirmed**). The movie state machine has no switch check either (**RE**). The two movies are `ealogo_audio.movie` (the newest pack's copy wins) and `intro_eng_audio.movie` (base game only) under `TSData/Res/Movies`. The community removes or renames them, and the game then skips them without complaint. The plugin gets the same effect without touching the install: the function that starts a state's movie has only the two intro callers, and when it reports failure the state machine moves on (**Confirmed**: with the intro skipped, the neighbourhood is up about 20 seconds after launch).

### Startup cheat files

At startup the cheat system runs `Config/globalStartup.cheat` from the game folder (aliases only), then `Config/userStartup.cheat` under the user data root (**RE**). With `-activeUserDataDir`, the second file sits in the scratch folder, so a launcher can write it: `boolProp testingCheatsEnabled true` and other property cheats take effect before the first neighbourhood loads. Neighbourhood commands such as `loadLot` don't work there, because no neighbourhood is loaded yet.

`loadLot` is registered only when `testingCheatsEnabled` is set at startup; otherwise the console answers "Unknown command" (**Confirmed**). `plumb game run --lot` adds the property cheat to `userStartup.cheat` for that reason.

### Cheats at run time

The cheat service is a framework system service (class `0x2A4915EA`, interface `0x4A490E00`). Its console object runs a script file, which is how the startup files are run, and parses command lines (**RE**). One of its methods runs a single line synchronously and catches the command's exceptions; the plugin calls it on the main thread (**Confirmed**). Useful commands, all verified as registered (**RE**):

- `loadLot <lot name> [family name]`: from the neighbourhood view, loads the lot by its display name (and moves the family in). Testilaakso's one family lives on lot 13, `Alue 52`.
- `quit [save] [interactive]`: quits; neither option saves.
- `setHour <0–23>`, `slowMotion <0–8>`, `boolProp`, `intProp`, `uintProp`, `floatProp`, `stringProp`.
- `motiveDecay`, `aging`, `maxMotives`, `moveObjects` and the rest (79 command classes in all).

The debug primitive `0x73` type 6 also runs a cheat line from SimAntics ([primitives.md](primitives.md)).

### Messages behind the UI

Mode, speed and lot changes are framework messages; a plugin can post them on the message server the same way the UI does (**RE**):

| Action | Message | Data |
|---|---|---|
| Live, Buy, Build, Options mode | `0x6CA29ABA` | 0, 1, 2, 4 (the F1, F2, F3, F5 accelerators) |
| Album mode | `0x2CBFCCEF` | 3 |
| Pause toggle | `0x6CA29B13` | (P, Pause, `` ` ``, NumPad0) |
| Speed | `0x6CA29B2D` | 0 normal, 1 fast, 2 ultra (keys 1, 2, 3) |
| Load a lot | `0x2BEA2063` | data 2 and the lot ID, as `loadLot` sends it |
| Load a neighbourhood | `0xCBEA26D7` | neighbourhood reference |

The accelerator tables (type `0xA2E3D533` in `Res/UI/ui.package`) list every key binding with its message and data for the main window, neighbourhood mode, lot mode and the object tools.

Posting the mode message switches Live, Buy and Build (**Confirmed**). Its handler acts only on the lot or neighbourhood screen and only once the lot's UI exists, which is a few seconds after the lot first reports Live mode; earlier messages are dropped (**Confirmed**), so a client reposts until the mode changes. Pause and speed messages are accepted, but in tests neither changed the sim clock's paused flag nor the rate of SimAntics nodes (about 400 per second), so their effect is unconfirmed.

### Game states

The game state manager's current state ID tells the screen (**Confirmed**):

| State | Screen |
|---|---|
| `0xCBEA28F9` | Startup, intro and main menu |
| `0xABEA28C7` | Neighbourhood view |
| `0x2C1805B0` | Loading a lot |
| `0x0BEA28C2` | Lot |

On a lot, the lot mode manager's mode is 2 for Live, 3 Buy and 4 Build; it reads 8 in the neighbourhood view and 0 while switching screens (**Confirmed**). The plugin records the mode as the manager sets it. A lot arrives in Live mode.

### Input

Keystrokes posted to the game window (`WM_KEYDOWN`, `WM_CHAR`) don't reach the game's UI (**Confirmed**: Enter doesn't close a dialog). Input simulation would need the window focused and real input events, which takes over the user's desktop, so it is not an option for unattended runs.

## Design

### Isolation

Each run uses its own user data folder, so tests never touch the user's saves or Downloads:

1. Copy the test neighbourhood folder (`Neighborhoods/N004` for Testilaakso), `Neighborhoods/NeighborhoodManager.package`, `Config/userProps.xml` and `Accessory.cache` into a cache folder, read-only from Documents. A run needs about 90 MB for Testilaakso.
2. Add whatever the test needs: packages under its own `Downloads/`, and `Config/userStartup.cheat`.
3. Launch with `-activeUserDataDir:<folder>\ -propsNoSave -load:<neighbourhood>`.

Packages under the scratch `Downloads/` are the test's own and never reach the user's Downloads. Only the neighbourhoods copied in are visible; the game shows a one-time notice about expansion areas without a neighbourhood; runs work with it open.

### `plumb game`

```
plumb game run --hood N004 [--lot "Alue 52"] [--mode live|buy|build] [--speed 1|2|3|pause] [--startup-cheat "<line>"]…
plumb game state | cheat "<line>" | mode <mode> | speed <speed>    # against the running game
plumb game stop
```

`run` builds the scratch folder under the user cache directory (`--fresh` rebuilds it), writes `userStartup.cheat`, copies the plugin into the loader's `mods\` folder as `plumb-debugger.asi`, launches Sims2RPC from the newest pack's `TSBin` with the switches above, and connects to the plugin's control channel ([debugger.md](../debugger.md#control-channel)). Each step waits on the reported state: the neighbourhood state, then `loadLot`, then the lot state with a lot mode, then the mode message until the mode matches. The intro is skipped unless `--intro` is given. `stop` runs `quit` and kills the process if the game hasn't exited after 30 seconds; with scratch user data nothing is lost either way.

**Confirmed**: `plumb game run --hood N004 --lot "Alue 52" --mode buy` reaches Buy mode in Testilaakso unattended, about 40 seconds from launch. Documents is untouched.

### The plugin

Automation lives in the debugger plugin, on the game's main thread:

- **Run a cheat line** through the cheat service. This covers `loadLot`, `quit`, property cheats and everything else in the console.
- **Post a message**: create a standard message, set its type and data, and post it on the message server, as the UI's accelerators do.
- **Report state**: the game state ID, the lot mode and the last requested speed, so clients wait on facts rather than timers.
- **Skip the intro** when the launcher sets `PLUMB_GAME_SKIP_INTRO=1`.

Requests reach the main thread through a hook on its message pump. Each engine function is checked against its expected first bytes at startup; automation stays off on a mismatch. Addresses and call details are in the local notes.

## Open questions

- The format `-load` expects for a lot (`<a>;<b>`). `loadLot` covers lot loads, so this matters only for starting without testing cheats.
- Which developer switches are gated, and on what.
- What the pause and speed messages change, and whether a dialog holds the game paused. The expansion-area notice stays open during runs; closing the front dialog is not implemented yet.
