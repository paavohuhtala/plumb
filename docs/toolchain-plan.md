# Plumb — plan

A modern toolchain and IDE for The Sims 2 modding: text-based, version-controllable sources for game resources, a high-level language that compiles to SimAntics, a whole-game analysis database, and a "Ghidra for The Sims 2" built on top of it.

Companion file: `language-mockups.md` (syntax sketches for every text format mentioned here).

## Goals

- **Version control and collaboration.** Every mod can live in git as text and standard asset files, and builds into a `.package` from them.
- **Compatibility.** Conflicts between mods become visible, explainable and, where possible, mechanically resolvable.
- **Understanding the game.** The entire shipped SimAntics corpus becomes readable, searchable, cross-referenced and annotatable, so modders (and agents) can find bugs in Maxis code and existing mods.
- **Approachable scripting.** A structured high-level language for SimAntics, plus documentation and typings for the game's Lua support.

## Background

Facts established so far; research should confirm or correct each.

- **SimAntics** is the language and VM; a **BHAV** resource stores one compiled SimAntics function: a header (format version, arg and local counts, tree type) and a node list. Each node is a primitive call or a call to another BHAV, with true and false branch targets, plus special targets for return true / return false / error.
- BHAV params, locals and temps are untyped 16-bit values. TPRP stores names for params and locals, no types. Locals are per call frame (count declared in the header); temps (8 per thread) are shared by every frame of the thread, and each frame has its own stack object.
- Supporting resources: **BCON** (constants), **TTAB/TTAs** (interaction menu entries pointing at guard and action BHAVs, plus their strings), **OBJf** (object event hooks), **GLOB** (semi-global library link), **TPRP/TRCN** (names for params, locals and constants), **STR#/CTSS** (string tables), **OBJD** (object definition, including GUID).
- BHAV call targets encode scope by instance range: `0x0100–0x0FFF` global, `0x1000–0x1FFF` private to the running object, `0x2000–0x2710` semi-global. Private and semi-global mean the object that runs the tree, not the tree's own group, so resolving a call needs the running object's OBJD and GLOB context.
- **Lua** arrived with Nightlife. Maxis shipped compiled Lua 5.0 scripts as `objLua`/`globalObjLua` resources (e.g. `PokerScoreHand`, `AttractionScore`). Primitive `0x7E` runs either a precompiled system script or custom Lua source stored in the description field of a STR# entry.
- **TS2 Extender** (LazyDuchess) for the Legacy Collection adds a Lua script loader and a new Lua API (custom cheats, file I/O, game event callbacks). Docs: https://lazyduchess.github.io/TS2-Extender-Docs/
- Game editions differ: disc + EPs, Ultimate Collection, Legacy Collection (Jan 2025). Executables and some data differ between them. The Ultimate Collection is treated as a superset of the Legacy Collection: Legacy lacks the IKEA Home Stuff and H&M Fashion Stuff packs (licensing) and adds DRM, and is otherwise assumed the same; to be confirmed when a Legacy install is available.
- Prior art: SimPE and its PJSE plugin, the Avalonia remaster of SimPE (`sims-hacker-zone/SimPE`), Sims2Tools (`whoward69/Sims2Tools`, DBPF library + XML export + BHAV Finder + HCDU Plus), disaSim2 (2004 BHAV disassembler), NASM macros for SimAntics (2005), a BHAV → Mermaid tool, FreeSO (Sims 1 SimAntics VM in C# with the Volcanic editor), OpenTS2 (engine reimplementation).

## Target editions

- **Ultimate Collection is the primary target for now.** Research, corpus tests and Ghidra analysis run against the UC install and its final executable (`Sims2EP9.exe`, Mansion & Garden), including Sims2RPC-patched builds.
- **Target: the fully patched game.** The toolchain supports only the final engine version, the one Mansion & Garden Stuff brought, which in practice means the Ultimate or Legacy Collection. Engine features, Lua through primitive `0x7E` included, are available to every mod.
- **Content baseline: the base game.** A mod that uses content from an expansion or stuff pack (objects, trees, strings, constants, Maxis Lua scripts) declares that pack as a dependency; nothing beyond the base game is assumed. The IKEA Home Stuff and H&M Fashion Stuff packs missing from Legacy are therefore opt-in like every other pack.
- Legacy Collection testing is deferred until a Legacy install is available.

## Architecture

Layered so every user-facing tool is a client of the same core:

```
core crates  →  analysis database  →  CLI · backend server (HTTP API · MCP · LSP)  →  web IDE · VS Code extension · agents
```

### Components

1. **`plumb-core`** — shared infrastructure.
   - RefPack/QFS compression (decompress + compress, byte-compatible with the game's expectations).
   - DBPF reader/writer: all index versions, the compression directory resource, deterministic output.
   - Installation locator and configuration: find installs, detect edition, enumerate EP/SP folders.
   - Load-order emulation: reproduce exactly how the game layers base game, EPs/SPs and Downloads (folder recursion, sort order, override rules).
   - Resource key types: (type, group, instance[, resource id]).
2. **`plumb-resources`** — typed parse/serialize for the coding-relevant resources: BHAV, BCON, TTAB, TTAs, STR#, CTSS, OBJD, OBJf, GLOB, TPRP, TRCN, VERS, objLua/globalObjLua. Unknown resources pass through as raw bytes.
3. **`simantics-asm`** — low-level SimAntics tooling.
   - Disassembler and assembler for a lossless text assembly format (labels for branch targets, decoded operands per primitive, raw bytes for anything not yet understood).
   - Text forms for all supporting resources, so a package can become a complete source tree.
   - Lua 5.0 bytecode disassembler for shipped objLua resources.
4. **`simantics-ir`** — the model of SimAntics code shared by everything above the assembler: node IR, the primitive semantics table (implicit operands, false-exit meaning, yields, world class), CFG and dataflow, effect summaries per (tree, code owner).
5. **`simantics-vm`** — partial interpreter with the game's confirmed semantics, against a mocked data world, with stubs for engine primitives; for tests, differential testing of compiler and decompiler, and debugging.
6. **Sima** — the high-level language: specification, compiler, structuring decompiler, formatter and linter, source maps, type and effect inference, Lua through extern declarations only. Design: [sima-design.md](sima-design.md).
7. **`plumb-db`** — analysis database.
   - Override stack per resource key across base game, EPs/SPs and mods; effective definition = top of stack; conflicts by construction.
   - A content hash per entry, so identical copies are known without reading them; pack history of every record from the older packs' `objects.package` copies; field-level diffs between any two copies ([ide-design.md](ide-design.md#fields-and-diffs)).
   - Context-dependent cross-references: BHAV calls, TTAB entries, OBJf hooks, BCON reads, string-based lookups (tree-by-name, Lua scripts named in STR#), GUID references.
   - String index over all STR#/CTSS/TPRP/TRCN content.
   - Identity data from `.meta` sidecars; annotation sidecars for decompiled code.
   - One index per install; an edition only decides which packs an install has.
8. **CLI** (`plumb`) — build, unpack, disassemble, decompile, query xrefs and overrides, conflict reports, lint, test. Command structure: [cli-design.md](cli-design.md).
    - Source trees ([formats/source-tree.md](formats/source-tree.md)): `plumb unpack` / `plumb build` between a package and a folder per group, with BHAVs as `.sasm` and other resources as text forms or raw files.
    - Object workshop, the SimPE features modders use most, in the CLI first and the IDE later: extract a game object into a source tree to modify it as an override (same keys), and clone one into a standalone object (new GUIDs, the package's own group, new names and catalog strings, GUID references fixed up). Strings and behaviour come first; meshes and textures stay references to the Maxis resources until mesh and texture editing is in scope.
9. **Backend server** (`plumb daemon run`) — one long-running process that owns the project state and the analysis database. Its protocols are thin layers over one shared query and edit layer, which the CLI calls directly as well:
    - HTTP JSON API for the web IDE, with a websocket for live updates. API types are defined in Rust (`plumb-api`) and the TypeScript types generated from them with ts-rs.
    - MCP server over HTTP (`/mcp`) with the same queries for agents: decompile tree X, list xrefs, list overrides, read/write annotations, run lints over the corpus. Agents and the IDE share one live session, so an agent's edit shows up in open views.
    - The built frontend, embedded in the binary, so users need no Node toolchain.
    - Local only: binds to 127.0.0.1, checks the `Host` header (DNS rebinding) and requires a per-session token, since it reads the install and writes mod files.
    - Queries and paging happen on the server; views load on demand (the corpus has over half a million BHAVs).
10. **LSP server** — go-to-definition across game + installed mods, find references, "who overrides this", hover with decoded operands, diagnostics from the linter. Served to VS Code and, over a websocket, to the web IDE's code editor.
11. **VS Code extension** — thin LSP client plus a webview for tree graphs.
12. **Web IDE** — "Ghidra for The Sims 2" plus mod-creation tools; TypeScript + React (Vite) in `web/`, talking to the backend server. `plumb browse` (static HTML pages per object) is the prototype of its first views. A desktop wrapper (Tauri) stays optional and can reuse the same frontend.
    - Core refactorings, in priority order: rename local, rename parameter, retype local/parameter (Ghidra's Retype Variable). In Sima source these are LSP operations. In decompiled Maxis code, locals go to the annotation sidecar, and parameters to the tree's binding declaration in the library.
    - Views: resource browser with override stack, tree graph view (layered layout with back-edges), decompiled code view with clickable xrefs, xref panel, hex view, annotation editor, conflict report.
    - Creation tools: object cloning, catalog/string editing, packaging.
    - Merged-mod builder: pick, per conflicting tree, which mod's version to keep (merge-tool style), chain wraps automatically, and emit one merged package for a player's set of tweak mods.
    - Building blocks: read-only code views with tokens and links from the backend, ELK layout drawn as SVG for tree graphs, virtualised tables for large lists, three.js for models ([ide-design.md](ide-design.md#web-ui)).
    - Code is edited in VS Code or another LSP-capable editor, over the LSP server; the web IDE edits data through forms.

## Key design decisions

- **Web UI over a local backend.** The IDE needs many different views (code, graphs, tables, string editors, hex, model viewers), and the browser ecosystem makes those fastest to build and iterate on. A native UI might feel better in the end, but iteration speed matters more now. One backend serves the UI, MCP and LSP from the same query layer, so the CLI, the IDE and agents always see the same data.
- **Round-tripping is the foundation.** Disassemble → assemble every coding resource in every supported edition and compare bytes, a gate from the first milestone; assets round-trip to the same look, with textures never recompressed.
- **Source tree grouped by meaning.** One directory per object/semi-global, with code, constants, strings and interactions together; the package layout (one resource per key) is a build artefact.
- **Identity: author-chosen IDs in code, allocated IDs in `.meta` sidecars.** IDs the author decides are attributes in source: wrap targets, IDs pinned to match a previously released version of a mod, anything another mod depends on (`#[bhav(0x1003)]`, `#[guid(0x…)]`). Everything else is allocated and recorded in a sidecar in the style of Unity `.meta` files: allocated instance IDs, GUIDs and a stable UID per asset, surviving renames and moves. The compiler never rewrites source files. The allocator consults the database because instance ranges are small (e.g. ~4096 private slots per object). Lot saves store running stacks by BHAV instance ID and node index ([r3-save-stacks.md](research/r3-save-stacks.md)), so the sidecar also pins the ID and the stop-point node indices of every BHAV that can be on a stack when the game saves, and the build reports changes that would break saved games. Duplicate IDs (e.g. from copying a file with its sidecar) are a hard error with an offer to reassign.
- **Value model: modern syntax over a 16-bit machine.** The language is expression-oriented (blocks, `if` and `match` as expressions), lowered onto locals. First-class values: `i16`, booleans, enums, object IDs, string and constant references. Structs and tuples desugar into several locals and stay out of function signatures (a call carries at most 8 arguments, at most 4 of them computed unless passed through temps). Functions exit true, false or error; other results return in temps by convention, since parameters are copied in and there is no by-reference passing. Objects are always named values: SimAntics only addresses Me and the single stack-object register, so the compiler routes field access on any other object through that register. Closures, function values, references and heap data are outside the model (call targets are static, apart from tree-by-name). The linter flags object IDs held across a yield, since the object may be deleted meanwhile. The VM allows 100,000 nodes before a thread must yield and 1,000 nested calls, has 8 temps per thread, and gives callees with more than 8 arguments garbage ([r3-vm-runtime.md](research/r3-vm-runtime.md)). The full language, compiler, decompiler and interpreter design is in [sima-design.md](sima-design.md).
- **Lua as externs.** Lua functions are declared in Sima (`#[lua("scripts/attraction_bonus.lua")] extern lua fn …;`) with their source in plain `.lua` files, by convention or via the attribute. Lua editing uses LuaLS with generated annotation stubs for the engine API (base game plus TS2 Extender where installed). The game runs Lua 5.0 and LuaLS targets 5.1+, so the build adds a Lua 5.0 compile check to catch the differences (no `#` operator, `arg` table for varargs).
- **TOML for data-heavy resources.** OBJD, BCON, TTAB and the other table-like resources get TOML text forms: every editor and language reads them, and `toml_edit` allows comment-preserving edits when tools need to change a file a person also edits.
- **Meshes and textures as standard asset files.** A source tree holds models as glTF and textures as image files, each with a sidecar manifest for what the standard format has no place for: GMDC data glTF can't express (alias lists, bounding and collision meshes, morph maps, element order, unknown fields), resource names and groups, and the material each mesh subset uses, with TXMTs as TOML. An unchanged asset builds back into resources the game draws the same, and already-compressed textures are never recompressed: they stay in their format (DXT as DDS). A new or edited texture may be in any format and is compressed when its content hash changes; that output needn't be deterministic. Conversions are cached by content hash. The same converters, run the other way, export models for the IDE's previews ([r5-previews.md](research/r5-previews.md)).
- **Assembly is ground truth; the high-level language is a layer above it.** Compiled output doesn't need to match Maxis bytes; disassembly must.
- **Decompiled Maxis code is a regenerable view.** The durable assets are the library's binding declarations (tree names and signatures) and the annotation layer (locals, comments, notes) in sidecars keyed by (group, instance, node), shared as a community database.
- **`wrap` for overriding Maxis code.** The compiler copies the original BHAV to a new ID and overrides the original with code that calls the mod's logic and the copy. Every mod works standalone. Packages are static and the last override of a resource wins, so two installed mods wrapping the same tree behave like conflicting overrides do today; the compiler keeps the overridden set minimal and the conflict tools make overlaps visible. Merging is optional: `plumb mods merge` generates a package, loaded last, that chains every installed wrapper in load order, using wrap metadata shipped inside each mod's package.
- **Licensing:** GPL is acceptable; SimPE code may be ported where useful. Ghidra findings are documented as behaviour and notes; decompiled EA code stays out of the repository.

## Phase 0 — research

Each task produces Markdown findings under `docs/research/` and, where applicable, format specs under `docs/formats/`.

### R1 — SimPE and related source

- Sources: original SimPE + PJSE, the Avalonia remaster, Sims2Tools, disaSim2 / NASM macros if obtainable, FreeSO's VM for SimAntics semantics shared with Sims 1.
- Extract: DBPF index versions and the compression directory; RefPack variants; BHAV header versions and node encodings; per-primitive operand layouts (PJSE's primitive wrappers are the richest source); TTAB format versions; STR# language handling; OBJD fields; GLOB/OBJf/TPRP/TRCN layouts.
- Limits per BHAV header version: maximum params, locals, temps and nodes; call stack depth.
- Note where SimPE is uncertain or wrong (comments, TODOs, "unknown" fields).
- Output: `docs/formats/*.md`, a primitive catalogue (ID, name, operands, yields?, world-dependent?).

### R2 — local install inventory

- Locate installs on this machine; identify edition(s) and EP/SP set.
- Build the effective load order; count resources by type per pack; histogram BHAV header versions and TTAB versions; list objLua/globalObjLua resources and STR# entries referenced by primitive 0x7E.
- Run the first round-trip experiments as soon as `plumb-core` can read packages.
- Testability measurement: using the primitive catalogue's pure / world-dependent classification, compute for every tree which world-dependent primitives are reachable through its call graph. Report how many trees are testable with zero stubs, one or two, or many; this sizes the mocking effort for the partial interpreter.
- Usage statistics that inform the language: locals, params and temps used per tree, call depth, how often temps carry values across calls.
- Output: corpus report plus manifests (paths, hashes, counts). Game data itself is never committed.

### R3 — Ghidra analysis of the game executable

- Targets: the Ultimate Collection executable (`Sims2EP9.exe`, plus the Sims2RPC-patched build to note any differences); the Legacy Collection executable later, for comparison.
- Tooling: Ghidra headless (`analyzeHeadless`) with scripts kept in the repo; Ghidra MCP only if headless scripting becomes a bottleneck.
- Questions:
  - The SimAntics VM: primitive dispatch table (ID → handler), per-primitive semantics and edge cases, iteration limits, yield points.
  - BHAV call resolution: instance ranges, private/semi-global lookup, tree-by-name lookup.
  - Resource loading: which folders, sort order, recursion depth, override semantics across EPs/SPs and Downloads.
  - Lua: Lua version and build options, every C function registered into Lua (the full engine API surface), objLua loading, primitive 0x7E argument passing.
  - Error reporting: what the in-game error dialog records (BHAV, node index, stack), for source-map design.
  - Save files: whether lot saves store running stack frames with BHAV IDs and node indices (affects ID stability requirements).
- Cross-check against TS2 Extender's documented Lua API and hooks.
- Output: findings documents; Ghidra project notes and symbol lists kept outside the repo.

### R4 — prior art review

- FreeSO VM and Volcanic editor, OpenTS2, TS2 Extender, Sims2Tools' HCDU Plus and BHAV Finder, the BHAV → Mermaid tool.
- Output: what to reuse, what to learn from, compatibility targets (e.g. reading Sims2Tools XML exports).

### R5 — object, floor and wall previews

- The scenegraph formats (CRES, SHPE, GMND, GMDC, TXMT, TXTR, LIFO, MMAT), the object → model → material chain, the game's material shader text and lighting, catalog thumbnails, and floor and wall coverings.
- Output: [r5-previews.md](research/r5-previews.md).

## Milestones

Ordered by dependency.

1. **Core + round trip.** `plumb-core` and `plumb-resources` read every package in the local Ultimate Collection install; BHAV disassemble → assemble and parse → serialize of every other coding resource (TTAB, STR#/TTAs/CTSS, OBJD, OBJf, BCON, GLOB, TPRP, TRCN) are byte-identical across the whole corpus.
2. **Source trees.** `plumb unpack` / `plumb build` round-trip whole packages; text forms for all coding resources (STR#/TTAs/CTSS and BCON first, then OBJD and TTAB); object extract and clone; `.meta` sidecars and the ID allocator.
3. **Analysis database + backend.** Override stacks, xrefs, string index, conflict reports; queries from the CLI, and from the start through the daemon (HTTP API and MCP).
4. **Shared IR and partial interpreter.** Node IR, primitive semantics, CFG and dataflow; the interpreter over pure and data primitives with stubbed engine primitives, so later steps have an oracle.
5. **Language round trip.** Spec v0, the structuring decompiler, and a compiler for the subset it emits; decompile → compile → validate over the whole corpus as a gate ([sima-design.md](sima-design.md#round-trip)). Then the analysed and annotated decompiler levels with effect inference.
6. **Language write path.** Idiomatic authoring: interactions, interfaces, BCON-backed enums and tables, string tables, `wrap`, the standard library, formatter, linter, source maps, `test` blocks.
7. **Editor integration.** LSP server, VS Code extension.
8. **IDE.** The web IDE: first the read-only views (object overview, tree view, xrefs, growing out of `plumb browse`), then data forms and annotations, then mod-creation tools.

## Testing strategy

- Corpus round-trip tests per edition (byte equality), run against a local install path from configuration.
- Snapshot tests for disassembly and decompiler output over a fixed list of Maxis trees.
- Compile → decompile → compile stability; compile → interpret equivalence against the original tree for pure-logic trees.
- Linter regression suite seeded with known bugs from community fix mods.

## Open questions

- Language name: Sima is the working name. It reads as short for SimAntics and is also the Finnish Vappu drink; the file extension and the language name can diverge later if needed.
- How far expression-oriented semantics can go before lowering cost (temps, locals, node counts) makes generated trees unreasonable.
- IDE design: the mockups have the right ideas and need iteration once research data is in.
- How far Legacy Collection data differs from Ultimate Collection data: which stuff packs are missing, and whether any shared resources or executable behaviour differ.
- Whether to read existing community metadata (Sims2Tools XML, SimPE descriptor files) to bootstrap annotations.
- Whether wraps can chain at run time without merging, e.g. through Run Tree By Name lookups (R3).
- Repository layout: the crates and the web frontend (`web/`) share this repository; whether the VS Code extension joins them is open.
