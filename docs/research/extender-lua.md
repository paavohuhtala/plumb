# TS2 Extender and Lua mods

How Lua reaches the game with [TS2 Extender](https://github.com/LazyDuchess/TS2-Extender) installed: how a mod replaces a Maxis script, how a custom object calls its own Lua, and what Plumb needs for both. Extender's API surface and its other hooks are in [r4-extender-sims2tools-mermaid.md](r4-extender-sims2tools-mermaid.md#ts2-extender); the vanilla loader and primitive `0x7E` are in [r3-lua-api.md](r3-lua-api.md).

Sources: Extender at `9f825dd` (Nov 2026) and its docs site, its shipped `ObjectScripts.package` compared with the UC install's SP9 one, and `Sims2EP9.exe` (UC) in Binary Ninja (names and comments saved in the database). **Confirmed** means read in source or code; **inferred** means a reading no test has settled. Nothing here has run in the game.

## Summary

- **A Maxis script is replaced by redefining its global from a loose `.lua` file.** Extender's loader runs user files after every Maxis script has loaded, and primitive `0x7E` looks the global up by name on each call, so the redefinition wins. There is no per-object or per-function override mechanism beyond that: one global namespace, last assignment wins (**confirmed**, details below).
- **A custom object can run its own Lua two ways.** Inline source in a STR# description works in the vanilla game and ships inside the object's package. With Extender, a BHAV can also call by name a global that a loose `.lua` file defines (**confirmed** from the code; neither path is tested in the game).
- **Distribution is loose text files under `<user data>/Lua/`, any depth.** Extender loads nothing from packages; its one package is its own replacement `ObjectScripts.package` (**confirmed**).
- No public Lua mod built on Extender turned up (GitHub code search, web search; LazyDuchess's bundled packages use no Lua). The examples are Extender's own `TS2Extender.lua` prelude and the docs' snippets: cheats, pie-menu callbacks, money-string and string overrides.

## Load order

1. The game loads the newest pack's `Res/ObjectScripts/ObjectScripts.package` once, at startup message `0xCD`, walking its OLUA/GLUA keys in index order: each OLUA chunk is stored as the global named by its script name, each GLUA runs at once (`lua_LoadScriptsFromSegment`; **confirmed**).
2. Extender replaces that package with one holding the same 561 Maxis scripts, byte-identical chunks under the same keys as SP9's, plus a GLUA `Lua Loader` (key `9012468A:FFFFFFFF:FFFC8DFF`) as **the last index entry** (**confirmed**, compared entry by entry). The only other difference is that GLUA `Tokens` moved to just before it. So when the loader runs, every Maxis OLUA global exists and every Maxis GLUA has run.
3. `Lua Loader` lists `GetUserDirectory() .. "/Lua"` recursively for `*.lua` (case-insensitive), runs every file named `TS2Extender.lua` first, then the rest, each as `pcall(loadstring(ReadFile(path)))` (**confirmed**, source and the chunk's constants). A failing file prints its error and the next one runs.
4. The listing is `std::filesystem::recursive_directory_iterator`: on Windows that is `FindFirstFile` order, depth-first, entering a folder where it appears among its siblings (**inferred**: NTFS name order, the same rule as package scanning in [r3-resource-loading.md](r3-resource-loading.md#scanning-a-folder)). Nothing else orders user files.
5. All of this runs in the VM script state, the one primitive `0x7E` uses; Extender registers its functions into that state only (hook on `lua_RegisterFrameAccess`, Extender's `RegisterPrimitiveSupportLuaCommands`; **confirmed**).

User scripts run once per game start, at the same moment as the Maxis GLUAs; editing one needs a restart (**inferred**, from the vanilla loader running once).

## How primitive 0x7E finds its script

`lua_ScriptManager_RunPrim7E` keeps a cache per STR# entry (group, instance, entry) holding the global's name, the inline source and a "compiled" flag; it never caches a function value (`lua_ScriptCacheEntry_ctor`; **confirmed**). `lua_ScriptManager_CallScriptByName` then:

- **By name** (`b4 & 1`): pushes the name and reads `globals[name]` on every call, then calls it with no arguments in protected mode (**confirmed**: `PushString`, `GetTable(LUA_GLOBALSINDEX)`, `CallProtected(0, 0, 0, 1)`). A global reassigned at any time, at load or later from a callback, is what the next call runs.
- **Inline** (`b4 & 1` clear): on the first call compiles the entry's description with `LoadString`, stores it with `RawSet` as global `"<entry string>_0x<group>"`, sets the flag, and calls it; later calls read that global by name like the by-name path (**confirmed**). A user script can't pre-empt an inline script, since the first call overwrites the global; it could replace it only after that first call.

A second cache, for scripts that called `SetCacheable`/`SetCacheableTemps`, can return the stored result and temps without running the script at all (`guess_lua_ResultCache_Lookup`, consulted only when a manager flag at `+0x63` is set; **inferred**). A redefinition made mid-session could be masked for such scripts.

## Answers

### 1. Replacing Maxis Lua

Yes. A file in `<user data>/Lua/` assigns the global:

```lua
-- replaces the objLua script "LotValue" (an OLUA global is its whole chunk: no arguments, reads its inputs through GetPrimitiveParameter/GetTemp)
function LotValue()
  ...
end

-- changes a GLUA's data or functions in place
Shop2Tuning.StayOnLotThreshold = 20
local base = Shop2.GetAverageMotiveBonus
Shop2.GetAverageMotiveBonus = function(rating, average) return base(rating, average) * 1.2 end
```

- **Order:** Maxis first (all of it), then `TS2Extender.lua`, then user files in listing order (**confirmed** for the first two steps, **inferred** for listing order).
- **Granularity:** per global, or per table field for GLUA tables, since OLUA code reads globals with `GETGLOBAL`/`GETTABLE` at run time. Nothing is keyed per object: all objects calling `LotValue` get the new one. A wrapper can branch on `GetRunningObjectId()` or the object's GUID to target one object (**inferred** from the API).
- **Conflicts:** two mods redefining one global both "succeed"; the later file in listing order wins silently. Wrapping (`local base = X`) chains them in listing order.
- **Inline Maxis scripts** (STR# descriptions, a large share of Maxis Lua) can't be replaced reliably this way (above). They are ordinary package resources, so a package override of the STR# replaces them, in the vanilla game too.
- **Without Extender** the only route is a whole replacement `ObjectScripts.package` for the newest pack, which also replaces Extender's own package if Extender is installed.

### 2. Lua for custom objects

- **Inline, no Extender needed:** prim `0x7E` with `b4 & 1` clear, the STR# entry's string as the name and its description as Lua 5.0 source. The STR# lives in the object's own package and resolves through the normal resource lookup (**inferred** for Downloads, since the string is fetched by key like other STR# reads; community mods already ship inline entries). Globals get the suffix `_0x<group>`, so objects in different groups don't collide; two entries in one group with the same string but different source do share one global, and whichever ran first is replaced by the later one's (**confirmed** from the name format and the cache key).
- **By name, Extender only:** prim `0x7E` with `b4 & 1`, the STR# string naming a global that a `.lua` file under `<user data>/Lua/` defines. Without the file (or without Extender) the global is nil and the call is a Lua error, which the primitive turns into a VM error (**inferred**). Names are global across all mods, so a prefix is the only protection.
- **From Extender callbacks:** `AddGameCallback(Delegates.OnBuildPieMenu, …)` can add interactions to the mod's object by checking `objectId`, running a tree by ID with four parameters; no BHAV needed to reach the Lua side. Callbacks run without a SimAntics frame.

There is no object-scoped script mechanism and no package-borne Lua in Extender.

### 3. What Extender adds, and what is new upstream

- **Environment:** the stripping of `debug`, `dofile`, `loadfile`, `loadlib`, `loadstring`, `require` is disabled by making `lua_SetFieldNil` (Extender's `nTSLua::Unregister`) return at once; it is the game's only "nil a global" helper, so nothing is removed in either state. The no-op `print` is never registered, so the base library's `print` remains. `cGZLua5::Open` gets flags `0x3E`; the VM state already opens `0x3C`, so the addition is `0x02`, the `io` library (**confirmed**; that it brings `os` too, as Lua 5.0's `luaopen_io` does, is **inferred**).
- **API:** about 30 functions (cheats, console commands, file I/O, string/UI/money-string overrides, keyboard, CAS lots, material variables), five delegates (`OnBuildPieMenu`, `OnModifyVoiceEvent`, `OnFrameUpdate`, `OnNeighborhoodLoaded`, `OnLotLoaded`) and a prelude with `DataWriter`/`DataReader` and string packing; tables in [r4](r4-extender-sims2tools-mermaid.md#api-surface-for-luals-stubs).
- **Since `9beaff8`:** one commit, `9f825dd` (2026-11-07), "start implementing RunTreeEx": an unfinished `RunTreeEx(treeName, objectId, p0, p1, p2)` that isn't registered (**confirmed**). The latest release is still 1.0.0 (`28dc288`, 2026-10-04); `UI_IsBusy` and the focus check on keyboard input (`9beaff8`, `71ed8a7`) are on `main` only, so typings should mark them as unreleased.

## What Plumb needs

- **Deploy target.** A Lua mod's output is `.lua` files under `<user data>/Lua/<mod>/`, alongside any package. `plumb game test` and Play deploy them like packages (scratch user data, `ts2test-` prefix). The project format needs a `lua/` section that builds to loose files, separate from L4's replacement `ObjectScripts.package`, which with Extender would fight Extender's own.
- **Lua toolchain.** The decompiler (L3) is what makes overrides practical: decompile `LotValue`, edit, save as a loose file. The 5.0 compile check (L2) runs on loose files; they load through `loadstring`, so they must be source (`ReadFile` stops at the first NUL, which a compiled chunk's header contains; **inferred**).
- **Typings profiles.** `vanilla` and `extender`, as r4 says, plus three contexts: top level of a loose file (load time, no frame), a function called by `0x7E` (frame functions valid), and callbacks (no frame). The `extender` profile marks `main`-only functions as unreleased. Stubs for every OLUA name as `fun()` globals let LuaLS flag a redefinition with the wrong shape.
- **Analysis database.** A user-content input for `<user data>/Lua/**/*.lua` in listing order, recording per file: top-level global assignments (`X =`, `function X`, `X.f =`), calls with constant arguments to `AddGameCallback`, `RegisterCheat`, `OverrideString`, `OverrideUI`. The Lua override stack becomes: Maxis `ObjectScripts.package` entry, then loose files that assign the name. Conflicts: two loose files assigning one global; a `0x7E` by-name call to a name no script defines (dead without Extender); two inline entries in one group with one name and different source.
- **Sima.** `extern lua fn` should default to inline STR# source (works in the vanilla game, travels in the package) and emit the by-name form only for an Extender-targeted project.

## Open questions

Small in-game tests, for later, with Extender installed on scratch user data:

1. **Listing order of user files** (inferred NTFS name order, depth-first): two files assigning one global, names chosen so name order and creation order disagree; print the winner.
2. **Redefinition wins** end to end: a loose file redefining `LotValue` changes the Electrono-Ticket Machine's default price.
3. **Result cache** (`+0x63`): when it is on, and whether a mid-session redefinition of a script that calls `SetCacheable` is ignored.
4. **Missing global** by name: which VM error and log a `0x7E` call to an undefined name gives.
5. **`io`/`os` availability** in the VM state: `print(io, os)` from a loose file.
6. **Inline STR# from Downloads**: a `ts2test-` object whose `0x7E` node runs inline source, in the vanilla game.
