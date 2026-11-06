# Driving the game unattended

How Plumb can start The Sims 2, load a neighbourhood and a lot, switch between Live, Buy and Build mode and change the game speed without anyone clicking, for tests and research. The design is a `plumb game` command that launches the game with command-line switches, then drives it through the [debugger plugin](../debugger.md).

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

**No switch skips the intro movies.** `-skipintro` (which SimPE passes) and `-nointro` are not in the executable, and with either the intro still plays for about 20 seconds (**Confirmed**). The movie state machine has no switch check either (**RE**). The two movies are `ealogo_audio.movie` (the newest pack's copy wins) and `intro_eng_audio.movie` (base game only) under `TSData/Res/Movies`. The community removes or renames them, and the game then skips them without complaint, so a movie that can't be found is simply skipped. The plugin gets the same effect without touching the install by making the lookup of those two names fail (below).

### Startup cheat files

At startup the cheat system runs `Config/globalStartup.cheat` from the game folder (aliases only), then `Config/userStartup.cheat` under the user data root (**RE**). With `-activeUserDataDir`, the second file sits in the scratch folder, so a launcher can write it: `boolProp testingCheatsEnabled true` and other property cheats take effect before the first neighbourhood loads. Neighbourhood commands such as `loadLot` don't work there, because no neighbourhood is loaded yet.

### Cheats at run time

The cheat service is a framework system service (class `0x2A4915EA`, interface `0x4A490E00`). Its console object runs a script file, which is how the startup files are run, and parses command lines (**RE**). Useful commands, all verified as registered (**RE**):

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

The accelerator tables (type `0xA2E3D533` in `Res/UI/ui.package`) list every key binding with its message and data for the main window, neighbourhood mode, lot mode and the object tools. The game state ID tells the screen: `0x0BEA28C2` is the neighbourhood view.

### Input

Keystrokes posted to the game window (`WM_KEYDOWN`, `WM_CHAR`) don't reach the game's UI (**Confirmed**: Enter doesn't close a dialog). Input simulation would need the window focused and real input events, which takes over the user's desktop, so it is not an option for unattended runs.

## Design

### Isolation

Each run uses its own user data folder, so tests never touch the user's saves or Downloads:

1. Copy the test neighbourhood folder (`Neighborhoods/N004` for Testilaakso), `Neighborhoods/NeighborhoodManager.package`, `Config/userProps.xml` and `Accessory.cache` into a cache folder, read-only from Documents. A run needs about 90 MB for Testilaakso.
2. Add whatever the test needs: packages under its own `Downloads/`, and `Config/userStartup.cheat`.
3. Launch with `-activeUserDataDir:<folder>\ -propsNoSave -load:<neighbourhood>`.

Packages under the scratch `Downloads/` are the test's own and never reach the user's Downloads. Only the neighbourhoods copied in are visible; the game shows a one-time notice about expansion areas without a neighbourhood, which the plugin closes.

### `plumb game`

```
plumb game run [--hood N004] [--lot "Alue 52"] [--mode buy] [--speed 3|pause] [--cheat "<line>"]… [--package <file>]…
plumb game do <action>        # against the running game: lot, mode, speed, pause, cheat, quit, screenshot
plumb game stop
```

`run` builds the scratch folder, writes `userStartup.cheat`, installs the plugin into the loader's `mods\` folder, launches Sims2RPC with the switches, then sends the remaining actions through the plugin once the plugin reports the game state. `stop` asks the plugin to quit without saving, and kills the process if that fails; with scratch user data nothing is lost either way.

### What the plugin needs

The plugin already runs on the simulation thread and talks to the daemon ([debugger.md](../debugger.md#architecture)). Automation adds, all on the main thread:

- **Run a cheat line**: get the cheat service from the framework and pass it the command string. This covers `loadLot`, `quit`, property cheats and everything else in the console.
- **Post a message**: create a standard message, set its type and data, and post it on the message server. This covers mode, speed and pause, and lot and neighbourhood loads by ID.
- **Report state**: the current game state ID (main menu, neighbourhood, lot), the lot mode and the speed, so the client waits on facts rather than timers. Sims2RPC's Discord presence reads the same states.
- **Close modal dialogs**: dismiss the front dialog with its default button, for the expansion-area notice and similar first-run prompts.
- **Skip the intro**: when automation asks for it, make the path lookup for `ealogo_audio.movie` and `intro_eng_audio.movie` report not found, which is what deleting the files does. Ending the movie state when a movie starts is the fallback if the lookup turns out to be shared with other files.

Addresses and call details are in the local notes.

## Proof of concept

Without code changes, a PowerShell launcher in the local notes does the first half: it builds the scratch user data from Documents (read-only), writes `userStartup.cheat` and starts the game straight into Testilaakso's neighbourhood view, with no clicks (**Confirmed**: about 60 seconds from launch to the neighbourhood, of which the intro is about 20). Documents was checked file by file before and after the runs and is unchanged. The lot load, mode, speed and dialog steps need the plugin functions above.

## Open questions

- The format `-load` expects for a lot (`<a>;<b>`): read the transition's lot-load state, or try `loadLot` through the plugin instead.
- Which developer switches are gated, and on what.
- Whether posting `0x6CA29ABA` directly switches modes or must go through the lot's window.
