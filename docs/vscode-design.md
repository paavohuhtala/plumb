# VS Code, the language server and PlumbEd

This doc covers how work splits between PlumbEd and VS Code, how decompiled game code shows in VS Code, how both apps debug the interpreter and the live game, and the language server for mod sources. It fills in the VS Code and LSP parts of [ide-design.md](ide-design.md#vs-code-extension). It builds on [tree-source-design.md](tree-source-design.md) (the `source` operation, tokens, node maps, annotations), [debugger.md](debugger.md) (plumb-debugger) and [sima-design.md](sima-design.md#interpreter) (the interpreter).

## The split

PlumbEd is the workstation for the game and for structured data. VS Code is the text editor, and the place where mod code is debugged. Neither computes anything the other needs: both render what the daemon returns, so a line, a node and a token mean the same in both.

- **PlumbEd** owns everything that is not free text: entity pages, forms, override stacks and diffs, graphs, previews, conflict reports. It also owns reading and annotating decompiled code, through the views it already has: split Sima and assembly, the graph, node selection, the owner menu and the inspector.
- **VS Code** owns every text file a person types into: Sima, `.sasm`, the TOML forms, Lua. It shows game code as read-only documents, so following a call from mod code into Maxis code, and stepping into it, works like any other language.
- **Debugging** is one session in the daemon. VS Code reaches it over DAP, and PlumbEd's Debugger panel over HTTP and the websocket. Either app can drive it, and both show the same stop.

| Capability | Home | Why |
|---|---|---|
| Browse the game (catalog, objects, libraries, packages) | PlumbEd | Entity pages, thumbnails, tables. VS Code gets a quick pick over game names that opens code, not a second browser |
| Read decompiled code | Both; PlumbEd for study | PlumbEd has the split views, the graph and node selection. VS Code needs the text to follow calls and to show stack frames |
| Annotate | PlumbEd; VS Code by command later | The inline editors, the inspector and the graph's `;` are in PlumbEd. VS Code can't rename in a read-only editor (below), so it gets keyboard commands that post the same `annotate` operation |
| Edit mod source (Sima, `.sasm`, TOML, Lua) | VS Code | All unstructured text editing is in VS Code. PlumbEd shows project code read-only, with *Open in VS Code* at the selected node |
| Edit data through forms | PlumbEd | Forms write the TOML files through the daemon; an open VS Code buffer gets the edit through `workspace/applyEdit` ([ide-design.md](ide-design.md#files-and-views-stay-in-sync)) |
| Build | Both | One daemon operation: a VS Code task and status bar item, PlumbEd's status bar |
| Deploy | Both | The same operation and the same deploy-on-save setting |
| Diff and conflicts | PlumbEd; VS Code for one file | Field diffs, pack history and mod-against-mod are PlumbEd views. VS Code adds *Compare with game copy*, which opens its own diff editor between a project file and its `plumb-game:` document |
| Debug in the interpreter | Both, one session | Stepping through mod code happens in VS Code. World state, object data and execution history are in PlumbEd |
| Debug live | Both, one session | The same model, backed by plumb-debugger. A VM error is investigated in PlumbEd, which needs no editor running |
| Search | PlumbEd; VS Code for names | Go to anything, string and instruction search are PlumbEd's. VS Code gets workspace symbols over game and project names |
| References | Both | PlumbEd's References panel. VS Code gets find references and call hierarchy, from the same index queries |
| Graphs | PlumbEd | Control flow and call graphs. VS Code links to them |
| Previews | PlumbEd | Models and thumbnails |
| Lua | VS Code | LuaLS with `plumb lua stubs`. PlumbEd keeps the engine API browser |

## Decompiled code in VS Code

### What PlumbEd's tree view does

The tree view (`web/src/views/tree/`) renders the daemon's `Source` (text, tokens with targets, node map, diagnostics, annotations) and the graph's blocks:

- **Node selection.** A click on a line selects every node on it. A node can span several ranges (a copied tail), and all of them light up. The selection is shared by the split's other view (Sima beside assembly, or the graph), the inspector's node detail and the status bar. The arrow keys step between lines that have nodes, and Escape clears the selection.
- **Targets.** A click on a name highlights every occurrence. A double click opens the name's target, or jumps to its node for a label. Enter opens the line's call, and X lists references.
- **Peek.** Hovering a call shows a card with the tree's name, scope, parameters and node count.
- **Annotations.** `;` comments on the selected node, N renames and Y retypes the variable last clicked, `+` in the gutter comments on a line's first node, and a double click edits a comment. All of these edit inline under the line; the inspector has the same fields.
- **Owner and copy.** The owner menu re-reads a shared tree for another object, or for all users. A copy from the override stack or pack history shows with a notice and the way back.
- **Graph.** Blocks laid out by ELK, true exits left of false, sharing the selection. Space toggles between graph and assembly.
- **Problems.** The decompiler's diagnostics. A row selects its nodes.

### Options

**(a) Read-only documents and LSP features.** The extension serves game code as read-only documents on the `plumb-game:` scheme. The LSP gives them what PlumbEd draws from the same `Source`:

| LSP feature | From |
|---|---|
| Semantic tokens | token kinds (`call`, `primitive`, `constant`, `label`, …) as token types |
| Hover | the target: a tree's peek facts, a constant's value and label, a primitive's documentation, a variable's annotation |
| Go to definition | a token's target, through the target's document |
| References, call hierarchy | the index's references, callers and callees |
| Document highlight | every range of the node under the cursor, plus a name's other occurrences: the node map's multi-range selection |
| Document links | key URIs in comments and strings |
| Inlay hints | constant values and parameter names at calls |
| CodeLens, on the tree's first line | *N callers*, *Read for: All users*, *Assembly*, *Open in PlumbEd* |
| Diagnostics | decompiler diagnostics, info as Hint so they stay out of the Problems panel, warnings as Information |
| Workspace symbols | game tree, object and constant names |

- **Survives:** the shared node selection (as highlights, and synced to PlumbEd), targets, peek (as a hover, plus VS Code's own Peek Definition, which shows the callee's code inline), owner and copy switching (as URI query parameters behind a quick pick), Sima and assembly side by side (two documents, with *Assembly* revealing the same nodes). Reading annotations survives, since they are in the text.
- **Lost:** the graph, the inspector's node detail, and inline annotation editing. VS Code disables rename in read-only editors. Annotation edits become commands bound to N, `;` and Y in `plumb-game:` editors, where letters type nothing, and they prompt with an input box. Later, the Comments API (the inline threads VS Code's PR review tools use on read-only documents) can carry node comments.
- **Debugging:** full. The documents are real text documents, so breakpoints, the current-line marker, hover evaluation and Peek work as in any language.
- **Cost:** a `FileSystemProvider` of about 200 lines in the extension, and LSP handlers in the daemon over data `source` already returns.

**(b) A custom editor or webview that embeds the tree view.** A `CustomReadonlyEditorProvider` for `plumb-game:` documents, or a webview panel, that loads PlumbEd's tree page from the daemon in an iframe.

- **Survives:** everything PlumbEd's view does, since it is the same component.
- **Lost:** everything VS Code does with text. A custom editor gets no breakpoints, no current-line marker, no Peek, no find, no LSP. A stack frame opens its source in the default editor for the URI, so the editor must stay an option behind *Reopen With*, or debugging breaks. The webview is a second copy of the app: it has its own tabs, selection and history, and is neither PlumbEd's state nor VS Code's. It also brings keybinding clashes (webviews take keys first), a Pearl theme inside a VS Code theme, and an embed mode in the web app to maintain and test.
- **Cost:** an embed route in `web/` and about 150 lines of webview host. More lasting is that every tree view change has to be checked in two hosts.

**(c) Deep links only.** VS Code shows no game code. *Open in PlumbEd* from a mod's call, and *Open in VS Code* from PlumbEd for project files.

- **Survives:** everything, in PlumbEd.
- **Lost:** go to definition into game code, and every Maxis frame in a VS Code debug session. DAP can still ship a frame's text through `sourceReference`, but that document exists only while paused, takes no breakpoint before the session starts, and gets no LSP features.
- **Cost:** a URI handler and two commands.

**(d) Hybrid.** (a) for text, and (c)'s links in both directions with node selection carried along. The graph and annotation work stay in PlumbEd, one click away. (b) is kept only as a possible later graph panel, if following along in PlumbEd turns out not to be enough.

| PlumbEd feature | (a) documents + LSP | (b) embedded view | (c) links | (d) hybrid |
|---|---|---|---|---|
| Node map, multi-range selection | highlights, synced | yes, not synced with VS Code | in PlumbEd | highlights, synced both ways |
| Graph | no | yes | in PlumbEd | in PlumbEd, following VS Code |
| Peek | hover and Peek Definition | yes | in PlumbEd | hover and Peek Definition |
| Annotation editing | commands, later comment threads | yes | in PlumbEd | in PlumbEd; commands for quick edits |
| Owner and copy switching | URI query, quick pick | yes | in PlumbEd | URI query, quick pick |
| Breakpoints, stepping into game code | yes | no | no | yes |
| Go to definition from mod code | yes | opens the panel | opens PlumbEd | yes |
| Extension size | ~1,500 lines with LSP client glue | ~300 lines plus web embed mode | ~100 lines | ~1,500 lines |

**Recommendation: (d).** The VS Code document is a navigation target and a debugging surface, not a second reading workstation. Its features come from the daemon's existing `Source`, so it costs little beyond what go to definition needs anyway, and PlumbEd's investment stays where it pays off. (b) duplicates the app without gaining the one thing VS Code is needed for.

### Documents

- **URIs.** Documents use the virtual paths of [ide-design.md](ide-design.md#addresses), with the extension that sets the language, and the owner and copy in the query: `plumb-game:/semiglobals/televisionglobals/bhav/200A channel-find-max-fun-channel.sima?owner=7F2785FB`. Key URIs (`plumb:tree/…`) stay the addresses that links, MCP and PlumbEd use. The extension resolves them to paths through the daemon. Each tree has a `.sima` and a `.sasm` document, and other resources have their TOML or text form.
- **A `FileSystemProvider`, read-only.** It is registered with `isReadonly` set to a message ("Game code is read-only. Extract it into the project to change it."), which VS Code shows when someone tries to type. It lists folders lazily, so *Add to workspace* and a Game view in the Explorer work. When the daemon reports a changed source (an annotation, an index update), it fires a change event and VS Code reloads the open document.
- **The LSP also answers `workspace/textDocumentContent`** (LSP 3.18) for `plumb-game:`, so other editors with an LSP client can open game documents without an extension. VS Code's client turns that request into a content provider for the scheme, which would clash with the file system provider, so the extension asks the server, through its initialization options, not to offer it.
- **One `Source` behind both.** The provider's text and the LSP's tokens and map come from the same cached `source` result by `version`. The LSP checks the text from `didOpen` against it and re-reads on a mismatch, so positions can't drift.

## Debugging

### One session in the daemon

A debug session lives in the daemon, behind the model [debugger.md](debugger.md#in-the-daemon-and-clients) describes: threads, frames, scopes, variables, breakpoints and stepping, with the interpreter or plumb-debugger as backend. Clients are views of it:

- **VS Code** connects over DAP, through an adapter that translates the model.
- **PlumbEd** is not a DAP client. DAP is shaped for one editor's lifetime: sequence numbers, variable references valid only while paused, one client per adapter. PlumbEd already has typed HTTP queries and websocket events. It reads the model directly, and gets more than DAP carries: execution history, object data, the object list.
- **MCP** tools read and drive the same session ("run until this tree errors and report the stack").

Commands from any client go through one queue: a step from PlumbEd moves the session VS Code shows, and every client gets the stop.

### The adapter

- **It runs in the daemon.** The session model, the source maps and the index are all there, and an adapter elsewhere would need all three over the API. The daemon serves DAP on a websocket, `/dap`. `plumb dap` pipes stdio to it, adding the token, so VS Code and other DAP clients (nvim-dap) configure a plain command.
- **The extension** registers a `DebugAdapterDescriptorFactory` that returns `plumb dap` as the executable. It writes no adapter code of its own. An inline adapter in the extension would only forward messages, and VS Code's direct socket descriptor can't send the token.

### Where frames point

- **A project tree's frame** points at the project's file: the `.sima` through the compiler's source map in `.meta`, or the `.sasm` line of the node.
- **A game tree's frame** points at its `plumb-game:` Sima document, read for the frame's owner, so the text matches the code that ran ([tree-source-design.md](tree-source-design.md#editing)). VS Code opens a frame's `source.path` as a URI when it has a scheme, so the provider serves it like any open. The DAP `Source` carries `origin: "decompiled"`.
- **A launch setting** (`gameSyntax: "sima" | "sasm"`) picks assembly instead, where one node per line makes every step visible.
- **A return** is a step of its own in the game: when a frame's node is an exit, the frame shows at the node that jumped there, with "returns true" in the frame name.

### Breakpoints: lines to nodes and back

A breakpoint is stored as (tree, node), plus a condition, a hit count, a log message and an optional owner filter. It has no syntax or owner of its own, so one set from a Sima line shows on the assembly line, the graph node and in PlumbEd. That matches annotation addresses, which leave out the owner for the same reason: node indices are the same under every owner.

- **Line to nodes.** DAP `setBreakpoints` names a document and lines. The daemon parses the URI into (tree, syntax, owner, copy), takes that document's `Source`, and binds each line to its **entry nodes**: the nodes on the line that control can reach from outside it (node 0, or a predecessor on another line). The breakpoint then fires once when the line starts, not once per node. A line with no nodes (`}`, `loop {`) moves to the next line that has one, and the reply reports the line used.
- **Column breakpoints.** `breakpointLocations` returns each node's start on a line, so VS Code's inline breakpoints pick one node of `if a && b`.
- **Copied tails.** A node printed in several places binds from any of them. When it hits, the frame shows at the copy whose predecessor matches the node that ran before it, taken from the thread's history.
- **Node to line.** A frame's (tree, node, owner) gives that owner's `Source`, and the node's range in its map. A stepping position in Sima is a statement: *step over* runs until the thread reaches a node on another line at the same or a shallower depth. With granularity `instruction` it steps one node.
- **Text that moves.** An annotation comment adds a line above its node. On a source version change, the daemon maps each breakpoint's (tree, node) to the new line and sends DAP `breakpoint` events with reason `changed` while a session is attached.
- **Breakpoints outside a session.** The set lives in the daemon, persisted per workspace in `.plumb/`, so PlumbEd's gutter and graph can set one with no session running. The extension mirrors it into VS Code's breakpoint list in both directions: `debug.onDidChangeBreakpoints` to the daemon, and daemon events to `debug.addBreakpoints`. It translates locations through the daemon. Inside a session, the adapter reports breakpoints that other clients added as `breakpoint` events with reason `new`, which VS Code adds to its list.
- **Owner variants.** A breakpoint set in the all-users document of a shared tree stops for every owner, and its dot shows in that document. A stop in another owner's variant shows the current line there, without the dot.

### PlumbEd's Debugger panel

The panel of [ide-design.md](ide-design.md#web-ui) (view 12), over the session API:

- Sessions, with start, attach, pause, continue and the steps, and *Attach VS Code*, which opens the session in VS Code through the extension.
- Threads (objects on the lot), the selected thread's stack, and scopes: Params, Locals (named by annotations and Sima variables), Temps, Me, Stack object, object data, with edits on explicit commands.
- The execution history of the stopped thread. Selecting an entry selects its node in the tree view.
- **Follow mode**, on by default while a session is stopped: the focused frame's tree opens in one reusable tab. That tab shows the current node marker in code and graph, and the path the history took drawn on the graph. This is what PlumbEd adds over VS Code during a debug session.
- Breakpoints as a list, and a gutter dot and graph marker in the tree view.

### Launch and attach

| Configuration | Backend | Starts |
|---|---|---|
| `launch`, `test: "<name>"` | interpreter | a Sima `test` block; CodeLens *Run* and *Debug* above each one |
| `launch`, `interaction: "<object>/<name>"` | interpreter | an interaction on a mocked lot seeded from the object |
| `launch`, `tree: "<key>"`, `args`, `owner` | interpreter | one tree with arguments |
| `attach`, `backend: "game"` | plumb-debugger | the running game, found through its discovery file |
| `attach`, `session: "<id>"` | either | a session started elsewhere (PlumbEd, an agent) |

PlumbEd starts the same sessions from a tree page or an interaction (*Debug in interpreter*) and from the status bar (*Attach to game*).

### DAP capabilities

- Conditional, hit-count and log breakpoints; `breakpointLocations`.
- Exception filters: *VM errors the game reports*, *All VM errors*, *Break Point nodes*. `exceptionInfo` carries the error code and message.
- `gotoTargets` for set next node; `setVariable` for params, locals and temps.
- `evaluate` for hovers: a variable or constant under the mouse is read through its token target.
- Stepping granularity.
- `stepBack` and `reverseContinue` on the interpreter, which can record every step. The live game has only its history ring.
- Custom events for the history. VS Code ignores them, and PlumbEd reads history from the session API instead.
- Later: `disassemble` and instruction breakpoints, mapping (group, instance, node) onto one 64-bit address, so VS Code's disassembly view shows the `.sasm` of any frame. VS Code parses instruction addresses as numbers, so a key string won't do.

## Mod source in VS Code

### Language server

| | `.sasm` | TOML forms | Sima |
|---|---|---|---|
| Diagnostics | assembler errors from plumb-source, with line and column; references that don't resolve | parse and field errors from plumb-source; broken keys and GUIDs | compiler errors, type and effect checks, pinned-ABI violations |
| Completion | primitives, operand fields, labels, tree and constant names | tree names, keys and GUIDs in reference fields (JSON schemas still serve plain fields to any TOML extension) | the symbol table: bindings, library declarations, locals, fields, enum variants |
| Hover | decoded operands, constant values, string text | the referenced resource's name and summary | signatures, effects (`yield`, temps written), doc comments |
| Go to definition | calls into project files, or into `plumb-game:` documents | the tree, string or object a field names | bindings go to the library `.sima` or the game tree's document |
| References, call hierarchy | across project and game | — | across project and game |
| Rename | labels; locals and params through TPRP | — | locals, params, functions within the project; a Maxis tree's name or parameter goes to its library declaration |
| Other | document symbols, CodeLens (*12 callers*, *Overrides Maxis 0x2042*) | — | formatting (`plumb fmt`), inlay hints (`await`, parameter names), CodeLens on `test` blocks, code actions (*Wrap this tree*) |

`plumb lsp` serves a source tree's problems as `plumb check` reports them, in every file, as they are typed; formatting of `.sima` files as `plumb fmt` does; and hover and go to definition for the names in `.sima` files: trees in the project or the game, with their library declarations, wrappers, interface methods, BCON entries and typed attributes. A definition goes to the tree's or BCON's file in the project, or else to its library declaration. In the library's own `.sima` files it serves their problems as the daemon resolves them, hover and go to definition for the types, enums, variants, tables and trees they declare, and formatting of their layout (indentation by brackets, blank lines).

The plumb LSP attaches to TOML files only inside source trees, alongside whatever TOML extension the person uses. VS Code merges both servers' results.

Lua stays with LuaLS. The extension points LuaLS's library setting at the stubs `plumb lua stubs` writes.

### Build and deploy

- A task provider with *Build* and *Deploy*. Both call the daemon, and errors arrive as LSP diagnostics, so no problem matcher is needed.
- A status bar item: whether the deployed build matches the files, and the deploy-on-save toggle, as in PlumbEd's status bar.
- *Extract into project*, a code action on a `plumb-game:` document, runs the same extract operation PlumbEd's dialog does, and opens the new file.

## Keeping the apps in step

### Events

The daemon's websocket carries shared state. The extension connects to it like PlumbEd does. Every event has the `origin` client ID from `hello`, so a client ignores its own echo.

| Event | Sent when | Receiver does |
|---|---|---|
| `selection { uri, nodes, target }` | a selection changes in a code view or a `plumb-game:` editor (debounced) | selects the nodes in an open view of that tree, and opens nothing |
| `reveal { uri, nodes, app }` | *Open in PlumbEd*, *Open in VS Code*, MCP `reveal` | the named app opens the view and selects the nodes |
| `source_changed { uri }` | an annotation or index update changes a source | refetches; the provider fires a file change |
| `debug_session`, `debug_stopped`, `debug_focus { session, thread, frame }` | session state, a stop, a frame focused | the Debugger panel and follow mode update |
| `breakpoints { added, removed }` | the shared set changes | the gutter, graph and VS Code's list update |

### Focus rules

- **Only an explicit action crosses apps.** Selections, focused frames and stops update the other app's state quietly. They change an open view or follow mode's one tab, and never open new tabs or raise a window.
- **Raising a window** is done by the OS. *Open in VS Code* from PlumbEd follows a `vscode://<extension id>/open?uri=…` link, which the OS hands to VS Code and brings it forward. *Open in PlumbEd* from VS Code sends `reveal` when a PlumbEd client is connected, and opens a browser tab with `env.openExternal` only when none is. A browser tab can't bring itself forward.
- **Frame focus syncs from VS Code to PlumbEd only.** The extension reads `debug.activeStackItem` and its change event, but VS Code has no API to focus a frame. A frame picked in PlumbEd therefore opens its location in a VS Code editor without moving VS Code's call stack.
- **VS Code raises itself on a break** (`debug.focusWindowOnBreak`, on by default). So the extension attaches to sessions it didn't start only on *Attach VS Code*, and a session run from PlumbEd doesn't pull VS Code forward on every stop.

### Workflows

**Following a call into Maxis code.**
1. In `juggle.sima`, F12 on `standard_entry()` opens its `plumb-game:` Sima document in a preview tab. A hover on a constant shows its value, and Alt+F12 on a callee peeks at it inline.
2. The cursor on a line highlights the line's nodes, and PlumbEd, if that tree is open, selects them too.
3. *Open in PlumbEd* (CodeLens) opens the tree page there with the same nodes selected. The person reads the graph and names a variable with N.
4. The daemon sends `source_changed`, and the VS Code document reloads with the new name.

**Debugging a mod interaction in the interpreter.**
1. CodeLens *Debug* over `test juggle_drops_balls` starts a `launch`. The daemon creates the session, and PlumbEd's status bar shows it live.
2. The person sets a breakpoint on line 40. The daemon binds it to the line's entry node, and the session stops there.
3. F11 into `standard_entry()` opens its `plumb-game:` document with the current line. PlumbEd's follow tab shows the same tree with the node marked and the path drawn on the graph.
4. In PlumbEd's Debugger panel the person reads the stack object's object data and the history. They pick an older frame, and VS Code shows its line.
5. The person fixes the mod in VS Code, and *Debug* again.

**An error in the running game.**
1. The game runs with plumb-debugger and PlumbEd is attached. A VM error stops the session first-chance.
2. PlumbEd shows the stop: the stack, values and the last few hundred nodes of the thread, each a link into the tree view. No editor is involved.
3. The bug is in a Maxis tree. *Extract into project* writes it as a project file, and *Open in VS Code* opens it at the faulting node.
4. The person edits and saves. The daemon reparses, PlumbEd's view of the tree switches to the project's copy, and *Deploy* writes the package. The game needs a restart to read it.

**Overriding a tree from PlumbEd.**
1. On a game tree's page, *Extract into project*, then *Open in VS Code*, which opens the real file in VS Code.
2. With each save, PlumbEd's open view of the tree (code and graph) updates from the file, and diagnostics show in VS Code's Problems.
3. *Compare with game copy* in VS Code opens the file against its `plumb-game:` document in VS Code's diff editor. PlumbEd's Overrides view shows the field diff.

## Architecture

### Where the LSP runs

**Inside the daemon**, which holds the index, the project layer and the VFS of unsaved buffers that every client's queries read ([ide-design.md](ide-design.md#files-and-views-stay-in-sync)). An LSP in its own process would duplicate that state, or call the daemon for every request and still need to push buffers into it.

- **Transport.** LSP is a two-way stream: diagnostics, `applyEdit` and refreshes come from the server. MCP's one-POST-per-request transport doesn't fit, so the daemon serves LSP and DAP on websockets (`/lsp`, `/dap`, with the token as on `/api/events`). `plumb lsp` and `plumb dap` pipe stdio to them. Editors configure the commands, as [cli-design.md](cli-design.md) keeps them at the top level.
- **Restarts.** LSP state (open documents, capabilities) doesn't survive a daemon restart. The proxy exits when its socket closes, and VS Code's language client restarts the server, which replays `didOpen` for open documents. This differs from the MCP proxy, which reconnects in place because MCP has no session state.
- **Crates.** `tower-lsp-server`, the maintained fork of `tower-lsp`, fits the daemon's tokio and axum. Each connection becomes one LSP session over the shared workspace. DAP has no maintained Rust crate, so the adapter defines the types for the messages it uses, generated from the DAP JSON schema.

### The extension

`editors/vscode/`, TypeScript bundled with esbuild, built with pnpm like `web/`. Its API types come from `web/src/api` (generated by `cargo test -p plumb-api`) through a path alias. Its only runtime dependency is `vscode-languageclient`. `pnpm check` typechecks, lints and tests it (the grammars are tested through `vscode-textmate`), and `pnpm package` builds `plumb.vsix`.

| Part | Size |
|---|---|
| Daemon connection: `plumb daemon status --json`, start when absent, websocket events | ~150 lines |
| `plumb-game:` file system provider and the Game view | ~250 |
| Language client for `plumb lsp`; TextMate grammars for Sima and `.sasm` | ~100, plus grammars |
| URI handler, *Open in PlumbEd*, owner and copy quick picks, *Assembly* | ~200 |
| Selection highlights and sync, follow of `debug.activeStackItem` | ~150 |
| Debugger: adapter factory, launch configuration provider, breakpoint mirroring | ~250 |
| Tasks and status bar | ~100 |
| Annotation commands (N, `;`, Y), later comment threads | ~100 to 250 |

About 1,500 lines in total. Every feature that has a language meaning is in the daemon, so other editors get it through `plumb lsp` and `plumb dap`.

### Daemon API additions

- **Paths:** `GET /api/path?key=` (key URI → virtual path) and `GET /api/vfs?path=` (stat, a folder's entries, or a file's text by virtual path), for the provider and for links.
- **Shared state:** `POST /api/selection` and `POST /api/reveal`, sending the events above; MCP's `selection` and `reveal` use the same state. `hello` gains a client ID and kind (`web`, `vscode`, `agent`), so `reveal` can tell whether the named app is connected.
- **Events:** `selection`, `reveal`, `source_changed`, `debug_session`, `debug_stopped`, `debug_focus`, `breakpoints`, alongside today's `annotated`.
- **Debug sessions:** `GET` and `POST /api/debug/sessions`, a session's `threads`, `stack`, `scopes`, `variables` and `history`, `POST` `continue`, `pause`, `step` (`in`, `over`, `out`, `back`, with a granularity) and `goto`, and `/api/debug/breakpoints` for the shared set. The DAP adapter and the MCP tools are layers over the same model.
- **Protocols:** websocket upgrades at `/lsp` and `/dap`.
- **CLI:** `plumb lsp`, `plumb dap`, and `--json` on `plumb daemon status` (port, token, pid), which the extension reads to connect.

## Plan

| Phase | Contents | Unblocks | Size |
|---|---|---|---|
| **1. Game documents and links** | Extension skeleton and daemon connection; the read-only `plumb-game:` provider over `/api/path` and `/api/vfs`; TextMate grammars; the URI handler and *Open in VS Code* from PlumbEd's tree view for game trees; *Open in PlumbEd*; *Go to game tree* quick pick over `/api/search` | Game code beside mod code, and links both ways. Needs no project layer | S: ~500 lines TS, ~300 Rust |
| **2. LSP over game documents** | `/lsp`, `plumb lsp`; semantic tokens, hover, definition, references, call hierarchy, document highlight from the node map, inlay hints, CodeLens, diagnostics, workspace symbols, `textDocumentContent`; selection sync and the `selection` and `reveal` events | Real navigation in VS Code; the position mapping the debugger reuses | M |
| **3. LSP for mod sources** | `.sasm` and TOML diagnostics, completion, hover and go to definition into game code; Sima as the compiler grows; rename; build and deploy tasks; *Compare with game copy*; *Extract into project* | The mod editing loop in VS Code. Needs the project layer ([ide-design.md](ide-design.md#order-of-work) step 4); Sima features follow the language track | M to L |
| **4. Debugger, interpreter** | The session model and its API; the adapter on `/dap` and `plumb dap`; line and node mapping, the shared breakpoint set, launch configurations, CodeLens on tests; PlumbEd's Debugger panel and follow mode | Stepping mod and Maxis code in both apps. Needs the interpreter's single-step and the scheduler behind a session | L |
| **5. Debugger, live game** | The plumb-debugger backend behind the same model: attach, break on VM error, history, values | Debugging the real game from both apps. Follows [debugger.md](debugger.md#order-of-work) steps 2 and 3 | M, on top of plumb-debugger |
| **6. Polish** | Annotation commands in VS Code, then comment threads; `gotoTargets`, `stepBack`; the Game view in the Explorer; the disassembly view mapping; a graph webview only if follow mode proves not enough | Comfort | M |

Phases 1 and 2 can start now: they need only the game index and `source`, which exist.

## Decisions

- **Annotation editing in VS Code:** keyboard commands with input boxes in phase 6, and comment threads only if people annotate during debugging often. PlumbEd stays the main place to annotate.
- **Breakpoints:** one shared set in the daemon, mirrored into VS Code. PlumbEd needs breakpoints without VS Code, and a stop looks the same in both apps.
- **Frames in game code:** Sima by default, with `gameSyntax` to switch. Stepping by statement is what a modder expects, and node granularity remains a step away.
- **Sessions started elsewhere:** VS Code attaches only through *Attach VS Code*, since it raises its window on every break.
- **One daemon per workspace:** VS Code's daemon is the one that counts. *Open PlumbEd* in VS Code opens that daemon's UI, and switching workspace in PlumbEd's title bar switches daemon.
- **Multi-root workspaces:** one project per window. The extension uses the first folder with a `mod.toml` or `package.toml` and says so.
- **Where the extension lives:** in this repository under `editors/vscode/`, built as a VSIX in CI and installed by hand until there are users, then on Open VSX and the Marketplace. The publisher ID is still to choose.
- **No graph in VS Code.** Follow mode puts PlumbEd's graph beside VS Code during debugging.
