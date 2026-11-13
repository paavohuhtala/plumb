# TS2 IDE — design

The IDE is a set of clients over one local backend: a web UI for people, a VS Code extension for code, MCP and the `plumb` CLI for agents. All of them see the same data: the whole game as a database, with installed mods and the mod project's files layered on top. Files on disk are the source of truth; every form in the UI reads and writes them.

Companion documents: [editor-design.md](editor-design.md) (projects, editing, build and deploy), [toolchain-plan.md](toolchain-plan.md) (components and milestones), [formats/source-tree.md](formats/source-tree.md) (the file layout everything here builds on), [sima-design.md](sima-design.md) (language, decompiler, interpreter). Initial sketches, not decisions: tree view, override stack and annotated decompiled code.

## Principles

- **Files first.** A mod is a folder of text and raw files ([source trees](formats/source-tree.md)); a `.package` is a build artefact. The UI never holds state the files don't: a form edit is a file edit, and a file edit by a person, an editor or an agent shows up in every open view.
- **Three levels: resources, files, entities.** Resources are what packages store. Files are their text forms, in the layout `plumb unpack` writes, and the game's resources have them too, at virtual paths ([Addresses](#addresses)): reading a Maxis tree in VS Code, extracting an object and diffing an override against the original use the same representation. Entities ([Entities](#entities)) sit on top: an object, a career or an outfit is one thing to a person even when it is a dozen files, so the web UI shows entities first and files when asked.
- **One backend, many clients.** The web UI, the VS Code extension (LSP, DAP), MCP and the CLI call one query and edit layer. Nothing is computed in a client that another client would need.
- **Structured data in the web UI, code in a code editor.** The web UI edits data (objects, strings, catalog entries, interactions, constants) through forms and annotates Maxis code. It is not a text editor: code views are read-only, highlighted and cross-referenced, with *Open in VS Code* (or the configured editor) for editing.
- **Agents are first-class.** Every view a person uses has an MCP tool or CLI command returning the same content as text, with stable addresses an agent can hand back to the person ("open this").

## Architecture

```
            web UI (React)    VS Code extension    agents
                 │  HTTP+ws        │ LSP · DAP       │ MCP · CLI
                 └───────────┬─────┴─────────────────┘
                 plumb daemon run (one daemon per game setup)
                 ┌───────────┴───────────────────────────┐
                 │ query + edit layer                    │
                 │ workspace: layers → effective view    │
                 │ VFS: project files + editor overlays  │
                 └───────┬───────────────┬───────────────┘
        game index       user-content index     project index
        (on disk, once   (on disk, updated      (per open project,
        per install)     per package)           on every change)
```

### The daemon

