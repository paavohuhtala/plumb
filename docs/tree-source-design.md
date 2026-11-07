# Tree source — proposal

How a client gets the code of a tree: one daemon operation, **the source of this tree**, which reads the project's file when there is one, decompiles or disassembles the effective copy when there isn't, and returns the text with what code views, the debugger and diffs need around it. The decompiler itself ([sima-design.md](sima-design.md#decompiler)) stays a library the daemon calls; no client calls it directly.

## The operation

`source(tree, syntax, owner)`:

- **tree**: a BHAV key or `plumb:tree/<group>/<instance>`.
- **syntax**: `sima`, `sasm`, or `sasm_exact`. A syntax is a source language, not a text form: one `.sima` file builds into several trees, and one tree can be shown in any of them.
  - `sasm_exact` is the `.sasm` that source trees store: every byte of the tree, with `unused(…)` clauses for operand bits no handler reads, and the fields the game stores but ignores (node versions where loading converts them away, `animate_sim`'s `to_idle`, event-tree scope bytes).
  - `sasm` leaves out everything the game doesn't read, so it shows what the tree does. Two trees that differ only in unread bytes print the same.
  - `sima` reads only what the game reads by design ([sima-design.md](sima-design.md)).
- **owner**: the code owner, the group whose tree table the tree runs against (below). Optional.

What it reads, in order:

| syntax | The project has a `.sima` source for the tree | The project has a `.sasm` file | Otherwise |
|---|---|---|---|
| `sima` | that source | the decompiled project tree | the decompiled effective copy |
| `sasm`, `sasm_exact` | the compiled tree, disassembled | that file (reprinted, for `sasm`) | the disassembled effective copy |

A project file opens in the configured editor (`POST /api/open` with `{ path, line }`, the `editor` setting's command line or the system's handler; only source text files (`.toml`, `.sima`, `.sasm`, `.xml`, `.txt`) under the annotation and library folders, and the project's once projects exist). Shown text with no file behind it (decompiled, disassembled) has a `plumb-game:` URI for VS Code ([Clients](#clients)). *Convert to Sima*, which writes decompiled source into the project, comes after the compile round trip gates every build.

## Owner context

A private or semi-global call from shared code resolves through the running object's tree table, so a semi-global or global tree decompiles differently per object: callee names, argument trimming (the callee's parameter count), and which calls are stop points (whether the callee yields). The owner is part of the request and of the result.

- A private tree's owner is its own group; `owner` is ignored.
- A semi-global or global tree opened from an object (an interaction, a hook, the object's call tree, a debugger frame) carries that object's group.
- Opened with no object behind it, it is decompiled for **all users** (below).
- The tree view shows the owner and offers the others: the tree entity's `objects`, or its library's users. Switching re-requests with the new owner.

### Trees with no owner

A semi-global or global tree is opened without an object far more often than with one: from search, the library view, a reference list, an MCP `read` by key, and in every diff between pack versions. The two obvious answers fail different cases:

- **Calls by instance only** (`bhav(0x1002)()`): honest and stable, but a library's trees read as a wall of numbers, though most of its private calls mean the same thing for every user. All 17 channel objects have "CT - Get Like Value" at 0x1002.
- **The most common user as owner**: readable, but an arbitrary pick that changes with installed mods, and wrong without a hint wherever users differ, which is where it matters most.

So no owner means **all users**: the daemon resolves each private or semi-global call against every user of the library (every object, for a global tree) and takes what they agree on.

- Where every user's tree at that instance has the same name, parameter count and effects, the call is written by that name with those facts, as for a single owner. Its target opens a list of the users' trees, as the mockup's "Trees with this name" does for Run Tree by Name.
- Where they differ, the call is written by instance, with a `divergent_call` diagnostic listing the variants and their users. Arguments aren't trimmed, and the call is assumed to yield if any user's tree can.
- Where no user has the tree, `unresolved_call`.
- The agreement per library and instance comes from the index, so it costs no more than a single owner. For global trees calling into the private range, users rarely agree and the instance form is the norm.

The output names only what holds for every user, so it is stable across owners, the right input for diffs, and what annotations attach to.

## Annotations

Annotations are what a person or agent adds to decompiled code: names and types for variables, and comments on nodes. Tree names, parameter names and signatures are not annotations. They live in the library's binding declarations ([sima-design.md](sima-design.md#primitives-and-the-standard-library)), and renaming one edits that `.sima` file. A project's own Sima has no annotations, since its source is the file itself. Types, enums and interfaces, and how the printer applies them, are in [annotated-decompile.md](annotated-decompile.md).

### Addresses

Everything that can be annotated has a fully qualified address: the tree's URI plus a fragment.

| Target | Address |
|---|---|
| A node | `plumb:tree/7F92832C/200A#n15` |
| A variable: slot and the lowest node defining its web, or `entry` for a web live from entry | `plumb:tree/7F92832C/200A#local[0]@n4`, `#temp[1]@n7`, `#local[3]@entry` |

Addresses don't include the owner: node indices and variable webs are the same under every owner. A token's `target` uses the same address, so whatever the view shows can be annotated by the address it already has.

### Files

Annotations are read from three folders, the first that has a tree's file winning:

1. the active project's `annotations/` folder;
2. the per-user folder, `annotations/` in Plumb's data directory (`%APPDATA%\Plumb`, or `annotations_dir` in the configuration);
3. the shared folder that ships with Plumb ([sima-design.md](sima-design.md#primitives-and-the-standard-library)).

Edits go to the active project's folder when a project is open, and to the per-user folder otherwise. The same rule covers Maxis and mod trees. Contributing to the shared set is a pull request to the repository.

Each folder holds one TOML file per tree, laid out like a source tree (`annotations/semiglobals/televisionglobals/200A channel-find-max-fun-channel.toml`). The `tree` key inside is authoritative and the file name is for people, so renaming a tree doesn't move its annotations.

```toml
tree = "plumb:tree/7F92832C/200A"
hash = "9c41…"          # the copy they were written against

[variables]
"local[0]@n4" = { name = "best_fun", type = "i16" }
"local[2]@entry" = { name = "channel", type = "Channel" }

[comments]
n15 = "Below every like value, so the first channel that answers is always taken."
```

- A person can write this file in any editor, and an agent with its file tools. The daemon watches the folder like project files.
- Comments show in all three syntaxes, as `//` lines above the node's statement in Sima and after the node in `.sasm`, as `comment` tokens with the node's address.
- When the effective tree's hash differs (another pack's copy, an override), its annotations are shown for review, with `stale_annotations`, and are not applied. A later step can carry them over by matching nodes between the two copies.

### Editing

The tree view edits annotations as the mockup shows, with the keys reverse-engineering tools share:

| Action | Key | Where |
|---|---|---|
| Rename the variable, call or constant under the cursor | N | inline, every occurrence updates |
| Comment on the selected node | ; | inline editor under the line, or + in the gutter |
| Retype a variable | Y | inline, with completion from the symbol table |
| Edit everything on the selection | | the inspector's Annotations section |

- A variable rename or retype writes the annotation file. A rename of a call, a parameter or a constant goes to the library declaration it belongs to, through the same key.
- A comment on a Sima line goes to the line's first node in node order, or the selected node when the line has several. A line without nodes (`loop {`, `}`) passes it to the next line that has one.
- Every edit is an operation, `annotate(address, field, value)`, with an empty value removing the entry. `POST /api/annotate` (`{ address, field, value }`), the MCP `annotate` tool and `plumb resource annotate` take the same operation, and the daemon sends an `annotated` event with the tree. The daemon edits the file with `toml_edit`, so comments and layout survive, bumps the annotation generation, and open views refetch. Ctrl+Z in a view reverts the last annotation edit made there.
- URLs and tab keys carry it: `plumb:tree/7F92832C/200A?owner=7F2785FB`. The same tree under two owners is two tabs.
- The debugger asks with the owner of the frame it shows, so its source map matches the code that actually ran.

## Result

```rust
pub struct Source {
    pub key: String,
    /// The syntax produced: the one asked for, or `sasm` when decompiling failed.
    pub syntax: String,
    /// `project` (with `path`), `decompiled` or `disassembled`.
    pub origin: String,
    pub path: Option<String>,
    /// The owner used; `None` for all users.
    pub owner: Option<String>,
    /// What the output couldn't use yet, when it is below the full decompile (below).
    pub partial: Option<String>,
    pub text: String,
    pub tokens: Vec<Token>,
    pub map: Vec<NodeSpans>,
    pub diagnostics: Vec<Diagnostic>,
    /// Changes whenever any input changes; the HTTP ETag.
    pub version: String,
}

/// A range of `text` with a syntax kind, and what it names.
pub struct Token { pub range: Range, pub kind: String, pub target: Option<String> }

/// The ranges a node's code occupies: one, or several for a copied tail.
pub struct NodeSpans { pub node: u16, pub ranges: Vec<Range> }

pub struct Diagnostic { pub severity: String, pub code: String, pub message: String, pub range: Option<Range>, pub nodes: Vec<u16> }

/// Line and column, 0-based, columns in UTF-16 code units as LSP and JavaScript count them.
pub struct Range { pub start: (u32, u32), pub end: (u32, u32) }
```

- **Tokens** drive the code view, which renders lines of tokens rather than parsing text ([ide-design.md](ide-design.md#web-ui)). Kinds are a fixed set: `keyword`, `name`, `call`, `primitive`, `operator`, `number`, `string`, `comment`, `constant`, `label`, `anchor`. The printer emits each token with what it refers to (a tree by instance and scope, a BCON entry, a string table entry, a GUID, a param, local or temp slot, an engine field, a primitive by opcode), and the daemon turns that into `target`, a key URI with the owner applied, so names are links and hovers without the client knowing the language: a call opens its tree, a constant its table entry, a primitive or field its documentation, a `goto` its label.
- **Map** is node → ranges. The printer emits one span per node expression (an assignment, a comparison, a call, an intrinsic; `a && b` is two), as byte offsets into ASCII text; structure and exits have none, and spans never nest, so a position belongs to at most one node. The daemon turns offsets into line and column. Nodes the decompiler drops (unreachable from node 0) have no span and come as an `unreachable` diagnostic. Both `.sasm` syntaxes have the same map, one node per line, so a split view shares one selection: selecting a Sima line selects every node on it, and the reverse. A breakpoint on a copied node binds to every copy.
- **Diagnostics** are structured, not comments in the text:
  - info: `goto`, `labelled_jump`, `copied_tail` (with the copied nodes), `unreachable` (nodes left out), `dead_store` (stores into locals nothing reads, left out), `divergent_call` (all users, with the variants), `unresolved_call` (no tree at that instance);
  - warning: `stale_annotations` (the annotation file was written against another copy of the tree), `ignored_annotation` (a variable name that isn't an identifier or that another variable already has), `orphaned_annotation` (annotations on variables or nodes the output no longer has, after the analysis changed);
  - error: `decompile_failed`: the structural check failed, and the result is `sasm` with this diagnostic first.
- A project Sima source's map comes from the compiler's source map in `.meta`, so the shape is the same whichever way the text was made.

## Partial output

Clients don't choose a decompiler level: `source` returns the most complete output it can. The levels ([sima-design.md](sima-design.md#decompiler)) are the decompiler's internal stages, which its tests check against each other and `plumb resource decompile --level` prints for that work. Structured output (level 1) needs only the tree; variables, signatures, `for`, `match` and wrappers need callee summaries, and names and comments need current annotations. While the index is still computing summaries, or when a tree's annotations were written against another copy of it, the result is the lower level, `partial` says what was missing, and the view refetches when the generation changes.

## Caching

Decompiling is cheap (about 0.7 ms a tree, the corpus in 25 s on 16 threads), so the daemon keeps results in memory only:

- **Key**: the tree, its BHAV content hash, owner, syntax, Plumb's version, the index generation (bumped by every index update), and the annotation file's text.
- **Value**: the `Source`, LRU-bounded. Symbol environments (a group view for owner, library and globals) are cached per owner beside it, since building one costs more than decompiling.
- **Invalidation** by generation, not by dependency tracking: an index update or an annotation edit bumps it, and entries of older generations miss. Open views refetch through the usual invalidation events.
- `version` is the hash of the key, used as the ETag, and as the TanStack Query key next to the URI.

## Clients

- **HTTP**: `GET /api/source?key=…&syntax=sima&owner=…`, with `&copy=<content hash>` for a copy other than the winning one, from the override stack or pack history. The graph view takes the tree's basic blocks from `GET /api/graph?key=…&owner=…`: runs of nodes with one way in and one way out over the edges each node can take (a call has no false edge when every tree it can reach never returns false), each with its exits to other blocks or out of the tree. Its node indices are those of `map`, so the graph shares the code views' selection.
- **MCP and CLI**: the existing `read` tool takes `syntax` (`sasm_exact` by default for trees, as the file it would unpack to) and `owner`, and returns the text with the diagnostics as a short trailer; `plumb resource read --syntax sima --owner <group>`. `plumb resource decompile --package <file>` stays for reading a package file without the indexes, as `read --package` does.
- **VS Code**: `plumb-game:` serves the same text as read-only `.sima` documents next to the `.sasm` ones, with the owner in the query; hover and go to definition use the tokens' targets through the LSP.
- **Diffs** (pack history, mod against game, mod against mod) diff two `source` results of the same syntax and owner. The output is canonical for the same input and context, so a diff shows real changes; in `sima` or `sasm`, a change to unread bytes shows no difference, and `sasm_exact` shows it.
- **Debugger**: trace events carry (tree key, node); the client maps them through the `map` of the source it shows for that frame's owner.
