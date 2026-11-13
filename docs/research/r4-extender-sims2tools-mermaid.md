# R4 — prior art: TS2 Extender, Sims2Tools, BHAV → Mermaid

What three community projects do, what to reuse or learn from them, and where they agree or disagree with the R3 findings. Sources were shallow-cloned into `external/r4/` (gitignored) and read, never built or run:

- [LazyDuchess/TS2-Extender](https://github.com/LazyDuchess/TS2-Extender) (commit `9beaff8`, Oct 2026; `9f825dd` for [extender-lua.md](extender-lua.md)) and [TS2-Extender-Docs](https://github.com/LazyDuchess/TS2-Extender-Docs)
- [whoward69/Sims2Tools](https://github.com/whoward69/Sims2Tools) (Oct 2026)
- `bhav-to-diagram.html` in [Cosmatevs/cosmatevs.github.io](https://github.com/Cosmatevs/cosmatevs.github.io) (Aug 2026)

**Read** means read from source or docs; **inferred** means a reading that still needs a check in the game or the executable.

## Recommendations

**Reuse**

- TS2 Extender's Lua surface as input for the LuaLS stubs: about 30 C functions, 5 delegates and a small Lua prelude (below). We write the stubs ourselves; the repository has no licence.
- The Sims2Tools XML export as an import-only compatibility target (exact shape below). It is a diff format, not a round-trip format.
- From BHAV → Mermaid (MIT): drawing loops as subgraphs and hiding false edges that go to Error. Its group-name table (`database/ts2-group-info.txt`, about 5,350 groups with names and parents) can seed group names.

**Learn from**

- BHAV Finder's filters as a checklist for `plumb resource search` and `plumb index sql`.
- HCDU Plus's report shape: package pairs, the overlapping keys, a regex list of known conflicts, toggles for known noise.
- WhatCausedThis's matching of packages to an ObjectError log.
- Extender's address lookup comments name the functions it hooks, apparently with the Mac build's symbol names. They can name functions in our Ghidra project.

**Ignore**

- Sims2Tools' DBPF library as code: C#, writes edited resources uncompressed, SimPE-derived code under a custom licence. `plumb-core` already covers it.
- HCDU Plus's ordering and local-group rules (see Contradictions).

**Linter and interpreter**

- Extender raises the iteration limit to 500,000. A mod tested with Extender installed can hit error 1101 in a vanilla game, so the linter and the partial interpreter keep the vanilla limits.
- Extender Lua scripts are loose `.lua` files under `<user data>/Lua/`, not package resources. They run after every Maxis script and can redefine any OLUA or GLUA global, so the analysis database needs a separate input for them to see those redefinitions and the `OverrideString`/`OverrideUI` redirections ([extender-lua.md](extender-lua.md)).

## TS2 Extender

### What it is

- An ASI plugin loaded through Ultimate-ASI-Loader (`dsound.dll` on UC, `wininet.dll` on Legacy), built twice from one source with per-edition address tables (**read**, `CMakeLists.txt`, `README.md`). Tested with the Steam Legacy Collection and UC.
- It finds functions by byte-pattern scan (`src/Addresses.cpp`). Each pattern carries a comment with a Ghidra address and a function name such as `cTSTreeSim::DoNodeAction`, `nTSLua::Unregister()`, `cGZLua5::Open()`, `RegisterPrimitiveSupportLuaCommands()`, `cTSPersistSystem::load_groupmap_cache`, `nTSUI::LoadUIScript` (**read**). The Legacy table also has `MAC:` addresses. **Inferred:** the names come from the symbolised Mac build.
- **Licence:** none (no LICENSE file), so all rights reserved. We can document behaviour and write our own typings, but not copy code or headers.

### Changes to the Lua environment (`ExtendedLua = true`, the default)

From `src/Core.cpp` and `src/LuaExtensions.cpp` (**read**), with each patch site matched in the UC executable in Binary Ninja. How mods use this, the load order and how primitive `0x7E` finds scripts are in [extender-lua.md](extender-lua.md).

- `nTSLua::Unregister` (Binary Ninja's `lua_SetFieldNil`, the game's only helper that nils a global) is patched to return at once, so `debug`, `dofile`, `loadfile`, `loadlib`, `loadstring` and `require` stay registered in both states (**confirmed** in the executable). The bundled loader depends on `loadstring`.
- In `RegisterGeneralSimulatorLuaCommands` (`lua_RegisterGlobals`) the registration of the game's no-op `print` is NOPed, so the base library's `print` stays (**confirmed** in the executable).
- `cGZLua5::Open` gets flags `0x02|0x04|0x08|0x10|0x20` ORed into its argument. The VM state already opens `0x3C` (string, math, debug, table), so the one new library is `0x02`, `io` (**confirmed**); that it brings `os` too, as Lua 5.0's `luaopen_io` does, is **inferred**.
- `RegisterPrimitiveSupportLuaCommands(cIGZLua5Thread*)` is hooked to register Extender's functions after the original, and that thread's `lua_State` is used for every callback. It is `lua_RegisterFrameAccess` (**confirmed**, same address), so Extender functions exist only in the `0x7E` script state, not in the UI state.
- **Script loading.** A replacement `TSData/Res/ObjectScripts/ObjectScripts.package` (installed into the newest pack) holds the full Maxis set (497 objLua, 65 globalObjLua) plus one more globalObjLua, `Lua Loader` (source `Lua Loader.lua`), as the last index entry, so it runs after every Maxis script (**confirmed**). It lists `GetUserDirectory() .. "/Lua"` recursively for `.lua` files, runs any `TS2Extender.lua` first, then the rest in iterator order, each through `pcall(loadstring(ReadFile(path)))`. **Inferred:** iterator order is per-folder NTFS name order; there is no documented order between user scripts.
- **Lua version:** the chunks are Lua 5.0 bytecode (`1B 4C 75 61 50`), and the prelude uses 5.0 idioms (`table.getn`, `string.len`), which fits the plan's Lua 5.0 compile check.

### API surface (for LuaLS stubs)

Functions registered from C (**read**, `LuaExtensions.cpp`; argument handling from each body):

| Function | Arguments → result | Notes |
|---|---|---|
| `GetExecutableDirectory()`, `GetUserDirectory()` | → string | UTF-8 paths |
| `GetTS2ExtenderVersion()` | → string | |
| `IsLegacy()` | → boolean | fixed at compile time |
| `RegisterCheat(name, desc, fn)` | | `fn` gets the console arguments, all as strings |
| `ExecuteCommand(cmd)` | | runs a cheat-console command |
| `GetUserInput()` | → string | last text-entry dialog input |
| `OverrideString(oIdx, oInst, oGroup, nIdx, nInst, nGroup)`, `ClearStringOverride(oIdx, oInst, oGroup)` | | applied when string tables load; index and instance cast to u16, group u32 |
| `OverrideUI(oInst, nInst)`, `ClearUIOverride(oInst)` | | applied when UI scripts load |
| `OverrideMakeMoneyString(fn(money) → string)`, `ClearMakeMoneyStringOverride()` | | |
| `AddGameCallback(delegate, fn, priority)` | → string id | id is a 64-bit integer as a decimal string; callbacks run by ascending priority (`std::sort`, not stable) |
| `RemoveGameCallback(delegate, id)` | | |
| `EnsureDirectory(path)` | | |
| `GetFilesInDirectory(path, ext)` | → array of strings | recursive; `ext` includes the dot, case-insensitive |
| `ReadFile(path)` | → string | `""` if missing; truncates at NUL |
| `WriteFile(path, s)` | | writes up to the first NUL; narrow path API, so non-ASCII paths likely break |
| `GetCASLot()`, `GetYACASLot()`, `SetCASLot(s)`, `SetYACASLot(s)` | | lot names of at most 7 characters |
| `KBM_GetKeyDown(vk)`, `KBM_GetKey(vk)`, `KBM_GetKeyUp(vk)` | → boolean | false when the game window isn't in front |
| `UI_IsBusy()` | → boolean | undocumented |
| `MAT_SetVariable(name, value)`, `MAT_RemoveVariable(name)` | | material-parser variables |
| `SetLoadUIScriptDebug(bool)` | | undocumented |

The Lua prelude (`files_shared/Documents/Lua/TS2Extender.lua`, **read**) defines `TS2Extender = true`; `Delegates = {OnBuildPieMenu=0, OnModifyVoiceEvent=1, OnFrameUpdate=2, OnNeighborhoodLoaded=3, OnLotLoaded=4}`; `UTF8StringToTable` (undocumented), `PackString` and `UnpackString` (two bytes per 16-bit number); and the `DataWriter`/`DataReader` classes (`new`, `Write`/`Read`, `WriteString`/`ReadString`, `ApplyToToken`, `FromToken`, fields `index` and `data`).

Delegates (**read**, `Core.cpp`):

| Delegate | Callback arguments | Notes |
|---|---|---|
| `OnBuildPieMenu` | `(list, simId, objectId, clicked, debug)` | `list` has `Clear()` and `AddInteraction(id, objectId, blocking, name, p0, p1, p2, p3)` |
| `OnModifyVoiceEvent` | `(args)` | `args.Vox`, `args.Suffix`, `args.PersonId`; edits to `Vox` and `Suffix` are read back |
| `OnFrameUpdate` | `(deltaSeconds)` | |
| `OnNeighborhoodLoaded` | `()` | |
| `OnLotLoaded` | `()` | |

- Callbacks run with no SimAntics frame. **Inferred:** frame-access functions (`GetLocal`, `SetScriptReturnValue`, …) are meaningless or unsafe there, so the stubs should separate the `0x7E` script context from the callback context.
- `AddInteraction` creates a cheat-style interaction (type −1 blocking or −2 immediate, flags `0x32`) and passes `p0`–`p3` as four 16-bit values into its action tree (**read**), which is relevant to Sima interaction declarations.
- The prelude uses engine functions not spelled out in R3's list: `BitwiseAnd`, `BitwiseOr`, `BitShiftLeft`, `BitShiftRight`, `nUI.ShowTextNotification(style, text)`, `nWorld.GetLotSizeX/Y()`, and token methods `clearProperties`, `setProperties(table)`, `getPropertiesCopy()`. **Inferred:** these are R3's bit helpers and UI functions, the latter in an `nUI` table; the R3 argument-count pass should confirm them.
- The docs site matches the source except that `UI_IsBusy`, `SetLoadUIScriptDebug` and `UTF8StringToTable` are undocumented. For the base-game API it documents one function, `RunTree(treeName, objectId, p0, p1, p2) → boolean`, suggested for use as a check tree, which fits R3's inference that `RunTree` takes the synchronous path (documentation only).

Stubs needed: one `---@meta` file for the base game (from R3's registration dump), one for Extender, the context split, `---@alias` for delegate ids, and gating through `TS2Extender ~= nil`.

### Other hooks

- **`ExtendedSimAntics = true` (default)** writes 500,000 into the iteration-limit global and NOPs the two stores that normally set it (the pattern contains `mov eax, 100000` and error `0x44D`) (**read**). So with Extender the limit is a flat 500,000 instead of R3's 100,000/300,000. The same option patches out the "Requested animation for the third time" error.
- **`DisableGroupsCache = true` (default)** makes the Groups.cache load and save return at once (**read**), so Extender users have no fresh Groups.cache and our tools must not depend on one.
- Extender doesn't touch primitive `0x7E`, BHAV resolution or package loading. Upstream since `9beaff8` is one unfinished, unregistered `RunTreeEx`; the latest release is 1.0.0 (`28dc288`), which predates `UI_IsBusy`. Its headers are thin method declarations without struct layouts.

## Sims2Tools

**Licence** (file headers): "Permission granted to use this code in any way, except to claim it as your own or sell it", with many files "derived from the SimPE project" (GPL) and SimUnity2. Usable, but of mixed provenance; porting from SimPE directly is cleaner.

### DBPF library (`DbpfLibrary/`)

**Read:**

- Reads DBPF 1.x with index 7.0–7.2 and the compression directory; decompression only (`Utils/Decompressor.cs`).
- A resource missing from the directory is still decompressed if its first nine bytes look like a RefPack header with the compressed size equal to the entry size and a larger uncompressed size (`DBPFFile.cs`). Our reader treats the directory as authoritative ([dbpf.md](../formats/dbpf.md#compression-directory-dir-type-0xe86b1eef)); whether the game ever decompresses undeclared data is untested.
- Typed resources: all coding resources (BCON, BHAV, CTSS, GLOB, OBJD, OBJf, STR#, TPRP, TRCN, TTAB, TTAs, VERS), NREF, SLOT, XFLR, XFNC, XOBJ, XROF, XWNT, images, sounds, neighbourhood resources, CPF/XML and scenegraph. Not objLua.
- Writing: header, directory, index, then data. Untouched entries are copied raw; edited ones are written uncompressed (there is no compressor). Dates are 0. Duplicate keys are logged, the first index entry wins in lookups, and both are written back.

### XML export (DbpfViewer "Export XML")

**Read**, from `DbpfViewer/DbpfViewerForm.cs`, `Utils/XmlHelper.cs` and each resource's `AddXml`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!--<local short date> <local short time>-->
<dbpf file="C:\...\x.package">
  <bhav groupId="0x7FD46CD0" instanceId="0x00001001" name="..."
        format="0x8009" params="0x02" locals="0x01" headerFlag="0x00"
        cacheFlags="0x00" treeType="0x00" treeVersion="0x0000">
    <instruction opCode="0x0002" nodeVersion="0x0000" trueTarget="+1" falseTarget="Error">
      <operands operand0="0x00" … operand15="0x00"/>
    </instruction>
  </bhav>
  <str groupId=… instanceId=… name=…>
    <language id="0x01"><item index="0x0000"><text><![CDATA[…]]></text><desc><![CDATA[…]]></desc></item></language>
  </str>
</dbpf>
```

- Element names are the lower-cased type names (`bcon`, `bhav`, `ctss`, `glob`, `objd`, `objf`, `str`, `tprp`, `trcn`, `ttab`, `ttas`, `vers`, …). Each has `groupId`, `instanceId`, `name`, and `resourceId` when non-zero; IDs are `0x` plus 8 uppercase hex digits. Resources are grouped by type and sorted by key.
- **BHAV targets** are `True`, `False`, `Error`, or a **signed delta** from the node's own index (`+1`, `-3`, `0`); there is no node-index attribute (removed for cleaner diffs). For formats below `0x8007` the 8-bit specials `0xFD`/`0xFE`/`0xFF` map to Error/True/False first, matching [bhav.md](../formats/bhav.md). All 16 operand bytes are written.
- **TTAB**: `format` and `<entry>` elements (`ttasIndex`, `action`, `guardian`, `flags`, `flags2`, attenuation, `autonomy`, `joinIndex`, `uiDisplayType`, `objectType`, `facialAnimationId`, `modelTableId`, `memoryIterativeMultiplier`, motive tables), **sorted by `ttasIndex`**, not file order. **OBJD**: `type`, `guid`, `originalGuid`, `proxyGuid`, plus `<data index=…>` per raw field. **OBJf**: `<item index name guardian action>`. **TPRP**: `<param index data>`, `<local index>`. **TRCN**/**BCON**: `<item index>`. **GLOB**: `<semigroup>`, `<seminame>`.
- Good for names, labels and node lists, but **lossy** for a byte-exact rebuild (filename padding, TTAB order and trailing bytes are not represented; **inferred**). Import it as annotation and diff input, never as a source format.

### HCDU Plus (`HcduPlus/`)

**Read**, from `HcduPlusForm.cs`, `DataStore.cs`, `KnownConflicts.cs`, `Resources/XML/defaultconflicts.xml`; the [HcduPlus page](https://www.picknmixmods.com/Sims2/Notes/HcduPlus/HcduPlus.html) agrees.

- **Inputs:** a "Downloads" folder and an optional "Scan" folder, each listed recursively for `*.package`, optionally with SavedSims, `*.noload` files and packages inside `.zip`s. Files are sorted by comparing the upper-cased full relative path character by character (`UtilsLibrary/IO/Sims2Directory.cs`). In a two-folder scan only the last Downloads package holding a key is added to the Scan list, so Downloads-versus-Downloads conflicts aren't reported.
- **Key overlap:** per enabled type, packages are listed per exact key, and each *adjacent* pair in load order is reported as "earlier --> later" (A, B, C sharing a key give A→B and B→C). Contents are never compared, so identical duplicates count. Local-group (`0xFFFFFFFF`) resources are skipped. Types on by default: BCON, BHAV, GLOB, OBJD, OBJf, STR#, TTAB, TTAs; off: CTSS, TPRP, TRCN, VERS, scenegraph.
- **GUID check** (on by default): packages whose OBJDs share a GUID, optionally ignoring clashes with Maxis GUIDs (usually default replacements).
- **Group check** (off by default, OBJD only): local-group OBJDs are mapped to `CRC24(lower(trim(stem))) | 0x7F000000`, so same-stem packages collide.
- **Known noise:** STR# `0x7B` (HomeCrafter), STR# `0xFF648785` (store version), STR# 1 in group `0x7FC078F3` (Castaways), internal duplicate keys, all ignored by default; plus a user-editable list of `<earlier>`/`<later>` path regex pairs (e.g. `*-STORE.package`).
- **Output:** package pairs with the overlapping keys (type, instance, name, group, reason), saved as text. A mod replacing a Maxis resource is not a conflict to HCDU.

### BHAV Finder (`BhavFinder/BhavFinderFilters.cs`)

Combinable filters (**read**): BHAV name regex, parameter and local count; exact group, or every group whose GLOB names a given semi-global; opcode range plus node version, or a regex over the opcode text; a byte value under a mask at any operand; "operand N indexes a STR# entry matching a regex", resolved against the BHAV's group, its semi-global group and the globals. It corrects for 1-based string indices in `0x1C`, `0x24` and `0x7E`, as [primitives.md](primitives.md) does. All of these should be plain queries on our database; the string filter shows the value of typed operand decoding.

### WhatCausedThis and the rest

- **WhatCausedThis** (`WhatCausedThisForm.cs`, **read**) parses ObjectError logs with regexes on `Error:`, `  Frame N:`, `    Node: N`, `    Tree: id N name '…'` and `    from …`, matching [r3-error-reports.md](r3-error-reports.md). It maps `from global` to `0x7FD46CD0`, `from <X>Globals` to a semi-global group by name, and other values to a package whose NREF or file stem has that name. A package is a probable culprit when instance, tree name and group match and the node index is within the tree. This fits the inference that private `from` names are the owning object file's name.
- Not reviewed in depth: DbpfCompare, DbpfScripter, ObjectRelocator, SceneGraphPlus, SgChecker, LogWatcher. DbpfCompare's per-resource diff summary may be worth copying as an output format for `plumb package diff`.

## BHAV → Mermaid

A single static page, `bhav-to-diagram.html`; MIT licence (© 2024–2025 Nopke). All **read**.

- **Input:** not packages, but the text of PJSE's "Copy" button, two lines per node: node, opcode, node version, true target, false target (16-bit) and operand hex, then the node's description.
- **Graph model:** opcodes are classed as primitive, global, private or semi-global. A synthetic START node points at node 0. `0xFFFD`, `0xFFFE`, `0xFFFC` become TRUE, FALSE and "UNDEFINED" nodes (the last matches error 1100 "Undefined Transition"), unknown targets "MISSING 0x…". Edges with equal true and false targets are drawn once as "BOTH". **A false edge to Error is hidden**, except on Expression nodes whose operator is a comparison.
- **Layout:** Mermaid's flowchart layout places nodes. The tool groups unreachable components into dashed "DISCONNECTED" subgraphs and loops (DFS back-edges, merged when they share entries, nested by set intersection) into dashed "LOOP" subgraphs. Node colours follow the call class; edges are green (true), red (false), grey (both). The author notes the DFS can be slow on big BHAVs.
- **For us:** the Error-edge rule and loops as subgraphs are worth copying into the IDE graph view and a `--format=mermaid` disassembly. The structuring decompiler needs real loop and dominator analysis anyway and can emit exact natural-loop regions. Mermaid is a cheap first visual output for the CLI and MCP before the IDE exists.

## Contradictions with our findings

1. **HCDU Plus load order.** Both HCDU and the game scan recursively without a depth limit and let the later package win. But HCDU sorts whole relative paths character by character, while the game takes each folder's listing and scans subfolders depth-first where they appear ([r3-resource-loading.md](r3-resource-loading.md#scanning-a-folder)). The orders disagree when a folder name is a prefix of a sibling file name (**inferred**): for `Downloads\foo\x.package` against `Downloads\foo.package` or `Downloads\foo bar.package`, HCDU's `\` (0x5C) sorts after space, `.`, digits and letters, so the file comes first; NTFS lists `foo` first, so the folder comes first, and the winner flips. HCDU also scans only Downloads (plus SavedSims), not the whole user-data root, and can include `.noload` and zipped packages the game never loads.
2. **Local group.** HCDU's key check ignores `0xFFFFFFFF` resources; the game gives them a group per lower-cased file stem, so same-named packages in different folders conflict on all their local resources. HCDU only sees that through its optional OBJD-only group check, whose `0x7F` hash can collide with a real semi-global group.
3. **Duplicate keys within a package.** Sims2Tools keeps the first index entry, which agrees with the game (tested, [r3-resource-loading.md](r3-resource-loading.md#which-copy-wins)).
4. **Lua sandbox.** R3's "scripts can't load code" and "print does nothing" hold for vanilla UC. With Extender, `loadstring`, `dofile`, `require` and the rest stay registered, `print` works, `io` opens, and the iteration limit is 500,000. Typings and linter should model "vanilla" and "Extender" as two profiles.
5. **Extender docs:** `InteractionList.AddInteraction` says global interaction IDs start at `0x0000`; they start at `0x0100`, below which are primitives.

No contradictions on primitive `0x7E`, BHAV call-scope ranges, "last registered wins", or the ObjectError log layout.