- `plumb daemon run` is one process per game setup, holding any number of open projects ([editor-design.md](editor-design.md#daemon-api-and-mcp)). It writes its daemon file (port, token, pid) next to the game index (`game-<id>.daemon.json`), and opening a project writes `.plumb/daemon.json` in the project folder pointing at it. A lock file next to the daemon file keeps a second daemon for the game setup from starting. On start it brings both indexes up to date in the background, announcing each layer's update as events; queries meanwhile read the indexes as they were. `POST /api/refresh` runs the same update and answers when it is done, or with 409 while one already runs; one runs at a time. An update that changed an index makes what was read from it stale, and its `indexed` event has clients read everything again. `plumb index update` asks a running daemon to update, so one process writes the indexes and the daemon's views follow; without a daemon it updates in process, holding the lock file so none starts meanwhile. A watcher on the install and the user folder will start updates as packages change. `plumb daemon status` shows it and `plumb daemon stop` stops it.
- `plumb lsp`, `plumb mcp` and `plumb dap` are stdio proxies for the Language Server Protocol, the Model Context Protocol and the Debug Adapter Protocol (VS Code's protocol between the editor and a debugger): they find the game setup's daemon, start it in the background if none is running (its output goes to a log next to the daemon file), and forward the protocol, starting it again if it goes away. VS Code and agents configure a plain command (`plumb mcp`), and every client shares one loaded game index and one live session.
- Updating an installed `plumb` while sessions run it: `tools/install-plumb.ps1` builds a release, renames the running `~/.cargo/bin/plumb.exe` aside (Windows can rename a running executable but not replace it), copies the new one in and stops the daemon. The next MCP request starts the new build from `plumb.exe`, and each proxy that finds another build than before sends `notifications/tools/list_changed`, so clients pick up new tools without restarting.
- The API: JSON over HTTP under `/api/` (`status`, `packs`, `packages`, `entries`, `overrides`, `history`, `references`, `read`, `search` (a few hits of every kind) and `search/page` (one kind's hits a page at a time, with `has_more`), the entities `object`, `tree`, `library`, `callers` and `callees`, `libraries` (the semi-global libraries and the global group, with tree and user counts), `types` (the loaded resource types with their key counts) and `resources` (one type's winning copies), the catalog's `catalog` (categories with counts) and `objects` (a category's or a library's objects, sorted), `patterns` (the floor and wall patterns of Build mode with their materials and textures), `game-mods` (the game packages that aren't Maxis's, grouped by mod), `languages` (the languages the install has translations in, and the game's), `agents` (the connected MCP sessions), `game` (the running games with the debugger plugin) and `game/errors` (their VM errors, [debugger.md](debugger.md#in-the-daemon-and-clients)), and `refresh` (POST: update the indexes), with `offset` and `limit` on lists and `lang` on the entity, `objects` and `search` routes), keys and package paths as query parameters, and `/api/events`, a websocket of tagged JSON events (`hello`, `indexing`, `indexed`, `annotated`, `game_changed`, and `resync` when the connection fell behind and dropped some, after which the client reads everything again; with `?agents=true` also `agent` events). Its types are Rust structs in `plumb-api`, from which `cargo test -p plumb-api` generates the TypeScript types in `web/src/api/`.
- MCP is served at `/mcp` over HTTP: each JSON-RPC request is a POST answered with one JSON response, and the daemon opens no stream of its own. Every MCP tool returns the same text as its `plumb resource` subcommand, from the same renderer. `initialize` starts a session whose id comes back in the `Mcp-Session-Id` header; a session announces itself with `agent` events when it starts, on each tool call (the tool and the resource it names) and when it ends, by `DELETE /mcp` or by going 30 minutes without a request. A request with an id the daemon doesn't know, as after a restart, brings that session back; a session is forgotten a day after its last request. `plumb mcp` holds one session for its client, starts it again on a restarted daemon and ends it with stdin.
- The web UI is opened with `plumb ide`, which starts the daemon if needed and opens `http://127.0.0.1:<port>/#token=…`; the page keeps the token for the tab and drops it from the address. Release builds embed the built frontend (`web/dist`) in the binary and serve it from the daemon; debug builds read it from disk. In development the Vite dev server (`pnpm dev` in `web/`, opened with `plumb ide --dev`) serves the frontend with hot reload and proxies API and websocket requests to the daemon, finding its port in the daemon file on every request.
- Local only: binds to 127.0.0.1, checks the `Host` header, requires the session token as a bearer token, or as `?token=` on a websocket upgrade, which browsers send without headers, and takes websockets only from the daemon's own origin or from clients that send no `Origin`. The frontend's Content-Security-Policy allows only the daemon's own files and connections, `blob:` images and `data:` fonts. The dev server rewrites a proxied websocket's `Origin` to the daemon's. Writes are limited to project folders and the annotations folder; the game's user folder is written only by an explicit deploy ([guard rails](editor-design.md#guard-rails)).
- The CLI keeps working without a daemon by calling the same library directly.

### Workspace and layers

The effective view of the game is an override stack per resource key, built from packages in the order the game loads them ([r3-resource-loading.md](research/r3-resource-loading.md)). Packages are grouped into three layers, which differ in how often they change:

| Layer | Packages | Changes | Kept in |
|---|---|---|---|
| Game | the install's packs in load order (and `TS2Downloads/`), each package tagged with its pack and provenance: Maxis, or a mod placed in the install folder such as CEP. `Objects/`, `ObjectScripts/`, `Text/`, `Overrides/`, `Materials/` and a few other folders are read from the newest pack only ([r3-resource-loading.md](research/r3-resource-loading.md)), so the older packs' copies of `objects.package` are not layers; they are [pack history](#pack-history) | never | game index, built once per install |
| User content | every package under the user-data root in the game's scan order (`Downloads` and other root folders), except `Neighborhoods`, which is save data | when packages are added, removed or replaced | user-content index, updated per package |
| Project | each open project, built from its files | on every file change | project index (`.plumb/project.sqlite`) |

**Indexing per package.** Both indexes store everything per package: its resource entries, names, outgoing cross-reference edges and strings, keyed by the package's path, size and modification time. Every entry carries a 128-bit hash of its decompressed contents, for every type, and whatever is derived from the contents alone (names, strings, fields, edges) is stored once per distinct content: older packs' copies and mods' unchanged copies of a resource cost one row each, and two copies are the same exactly when their hashes are. The game index is built once (minutes are acceptable). The user-content index is a second database with the same schema; on start and when the watcher sees a change it rescans the folder listing, reindexes only new or changed packages and the ones it couldn't read before, and drops removed ones, so adding a mod costs the time to index that one package. Neither index stores the effective view: resolution happens at query time, so changing the load order never requires reindexing.

**One consistent view.** Each package has a load position (game packs first, then user content in scan order). For a key, the effective resource is the entry with the highest position among the enabled packages. The layers above the game are small next to it, so a query starts from the game index and corrects it with an in-memory overlay of the upper layers' keys:

- *Lookup of a key*: the overlay first (project, then user content), the game index otherwise.
- *Edges* (callers, references to a constant or GUID): the game index's edges to the target, minus those whose source resource is shadowed by an upper layer, plus the upper layers' own edges. Shadowed keys are exactly the overlay's keys, so the correction is a set lookup.
- *Names and string search*: the same rule, so an override's new name or text replaces the Maxis one in results.

**The project's place in the order.** The project layer takes the load position its built package would have in user content: its deploy folder's place in the scan order, or after all user content when it has no deploy folder. "Which copy wins" then answers the same in the editor and in the game.

**A deployed copy of the project.** Deploy writes a marker file next to the built packages naming the project. The user-content indexer recognises the open project's deployment and leaves those packages out of the view: the live project layer takes their place, so the editor never shows the project twice or a stale copy overriding current files. The status bar shows whether the deployed build matches the files, which is what matters when testing in game. Deployments of other projects are ordinary user content, labelled with their project.

Layers are the data model, not a user setting. Everything installed is always indexed and readable; what differs is which copy of a resource wins when several packages define it. That decides which copy opens, the code and values shown, cross-references (an override can call other trees) and diagnostics. People never pick it directly:

| Concept | Where it lives | What it decides |
|---|---|---|
| **Game setup** | settings | the install folder and the game's user folder (under My Documents) the tool reads; usually one, a second for a clean test folder or another edition |
| **Workspace** | the title bar's project menu | which copy wins: in *your game* as the game resolves it with everything installed, in a project against the project and its dependencies |
| **Dependencies** | the project's `mod.toml` ([below](#dependencies)) | what a project may use |
| **Filters** | the browser and search | which rows a list shows; never which copy wins |

- **Your game** (no project open): resolves like the game, everything installed in load order. For finding conflicts, where something comes from, and what the game ran when it logged an error.
- **A project**: resolves against the base game, the packs and mods the project depends on, and the project, so it is the same on every machine and matches what the compiler, linter, completion and `omit_unchanged` see. Installed mods outside the dependencies stay readable and appear as other copies in override stacks; checking the project against them is a conflict report, not a mode.
- **Comparing copies** of one resource (the Maxis copy against a mod's, one pack's version against another) is per resource, through the override stack, [pack history](#pack-history) and diffs. Entity views show it per field once they have forms: which layer set each value, and what it was underneath.

#### Pack history

Each pack ships a nearly complete `objects.package` and the game reads only the newest, so the older copies show how Maxis changed every record from pack to pack. The index keeps them as history, not as layers:

- A resource's history lists the packs whose copy contains it, from the one that introduced it to the current one, marking the packs where it changed. Its versions are the distinct content hashes in pack order; a pack whose copy lacks the key removed it. Any two versions can be diffed, as text or [field by field](#fields-and-diffs), and the field history of a record follows from diffing its consecutive versions: `price: 350 (Base) → 299 (Seasons)`. In the UC install 130,077 of the 156,944 keys in the packs' `objects.package` copies never change and the rest have 2 to 14 distinct contents, about 200,000 in all, so the history's field diffs are tens of thousands of transitions.
- A record's pack of origin is the first pack whose copy contains it; that is what "content from Seasons" means for objects and code. Folders read from every pack (catalog, meshes, effects) give their pack directly.
- On the target, the fully patched game, every player runs the newest pack's copy of code and tuning, so an override always replaces the same Maxis version.

#### Fields and diffs

Every comparison of two copies of a resource (an override against the copy beneath it, two packs' versions, two mods) has three levels:

- **Content**: equal hashes mean equal copies. An override identical to the copy beneath it changes nothing and is reported as redundant.
- **Fields**: a field is a path in the resource's [TOML form](formats/source-tree.md), `price` or `interaction[2].flags`, the same paths build diagnostics point at and form edits write. A field diff parses both copies' forms and compares the tables, giving (path, old, new) triples; comments, which carry names from context, are ignored. List items are compared by position, which is their identity in SimAntics: strings, constants, interactions and nodes are all referred to by index. BHAVs are compared as their header fields and `node[i]`, decoded and shown with today's names, so renaming a callee never shows as a change. A lighting script, kept as text, is compared line by line as `line[i]`.
- **Text and bytes**: a text diff of the text forms, and a byte diff for raw resources.

Fields make overrides and conflicts precise: the fields a mod changes in a Maxis record, two mods changing the same record in different fields (mergeable) or the same field (a real conflict), and reverting one field to the Maxis value as a form edit.

**Save data** (the user-data root's `Neighborhoods`) is not a layer: it is read only by the neighbourhood and save-data views. The base neighbourhoods shipped in the install are game data.

Save editing works on working copies and writes back only through a confirmed apply with a backup ([save-editing.md](save-editing.md)).

**Editions.** The Ultimate Collection is treated as a superset of the Legacy Collection, which lacks the IKEA Home Stuff and H&M Fashion Stuff packs and is otherwise the same. The game index is per install; an install's edition only decides which packs it has.

### Addresses

Every thing a client can show has two addresses:

- **Key URI**, stable: `plumb:BHAV/7FD46CD0/2042` (type, group, instance, optional resource word), optionally pinned to a layer or package (`?layer=downloads&package=SomeHack.package`). Entities have their own: `plumb:object/<guid>`, `plumb:tree/<group>/<instance>`, `plumb:library/<group>`, `plumb:string/<group>/<instance>#<index>`, `plumb:node/<group>/<instance>#<node>`.
- **Path**, for reading: project files by their real path; game resources by a virtual path in the source-tree layout, `plumb-game:/semiglobals/personglobals/bhav/2042 social-dance-test.sasm`. Folder names over the whole game follow the source-tree naming rules, made unique across the effective game.

The web UI's URL carries the key URI, so every view is a deep link; MCP results and CLI output print key URIs; the VS Code extension serves `plumb-game:` paths as read-only documents.

### Index and queries

- **Storage**: SQLite databases in the user cache directory, one per install for the game and one for user content. Packages (path, file stem, size, modification time, the DBPF header's created date, a hash of the whole file, layer, pack, scan position, and role: live, or history for older packs' copies of the newest-pack-only folders), and for game packages their provenance: `maxis`, `maxis_replaced`, `added` or `unknown`, with a confidence and the signals behind it, judged on every update from known mod names, sibling copies, the pack's dominant file date, file names and created dates ([r2](research/r2-game-folder-mods.md#detection-design)); `/api/packages` filters by it (`provenance`). The user folder's `Collections`, `PetBreeds` and `PetCoats` hold the game's own data, copied from the install's `Res/UserData` templates and written by the game as it is played: they are layers but not mods, and when read each package is judged against the templates: Maxis's when it is one byte for byte, changed by the game at a template's path, otherwise the player's; entries (package, key with local groups resolved by file stem, offset, sizes, content hash); and per content hash: names (OBJD filenames, BHAV names, catalog strings), cross-reference edges, FTS5 over STR#, CTSS and TTAs text, and catalog names and descriptions. Strings are kept in US English and, where they differ from it, in the game's language and any configured in `plumb.local.toml`; catalog strings in every translated language. Every client picks a language per request (`lang`), falling back to US English string by string, and gets the US English text alongside where it differs; MCP and the CLI answer in US English. Indexing runs in parallel over packages.
- **Access**: the daemon's request pool and CLI reads open the indexes read-only and answer each request from one snapshot. Only an update writes: one transaction per index, the winning-copy tables rebuilt inside it, so a reader sees an index as it was before an update or after it. A reader refuses an index of another version until `plumb index update` rebuilds it; the rebuild happens beside the old file (`<name>.new`) and replaces it when it commits. Local groups are keyed by a 62-bit hash of the file stem, and two stems with one key fail the update.
- **Cross-references**: stored per content as the reference the resource makes, not as a key: a BHAV node's call, constant read (`bcon(private 0x1005, 3)`), string table read (dialog, animation and run-by-name tables) or GUID; a TTAB interaction's action and guard; an OBJf hook; an OBJD's interaction table, catalog strings and slots. Each keeps its scope (private, semi-global, global, the referrer's own group, or by GUID), and a query resolves it against the referring entry's group: private references land in an object's group, semi-global ones in the library its GLOB names, global ones in the global group. A private or semi-global reference from shared code (a semi-global or global tree) depends on the object running it and is shown as such. Only winning copies count in either direction, so an override's calls replace the Maxis tree's. Each index keeps its winning copies and the references they make, with the referring group, in tables rebuilt when an update changes the packages or the derived contents (about 2 s for the game index), so callers are found by index lookups rather than by reading every copy of each content that names the same instance. In the UC install the game index holds 420,000 references from 124,000 contents, derived in about 10 s; the derived tables have their own version and are rebuilt without reindexing packages.
- **Per-type facets**: what a type's listing shows besides key and name, derived once per content and read for the winning copy of each key (`Index::facets`): a tree's arguments, locals and nodes, a string table's US English string count and first string, a texture's pixel format, size and mip levels; an object's catalog name, price and kind come from the catalog query. A tree's caller count is the number of distinct winning resources that refer to it by the rules of `references_to`, computed for all trees in one pass over the winning references. The game index lists each type in well under a second.
- **Pack changes**: what a game pack adds and changes (`Index::pack_changes`), computed from the entry table when asked: for each key in the pack's live and history packages, its copy (the one the game would load from the pack) against the newest earlier pack's copy. A key no earlier pack has is added, one with other contents is changed, the rest are counted as unchanged. Changed keys carry the stored count of changed fields when that pair was compared. The largest pack takes about a second.
- **Stored field changes**: the field diffs of every pack-history transition (fixed per install) and of every user package's overrides against the game's copy beneath them (fixed per package): for each pair of content hashes, the paths of the fields that differ, so "what did Seasons change" and "which mods change prices" are queries. Values are read from the contents when shown, since storing them would quadruple the index (string tables change in every language), and other pairs are diffed on demand. In the UC install the history holds 62,748 changed resources with 1.95 million changed fields, 55 MB, compared in 30 s.
- **Resource contents** are read on demand from the packages through mmap, with an LRU of decoded resources; the index never copies them.
- **Project layer**: each open project's index, `.plumb/project.sqlite`, with the user index's schema, rebuilt from the whole project on every change and attached beside the other two ([editor-design.md](editor-design.md#plumb-db-the-project-layer)).
- **Entities** are computed from the effective view on demand and cached until an invalidation names one of their resources.
- Paging and limits on the server for every list; the corpus has hundreds of thousands of trees.

### Files and views stay in sync

- **VFS**: files under the project folder from disk (watched), plus unsaved buffers of documents open in VS Code (from LSP `didOpen`/`didChange`). Queries read through it, so hovering an unsaved edit already uses the new code.
- **Invalidation events**: when a file changes, the daemon reparses it, works out which entities changed and pushes their URIs over the websocket. The UI refetches what it shows (TanStack Query keys are URIs). Agents' edits appear in open views this way, with no extra protocol.
- **Edits from forms** are operations (`set objd.price = 120`, `rename string 3`, `add interaction`), not documents. The daemon turns them into minimal text edits: `toml_edit` for TOML forms, so comments and layout survive; the `.sasm` formatter for the edited block only. If VS Code has the file open with unsaved changes, the edit goes through LSP `workspace/applyEdit` instead of the disk, so nothing is overwritten.
- **Transactions**: an operation that touches several files (clone, ID allocation, a rename across trees) is applied as one transaction, shown first as a diff preview when it touches more than the open entity, and undone as one step. The daemon's undo journal records each file's content before and after and refuses to undo over later changes; in a project that is a git repository, git is the long-term history.
- **Parse errors** keep the file's last good parse in the effective view and show diagnostics in every client.

### Entities

People work with entities; resources and files are how they are stored. An entity is a typed view over a set of resources, defined once in the backend so every client gets the same model: the web UI renders it as a page with forms, MCP and the CLI as a text summary with links to its parts, the LSP as hover and symbols.

- An entity's parts are resolved through the effective view, and each part keeps its key URI and file path, so any part opens as a file or in VS Code.
- An entity view shows its parts, its override stack (per part: which package each comes from) and its cross-references.
- Edits from an entity view are operations on the entity (`set price`, `add interaction`, `rename`), which the edit layer turns into edits of the files behind it ([below](#files-and-views-stay-in-sync)). An entity in the game is read-only; editing it offers *Edit this*, an override or clone into a project ([editor-design.md](editor-design.md#entry-points)).
- An entity can span groups and packages: an object's code is in its group, its model and textures in other packages.

Entity types, roughly in the order they are needed:

- **Object**: a group with OBJDs; tiles, catalog entry (CTSS, price, sort flags), interactions, private trees, constants, strings, colour options, model.
- **Library**: a semi-global or the global group, with the objects that use it (GLOBs naming it).
- **Tree**: a BHAV with its names (TPRP), its owners (which objects run it and with which tree tables), callers and callees.
- **Interaction**: a TTAB entry with its menu string, guard and action trees, flags and motive advertisements.
- **Constant table** and **string table**, with every reader.
- **Colour option** (MMAT → material → textures) and **model** (resource chain to geometry).
- **Floor and wall pattern**: a block of a pack's `floorPatterns.txt` or `wallPatterns.txt`, or an XOBJ property set (catalog bundles and mods), through its material to the base texture; a floor's TXMT gives the scale. A script pattern and an XOBJ naming the same material are one pattern. Build mode's catalog lists them under Floors and Walls as swatches of the raw texture, a floor as a two-tile patch repeating at its scale.
- **Career**: its object, levels, pay, hours, requirements and chance cards, gathered from the BCONs and string tables that hold them.
- **Outfit and CAS part**: property sets, meshes and textures per age and gender.
- **Neighbourhood and save data**, read-only: Sims, families, lots and relationships, and the running stacks a lot save stores (for seeding the debugger).
- **Raw resource** for everything without a richer type.

Careers, outfits and save data each need format research before they get views.

## Clients

### Web UI

- **Shell**: fixed regions with resizable splitters, as in VS Code (mockup 02); tabs in the editor area drag to split it, and panel tabs move between the bottom panel and the inspector. Left: the sidebar views of [Browsing](#browsing), search and bookmarks. Centre: tabs of entity views. Right: inspector (properties, override stack, annotations). Bottom: cross-references, problems, build output, agent activity (tools called and files touched by connected agents).
- **Navigation** in the style of IDA and Binary Ninja: go to anything (`Ctrl+P` over names, hex instances, GUIDs and string text), back and forward history, bookmarks, cross-references of whatever is under the cursor, a command palette for every action.
- **Building blocks**: React + Vite + TypeScript, TanStack Query for server state, Zustand for client state (layout, tabs, selection, navigation history), TanStack Virtual and Table for long lists, Base UI for popovers, menus, dialogs and form fields, cmdk for go to anything, react-resizable-panels for the splitters and the editor area's tabsets, three.js for models. Code views are Plumb's own: virtualized lines of tokens from the backend, read-only, so the decorations the tree view needs (jump arrows, inline values, comment rows) are plain components. Graphs are laid out by ELK in a worker and drawn as SVG. API types are defined in Rust and generated for TypeScript. Conventions are in [web/README.md](../web/README.md).

#### Browsing

Game data is seen three ways, and each has its own sidebar view and lists:

| Axis | Levels | Examples |
|---|---|---|
| **Source**: where it comes from | origin, source, file | Maxis › Seasons › `objects.package`; Downloads › Hacks › `foo.package`; the project |
| **Content**: what it means to the game | kind, entity | objects, libraries, floor and wall patterns, careers |
| **Resources**: how it is stored | type, key | BHAV, OBJD, TXTR |

Saves are a fourth world beside them: neighbourhoods with their lots, families and sims, the neighbourhood templates in the install, and sims saved from Create a Sim, none of them part of a source.

- **Entities use resources**; they don't own them, since objects share textures, libraries and strings. An entity page lists the resources it uses, a resource page the entities using it (from the reference index), and both show each resource's source.
- **A mod is a package.** People group packages into folders by mod and by theme alike, so nothing tells which packages ship together; a mod and its package are one source page. Its tabs: Overview (the entities it adds and changes), Resources (the Resources table for this source), Conflicts (what it overrides, who it collides with, its lints) and, for a folder or a known mod of several packages in the game folder, Files. A Maxis pack has the same page with Changes (its pack history) in place of Conflicts.
- **Catalog is how the player sees things, Objects what they are.** Catalog groups Buy and Build mode as the game does, floors, walls and modular stairs included; Objects lists every object, those outside the catalog too.
- **Filters show where they apply.** Content and Resources lists carry the same Source filter in their toolbar (everything, Maxis, mods, one pack or mod; `source=` in the route), and a source's page shows those lists with the source fixed.

**Your game** is the workspace (the title bar's picker, which becomes the project picker), and its page the overview every view links back to: the install, the index, the packs, each opening its source page, and the places to start. With a project open it describes the project.

Sidebar views, one activity bar icon each:

1. **Content**: Catalog (Buy mode, Build mode), Objects (all, not in the catalog) and the semi-global libraries. Further kinds join as they get pages; what a kind such as Code offers over a list of its resources is decided per kind.
2. **Resources**: All resources, then families (Code, Tuning, Strings, Objects, Models, Textures, Other), each expanding to its types with counts; every row opens the Resources table.
3. **Sources**: Maxis (base game and each pack), Mods (all mods, conflicts, the mods in the game folder, then the Downloads folders as the user sorted them, each opening the mod list filtered to it), the game data in the user folder (collections, pet breeds and coats, listing the packages that aren't as shipped) and the project. A toggle shows files instead: every package by folder.
4. **Saves**: neighbourhoods, templates, saved sims.
5. **Docs**: the language reference, guides, formats and the game's Lua API.

**The Resources table** lists the winning copy of every key. Columns: Type (when more than one is shown), Group (with its object or library name), Instance, Name, Source (the pack for Maxis content, the mod for user content, linked), and size. Filtering, sorting and paging run in the daemon, and the filters are the route (`/resources?type=&group=&source=&q=`), so any list is a link: the type and group in a resource's location bar and inspector open the table of that type or group. Picking one type drops the Type column and adds that type's columns and filters, read from per-type fields the index stores per content: a BHAV's args, locals, nodes and callers, an OBJD's catalog name, price and kind, a string table's entries and first string, a texture's format, size and mips. The text filter takes names, keys and GUIDs, as go to anything does: a GUID lists the object's OBJD first, then the resources and entities that refer to it. A package page's resource list is this table with the package fixed.

Views, in the order they are built:

1. **Game browser and object view**: objects by catalog category and pack, libraries, globals, string tables, raw resources by type; the object view shows the object as one page (catalog entry, tiles, interactions, code, strings) with links to its parts. The browser also has a *files* mode showing the virtual source tree. Any category, at any level, opens as a list of every object under it (Buy mode lists every buyable object); the tree's chevron only expands, and the list's breadcrumb widens it to a parent category, keeping the filter and sort. The list is a table or grid whose columns are Name, Category (when the list spans several categories), Price, Pack and Library, plus every needs and skill rating that is nonzero for some object in the list, in the catalog's order; a Columns menu pins or hides columns per category.
2. **Resource inspector**: the text form (`/api/read`), decoded fields and hex (`/api/bytes`, the decompressed contents) of any resource or any of its copies, with its override stack.
3. **Tree view** (mockup 05): a Maxis tree opens as Assembly (the `.sasm` text), Decompiled (Sima, read-only), Graph or Calls, and a split shows two of them with one shared selection; a decompiled line selects every node it came from. A tree written in Sima opens as its source file, read-only here and edited in an external editor, with the other views built from it. Assembly draws jumps as arrows in the margin, dimming all but the selected node's, and shows constants' values inline. Graph shows blocks (runs of nodes with one way in and one way out) laid out by ELK, true exits left of false, with one input port per block so a loop's back edges merge into one line. Names are links: clicking one highlights it in every view and lists its references, hovering a call, constant or object peeks at it, and double-clicking a call opens it.
4. **Cross-references and call graph**: callers and callees as an expandable tree and as a graph with a depth limit, callers to the left; calls by name (Run Tree by Name) are drawn apart from static calls.
5. **Search**: string full-text search; name search; instruction search by primitive and operand fields (every field the primitive descriptors decode is searchable: "every Expression that writes stack object attribute 3", "every read of BCON 0x1086 entry 2"); later, patterns written as `.sasm` with holes.
6. **Data forms**: OBJD, catalog strings, string tables (one column per language), TTAB, BCON, each writing its TOML file.
7. **Workshop flows**: extract and clone as dialogs over `plumb extract` and `plumb clone`, with the resulting files previewed before they are written. Cloning, with shallow clones, forking and the clone wizard: [object-cloning.md](object-cloning.md).
8. **Diffs**: a project resource against the game's (what an override changes), one pack's version of a tree against the previous pack's (how Maxis changed it across expansion packs), mod against mod. All of them are diffs of text forms.
9. **Previews**: catalog thumbnails and the 3D model viewer.
10. **Overrides and conflicts** across Downloads (mockup 2): conflicts grouped by the mods involved, with patches told apart from accidents ([mod-conflicts.md](mod-conflicts.md)).
11. **Annotations** on decompiled Maxis code (mockup 3), stored in the annotation sidecars.
12. **Debugger**: threads, stack, params, locals, temps, the stack object and object data, breakpoints and stepping, over the interpreter or the running game ([debugger.md](debugger.md)).

### VS Code extension

The split with PlumbEd, decompiled documents, the LSP and debugging are in [vscode-design.md](vscode-design.md).

- **Languages**: `.sasm` now, `.sima` later: TextMate grammars plus the LSP from the daemon. Diagnostics from the assembler, hover (primitive documentation, decoded operands, constant values, string text), completion (primitives, fields, tree and constant names), go to definition and find references across project and game, rename (labels; locals and params through TPRP), document symbols, code lenses ("12 callers · overrides Maxis 0x2042").
- **Game documents**: a read-only `FileSystemProvider` serves `plumb-game:` paths from the daemon, so following a call from a mod into Maxis code works like opening any file, and nothing is written to disk.
- **Game view**: a tree view in the Explorer sidebar, below the workspace's files, lists the virtual game tree, loading folders as they are expanded. *View in VS Code* from the web UI reveals an entity's folder there and opens its main file. The workspace itself is never changed; an explicit *Add to workspace* command adds a game folder as a workspace folder for people who want it in the file explorer. VS Code's file and text search don't cover `plumb-game:` (their provider APIs are proposed, not public), so search goes through the language server's workspace symbols and Plumb's own search commands.
- **TOML forms**: JSON schemas generated from the Rust form definitions give completion and validation in any TOML extension that reads schemas.
- **Bridges to the web UI**: *Reveal in IDE* (the daemon tells the open web UI to navigate) and *Open in VS Code* from the web UI (`vscode://file/…`). Graph views open in VS Code webviews by embedding the daemon's own view pages.
- **Debugging** through DAP over the interpreter or the running game, the same session the web UI's debugger shows.
- **Commands**: extract, clone, build, deploy, switch workspace.

### MCP and CLI

- **Read tools**: search (key URIs, GUIDs, names by substring, US English strings by words), read (a key URI → its text form, written with names from its group, its semi-global library and the global group), references (both directions), override stack, pack history, resolve (an object, tree, library or other resource → its summary), callers and callees as a tree to a depth, the catalog (categories with counts) and a category's objects, the mods in the game folder, and the game's Lua engine API now; diff and lint over the corpus to come.
- **Write tools** for operations, not files: override, edit, clone, undo, annotate, build, and deploy where the machine's agent setting allows it ([editor-design.md](editor-design.md#guard-rails)). Agents edit project files with their own file tools; the daemon picks the changes up like any other edit.
- **Shared session**: `reveal` opens a view in the person's web UI; `selection` returns what the person is looking at. An agent can say "look at this tree" and show it.
- Results are text forms and key URIs, paged, with size limits per call.
- A read-only SQL tool over the index for open-ended bug hunting, with the schema documented.
- Every MCP read tool has a `plumb resource` subcommand of the same name with the same output, for agents without MCP ([cli-design.md](cli-design.md)).

## Mod projects

The editor design is in [editor-design.md](editor-design.md). A project has two manifests with different jobs: `mod.toml` describes the mod (name, version, authors, dependencies, deployment), and each source tree's `package.toml` says how one `.package` is generated from its files.

```
juggling-balls/
├── mod.toml
├── package/        # the source tree: package.toml, objects/, semiglobals/, …
├── .plumb/           # daemon state, gitignored
└── build/          # built packages, gitignored
```

```toml
name = "Juggling Balls"
id = "juggling-balls"
version = "1.0.0"
authors = ["…"]

[[package]]
tree = "package"                 # the source tree
output = "JugglingBalls.package"

[dependencies]
packs = ["seasons"]              # beyond the base game

[[dependencies.mod]]
id = "juggling-base"
name = "Juggling Base"
version = "1.2"
content = "4f1c9a…"              # package content digest: the resources, not the file

[deploy]
folder = "Juggling Balls"        # Downloads/<folder>/
```

- A folder that holds only a `package.toml` opens as a project too, named after the folder.
- `plumb build` builds into `build/`; deploy brings that build up to date and copies the package into `Downloads/<folder>/` with a marker file naming the project ([layers](#workspace-and-layers)), and only ever replaces a folder holding its own marker. Each deploy records the files it copied, with their hashes, in `.plumb/`; the next deploy removes the previous files it no longer writes (after a rename of the package or the folder, or an edit of `mod.toml` anywhere) if their hashes still match, and an emptied folder. Renaming the package or the deploy folder in the UI is an explicit action that redeploys. *Deploy on save*, an application setting (in Settings and the status bar's deploy menu), rebuilds and redeploys after every saved change, since a build takes a fraction of a second. The game reads packages when it starts, so a running game sees the change after a restart.
- The ID allocator and `.meta` sidecars ([toolchain plan](toolchain-plan.md#key-design-decisions)) work per project, consulting the game and user-content indexes for taken IDs and GUIDs.
### Dependencies

The toolchain targets the fully patched game ([toolchain plan](toolchain-plan.md#target-editions)): engine features are always available, and content beyond the base game is used only through a dependency.

- **Packs**: expansion and stuff packs by name. The base game is always included.
- **Mods**: identified by content, since people rename and move package files. `content` is the package content digest, an xxh3-128 over the package's keys and the content hashes of their decompressed resources, in key order, without the compression directory, so a renamed, moved or recompressed copy still matches. `name` and `version` are for people. The daemon finds the package anywhere in the user folder by its content hash.
- A dependency's resources are never built into the project's package, and `omit_unchanged` compares against them as well as the game, so a mod for a mod contains only what it changes.
- **Missing mod**: an error on the project, with the steps to fix it:
  - *Install into Downloads…* copies a chosen package there, so the editor and the game both load it.
  - *Locate a copy…* points the editor at a package elsewhere, without copying it; the path is machine-specific and kept in `.plumb/`, not `mod.toml`. The game still doesn't load it, so the error becomes a warning ("Located, not installed in the game") until the package is in the user folder.
  - *Remove dependency* edits `mod.toml`.
- **Different version**: a package with the same name and different content is a warning, with a summary of what differs and *Use this version*, which updates the hash.
- **Content outside the dependencies**: anything the project references or overrides that resolves only through a pack or mod it doesn't depend on is an error, with *Add dependency* as the fix. Removing a dependency turns every use of it into such an error; nothing is hidden.

### Multi-package projects

They are out of the initial scope but shape the manifests: mods ship variants per expansion pack, or packages that differ from each other in one or two tuning values. That suggests variants sharing one source tree with per-variant overrides, rather than copies, and is designed later. `mod.toml` keeps project settings out of `package.toml` so that step adds to the format without moving keys.

## Annotations

Annotations of Maxis code belong to the language track ([sima-design.md](sima-design.md#primitives-and-the-standard-library)): their format, keys and staleness rules are designed there, with the decompiler that consumes them. The IDE shows them in code views and writes them from the inspector's Annotations section, a line's comment button and the MCP `annotate` tool. Annotations are for decompiled Maxis code only: names for locals and parameters, and comments on nodes. A comment belongs to a node, so it also shows in the assembly and survives changes to the decompiler's output; the assembly keeps index names like `local[2]`. Sima source has no annotations, since its author edits the file. Names for nodes and jump labels come later. The early read-only IDE and MCP (steps 2–3 below) are also the research tools for writing them: browsing trees, following cross-references and searching the corpus is most of the work of naming what a tree does.

## Previews

Findings and the proposed design are in [r5-previews.md](research/r5-previews.md).

- **3D**: the daemon resolves an object's model chain (OBJD → STR# 0x85 → CRES → SHPE → GMND → GMDC, materials TXMT → TXTR, colour options MMAT) and serves it as `.glb` with each material's TXMT properties as extras; textures are separate, content-hashed URLs. The browser draws it with three.js (`WebGPURenderer`, falling back to WebGL2) and one TSL shader that implements the game's StandardMaterial, lit like a lot at noon. The viewer shows the object on the tile grid, toggles mesh groups and drop shadows, and switches colour options. Viewing only; mesh and texture editing are out of scope.
- **2D**: object thumbnails are rendered by the same viewer with the game's thumbnail light rig and camera angle, and cached in the user index; the seed thumbnails in each pack's `TSData/Res/UserData/Thumbnails/` serve Maxis content at once and are the fidelity test. Floor and wall thumbnails are the texture itself, as in game.

## Crates and repository layout

- `plumb-source`: source trees as a library (unpack, build, per-file parse with diagnostics, text forms, form edits), moved out of `plumb-cli`.
- `plumb-db`: layers, the indexer, the effective view, names, cross-references, search.
- `plumb-project`: project and `mod.toml`, the project index, VFS, watcher, journal and undo, write policy, build orchestration, deploy and rebase.
- `plumb-api`: request and response types, the generated TypeScript types and JSON schemas.
- `plumb-server`: HTTP and websocket (axum), MCP, LSP, DAP, the frontend embedded in release builds.
- `web/`: the web UI. `editors/vscode/`: the extension.

## Order of work

The IDE track runs alongside the source-tree and language work and takes over milestones 3, 7 and 8 of the toolchain plan.

1. **Shell.** The daemon with discovery, token and websocket events; the stdio proxies; the frontend (Vite in development, embedded in release builds) with the docked shell, go to anything, URI routing and generated API types. Shows the install's packs and a package's resource list.
2. **Game index and read-only browser.** Load order, override stacks, names, virtual game paths with text forms; game browser, object view, resource inspector, tree view with `.sasm` and links.
3. **Cross-references, search and MCP.** Call, constant, string and GUID edges; search; call graph and graph view; MCP read tools and `reveal`. Agents can hunt bugs from here on.
4. **Project layer** ([editor-design.md](editor-design.md#phases)). `mod.toml`, watcher and VFS, project workspaces and dependencies, diff against the game, data forms writing TOML, extract and clone in the UI, build and deploy, MCP write tools.
5. **VS Code extension.** `.sasm` grammar and LSP, `plumb-game:` documents, reveal, TOML schemas.
6. **Previews** (after R5).
7. **Downloads and conflicts**: override report, conflict detail, mod-against-mod diffs.
8. **Following the language track**: decompiled views and annotations when the decompiler lands; Sima in the LSP; the debugger with DAP when the interpreter lands; the merged-mod builder.

## What the IDE needs from the source-tree work

- Source-tree code in a library crate the daemon can call, not only in `plumb-cli`.
- Per-file parsing: one file → its resources, with diagnostics that carry line and column.
- Per-resource writing: one resource → its file name and text, as unpack writes it, for the virtual game tree.
- Folder naming that is deterministic over the whole effective game.
- Field-level edits of TOML forms that keep comments and layout.

## Later

- A desktop wrapper (Tauri) around the same frontend.
- Multi-package projects and variants ([Mod projects](#mod-projects)).
- **Lints beyond the project**: checks over the game and over save files, not only over the mod being built (Maxis bugs, broken references, save-file corruption). Problems then come from several sources (the project, the game, a save) and need grouping by source. A fix to the game produces a fix mod in a project; a fix to a save edits it, after a backup.
- **Wizards** for multi-step tasks: object cloning, career creation, save-file cleanup.

## Open questions

- Trees and other resources written in Sima. The views follow the tree view above. One `.sima` module compiles to several resources, so Changes lists resources and links each to its file and function. Diffs come two ways: Sima source against the decompiled copy it replaces (readable), and compiled assembly against that copy (exact). *Convert to Sima* decompiles a `.sasm` file, keeping behaviour, not bytes, so the unchanged-files lint needs a behavioural comparison through the interpreter for converted but otherwise untouched trees.
- Project files identical to the game (like "identical to master" records in Bethesda modding): the build leaves them out, but a lint should say which are safe to remove (extracted and never edited) and which were edited back to the game's values, and catch a file that stops matching when a pack's copy differs from the one it was extracted from.
- Objects outside the buyable catalog (fire, roaches, plates and food, NPC cars, controllers, tokens, channels): how the browser groups them, and which columns their lists show, since they have no price or ratings.

- Deferred: packages inside the user-data `Neighborhoods` folder do load in game ([r3-resource-loading.md](research/r3-resource-loading.md#scanning-a-folder)); whether any of them carry overrides that code views should show. Until then they are save data only.
