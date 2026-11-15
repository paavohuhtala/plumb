# PlumbEd editor: design

PlumbEd reads the whole game and every installed mod. This document covers how it writes: how a person, an editor or an agent changes game content, and what that means for every layer from the web UI to the database. Terms are defined in [GLOSSARY.md](../GLOSSARY.md). Companion documents: [ide-design.md](ide-design.md) (daemon, layers, browsing), [formats/source-tree.md](formats/source-tree.md) (the files a project holds), [object-cloning.md](object-cloning.md) (clones, inheritance, forks), [save-editing.md](save-editing.md) (saves, which are not projects), [mod-conflicts.md](mod-conflicts.md) (conflicts and patches), [vscode-design.md](vscode-design.md).

## Purpose and principles

- **Every write goes into a project.** A project is a folder of text and asset files that builds one mod. PlumbEd has no edit mode for installed content. To change something, you override it or clone it into a project, and the game sees the change once the project is deployed.
- **A project touches only itself and its deployment.** Outside its folder, a project writes only its own deployed packages with their marker and records, and the installed package a replacing import takes over ([import](#import)). Plumb's other features keep to their own folders ([guard rails](#guard-rails)).
- **Git is encouraged, not required.** Many modders aren't programmers. A project may be a git repository, and text forms keep it diffable and mergeable with standard tools, but every feature works without one. Plumb reads git state and never writes it.
- **Overrides, not edits in place.** TS2 loads every package at startup and the last copy of a key wins, so a mod changes Maxis behaviour by shipping its own copy of a resource under the same key. Plumb builds exactly those copies and leaves out anything unchanged. The original stays untouched, as in Lightroom; the project is the edit stack.
- **Files are the truth.** A form edit is a file edit, made through `toml_edit` so comments and layout survive. An edit by VS Code, an agent's file tools or `git checkout` shows in every open view. The daemon's indexes and journal are caches and conveniences over the files.
- **No unsaved state in forms.** A field commits on Enter or blur, as in Figma. Undo replaces Save. Only text buffers in VS Code are ever unsaved.
- **The same rules for every client.** The web UI, VS Code, MCP and the CLI call one edit layer with one write policy. An agent can do what a person does; whether it may deploy is a setting of the machine ([agents](#guard-rails)).
- **Explain, don't decide silently.** When an override won't win in the game, when a base changed under a fork, or when a deploy would load too early, Plumb says so and proposes the fix (LOOT's rule). It never renames, reorders or merges on its own.
- **Fidelity.** An override with no edits builds the base's bytes. A forked texture stays byte-exact. An imported mod rebuilds to its original bytes except where it was edited.
- **Exact conversions are automatic, lossy ones opt-in.** Extraction, forks and deep clones write GMDC meshes, DDS textures and `.sasm` code, which build back exactly. Converting to a modern form (glTF, a PNG of a compressed texture, Sima) is a one-way action the person chooses, and its confirmation names what may degrade: "Encoded to DXT1 at build: fine detail and gradients may band." Texture recompression is the main case and never happens unasked.

## The model

### Projects

A project is a folder with `mod.toml` and a source pool: the project's resources, each once at its [canonical path](formats/source-tree.md), which every package of the project builds from. How one project builds several packages is [multi-package-design.md](multi-package-design.md).

```
bed-tuning/
├── mod.toml
├── semiglobals/        # the source pool: objects/, semiglobals/, global/, other/, assets/
├── .plumb/             # gitignored: project.sqlite, cache/, bases/, deploys.toml
└── build/              # gitignored: built packages
```

```toml
name = "No nightmares"
id = "no-nightmares"              # stable; used in deploy markers and sidecars
version = "1.0.0"
authors = ["…"]

[build]
names = "game"
omit_unchanged = "base"

[[package]]                       # one per output; a project with one package may omit the array
id = "main"
output = "NoNightmares.package"

[dependencies]
packs = ["seasons"]               # the base game is always included

[[dependencies.mod]]
id = "bookshelf"                  # what group.toml and fork sidecars refer to
name = "Bookshelf"
version = "1.2"
content = "4f1c9a0e…"             # package content digest, 32 hex digits

[deploy]
folder = "No nightmares"          # Downloads/<folder>/; defaults to the project name
order = "auto"                    # auto | late | "<prefix>"
```

- **Package content digest** identifies a mod by what it holds, not by its file: xxh3-128 over the `(key, content hash)` pairs of its entries in key order, without the DIR. The user index stores a content hash per entry, so `plumb-db` computes the digest at index time into a `package.digest` column, and finding a dependency anywhere in the user folder is one lookup. A renamed, moved or recompressed copy still matches.
- **Multiple packages**: each `[[package]]` takes its resources from the pool with `include` patterns, and packages differ by variables and overlays. `requires` and `[[choice]]` decide which packages can be enabled together. A family of mods, a base mod and the mods built on it, or variants to choose from, is one project producing several packages, so a change to the base reaches its dependents in the same build and never drifts. Each enabled package deploys to the project's folder, and deploy orders their file names so a package loads after what it requires. Dependencies between projects are for other people's mods, which rarely change: CEP last changed in 2009.
- `plumb new` and *New project* write `mod.toml` and a `.gitignore` for `.plumb/` and `build/`, and run `git init` when git is installed and the folder isn't already inside a repository. Projects go in a projects folder setting (default `Plumb` in the user's home), never in the game's Documents folder.
- **`build/`** holds the built packages, build artifacts that are never edited. Deploy copies from it.

### Overrides

An override is a project file whose key equals a key in the game or a dependency. The file builds a copy that replaces the one beneath it.

- **Fork** writes a base's resource into a project file and records the base copy's content hash in the `.meta` sidecar. For a dependency mod's copy the sidecar names the dependency too:

  ```toml
  [fork]
  base = "7b469c1d0f6ae83c2a45b0d91e7f3342"
  from = "bookshelf"              # omitted: the game's winning copy
  ```

- **Override folder**: a group folder in the base's own group, `[inherit] object` or `group` in `group.toml` (with `mod = "<id>"` when the base is a dependency's). It builds overrides under the original keys. "Edit this" makes one when needed.
- **`omit_unchanged = "base"`** in `[build]` leaves out every resource identical to its base, the game's or a dependency's. A dependency's resources are never built into the package.
- **Redundant**: a fork identical to its base. The build leaves it out, and Changes offers *Remove these files*. Forking never marks anything changed by itself, which avoids the Creation Kit's dirty edits.
- **Patch**: a project overriding a dependency mod's copy. It must load after that mod, which the deploy check enforces.
- **Revert** deletes a fork so the base applies again.

### Clones

A clone is a group folder in a new group, with new GUIDs, inheriting from a base object ([object-cloning.md](object-cloning.md)). Inherited parts follow the base, and forked parts are the project's own. Editing an inherited part's field forks it first (fork on edit) and shows a notice with Undo. Presets (New look, New behaviour, Independent copy) are initial sets of forks. GUIDs come from the ID allocator, checked against the game, user and project indexes, and stay stable across rebuilds.

### Drift and rebase

| Drift | Detected by | Fix |
|---|---|---|
| Base drift: the copy under a fork changed (a game-folder mod such as CEP replacing the winning game copy, a new dependency version) | sidecar `base` against the current base hash | *Compare*, then edit by hand and *Mark as updated* |
| Dependency drift: the installed dependency's digest differs from `mod.toml` | digest lookup | *Use this version*, which updates `content` and then shows base drift per file |
| Deploy drift: the deployed files differ from the current build | `.plumb/deploys.toml` hashes against the build | *Deploy* |

Base drift is a warning with a two-way view: the new base against the file, field by field. The person brings the file up to date by hand (in the form, VS Code or by forking again) and *Mark as updated* writes the new base hash into the sidecar. A fork always stores its base in `.plumb/bases/<hash>`, a content-addressed store, so a later rebase has the old base. Clones' inherited parts never drift: the build picks up the new base, and lineage lists what moved.

**Rebase** is an advanced operation run explicitly (`plumb rebase`, *Rebase…* on a drifted file), built after the editor's first phases. It is a three-way field merge, the source-tree counterpart of `plumb save rebase`. Ours is the field diff from the old base to the file, and theirs is the field diff from the old base to the new base, with the field paths of [ide-design.md](ide-design.md#fields-and-diffs): BHAVs by header fields and `node[i]`, string tables by index, BCONs by entry. The old base comes from `.plumb/bases/<hash>`, a content-addressed store every fork writes into, or from pack history for game resources. Changes that don't overlap are applied as `set_field` text edits, and the sidecar takes the new hash. A field both sides changed is a conflict: the file keeps ours, the sidecar keeps the old hash, and the three-way view lists it with *Take base* and *Keep mine*. Without the old base, rebase shows the new base against the file, two-way. A `.sasm` tree whose nodes changed on both sides conflicts as a whole. Sima trees always rebase two-way, since they build to equivalent trees rather than identical ones.

### Import

Import converts an installed `.package` into a project, one way. It serves two people: a modder moving their own mod, made in SimPE, to Plumb; and a player fixing an installed mod's bugs, conflicts or missing translations (ACR, say, with many strings never translated into Finnish). The importer chooses what the project does with the installed package:

- **Replace the installed package**: the project is the mod. Import unpacks the whole package, by the same exact forms as extraction, and records `[import] path = "Downloads/…/X.package"` and `content = "<digest>"` in `mod.toml`. Its deploy replaces the installed file.
- **Make a fix on top**: a patch project that depends on the mod by digest. Nothing is unpacked up front; resources are forked from the mod as they are edited, the fix deploys as its own package loading after the mod, and the installed file stays as it is.

`plumb import <package> -o <dir> --replace|--fix` and the import dialog do the same. The dialog selects the fix when `authors` doesn't match the person's name from settings, and the replace when it does.

A replacing project:

- builds in **preserve mode**: unchanged resources are copied as stored (compressed bytes, index order), and only edited ones are rewritten, as `plumb_save::rebuild` does for saves. The result differs from the original only where it was edited.
- refuses to deploy when the installed file's digest no longer matches `content`, since someone else changed it. Until the first deploy the original stays installed and loading, so a save that uses the mod never loses it. The first deploy renames the original in place to `X.package.backup`, which the game skips (it opens only `*.package`, [r3](research/r3-resource-loading.md)), and writes the build at the original path, so the file name and the local group derived from it stay the same. Deploy records both with a marker; later deploys replace only the build. Undeploy and *Restore original* delete the build and rename the backup back.
- keeps the original author and digest. A migrated mod that should deploy under its own name drops `[import]` with *Deploy as a new package*, which restores the original first.

A replacing import is the only case where Plumb replaces a file it didn't write. No route, tool or flag edits an installed package in place.

### Guard rails

`WritePolicy` in `plumb-project` decides every write, for every client. It resolves paths (junctions and symlinks included) before it checks them.

| Target | Rule |
|---|---|
| Install folder: Maxis packs, pack history and game-folder mods such as CEP | Never written, by any route or flag. Changing their content is an override in a project. |
| User folder: `Downloads` | Written only by deploy (and Play): into a folder holding this project's marker (or a new one), and at a replacing import's recorded path. |
| User folder: `Collections` | Written only by deploy of a project's collection packages ([Collections](#collections)). |
| User folder: `Neighborhoods` and the rest | Never written by projects. Saves change only through save-editing.md's confirmed apply. |
| Open project folders (not `.git/`) | Written by edits, builds and added assets; an import writes a new one. |
| Annotations, library and save working-copy folders | Written by their own features. |
| Scratch user-data roots | Written by in-game tests (`plumb game test`) and isolated runs (`plumb game run --scratch`). |

In-game tests run on a scratch root and place packages only there, with the `ts2test-` prefix `plumb game test` enforces. Play's *Project only* runs on the same kind of scratch root: a copy of the user folder with only the project in `Downloads/`. Under `cfg(test)` the policy refuses the configured `user_dir` and the real Documents path pattern outright, and a policy test asserts both.

**Agents** follow the same table. MCP write tools take a project and refuse any other path. Deploying is a setting of the person's machine, `[agents] deploy = true` in Plumb's user config, off by default; it enables the MCP `deploy` tool and Play for agents. There is no approval step in Plumb. The CLI deploys for whoever runs it, so for an agent using the CLI its own permission system decides when deploying is fine.

### Workspace

Each client picks its workspace in the title bar: **Your game** (everything installed, in load order) or a **project** (base game, the project's packs and dependencies, and the project). The workspace decides which copy wins in views, cross-references and search. Installed mods outside a project's dependencies stay readable as other copies in override stacks, and the project's conflicts with them are a report, not a mode. "Edit this" can target any known project, whichever workspace is open.

In Your game with a project open, the project's keys take the load position its deploy folder would have, so a view answers "which copy wins" as the game will after a deploy. The live project replaces its own deployed copy in the views, so the editor never shows the project twice.

In both workspaces, a project with several packages is seen through the client's **active configuration**, the set of its packages enabled together. It decides which of the project's copies wins, which copy a view shows and edits, and what Play and Deploy install ([multi-package-design.md](multi-package-design.md#configurations-and-rules)). The picker in the status bar sets it, presets first. A project with one package has one configuration.

## User experience

### Entry points

**Edit this.** Every read-only resource, entity part or form has a lock bar naming its source ("Maxis, Seasons" or "Mod: FairTV.package") with one button, **Edit…**. Typing into a read-only field opens the same popover, carrying that edit with it. The popover has three parts.

1. **Into**: the workspace project, recent projects, or *New project…* ("No nightmares"). New project is the default with no project open.
2. **As**:
   - **Override** (default) forks the resource under its own key into the project's override folder. A reach line states who it affects: "Changes every bed using BedGlobals" or "Used by 2 materials of 1 object". When the copy comes from a mod, the popover says "Patch of Bookshelf.package"; the mod becomes a dependency by digest, and its copy is forked.
   - **Clone** opens the clone wizard with this part pre-forked. It is offered only for an object's own resources; on a semi-global or global resource it is disabled with "Only objects and their parts".
   - **Import the mod** (Downloads mods only) opens the import dialog with *Replace the installed package* selected; Override on a mod's copy is already the fix on top.
3. **Apply** runs one transaction: it creates the project if needed, forks, and applies the pending field edit. A notice follows, "Forked BCON 0x2000 into No nightmares", with Undo. When the fork writes more than one file (*Extract*, a clone, an object's strings in several tables), the popover first shows the file plan from the dry run.

"Copy as override" works from every row of an override stack, not only the winner: the Inspector's Overrides section has *Edit this copy…*, which forks a particular pack's or mod's copy. This is xEdit's *copy as override into*.

**Clone.** An object page has *Clone…*, and *New project* has *Clone an object*. The wizard ([object-cloning.md](object-cloning.md)) asks for the base, name, price and preset, and shows the file plan beside them.

**New project.** *New project…* in the title bar picker offers Empty, Clone an object, Override a resource, Patch a mod (pre-forks nothing, adds the mod as a dependency) and Patch for A + B (forks the keys two mods collide on from the conflict view, depending on both).

**Import.** *Import…* on a package's source page, or *Import the mod* in the Edit popover, opens a dialog with a project name and folder and one choice:

- *Make a fix on top*: "Your changes go in a separate package that loads after FairTV.package. The installed file stays as it is."
- *Replace the installed package*: "Plumb unpacks FairTV.package into a new project. The installed file keeps working until your first deploy, which replaces it and keeps the original beside it as FairTV.package.backup."

### Editors per resource kind

Every editor is built on one form layer. The daemon serves `ResourceForm { schema, values, base_values, changed, version, writable }` per resource. The schema comes from the same Rust form definitions that generate VS Code's TOML JSON schemas, and the web renders it with `web/src/ui/form/` (`Field`, `NumberField`, `FlagsField`, `EnumField`, `KeyField`, `GuidField`, `StringField`). Kind-specific editors wrap it.

**Override markers** (Unity prefabs, Figma instances): in a forked resource, each field that differs from its base has a tangerine bar at the left and *Reset to base*, which writes the base value. A field whose base changed since the fork shows the new base value as a hint. A forked resource's lock bar becomes a tinted "This project, overrides Maxis, base game" bar with *Revert…*.

A fork's base is the winning game copy, game-folder mods included, so a fork of a resource CEP replaces names "CEP, game folder" as the copy beneath. Maxis packs don't change in the final game, so base drift on game content comes from game-folder mods.

**Which copy a view shows.** A resource view's header names its copy. By default it's the loaded copy, the one the game loads in the workspace and active configuration: "Loaded: Advanced's copy ▾". The menu is the key's override stack, the project's packages, dependency mods and each pack's copy down to the base game's; picking one pins the view to it, and *Follow loaded copy* unpins. Edits go to the copy the view shows, and copies from outside the project are read-only with *Edit…* ([multi-package-design.md](multi-package-design.md#which-copy-a-view-shows)).

| Kind | Editor | Notes |
|---|---|---|
| OBJD, CTSS | The object page's Overview becomes a form: name, price, catalog flags, ratings, kind | `views/object/ObjectOverview.tsx` |
| STR#, TTAs, CTSS text | String grid: rows are indices, columns languages. **Translate** mode shows a source and a target language with empty targets first, committing each cell on Enter and moving to the next empty one | Model and animation name tables (STR# `0x85`, `0x88`) are listed as Names and kept out of Translate mode: they are file names the game looks up, not text. An override replaces the whole table, so the fork carries every language |
| BCON (+ TRCN) | Tuning table: index, label, value (decimal or hex), readers | Readers link to cross-references |
| TTAB | Interaction list with a detail form: flags, guard and action tree pickers, autonomy, advertisements | *Add interaction* is one transaction |
| GLOB | Semi-global picker in the object's Overview | |
| BHAV, Lua | Read-only code views as today. A project copy's lock bar is *Open in VS Code* | Code is edited in VS Code or the configured editor |
| TXTR | Image view with *Replace image…* (drop or pick PNG or DDS), format and mips, *Export* | DDS and forked textures are kept byte for byte. Replacing with a PNG warns that it is encoded to DXT at build, which is lossy; encoding runs once per image hash |
| TXMT, MMAT | Material form: properties table, texture `KeyField`s | |
| Meshes | Model viewer, *Export glTF*; *Convert to glTF…* and *Replace mesh…* once glTF import exists | Meshes stay GMDC until converted; converting is one way and warns what the import can't carry |
| Career | A schema view over the career's BCONs and string tables: a table per level, GUID fields resolved and checked | Row labels from community editors, marked *Inferred* until confirmed in game |
| Anything else | Hex view, *Export file*, *Replace file…* | Raw passthrough |

Forms that create something with several required fields (a new interaction, a new string table) are dialogs that apply as one transaction. Every other form commits per field.

### Changes, history and undo

**The Project view.** The activity bar gains a Project view (after Sources), shown when a project is the workspace. Its header names the project with the *Deploy* and *Play* buttons. Below it are **Changes**, grouped by entity (objects, libraries, global code, strings, textures), each row the entity name with *added*, *overrides* or *cloned*, and a dot for drift; and **Files**, the source pool on disk with a *Packages* column, where a file opens its entity view, or VS Code for code.

**The Changes tab** of the project page is Plumb's Source Control view, but it lists what the mod does rather than what's uncommitted.

- One row per change: key and name, the copy beneath ("Maxis Seasons", "Bookshelf.package"), the changed field paths ("price, catalog.flags") and drift.
- A filter: **All**, **Since deploy** (content differs from the deployed package) and, in a git repository, **Since commit**. With several packages, rows carry the packages they're in, the list follows the active configuration, and the filter adds **All packages** and **Differs between packages**.
- Redundant forks, collapsed at the bottom with *Remove these files*.
- A row opens the change route, a field diff against the copy beneath with text and byte diffs as tabs (the existing `views/diff`). With drift it compares the new base with the file, with *Take base* per field and *Mark as updated*.
- **Conflicts with your game**: installed mods that also override the project's keys, and where they load relative to the deploy folder, reusing `views/mods/ConflictList`.

**History** is a bottom-panel tab listing the project's journal: time, origin (PlumbEd, an agent session's name, VS Code, CLI, external), label and files. Ctrl+Z undoes the latest transaction of this client's session, and Ctrl+Shift+Z redoes it, so an agent's or another tab's work is never undone by accident (Figma's multiplayer rule). History lists newest first, and any entry can be undone from it; undone entries stay dimmed with *Redo*. Undo refuses when a file changed since, naming the later entry on the row itself: "Can't undo: tuning.toml changed since, in Set Fun to 6 at 14:49." Edits from outside (VS Code saves, git, an agent's file tools) are journal entries labelled "External: retro.sasm" with *Restore previous*, which is JetBrains' Local History. Without git, History is the project's record. In a git repository git is the long-term history, and the project page shows the branch and "4 files changed since commit" with *Open in VS Code*. PlumbEd makes no git writes: no commit, branch or merge.

### Changes from outside

Projects change under PlumbEd all the time: VS Code and other editors, an agent's file tools, `git checkout`, `git merge` and `git pull`. The watcher picks them up and the views follow, in the manner of VS Code and IntelliJ.

- **One file changed.** Open views refetch and the tab shows a brief "Updated from disk". Selection and scroll stay.
- **A field being typed in.** Forms hold no draft beyond the focused field. When that field's file changes, the field keeps the typed text and shows "Changed on disk to 140", with *Use disk value* and *Keep mine*; committing writes only that field, as a `SetField` over the new file. A change to other fields of the file applies around it.
- **Many files at once** (a branch switch, a merge, a pull). The watcher waits while `.git/index.lock` exists and until the burst is quiet, then refreshes once. History records one external entry naming the files, and one notice says "37 files changed on disk" (in a repository, "Switched to branch translations"). A tab whose entity no longer exists shows "Not in the project any more" with *Close*. Transactions from before the burst can't be undone over it, by the journal's usual rule.
- **A deleted or renamed file.** An open tab of a deleted file says "Deleted on disk" with *Restore* from the journal and *Close*. A rename that keeps the key keeps the tab.
- **A file that doesn't parse.** The views keep its last good parse under a banner: "retro.sasm has 2 problems, showing the last version that read", with *Open in VS Code* at the first problem. Git conflict markers get their own message, "retro.sasm has merge conflicts", since text forms are resolved in a text editor like any other conflict. A form edit to such a file is refused with the same banner, and the build stays blocked.
- **`mod.toml` changed.** Dependencies resolve again and the workspace refreshes; a dependency the new manifest can't find becomes a problem.
- **Changes while the daemon was off.** Opening a project compares file hashes with `source_file` and records the differences as one external entry.

### Build, deploy, play

The **deploy chain** in the status bar is the one state a person tracks: *Problems block the build*, *Not deployed*, *Deployed build is older*, *Applies when the game closes* or *Deployed*. Switching configuration after a deploy makes it *Deployed configuration differs*.

- **Live check.** The daemon rebuilds the project in memory on every change, so Problems is always current. The package itself is written only by Build, Deploy or Play.
- **Deploy** (Ctrl+Shift+B, the status bar or the project page) brings the build in `build/` up to date, then copies each package of the active configuration to `Downloads/<deploy folder>/` with a `plumb-deploy.toml` marker naming the project and each package's id and build hash, and records the files and the configuration in `.plumb/deploys.toml`. A redeploy removes packages that are no longer enabled. The first deploy of a project shows the target and asks. A redeploy after a rename removes the files it wrote before, if their hashes still match. *Deploy on save* is an application setting, off by default. *Undeploy* removes what the deploy wrote.
- **Under a running game.** The game holds every loaded package open for the session, so it can't be replaced or renamed ([deploy-live](research/deploy-live.md)). Deploy checks its targets first. If any is locked, it writes nothing and the chain reads *Applies when the game closes*; the daemon deploys when the game exits. Otherwise each package is written beside its target as `X.package.plumb-new` and renamed over it.
- **Load-order check.** Each deploy places the build at its folder's scan position and consults the override stacks. Keys where an installed mod would win become a warning: "Nointeract.package loads after this and wins: your change won't apply in your game". A patch that would load before its base is an error. Both offer a rename naming the target, "Rename deploy folder to zz No nightmares", applied only on the click or with `order = "late"`. An agent's deploy returns the same warnings.
- **Play** deploys and starts the game (`plumb game run --project`). The game loads mods only from the user folder's `Downloads`, so Play deploys exactly as Deploy does, to the project's deploy folder. With the game already running, Play leaves the deploy pending until the game closes.

### Problems

Project problems come from the live check, grouped by file. Each has a severity, a message, a location (file and line, or a field path) and fixes the daemon supplies: *Add Seasons dependency*, *Use this version*, *Refresh*, *Rename deploy folder*, *Remove redundant files*, *Compare*, *Mark as updated*, *Retarget GUID*. A fix is a transaction. Clicking a problem in a TOML file opens the entity form with the field focused; in code it opens VS Code at the line.

Errors: unparsable files, content used from outside the dependencies, missing dependencies, a patch loading before its base, GUID collisions, guards that yield, broken package rules in `mod.toml`. Warnings: a resource file in no package, two packages building one key without one requiring the other, drift, an override that loses in your game, redundant forks, base GUIDs left in a clone.

### VS Code

VS Code edits code; PlumbEd edits data and shows code. The extension ([vscode-design.md](vscode-design.md)) talks to the same daemon through `plumb lsp`.

- Unsaved buffers (`didOpen`, `didChange`) are VFS overlays: hover, references and Problems see them, and PlumbEd's views of that file show the buffer under the tab marker "Unsaved in VS Code". Build and deploy read disk only and refuse while an overlay differs, unless asked to include unsaved buffers.
- A form or agent edit to a file VS Code holds with unsaved changes goes through LSP `workspace/applyEdit` to that editor, so nothing is overwritten. The transaction completes when VS Code saves.
- `plumb-game:` documents have a *Fork into project* code action, which is "Edit this" from VS Code.
- *Open in VS Code* from PlumbEd opens the project file at the node or line in view.

## Per-layer design

### Web UI

- **Title bar picker** (`shell/TitleBar.tsx`): *Your game*, recent projects, *New project…*, *Open folder…*. The workspace is per client and part of the client's state, not the route.
- **Activity bar**: the Project view, `shell/ProjectTree.tsx`, with the sections above. The Sources view gains a Projects section listing known projects.
- **Routes** (`route.ts`): `{ view: "project"; path; tab?: "overview" | "changes" | "history" }`, `{ view: "change"; project; key }` and `{ view: "file"; path }` for asset and raw files. Entity routes keep their key URIs. In a project workspace they show the project's copy, and the location bar says "This project, overrides Maxis Seasons".
- **Components**: `ui/form/` (form fields over `ResourceForm`), `ui/EditPopover.tsx`, `ui/LockBar.tsx`, `views/strings/StringTable.tsx`, `views/tuning/BconTable.tsx`, `views/project/` (overview, changes, file plan), `views/history/`, `views/problems` (extended with project problems and fixes), dialogs for clone and import.
- **Bottom panel**: Problems, Output (Build and Deploy channels), History.
- **Inspector**: the Overrides section shows the project on top ("This project") with *Revert*, and *Edit this copy…* on every row. A Fork section shows base, origin and drift.
- **Status bar**: the deploy chain, the deploy-on-save toggle, "Game running", and the branch when the project is a git repository.
- **Data flow**: every write is `POST /api/edit`; queries are keyed by URIs and refetched on `project_changed`. No form holds a draft beyond the field being typed in.

### Daemon, API and MCP

**One daemon per game setup.** The daemon file sits next to the game index, as now, so the game index and its whole-game caches load once. The daemon holds any number of open projects. Its registry is `projects.toml` in Plumb's config folder (recent projects and the projects folder). Requests name a project with `project` and choose `workspace=game|project`, which are global options on `Cli` (`-C <project>`, `--workspace`) read through `Context`. `plumb lsp` and `plumb mcp` started inside a project folder bind their session to that project, and opening a project writes `.plumb/daemon.json` pointing at the daemon so they find it.

**Write API.** One endpoint, `POST /api/edit`, takes `EditRequest { project, ops: Vec<EditOp>, label, expect: Vec<FileVersion>, dry_run }` and returns a `Transaction`. Each operation resolves to file writes through `plumb-source`, and the journal applies them atomically (temp file and rename, rolling back written files on failure).

| `EditOp` | Does |
|---|---|
| `SetField { target, path, value, package? }` | One field of a file or a key (resolved through `file_key`), via `plumb_source::set_field`; `.sasm` block edits through the formatter. Without `package`, the loaded copy in the client's active configuration; the transaction names the copy it edited |
| `Override { key, copy? }` | "Edit this": forks the winning copy, or a chosen copy from the stack, into an override folder; adds the dependency when the copy is a mod's |
| `Clone`, `Fork`, `Revert` | Today's plans from `plumb_server::cloning`, now journaled |
| `AddResource { type_id, name, form }`, `DeleteResource { key }` | A new resource file or block in the pool; delete one |
| `AddAsset { asset, kind }`, `ReplaceResource { key, asset }` | An asset (a path or an upload id from `POST /api/uploads`) into the pool; DDS textures copied, never recompressed |
| `AllocateIds { kind, count }` | GUIDs and instances, checked against all three indexes |
| `Rename { uri, name }`, `WriteFile { path, text }`, `DeleteFile { path }` | Names, and whole-text writes for clients that hold text |
| `MarkUpdated { files }`, `SetDependency { … }`, later `Rebase { files, take? }` | Drift fixes and `mod.toml` edits |

An operation that can't produce a parseable file is refused with the field. One that produces new build errors applies, since files are the truth, and `Transaction.diagnostics` lists the errors it added and removed. `dry_run` returns the same `Transaction` unapplied, which the UI shows as the file plan.

**Concurrency.** Each project has one write mutex, so operations from the web UI, LSP, MCP and the CLI serialize. Field operations re-read the file, so two clients setting different fields never conflict. Whole-text operations carry `expect: [FileVersion { path, hash }]`, and a mismatch answers 409 `EditConflict { path, expected, found, by }`. Every read of a project file or resource returns its `version`.

**Undo.** `POST /api/undo` and `/api/redo` without an id act on the caller's latest transaction (per origin and session); with an id, on that one. Undo writes each file's `before` content and refuses with 409, naming the later transaction, when a file's current hash isn't its `after`. Undo is itself a transaction and shows in every client. External entries can't be undone but block undo across them. The journal keeps 200 transactions.

**Routes.** `GET /api/project`, `POST /api/project/new|open|close`, `GET /api/project/files`, `/api/changes`, `/api/diagnostics`, `/api/transactions`, `/api/form`, `POST /api/buffers`, `/api/uploads`, `/api/edit`, `/api/override`, `/api/undo`, `/api/redo`, `/api/build`, `/api/deploy` (with `dry_run`), `/api/undeploy`, `/api/import`, `GET /api/deploy/status`. They live in `plumb_server::project` (`mod.rs`, `http.rs`, `mcp.rs`, `text.rs`), merged into `http.rs` with one line as `cloning` and `saves` are.

**Types** in `plumb-api` (`project.rs`, `edit.rs`): `WorkspaceMode`, `ProjectRef`, `ProjectStatus`, `ProjectPackage`, `Configuration`, `Dependency`, `DeployStatus`, `DeployPlan`, `Change`, `ResourceForm`, `FileVersion`, `EditRequest`, `EditOp`, `AssetSource`, `Transaction`, `DiagnosticDelta`, `EditConflict`, `Origin`, `TransactionSummary`, `UndoRequest`, `ProjectDiagnostic`, `Fix`, `BuildAnswer`, `ImportRequest`, `Shadowed`; `version` on `ReadAnswer`; `project` and `shadowed` on override rows. `FileChange` and `Plan` from `cloning` are reused inside `Transaction`.

**Events** on `/api/events`: `project_opened`, `project_closed`, `project_changed { project, generation, uris, files }`, `diagnostics { project, files }`, `transaction { project, id, origin, label, kind: applied | undone | redone | external | pending_editor }`, `built { project, fingerprint, ok }`, `deployed { project, folder, fingerprint }`.

**MCP.** Read tools, each with a `plumb resource` command of the same name: `project` (status, packages and their rules, the session's configuration, dependencies, fingerprint, deploy state), `changes`, `diagnostics`, `transactions`, `form` (a resource's fields with base values). Existing read tools see the project layer through the workspace; `overrides` lists the project's copy and its shadowed state, and `read` returns `version`. Write tools, listed in `project::WRITE_TOOLS` with their `plumb` verbs so the CLI test accepts them: `new_project`, `override`, `edit`, `undo`, `redo`, `build`, `add`, `import`, `rebase`, `deploy` (with the agent deploy setting, as above), and the existing `clone`, `fork`, `revert`, now journaled. An agent undoes only its own session's transactions unless it names an id. Agents may also edit project files with their own tools; those land as external transactions within the debounce.

### plumb-db: the project layer

Each open project has `.plumb/project.sqlite`, created by `plumb-db` with the user index's schema plus project tables, and attached to every pooled connection as `project`. It is disposable: deleting it costs a rebuild of well under a second, and the journal.

| Table | Holds |
|---|---|
| `package`, `entry` | One row per project package (`path = project:<package id>`, its `position` the deploy folder's scan position, else last) and its built resources, hashed like any entry |
| `blob(hash, data)` | Built resource contents and journal file contents, content-addressed |
| derived tables, `diffed`, `field_change` | As for user packages, filled only for hashes the game and user indexes don't already have; field diffs against the copy beneath |
| `dependency(package_path, mod_id)` | Links to dependency packages, which stay in the user index |
| `live_winner`, `live_ref` | Winners in project mode: project over dependencies over game |
| `over_user`, `shadowed` | Winners in your-game mode: project keys minus those a later user package defines; `shadowed` lists those packages and drives "loses in your game" |
| `source_file`, `file_key` | Each file's hash, size, mtime and `unsaved` flag; which file builds which key, both ways |
| `diagnostic` | Per file: range, severity, code, message, fixes |
| `txn`, `txn_file` | The journal: id, label, origin, session, time, state; each file's before and after hashes into `blob` |

**Resolution.** Queries resolve over "game plus upper layer". A `Layers` helper in `plumb-db` emits the SQL fragments, and each connection has TEMP views `upper_winner` and `upper_ref`. In your-game mode without a project, they are `main.live_winner` (today's behaviour). In your-game mode with a project, they are `project.over_user` over `main.live_winner`. In project mode, they are `project.live_winner` over the dependency packages' winners only. `live::not_overridden` and every query that names `main.` or `game.` directly is rewritten once to read through `Layers`. A connection materializes `temp.upper_winner` instead of the view where the latency check fails; the project and dependency rows number thousands, not millions.

**Contents.** Reading a resource goes through a `Contents` source, `Package { path, idx }` or `Blob { hash }`, behind today's `open_package` paths in `view.rs`, `mods.rs` and `query.rs`.

**Caches.** Whole-game caches (catalog, groups, mod copies, models) stay keyed by the index generation and are overlaid with the project's keys at query time, so a project edit never drops them. `Cached` gains `invalidate_keys` for entity caches, driven by `project_changed`.

**Digests.** `package.digest` for every user and game package, filled at index time, with `Index::package_by_digest`.

**Load-order check** logic (an override stack with a package placed at a given position) moves from `plumb_server::conflicts` into `plumb-db`, so the CLI build report and the daemon share it.

### plumb-project, source, build, deploy

`plumb-project` is a new crate over `plumb-source` and `plumb-db`. `plumb-source` stays file-only and builds one package at a time from the pool, its `include` patterns, variables and overlays. `plumb-server` and the CLI both use `plumb-project`; the CLI without a daemon opens the project index in process under the daemon's lock file, as `plumb index update` does.

| Module | Owns |
|---|---|
| `manifest` | `mod.toml`, dependency resolution by digest, the projects registry |
| `layer` | `ProjectLayer::refresh`: lenient build and the project index update |
| `vfs`, `watch` | Disk plus buffer overlays; `notify` watcher debounced 150 ms and held while `.git/index.lock` exists, ignoring `build/`, `.plumb/`, `.git/`; read-only git state (repository, branch, changed files) |
| `journal` | Transactions, undo and redo, external change detection |
| `policy` | `WritePolicy`, replacing `cloning::Env` and `Context::check_output` for writes |
| `build` | Stages, cache, preserve mode |
| `import` | Unpacking an installed package into a project, the fix or the replace |
| `deploy` | Deploy, undeploy, markers, an imported mod's replacement, the load-order report |
| `rebase` | Drift and three-way field merge, `.plumb/bases/` |

**Refresh.** On any change (a watcher event, a buffer update, a transaction), after the debounce, the daemon rebuilds every package in memory with `plumb_source::build_lenient`, sharing the content-addressed resource cache, so variant packages cost little more than one. A file that fails keeps its last good resources (from `file_key` and `entry`) and contributes diagnostics. The new key-to-hash map is diffed against `entry`: new blobs are inserted, new hashes derived, winners and field diffs recomputed for changed keys only, and diagnostics replaced for touched files, all in one transaction. Then `project_generation` moves and `project_changed` names the changed entities. A whole-project build takes a fraction of a second, and cross-file reach (symbols, `group.toml`, `[inherit]`, sidecars) makes per-file dependency tracking not worth having yet.

**Build stages**, each a function the CLI, daemon and tests call:

1. Resolve `mod.toml`: find each dependency by digest, failing with fixes when it is missing or different.
2. Parse each file to resources with diagnostics.
3. Materialize inheritance: clones copy inherited resources, overrides take their base from the game or a dependency.
4. Allocate and assemble: instances, `.sasm`, Sima.
5. Validate: errors block, warnings don't. `plumb check` is stages 1 to 5.
6. Omit unchanged against the bases.
7. Write the package, entries in key order, or in preserve mode the original order with stored bytes.
8. Report resources built and left out, and the load-order check.

**Cache** in `.plumb/cache/`, content-addressed. A resource's key is the hash of its input file, its sidecar, the form or compiler version and a name-context hash (the game index's build id and the dependency digests). Values are the built resource and, separately, its RefPack bytes keyed by the decompressed hash, so compression runs once per distinct content. PNG-to-DXT encoding runs once per image hash and encode settings, and is the only lossy step. `plumb build --no-cache` gives identical resources, and a test checks it. Same inputs give the same package bytes; that is a test, not a gate.

**Project fingerprint**: a hash of source file hashes, overlay hashes, dependency digests and the game index's live meta. It keys caches and answers whether the deployed build matches the files.

**Deploy** checks the project fingerprint against the build in `build/` and builds when they differ, then goes through `WritePolicy::deploy(folder)`, which allows only `Downloads/<folder>` when it is new or holds this project's marker, and a replacing import's recorded path. The CLI's `--user-dir` (global) points every command at another user folder, and tests use temporary ones only.

**Play** is `plumb game run --project <dir>`: deploy, then start the game as the player normally runs it, with all their mods. *Project only* (`--scratch`, opt-in) tests the project alone: the game starts on a scratch copy of the user folder whose `Downloads/` holds only the project's packages. Nothing in the real user folder changes, but lots and families that use other custom content can misbehave there (missing objects, clothes or hair), so the option warns first. `plumb game test --project <dir>` builds and places the packages, `ts2test-` prefixed, in a scratch root's `Downloads/` for in-game tests.

**Asset source forms**, written by extraction in their exact form, with modern forms as one-way opt-ins:

| Use | Source | Build |
|---|---|---|
| Code | `.sasm` | assembled exactly; *Convert to Sima* is opt-in and builds equivalent trees, not identical ones |
| Texture | `assets/<name>.dds`, or a `.png`, plus `txtr/<key> <name>.toml` (format, mips, LIFO split, `image = "assets/…"`) | DDS kept byte for byte. Extract writes DDS for DXT textures, so unchanged textures stay byte-exact. A PNG is encoded to DXT1, DXT3 or DXT5 with mips, which is lossy, and the person is told so when adding one |
| Strings | STR#, CTSS and TTAs TOML (canonical) | as today |
| Walls and floors | `assets/*.png` plus `pattern/<name>.toml` (catalog strings, price, material) | generates XOBJ, TXMT and TXTR with allocated GUIDs; needs a CPF text form |
| Meshes | GMDC, GMND, SHPE, CRES raw, with `.glb` export | built exactly. A glTF source form is an opt-in, one-way conversion once glTF import exists, warning what it drops (bones and morphs it can't map) |
| CAS | GZPS, 3IDR, BINX raw first, then text forms | recolours as mesh-linked shallow clones |

### CLI

Global: `-C <project>` (otherwise `mod.toml` is found upward from the working directory), `--workspace`, `--user-dir`. Existing tree commands (`build`, `check`, `fmt`, `set`) accept a project and act on all its packages; `--package <id>` narrows them, and `set --package` picks the copy to edit. The CLI's configuration is the project's defaults, or `--preset <id>`.

```
plumb
  new <dir> [--name] [--clone <object> | --override <key>… | --patch <package>…] [--dry-run]
  import <package> -o <dir> --fix|--replace   an installed mod as a fix on top or a project that replaces it
  status                               packages, problems, drift, dependencies, deploy state
  diff [<file>|<key>]                  changes against their bases (--fields, --text)
  override <key> [--copy <package>]    "edit this": fork a resource into the project
  edit --set <path>=<value> | --ops <json>   edit operations, journaled when a daemon runs
  add <file> [--as <key>]              an asset into the pool
  undo [<id>], redo
  build [--no-cache]                   every package of the project
  deploy [--preset <id>] [--dry-run] [--yes], undeploy
  rebase [<file>…] [--take ours|theirs] [--dry-run]
  dep add <pack|package>, dep rm <id>, dep update <id>
  game run --project <dir> [--scratch] play: deploy and start the game; --scratch on a scratch copy of the user folder
  game test --project <dir>              in-game tests on a scratch root
```

Modules under `crates/plumb-cli/src/commands/`: `new.rs` (new, import), `status.rs` (status, diff), `edit.rs` (override, edit, undo, redo), `deploy.rs`, `rebase.rs`, `add.rs` (add, strings), `dep.rs`. Each adds one `main.rs` variant. In the CLI, typing `plumb deploy` is the go-ahead; the first deploy of a project prints its target and asks, and `--yes` skips that for scripts. Logic lives in `plumb-project` with the plan-then-apply shape of `cloning` (`plan_*`, `--dry-run`, rollback on error).

## Use-case coverage

Status is today's master, with the CLI and API counted (the web UI edits nothing yet).

| Use case | Status | What closes it | Phase |
|---|---|---|---|
| Tuning values (BCON, OBJD, TTAB) | supported in CLI | Edit this, forms, deploy | 1 |
| Localized strings, translations | partial: format done, no grid | String grid with Translate mode, length lint | 1 |
| BHAV edited in VS Code | supported in CLI | Watcher, live check, Problems; buffers and `applyEdit` | 1, buffers 2 |
| Default replacement of a raw resource from another package | partial | *Edit this copy…* and *Replace file…* | 1 |
| Global mods and patches over another mod | partial: conflicts and fork from the game | Fork from a mod's copy, dependencies, patch load order, three-way view | 2 |
| Compatibility patch for two mods | partial | Patch for A + B template on the same machinery | 2 |
| Custom object by cloning | supported in CLI | Clone wizard, inherited and forked parts, fork on edit | 2 |
| Fixing an installed mod: bugs, conflicts, missing translations | partial: fork from a mod's copy | Import as a fix on top, or replacing the package in preserve mode | 2 |
| Moving a SimPE-made mod to Plumb | missing | Import replacing the package, preserve mode | 2 |
| Custom career | partial: clone and forms | Career schema view | 2 |
| Replace a texture | partial: decode and export | TXTR writer, image import, *Replace image…* | 3 |
| Recolours | partial: MMAT, TXMT forms | *New colour option* writing MMAT, TXMT, TXTR | 3 |
| Wall and floor textures | partial: read-only patterns | CPF form for XOBJ, pattern source form | 3 |
| Save or neighbourhood fix | partial: working copies, safe edits | Apply with backup, corruption lints, web forms ([save-editing.md](save-editing.md)) | 4 |
| Replace a mesh | partial: Rcol round trip, glb export | glTF source form | 5 |
| CAS content | missing | GZPS, 3IDR, BINX forms; CAS recolours; meshes | 5 |

## Phases

**Phase 1: overrides of existing resources.** The smallest editor that ships real mods: tuning hacks, fixes and translations.

1. `plumb-db`: the `Layers` helper and `upper_winner` with the user layer only, a pure refactor with surveys unchanged; `Contents`; `package.digest`; the project schema.
2. `plumb-project`: `mod.toml`, `-C`, multi-package build, `omit_unchanged = "base"`, `status`, `diff`; `ProjectLayer::refresh` with the lenient build, watcher and diagnostics; `WritePolicy`.
3. Journal: `/api/edit` with `SetField`, `Override`, `WriteFile`; clone, fork and revert journaled; undo and redo; events; MCP `project`, `changes`, `diagnostics`, `transactions`, `edit`, `override`, `undo`, `redo`, `build`.
4. Web: workspace picker, lock bar and Edit popover, Project view, Changes tab and change route, History, forms for OBJD, BCON and string tables, Problems with fixes, deploy chain.
5. Deploy and undeploy with markers and the load-order check; Play (`game run --project`); `game test --project`.

**First milestone, "No nightmares".** On the fixture install, from PlumbEd: open BedGlobals' "SG - Tuning - General" (BCON 0x2000), type 0 into "Nightmare Freq. %" (5 in the base game), and Apply creates the project "No nightmares" with an override folder and one forked BCON. The field shows its override bar, Changes lists one change with its field diff, and Ctrl+Z restores the base and Ctrl+Shift+Z brings it back. A fixture mod overriding the same table, as real bed tweaks do, produces the "loses in your game" warning. Deploy writes a temporary user folder's `Downloads/No nightmares/` with a marker, and the deploy chain reads *Deployed*. The same steps work from the CLI (`plumb new`, `plumb override`, `plumb set`, `plumb deploy --user-dir`) and over MCP up to the build. Gate: project fixture tests, policy refusals for the Documents pattern, and the latency check over `references`, `callers`, `search` and `resources` with a 300-resource fixture project.

**Phase 2: cloning and mod-on-mod.** Clone wizard and object pages with inherited and forked parts; *Edit this copy…*, dependencies by digest and patch load order; drift warnings with the two-way view and *Mark as updated*; import, as a fix or replacing in preserve mode; VS Code buffers and `applyEdit`; the TTAB editor; career schema view; the agent deploy setting and MCP `deploy`.

**Phase 3: images.** TXTR writer and image import, *Replace image…*, *New colour option*, then walls and floors with the CPF form.

**Phase 4: saves.** Apply with backup and corruption lints, web forms on the sim page. The Changes and History components are shared with projects.

**Phase 5: meshes and CAS.** The glTF source form and import; GZPS, 3IDR and BINX forms, CAS recolours, then CAS meshes.

**Later: rebase.** The explicit three-way rebase of drifted forks, with its three-column view.

## Open questions

1. **Deploying under a running game.** Settled statically ([deploy-live](research/deploy-live.md)): the game keeps every package open for the session with read-only sharing and reads resources from it on demand, so replacing, renaming or deleting a loaded package fails and the game never sees mixed content. Deploy defers while any target is locked ([Build, deploy, play](#build-deploy-play)). Left for the phase 1 in-game test: the lock and an unchanged old package after a failed deploy, a new file not loading until restart, the pending deploy applying when the game exits, and whether the game writes into packages it opened for write during a session.
2. **Materializing the upper layer.** Queries start on the `upper_winner` view. A cache or a materialized overlay of the project's keys follows where the latency check shows the view is too slow.

## Collections

A collection is a `.package` in the user folder's `Collections`, which loads before `Downloads`: one COLL CPF header (type, icon, strings, sort index) plus a BINX CPF and a 3IDR per member, whose second reference names the object (its instance taken to be the GUID, inferred). Names and icons are STR# and IMG in the same package. Collections alone don't make objects buyable: the ModTheSims "buyable rewards" mods also ship patch packages for the install's `TSData/Res/Catalog/Bins`. Loading gives no reason those would fail as overrides from `Downloads`, and CEP's game-folder parts differ only in registering earlier; their authors' reasons and what is untested are in [r3](research/r3-resource-loading.md#game-folder-mods). A project's collection package deploys to `Collections`, with CPF forms for COLL and BINX, and whether the Bins patches work from `Downloads` is checked when Collections are built. Everything deployed under the user folder is custom content to the game, listed in its startup dialog and switched off with it, so a kind that must count as game content (a Bins-style patch) can't be deployed and is exported instead ([r3](research/r3-resource-loading.md#the-custom-content-mark)). Projects deploy only under the user folder. Of everything a package kind could target, only Lua scripts need the install; a kind that needs it exports the file and says where it goes, and a kind that should load before the user's other mods deploys to a user-root folder that sorts before `Downloads`.
