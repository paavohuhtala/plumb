# PlumbEd editor: design

PlumbEd reads the whole game and every installed mod. This document covers how it writes: how a person, an editor or an agent changes game content, and what that means for every layer from the web UI to the database. Terms are defined in [GLOSSARY.md](../GLOSSARY.md). Companion documents: [ide-design.md](ide-design.md) (daemon, layers, browsing), [formats/source-tree.md](formats/source-tree.md) (the files a project holds), [object-cloning.md](object-cloning.md) (clones, inheritance, forks), [save-editing.md](save-editing.md) (saves, which are not projects), [mod-conflicts.md](mod-conflicts.md) (conflicts and patches), [vscode-design.md](vscode-design.md).

## Purpose and principles

- **Every write goes into a project.** A project is a folder of text and asset files that builds one mod. PlumbEd has no edit mode for installed content. To change something, you override it or clone it into a project, and the game sees the change once the project is deployed.
- **A project touches only itself and its deployment.** Outside its folder, a project writes only its own deployed packages with their marker and records. Plumb's other features keep to their own folders ([guard rails](#guard-rails)).
- **Git is encouraged, not required.** Many modders aren't programmers. A project may be a git repository, and text forms keep it diffable and mergeable with standard tools, but every feature works without one. Plumb reads git state and never writes it.
- **Overrides, not edits in place.** TS2 loads every package at startup and the last copy of a key wins, so a mod changes Maxis behaviour by shipping its own copy of a resource under the same key. Plumb builds exactly those copies and leaves out anything unchanged. The original stays untouched, as in Lightroom; the project is the edit stack.
- **Files are the truth.** A form edit is a file edit, made through `toml_edit` so comments and layout survive. An edit by VS Code, an agent's file tools or `git checkout` shows in every open view. The daemon's indexes and journal are caches and conveniences over the files.
- **No unsaved state in forms.** A field commits on Enter or blur, as in Figma. Undo replaces Save. Only text editors hold unsaved changes. PlumbEd reads the files on disk, so any editor works and a save shows everywhere; an editor connected through `plumb lsp` (the VS Code extension) also shares its unsaved buffers.
- **The same rules for every client.** The web UI, VS Code, MCP and the CLI call one edit layer with one write policy. An agent can do what a person does; whether it may deploy is a setting of the machine ([agents](#guard-rails)).
- **Explain, don't decide silently.** When an override won't win in the game, when a base was updated after an override was made from it, or when a deploy would load too early, Plumb says so and proposes the fix (LOOT's rule). It never renames, reorders or merges on its own.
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
id = "bookshelf"                  # local handle for group.toml and fork sidecars
name = "Bookshelf.package"        # the file name it's distributed under; for people
version = "1.2"                  # optional, for people
content = "4f1c9a0e…"             # package content digest, 32 hex digits: the identity

[[dependencies.mod]]
id = "cozy"
name = "CozyNights.package"
content = "b20e57d1…"
optional = true                   # not needed installed; loads after it when it is

[deploy]
folder = "No nightmares"          # Downloads/<folder>/; defaults to the project name
order = "auto"                    # auto | late | "<prefix>"
```

- **External packages** are referenced the same way everywhere, by `name` and `content`: dependencies, `[[conflicts]]`, `load_after`, imports, and later mod-manager data. The name is the file name the package is distributed under on mod sites, kept for people reading the file; the content digest is the identity.
- **Package content digest** identifies a mod by what it holds, not by its file: xxh3-128 over the `(key, content hash)` pairs of its entries in key order, without the DIR. The user index stores a content hash per entry, so `plumb-db` computes the digest at index time into a `package.digest` column, and finding a dependency anywhere in the user folder is one lookup. A renamed, moved or recompressed copy still matches.
- **Multiple packages**: each `[[package]]` takes its resources from the pool with `include` patterns, and packages differ by variables and overlays. `requires` and `[[choice]]` decide which packages can be enabled together. A family of mods, a base mod and the mods built on it, or variants to choose from, is one project producing several packages, so a change to the base reaches its dependents in the same build and never drifts. Each enabled package deploys to the project's folder, and deploy orders their file names so a package loads after what it requires. Dependencies between projects are for other people's mods, which rarely change: CEP last changed in 2009.
- `plumb new` and *New project* write `mod.toml` and a `.gitignore` for `.plumb/` and `build/`, and run `git init` when git is installed and the folder isn't already inside a repository. Projects go in a projects folder setting (default `Plumb` in the user's home), never in the game's Documents folder.
- **`build/`** holds the built packages, build artifacts that are never edited. Deploy copies from it.

### Overrides

An override is a project file whose key equals a key in the game or a dependency. The file builds a copy that replaces the one beneath it.

- **Creating an override** (the file operation `fork`) writes a base's resource into a project file and records the base copy's content hash in the `.meta` sidecar. For a dependency mod's copy the sidecar names the dependency too:

  ```toml
  [fork]
  base = "7b469c1d0f6ae83c2a45b0d91e7f3342"
  from = "bookshelf"              # omitted: the game's winning version
  ```

- **Override folder**: a group folder in the base's own group, `[inherit] object` or `group` in `group.toml` (with `mod = "<id>"` when the base is a dependency's). It builds overrides under the original keys. "Edit this" makes one when needed.
- **`omit_unchanged = "base"`** in `[build]` leaves out every resource identical to its base, the game's or a dependency's. A dependency's resources are never built into the package.
- **Redundant**: a fork identical to its base. The build leaves it out, and Changes offers *Remove these files*. Forking never marks anything changed by itself, which avoids the Creation Kit's dirty edits.
- **Patch**: a project overriding a dependency mod's copy. It must load after that mod, which the deploy check enforces.
- **Required and optional dependencies**: a required dependency must be installed. An optional one (`optional = true`) needn't be, and only sets load order: the project loads after it when it's installed. The relation is per package, and in a multi-package project per pair of the project's package and the dependency's, since packages load separately. Plumb can't prove an override independent of a mod, so it never picks the relation itself; the reference check only raises problems.
- **Delete override…** deletes an override's file, so whatever loads beneath it applies again (the file operation `revert`). Its dialog lists the changes it deletes (each field with its base value; for an object, each override) and, for each resource, the version in game after: base game or pack, another package in the project, or an installed mod.

### Clones

A clone is a group folder in a new group, with new GUIDs, inheriting from a base object ([object-cloning.md](object-cloning.md)). Inherited parts follow the base, and forked parts are the project's own. Editing an inherited part's field forks it first (fork on edit) and shows a notice with Undo. The wizard writes only the identity, a new GUID and name; every other part is inherited until edited, and the UI calls a forked part *copied*. GUIDs come from the ID allocator, checked against the game, user and project indexes, and stay stable across rebuilds.

### Drift and rebase

| Drift | Detected by | Fix |
|---|---|---|
| Base drift: the base was updated after the override was created (a game-folder mod such as CEP replacing the winning game copy, a new dependency version) | sidecar `base` against the current base hash | *Compare*, then edit by hand and *Mark as updated* |
| Dependency drift: the installed dependency's digest differs from `mod.toml` | digest lookup | *Use this version*, which updates `content` and then shows base drift per file |
| Deploy drift: the deployed files differ from the current build | the launcher's install records against the build | *Deploy* |

An optional dependency that isn't installed isn't drift: the base falls back to the next version down the stack (a mod it overrode, or the base game), and the file shows "CozyNights.package isn't installed" instead. A new version of it, when installed, is dependency drift as usual.

Base drift is a warning with a view of what the base changed: each field that differs between the old and the new base, with its old, new and the file's value. The project's own edits that the base didn't touch aren't listed. Without the old base, the view falls back to the new base against the file. The person brings the file up to date by hand (in the form, VS Code or by forking again) and *Mark as updated* writes the new base hash into the sidecar. A fork always stores its base in `.plumb/bases/<hash>`, a content-addressed store, so a later rebase has the old base. Clones' inherited parts never drift: the build picks up the new base, and lineage lists what moved.

**Rebase** is an advanced operation run explicitly (`plumb rebase`, *Rebase…* on a drifted file), built after the editor's first phases. It is a three-way field merge, the source-tree counterpart of `plumb save rebase`. Ours is the field diff from the old base to the file, and theirs is the field diff from the old base to the new base, with the field paths of [ide-design.md](ide-design.md#fields-and-diffs): BHAVs by header fields and `node[i]`, string tables by index, BCONs by entry. The old base comes from `.plumb/bases/<hash>`, a content-addressed store every fork writes into, or from pack history for game resources. Changes that don't overlap are applied as `set_field` text edits, and the sidecar takes the new hash. A field both sides changed is a conflict: the file keeps ours, the sidecar keeps the old hash, and the three-way view lists it with *Take base* and *Keep mine*. Without the old base, rebase shows the new base against the file, two-way. A `.sasm` tree whose nodes changed on both sides conflicts as a whole. Sima trees always rebase two-way, since they build to equivalent trees rather than identical ones.

### Import

Import unpacks a `.package` into a project to edit: a modder moving their own mod, made in SimPE, to Plumb, someone developing a mod further, or a mod used as a template whose GUIDs and keys will change. Fixing an installed mod without taking it over (its bugs, conflicts or missing translations: ACR, say, with many strings never translated into Finnish) isn't an import: it's *Create override…* in any project, which starts from the mod's version when it wins and makes the mod a dependency, required or optional.

- **As a new project** or **into the active project**. Into the active project, the package becomes a `[[package]]` of its own, its resources unpacked into a folder its `include` covers. The folder follows the package name ("Unpacks into fair-tv/", with *Change…*) and must be new or empty, so import never overwrites or mixes with existing files. Keys the project already builds become the existing warning for two packages building one key, so nothing is merged or skipped silently.
- **The original.** When the original is in the client's profile, the dialog has a checkbox, checked by default: "Disable FairTV.package in this profile" ("…in all 3 profiles that load it" when others do too). Disabling goes through the launcher; Undeploy enables it again where the import disabled it. Unchecked, a warning line says "Both packages will load with the same resources." Nothing links the two afterwards: they are two packages, and the project's Conflicts lists the shared resources until they change or the original is disabled there (*Disable in this profile*).
- **Notes** are one line each, shown only when they apply: "The project will become a multi-package project." when it had one package, and the warning above.
- **The file name stays.** `output` is the original's file name, so the local group derived from it stays the same; renaming the package is changing `output`.
- **Preserve mode.** An imported package builds with its unchanged resources copied as stored (compressed bytes, index order), and only edited ones rewritten, as `plumb_save::rebuild` does for saves.

Import starts from a package's context menu (Sources, Mods view), *Import into this project…* or *Import as a new project…*, and from the File menu, *New project from package…* (which makes the new project active) or *Import package into this project…*. `plumb import <package> -o <dir>`, or `--into <project>`, with `--disable-original`, does the same.

Plumb never edits, replaces or deletes a package it didn't write. Disabling one in the default profile renames it to `<name>.package.disabled`, which the launcher records and enabling reverses.

### Guard rails

`WritePolicy` in `plumb-project` decides every write, for every client. It resolves paths (junctions and symlinks included) before it checks them.

| Target | Rule |
|---|---|
| Install folder: Maxis packs, pack history and game-folder mods such as CEP | Never written, by any route or flag. Changing their content is an override in a project. |
| User folder: `Downloads` | Written only by deploy (and Play): into a folder holding this project's marker (or a new one). |
| User folder: `Collections` | Written only by deploy of a project's collection packages ([Collections](#collections)). |
| User folder: `Neighborhoods` and the rest | Never written by projects. Saves change only through save-editing.md's confirmed apply. |
| Open project folders (not `.git/`) | Written by edits, builds and added assets; an import writes a new one. |
| Annotations, library and save working-copy folders | Written by their own features. |
| Scratch user-data roots | Written by in-game tests (`plumb game test`). |

In-game tests run on a scratch root and place packages only there, with the `ts2test-` prefix `plumb game test` enforces. Under `cfg(test)` the policy refuses the configured `user_dir` and the real Documents path pattern outright, and a policy test asserts both.

**Agents** follow the same table. MCP write tools take a project and refuse any other path. Deploying is a setting of the person's machine, `[agents] deploy = true` in Plumb's user config, off by default; it enables the MCP `deploy` tool and Play for agents. There is no approval step in Plumb. The CLI deploys for whoever runs it, so for an agent using the CLI its own permission system decides when deploying is fine.

### Active project and baseline

Each client has an **active project**, or none, picked in the title bar. The active project is where every edit in that client goes; two PlumbEd windows, or a person and an agent, can each have a different one.

Views, cross-references and search show what the game loads: everything in the client's [profile](#profiles-and-installs), in load order, the active project included. There is no mode that hides part of it. A project resolves its own content against its **baseline**: the base game, its packs and its dependency mods. Checks, completion, `omit_unchanged` and the version an override starts from use the baseline, so they're the same on every machine and never pick up a mod the project doesn't depend on.

Telling the project's changes from what the base game and dependencies do is per resource: a view shows a project copy against its base, field by field (*base 450*, *Reset to base*), and the override stack lists every copy with its source. Installed mods outside the baseline that win over the project are a report (*Conflicts with installed mods*). Search and reference lists can filter by source.

The active project's keys take the load position its deploy folder would have, so a view answers "which copy wins" as the game will after a deploy. The live project replaces its own deployed copy in the views, so the editor never shows the project twice.

A project with several packages is seen through the client's **active configuration**, the set of its packages enabled together. It decides which of the project's copies wins, which copy a view shows and edits, and what Play and Deploy install ([multi-package-design.md](multi-package-design.md#configurations-and-rules)). The picker in the status bar sets it, presets first. A project with one package has one configuration.

### Profiles and installs

A **profile** is a [Plumb Launcher](launcher-mvp.md) game setup: an install, a user-data root and an ordered set of packages. Everything Plumb shows about installed content is seen through one.

- **The client's profile.** Each client views one profile, picked in the status bar beside the language, like the active project. The default is the default profile. The picker lists the active project's dev profiles first, then the rest; with several installs it groups profiles under each, and with one it shows no grouping. Views, references, search, conflicts and the override stack follow it, and MCP tools take `profile`, defaulting to the session's.
- **A profile is view state.** Switching it never changes the project. The baseline stays the base game, the packs the project declares and its dependencies, so checks and the version an override starts from are the same whatever the client views.
- **Incompatible profile.** When the viewed profile doesn't suit the active project (it lacks a required dependency, or a mod in it wins over the project's overrides), the status bar's profile item has a warning and Problems says why. The client's choice still holds.
- **Checks per dev profile.** The live check runs against each of the project's dev profiles, whatever the client views, and a problem names the profiles it occurs in.
- **All packs.** Every profile loads every pack its install has. The digital editions, Ultimate Collection and Legacy Collection, include them all, apart from Legacy's missing IKEA and H&M packs, which a project that needs them declares in `packs`.

**Installs.** A machine can have several installs, such as Ultimate Collection and Legacy Collection for testing; most players have one. An install is its folder, edition, packs, game executable and default user folder, listed in `plumb.local.toml`, with the first found automatically. Each profile belongs to one install, so picking a profile picks the install. Game state, launching and game-folder deploys are per install. A project tests on another edition with a dev profile on that install.

**Indexes.** Everything that depends only on a package's content (parsed resources, content hashes, references inside a resource) is keyed by package digest and shared by every profile and install holding it. What depends on the profile is layered:

| Layer | Keyed by | Built |
|---|---|---|
| Base game and packs | install | at index time; identical pack files are indexed once |
| Mods | profile and its generation | on first use, dropped when unused |
| Project | project, over the profile | live |

`Layers` gains the mods layer between the game and the project. Analysis that crosses resources, such as a tree's effects through the trees it calls, is cached by the hashes of its inputs, so profiles share it wherever their winners agree.

**The launcher doesn't need the daemon.** Both use the `plumb-mods` crate and meet in files, never by calling each other:

- Profiles and install records are files (`profile.toml`, `installs.toml`), read directly and watched; writes take a short file lock.
- The package index is SQLite in WAL mode, which both open. Whoever needs a package first indexes it; the index can be rebuilt from the files.
- Each profile's inventory generation is in a file either side watches.
- Whichever side starts the game, or sees it running, writes the process id and profile to a state file; the other checks that the process is alive. Pending installs are in the records, and whichever side sees the game exit applies them under the lock.
- The daemon, when running, follows the same files. HTTP or MCP between the two is a later convenience.

## User experience

### Entry points

**Projects.** The title bar's project picker is a choice of *No project* (browse only) or a recent project, each shown with its folder, and searches every project in the projects folder and any opened from elsewhere; below it are *All projects*, *New project…* and *Open folder…*. Choosing *No project* only clears the client's active project; the project stays listed. The **Projects page** lists every project with its folder, package count, last deploy and last opened, all read from mod.toml and .plumb/ without opening the project. Picking a project makes it the client's active project; nothing else changes with it.

**Naming the project.** The title bar names the active project, so views, menus and dialogs don't repeat it. The name appears only where the target is in question: choosing a project, the project picker and list, and notices about a fork landing somewhere unexpected.

**Edit this.** Every read-only resource, entity part or form has a lock bar with its source ("Base game", a pack such as "Mansion & Garden", or a mod's package such as "FairTV.package"), the state *Read-only*, and one button, **Create override…**. Its reach (*References 43*, opening Find references) is a labelled fact in the view's header, since it matters whether or not the copy is the project's. Creating an override is always explicit, so a stray keystroke never makes one. Every way of creating one (lock bar, context menus, version rows, typing, the command palette) opens the same dialog, so it always reads the same; with no active project, the shared project chooser comes first.

PlumbEd names the ways of making records by what they give the user: *Create override…* (same key, replaces the original in game), *Clone…* (new keys or GUIDs, a new record that remembers its base) and *New {type}…* (from scratch, in the project's add menus rather than context menus). Override and clone share one pipeline; a clone adds re-keying in the same transaction. Underneath, the file operation is `fork` and its undo `revert` ([cli-design.md](cli-design.md)), names the UI doesn't use.

- **The dialog** is titled "Create an override of SG - Tuning - General", with "An override is a copy of the resource that replaces the original in game." below, where *override* links to its entry in the docs, then *Create override* and *Cancel*. In a project whose packages use `include`, it has a *Package* choice, defaulting to the package whose patterns already cover the file's folder, else the first enabled package. Starting from a mod's version lists each mod in its chain that isn't a dependency yet (the mod, the mods it overrides, down to the base game or the mod that added the resource) under a *Dependencies* heading with "This resource has a version in Bookshelf.package." ("versions in A and B" for several), each as a row "Require Bookshelf.package", checked by default. Unchecked, the mod becomes an optional dependency. The mod that added the resource is always required, its row checked and disabled. A mod already a dependency has no row: the first override from a package sets the relation, later ones don't ask. When the override writes more than one file (*Extract*, an object's strings in several tables), the dialog lists the file plan from the dry run. Creating it copies the version the view shows into the pool as one transaction: the winning version, the one in game, unless another is picked, and the view becomes the project's copy. No notice follows: the dialog already said what happens, and Undo is in the app menu. When that version is a mod's, the override is a patch of it, loading after it.
- **Work from outside PlumbEd** (agents, the CLI, editing files directly) shows no notices. A resource file in no package is a problem in Problems, with *Add to {package}* fixes, whoever made it.
- **With no active project**, any edit opens the shared project chooser, "Choose a project": recent projects and *New project*. Choosing a project makes it active and the edit proceeds; *New project* leads to the New project form (name, folder) with *Back* and *Create project*. Edits don't get their own variants of it.
- **Typing into a read-only field** applies nothing. It opens the same dialog titled "You need to create an override to edit this resource." The keystroke is dropped; afterwards the field has focus.
- **Starting from another version** is *Create override from this…* on its override stack row: an older pack's copy under the winner, or a mod's version that doesn't win.

**Conflict row.** When an installed mod outside the baseline loads after the project and overrides one of its overrides (installed later, or moved in load order), a row under the header names it and what it means here: "**BedTweaks.package also overrides this resource.** Your change won't show in game with your current load order." Several mods read "BedTweaks.package and 3 other mods". The row carries only resource actions; the mod's name opens its entry in the project's conflicts, where the mod actions are ([Conflicts](#conflicts)).

*Create override from this…* works from every row of an override stack, not only the winner: the Inspector's Versions section has it on each row, starting from that pack's or mod's version the same way. This is xEdit's *copy as override into*.

**Clone.** An object page has *Clone…*. Like every edit, a clone goes into the active project, and with none active the project dialog comes first. The wizard ([object-cloning.md](object-cloning.md)) starts from the object it was opened on, asks for the name in the client's language and the internal name, shows the base and new GUID as facts, and the file plan beside them. Clone applies only to an object's own resources.

**New project.** *New project…* asks for a name and a folder, and makes the project active. The folder defaults to the name's slug in the projects folder and follows the name until it's edited, with *Browse…* beside it. A folder that already holds a mod.toml is refused; a folder with other files gets a warning that they become part of the project. Work starts from the thing to change, not from a template.

**Patch two mods.** The conflict view between two mods has *Patch these conflicts*, which forks the keys they collide on into the active project and adds both mods as dependencies.

**Import.** *Import…* on a package's source page or a mod's row in the Mods view opens a dialog with a project name and folder, and:

- for an installed package: a checkbox *Disable {package} in this profile*, on by default. Unchecked, it shows the warning "Both packages will load with the same resources." The original is never replaced or backed up; in the default profile, disabling is the launcher's recorded rename.
- for a file from elsewhere, nothing more: it deploys like any project. *Import package…* in the project chooser picks such a file.

**Context menus.** Every row or tab that names a resource, entity or project file has a context menu with the actions that apply to it: browser and search rows, reference lists, override stack rows, editor tabs, and the Project view's Changes and Files.

| On | Actions |
|---|---|
| A resource or entity outside the project | *Create override…*; *Create override from this…* on a version row of the override stack; *Clone…* on an object |
| A project override | *Delete override…*, *Compare with base*, *Open in VS Code* (when its file is text), *Separate version per package…*, *Add to {package}* |
| A field in a form | *Reset to base* (when it differs), *Compare with base*, *Make this a variable* (or *Use one value for all* on a variable), *Copy value* |
| An installed package (Sources, Mods view) | *Import into this project…*, *Import as a new project…*, *Show in folder*, *Copy path* |
| An entry in the project's Conflicts | *Play without it…*, *Show in folder*, *Mark as incompatible…*, *Add as dependency*, *About load order* |
| A conflict between two mods | *Patch these conflicts* |

Menus on a keyed item end with the common read actions (*Open in new tab*, *Find references*, *Copy key*). On a target with no active project, editing actions lead to the shared project chooser as *Create override…* does.

Every menu action is a command in the one command list, so the palette reaches it too. A command acts on the focused or selected item; with none, it asks for its target (*Mark as incompatible…* asks which mod). Commands that share a name across targets carry a category in the palette ("Field: Reset to base", "Conflict: Mark as incompatible…"). Closing the palette returns focus to the item it acted on.

### Editors per resource kind

Every editor is built on one form layer. The daemon serves `ResourceForm { schema, values, base_values, changed, version, writable }` per resource. The schema comes from the same Rust form definitions that generate VS Code's TOML JSON schemas, and the web renders it with `web/src/ui/form/` (`Field`, `NumberField`, `FlagsField`, `EnumField`, `KeyField`, `GuidField`, `StringField`). Kind-specific editors wrap it.

**Override markers** (Unity prefabs, Figma instances): in a forked resource, each field that differs from its base has a tangerine bar at the left. The label's tooltip gives the base value ("Base game: 450"), and the field's context menu has *Reset to base*, which writes it, and *Compare with base*. No control shows a base value inline, so every control type works the same; tables, which have a column to spare, also keep *Reset to base* in their action column. A field whose base was updated since the override was created says so in the same tooltip. A forked resource has no bar: editable fields without a lock say it's the project's. Its header gains the fact *Overrides* (linking the version it overrides; a new record reads *New in this project* and offers *Delete…* instead) and a quiet *Delete override…*, also in the context menus. Both deletes confirm. The package that holds it is a fact too when the project has several packages. A bar comes back only when something needs attention, with its action: the base was updated ("Bookshelf.package updated Bookshelf - Interactions after you created this override. Compare the changes, update your copy, then mark it updated.", with *Compare with new base* and *Mark as updated*) or the resource is in no package (*Add to {package}*).

A fork's base is the winning game copy, game-folder mods included, so a fork of a resource CEP replaces names "CEP, game folder" as the copy beneath. Maxis packs don't change in the final game, so base drift on game content comes from game-folder mods.

**Which version a view shows.** A resource view's header names its copy. By default it's the winning version, the one the game uses with the active configuration: "In game: Advanced's version ▾". The menu is the key's override stack, the project's packages, dependency mods and each pack's copy down to the base game's; picking one pins the view to it, and *Follow winning version* unpins. Edits go to the copy the view shows, and copies from outside the project are read-only with *Create override…* ([multi-package-design.md](multi-package-design.md#which-version-a-view-shows)).

| Kind | Editor | Notes |
|---|---|---|
| OBJD, CTSS | The object page's Overview becomes a form: name, price, catalog flags, ratings, kind | `views/object/ObjectOverview.tsx` |
| STR#, TTAs, CTSS text | String grid: rows are indices, columns languages. **Translate** mode shows a source and a target language in two groups, *Untranslated (3/14)* first and *Translated (11/14)*, committing each cell on Enter and moving to the next empty one. Each string carries its context: *Used by* links each place that shows it (a pie menu entry from the TTAB, a dialog in a tree at its node, a catalog name), the focused string shows the entry's own comment, and tokens such as `$Me` are highlighted, with a lint when a translation drops one | Model and animation name tables (STR# `0x85`, `0x88`) are listed as Names and kept out of Translate mode: they are file names the game looks up, not text. An override replaces the whole table, so the fork carries every language |
| BCON (+ TRCN) | Tuning table: index, label, value (decimal or hex), readers | Readers link to cross-references |
| TTAB | Interaction list with a detail form: flags, guard and action tree pickers, autonomy, advertisements | *Add interaction* is one transaction |
| GLOB | Semi-global picker in the object's Overview | |
| BHAV, Lua | Read-only code views as today. A project copy's header offers *Open in VS Code* | Code is edited in VS Code or the configured editor |
| TXTR | Image view with *Replace image…* (drop or pick PNG or DDS), format and mips, *Export*. With a PNG source, *Format* is a choice (DXT1, DXT3, DXT5; the base's by default) | DDS and forked textures are kept byte for byte. A PNG is encoded at build, lossily, once per image hash. *Replace image…* opens a file picker; the drop target appears only while a file is dragged over the view. On a read-only texture both open the Create override dialog first |
| TXMT, MMAT | Material form: properties table, texture `KeyField`s | |
| Meshes | Model viewer, *Export glTF*; *Convert to glTF…* and *Replace mesh…* once glTF import exists | Meshes stay GMDC until converted; converting is one way and warns what the import can't carry |
| Career | A schema view over the career's BCONs and string tables: a table per level, GUID fields resolved and checked | Row labels from community editors, marked *Inferred* until confirmed in game |
| Anything else | Hex view, *Export file*, *Replace file…* | Raw passthrough |

Forms that create something with several required fields (a new interaction, a new string table) are dialogs that apply as one transaction. Every other form commits per field.

### Changes, history and undo

**The Project view.** The activity bar gains a Project view (after Sources), shown when a project is active. Its header names the project with the *Deploy* and *Play* buttons. Below it are **Changes**, grouped by entity (objects, libraries, global code, strings, textures), each row the entity name with *added*, *overrides* or *cloned*, and a dot for drift; and **Files**, the source pool on disk with a *Packages* column, where a file opens its entity view, or VS Code for code.

**The Changes tab** of the project page is Plumb's Source Control view, but it lists what the mod does rather than what's uncommitted.

- One row per change: key and name, the copy beneath ("Maxis Seasons", "Bookshelf.package"), the changed field paths ("price, catalog.flags") and drift.
- A filter: **All**, **Since deploy** (content differs from the deployed package) and, in a git repository, **Since commit**. Both compare source file hashes, so neither builds or parses packages: Since deploy against the file hashes the deploy marker records (the inputs of its fingerprint), Since commit against the HEAD tree. Field diffs are computed only for the files that differ. With several packages, rows carry the packages they're in, the list follows the active configuration, and the filter adds **All packages** and **Differs between packages**.
- Redundant forks, collapsed at the bottom with *Remove these files*.
- A row opens the change route, a field diff against the copy beneath with text and byte diffs as tabs (the existing `views/diff`). With drift it lists what the base updated, in the columns *Before*, *Now* and *This project*, with *Take new* per field and *Mark as updated*; its bar drops *Compare*, since the view is the comparison.
- **Conflicts**: one entry per package the project conflicts with, with counts, keys and the mod actions ([Conflicts](#conflicts)), reusing `views/mods/ConflictList`.

**History** is a bottom-panel tab listing the project's journal: time, origin (PlumbEd, an MCP client's name from its `clientInfo`, numbered when several run at once, VS Code, CLI, external), label and files. Ctrl+Z undoes the latest transaction of this client's session, and Ctrl+Shift+Z redoes it, so an agent's or another tab's work is never undone by accident (Figma's multiplayer rule). A row opens what the transaction changed, per file, between its before and after content: the field diff the Changes tab uses, with the text diff as a tab. A small binary change shows in a hex diff; a large one shows sizes and hashes only, for outside tools. Every file has *Save before…* and *Save after…*, whether or not it can be shown. History lists newest first, and any entry can be undone from it; undone entries stay dimmed with *Redo*. Undo refuses when a file changed since, naming the later entry on the row itself: "Can't undo: tuning.toml changed since, in Set Fun to 6 at 14:49." Edits from outside (VS Code saves, git, an agent's file tools) are journal entries labelled "External: retro.sasm" with *Restore previous*, which is JetBrains' Local History. Without git, History is the project's record. In a git repository git is the long-term history, and the project page shows the branch and "4 files changed since commit" with *Open in VS Code*. PlumbEd makes no git writes: no commit, branch or merge.

### Conflicts

A conflict is a relation between the project and another package. It is shown at two levels, each with the actions that work there: the **resource** (one key both build) and the **mod** (everything the project and that package share). Leaving a mod out and marking incompatibility work on whole packages, so they are mod actions; comparing and creating overrides work on one key. Changing another mod's load position means renaming files the project doesn't own, so it's a workaround, not a fix: it belongs to the mod manager, and conflicts here only explain and test.

| Kind | Detected | Severity |
|---|---|---|
| **Hidden by a mod**: an installed mod outside the baseline overrides keys the project builds and loads after it | Override stacks with the project at its deploy position | Warning: the change won't show in game |
| **Hides a mod**: the project loads after an installed mod and replaces its version of keys | The same stacks | Information: usually the intent, but that mod's change to those keys is gone |
| **Patch before its base**: a project that patches a dependency mod loads before it | Load positions of the project and its dependencies | Error |
| **Missing dependency**: a dependency's digest is in no installed package | The user index's `package.digest` | Error |
| **Marked incompatible**: a mod in `[[conflicts]]` is installed | Digests | Warning, never silenced |
| **GUID collision**: a clone's GUID is used by an installed object | GUID indexes | Error |
| **Shared code**: an installed mod overrides a tree that reads or calls something the project changes (ACR's *Sleep - _Loop* reads the BCON No nightmares edits) | Cross-references from the project's keys | Information, listed in the resource's references; never a problem |
| **Between the project's own packages**: two packages build one key without one requiring the other | The live check ([multi-package-design.md](multi-package-design.md#two-enabled-packages-with-the-same-key)) | Warning |

**Mod level.** Changes has a **Conflicts** section, also listed in Problems, with one entry per package: "BedTweaks.package: hides 47 of your resources, loads after yours". The entry expands to its keys. Its actions, in a menu so none reads as the fix:

- *Show in folder* and *About load order*, for moving or removing the other mod by hand;
- *Mark as incompatible…*: records `[[conflicts]]` in `mod.toml` (an [external package reference](../GLOSSARY.md) with a note), for mods that can't work together in any load order. The warning stays;
- *Add as dependency*: when the project means to build on that mod, which then belongs to the baseline and its versions become patch bases.



**Resource level.** The conflict row and the Inspector's Versions list show each mod's version of the key. Their actions: *Compare* (the field diff between the project's version and the mod's), *Create override from this…* on the mod's version (a patch, adding the dependency), and the mod's name opening its mod-level entry. Merging a mod's changes into the project's version comes later, with Rebase.

**Many keys at once.** A fork or clone that writes many resources gives one notice, "14 of these are also overridden by 3 installed mods", opening the Conflicts section, never a row per key.

### Changes from outside

Projects change under PlumbEd all the time: VS Code and other editors, an agent's file tools, `git checkout`, `git merge` and `git pull`. The watcher picks them up and the views follow, in the manner of VS Code and IntelliJ.

- **One file changed.** Open views refetch and the tab shows a brief "Updated from disk". Selection and scroll stay.
- **A field being typed in.** Forms hold no draft beyond the focused field. When that field's file changes, the field keeps the typed text and shows "Changed on disk to 140", with *Use disk value* and *Keep mine*; committing writes only that field, as a `SetField` over the new file. A change to other fields of the file applies around it.
- **Many files at once** (a branch switch, a merge, a pull). The watcher waits while `.git/index.lock` exists and until the burst is quiet, then refreshes once. History records one external entry naming the files, and one notice says "37 files changed on disk" (in a repository, "Switched to branch translations"). A tab whose entity no longer exists shows "Not in the project any more" with *Close*. Transactions from before the burst can't be undone over it, by the journal's usual rule.
- **A deleted or renamed file.** An open tab of a deleted file says "Deleted on disk" with *Restore* from the journal and *Close*. A rename that keeps the key keeps the tab.
- **A file that doesn't parse.** Plumb never shows an older version of it. Its views give way to a fallback shared by every resource type: the current text with the errors marked and listed, *Open in VS Code* at the first one, or, for a binary asset that won't decode, the error and the file. References from the file are dropped while it's broken, and references to its resource raise no errors of their own, so the broken file is the one problem. Error recovery is an enhancement on top: `.sasm` and `.sima` parsers that recover give partial views (the nodes that parse, broken spans marked) and partial references, all from the current text. Git conflict markers get their own message, "retro.sasm has merge conflicts", since text forms are resolved in a text editor like any other conflict. A form edit to such a file is refused, and the build stays blocked.
- **`mod.toml` changed.** Dependencies resolve again and the baseline refreshes; a dependency the new manifest can't find becomes a problem.
- **Changes while the daemon was off.** Opening a project compares file hashes with `source_file` and records the differences as one external entry.

### Build, deploy, play

The **deploy chain** in the status bar is the one state a person tracks: *Problems block the build*, *Not deployed*, *Deployed, out of date*, *Applies when the game closes*, *Deployed, disabled in this profile* (with *Enable*) or *Deployed*. Switching configuration after a deploy makes it *Deployed configuration differs*.

- **Live check.** The daemon rebuilds the project in memory on every change, so Problems is always current. The package itself is written only by Build, Deploy or Play.
- **Deploy** (Ctrl+Shift+B, the status bar or the project page) brings the build in `build/` up to date, then copies each package of the active configuration to `Downloads/<deploy folder>/` with a `plumb-deploy.toml` marker naming the project and each package's id and build hash, and records the build fingerprint and the configuration in `.plumb/deploys.toml`. Writing the files is Plumb Launcher's install ([launcher-mvp.md](launcher-mvp.md)): it keeps the install records with each file's hash, and places the folder so the project loads after its dependencies. A redeploy removes packages that are no longer enabled. No deploy asks, the first included: the deploy folder is the project's own, the Output panel names the files it copied, and the status bar's deploy item has *Show in folder*. A redeploy after a rename removes the files it wrote before, if their hashes still match. *Deploy on save* is an application setting, off by default. *Undeploy* removes what the deploy wrote.
- **A deployed project is a mod** of the profile ([mod-manager-design.md](mod-manager-design.md#plumb-and-agents)). The first deploy into a managed profile adds it, enabled, with the source *PlumbEd project*. Later deploys update its files and keep the player's choice: turned off in the launcher, it stays off, and the deploy chain reads *Deployed, disabled in this profile* with *Enable*. Undeploy removes the mod. In the default profile before *Manage mods*, deployed files simply load.
- **Under a running game.** The game holds every loaded package open for the session, so it can't be replaced or renamed ([deploy-live](research/deploy-live.md)). Deploy checks its targets first. If any is locked, it writes nothing and the chain reads *Applies when the game closes*; the daemon deploys when the game exits. Otherwise each package is written beside its target as `X.package.plumb-new` and renamed over it.
- **Load-order check.** Each deploy places the build at its folder's scan position and consults the override stacks. Keys where an installed mod would win become a warning: "Nointeract.package loads after this and wins: your change won't apply in your game". A patch that would load before its base is an error, with the fix "Rename deploy folder to zz Bookshelf fi": the folder is the project's own, and the order is the project's to get right. A conflict with another mod has no rename fix; it opens the conflict. An agent's deploy returns the same warnings.
- **Play** deploys and starts the game (`plumb game run --project`). The game loads mods only from the user folder's `Downloads`, so Play deploys exactly as Deploy does, to the project's deploy folder. With the game already running, Play leaves the deploy pending until the game closes.

### Problems

Project problems come from the live check, grouped by file. Each has a severity, a message, a location (file and line, or a field path) and fixes the daemon supplies: *Add Seasons dependency*, *Use this version*, *Refresh*, *Rename deploy folder*, *Remove redundant files*, *Compare*, *Mark as updated*, *Use this clone's GUID*. A fix is a transaction. Clicking a problem in a TOML file opens the entity form with the field focused; in code it opens VS Code at the line.

Errors: unparsable files, content used from outside the dependencies, missing required dependencies, a patch loading before its base, GUID collisions, guards that yield, broken package rules in `mod.toml`. Warnings: an override using resources, directly or through further references, that only an optional dependency provides ("Uses resources only CozyNights.package provides", with *Make required*), a resource file in no package, two packages building one key without one requiring the other, drift, an override that loses in your game, redundant forks, base GUIDs left in a clone.

### VS Code

VS Code edits code; PlumbEd edits data and shows code. The extension ([vscode-design.md](vscode-design.md)) talks to the same daemon through `plumb lsp`.

- Unsaved buffers (`didOpen`, `didChange`) are VFS overlays: hover, references and Problems see them, and PlumbEd's views of that file show the buffer under the tab marker "Unsaved in VS Code". Build and deploy read disk only and refuse while an overlay differs, unless asked to include unsaved buffers.
- A form or agent edit to a file VS Code holds with unsaved changes goes through LSP `workspace/applyEdit` to that editor, so nothing is overwritten. The transaction completes when VS Code saves.
- `plumb-game:` documents have a *Create override* code action, which is "Edit this" from VS Code.
- *Open in VS Code* from PlumbEd opens the project file at the node or line in view. Every resource whose project file is text (TOML, `.sasm`, `.sima`, Lua) has it in its header and its context menus; a texture or mesh, whose file is an asset, doesn't.

## Per-layer design

### Web UI

- **Menu bar**: in the browser, an emulated menu bar (File, Edit, View, Project, Help) at the left of the title bar; the desktop wrapper (Tauri, later) uses the native menu. Both, and the command palette, are built from one command list.
- **Title bar picker** (`shell/TitleBar.tsx`): the active project (*No project*, recent projects, search, *All projects*, *New project…*, *Open folder…*). It is per client and part of the client's state, not the route.
- **Activity bar**: the Project view, `shell/ProjectTree.tsx`, with the sections above. The Sources view gains a Projects section listing known projects.
- **Routes** (`route.ts`): `{ view: "project"; path; tab?: "overview" | "changes" | "history" }`, `{ view: "change"; project; key }` and `{ view: "file"; path }` for asset and raw files. Entity routes keep their key URIs. With the project's copy loaded they show it, and the location bar says "This project, overrides Maxis Seasons".
- **Components**: `ui/form/` (form fields over `ResourceForm`), `ui/EditPopover.tsx`, `ui/LockBar.tsx`, `views/strings/StringTable.tsx`, `views/tuning/BconTable.tsx`, `views/project/` (overview, changes, file plan), `views/history/`, `views/problems` (extended with project problems and fixes), dialogs for clone and import.
- **Bottom panel**: Problems, Output (Build and Deploy channels), History.
- **Inspector**: the Versions section stacks versions like layers, the winning one on top with a check. When an installed mod wins over the project, its row is on top with a warning border and icon instead; the conflict row explains it. The project's row ("This project") has its file as a link, and *Create override from this…* on other rows. The version an override was made from reads "Base", or "Base, changed since override" when it has drifted. The override is just the project's version, with no separate details.
- **Status bar**: the deploy chain, the deploy-on-save toggle, "Game running", and the branch when the project is a git repository.
- **Data flow**: every write is `POST /api/edit`; queries are keyed by URIs and refetched on `project_changed`. No form holds a draft beyond the field being typed in.

### Daemon, API and MCP

**One daemon per machine.** It serves every install and profile ([Profiles and installs](#profiles-and-installs)), opening each install's game index on first use, and holds any number of open projects. Its registry is `projects.toml` in Plumb's config folder (recent projects and the projects folder). Requests name a project with `project`, and read requests can ask for `game_only` (the game's own content, without installed mods); both are global options on `Cli` (`-C <project>`, `--game-only`) read through `Context`. `plumb lsp` and `plumb mcp` started inside a project folder bind their session to that project, and opening a project writes `.plumb/daemon.json` pointing at the daemon so they find it.

**Write API.** One endpoint, `POST /api/edit`, takes `EditRequest { project, ops: Vec<EditOp>, label, expect: Vec<FileVersion>, dry_run }` and returns a `Transaction`. Each operation resolves to file writes through `plumb-source`, and the journal applies them atomically (temp file and rename, rolling back written files on failure).

| `EditOp` | Does |
|---|---|
| `SetField { target, path, value, package? }` | One field of a file or a key (resolved through `file_key`), via `plumb_source::set_field`; `.sasm` block edits through the formatter. Without `package`, the winning version in the client's active configuration; the transaction names the copy it edited |
| `Override { key, copy?, optional? }` | "Edit this": forks the winning version, or a chosen copy from the stack, into an override folder; adds each mod of the copy's chain as a dependency, required unless named in `optional` |
| `Clone`, `Fork`, `Revert` | Today's plans from `plumb_server::cloning`, now journaled |
| `AddResource { type_id, name, form }`, `DeleteResource { key }` | A new resource file or block in the pool; delete one |
| `AddAsset { asset, kind }`, `ReplaceResource { key, asset }` | An asset (a path or an upload id from `POST /api/uploads`) into the pool; DDS textures copied, never recompressed |
| `AllocateIds { kind, count }` | GUIDs and instances, checked against all three indexes |
| `Rename { uri, name }`, `WriteFile { path, text }`, `DeleteFile { path }` | Names, and whole-text writes for clients that hold text |
| `MarkUpdated { files }`, `SetDependency { … }`, later `Rebase { files, take? }` | Drift fixes and `mod.toml` edits |

An operation that can't produce a parseable file is refused with the field. One that produces new build errors applies, since files are the truth, and `Transaction.diagnostics` lists the errors it added and removed. `dry_run` returns the same `Transaction` unapplied, which the UI shows as the file plan.

**Concurrency.** Each project has one write mutex, so operations from the web UI, LSP, MCP and the CLI serialize. Field operations re-read the file, so two clients setting different fields never conflict. Whole-text operations carry `expect: [FileVersion { path, hash }]`, and a mismatch answers 409 `EditConflict { path, expected, found, by }`. Every read of a project file or resource returns its `version`.

**Undo.** `POST /api/undo` and `/api/redo` without an id act on the caller's latest transaction (per origin and session); with an id, on that one. Undo writes each file's `before` content and refuses with 409, naming the later transaction, when a file's current hash isn't its `after`. Undo is itself a transaction and shows in every client. External entries can't be undone but block undo across them. The journal keeps 200 transactions.

**Routes.** `GET /api/project`, `POST /api/project/new|open|close`, `GET /api/project/files`, `/api/changes`, `/api/diagnostics`, `/api/transactions`, `/api/form`, `POST /api/buffers`, `/api/uploads`, `/api/edit`, `/api/undo`, `/api/redo`, `/api/build`, `/api/deploy` (with `dry_run`), `/api/undeploy`, `/api/import`, `GET /api/deploy/status`. They live in `plumb_server::project` (`mod.rs`, `http.rs`, `mcp.rs`, `text.rs`), merged into `http.rs` with one line as `cloning` and `saves` are.

**Types** in `plumb-api` (`project.rs`, `edit.rs`): `ProjectRef`, `ProjectStatus`, `ProjectPackage`, `Configuration`, `Dependency`, `DeployStatus`, `DeployPlan`, `Change`, `ResourceForm`, `FileVersion`, `EditRequest`, `EditOp`, `AssetSource`, `Transaction`, `DiagnosticDelta`, `EditConflict`, `Origin`, `TransactionSummary`, `UndoRequest`, `ProjectDiagnostic`, `Fix`, `BuildAnswer`, `ImportRequest`, `Shadowed`; `version` on `ReadAnswer`; `project` and `shadowed` on override rows. `FileChange` and `Plan` from `cloning` are reused inside `Transaction`.

**Events** on `/api/events`: `project_opened`, `project_closed`, `project_changed { project, generation, uris, files }`, `diagnostics { project, files }`, `transaction { project, id, origin, label, kind: applied | undone | redone | external | pending_editor }`, `built { project, fingerprint, ok }`, `deployed { project, folder, fingerprint }`.

**MCP.** Read tools, each with a `plumb resource` command of the same name: `project` (status, packages and their rules, the session's configuration, dependencies, fingerprint, deploy state), `changes`, `diagnostics`, `transactions`, `form` (a resource's fields with base values). Existing read tools see what the game loads with the session's project in it, or the game alone with `game_only`; `overrides` lists the project's copy and its shadowed state, and `read` returns `version`. Write tools, listed in `project::WRITE_TOOLS` with their `plumb` verbs so the CLI test accepts them: `new_project`, `edit`, `undo`, `redo`, `build`, `add`, `import`, `rebase`, `deploy` (with the agent deploy setting, as above), and the existing `clone`, `fork` (with `version` to start from a chosen version of the stack, as *Create override from this…*), `revert`, now journaled. Tool descriptions and output speak of overrides: "Created an override of BCON 0x2000". An agent undoes only its own session's transactions unless it names an id. Agents may also edit project files with their own tools; those land as external transactions within the debounce.

### plumb-db: the project layer

Each open project has `.plumb/project.sqlite`, created by `plumb-db` with the user index's schema plus project tables, and attached to every pooled connection as `project`. It is disposable: deleting it costs a rebuild of well under a second, and the journal. The journal survives daemon and editor restarts and keeps the last 200 transactions; pruning drops older ones and the blobs only they referenced.

| Table | Holds |
|---|---|
| `package`, `entry` | One row per project package (`path = project:<package id>`, its `position` the deploy folder's scan position, else last) and its built resources, hashed like any entry |
| `blob(hash, data)` | Built resource contents and journal file contents, content-addressed |
| derived tables, `diffed`, `field_change` | As for user packages, filled only for hashes the game and user indexes don't already have; field diffs against the copy beneath |
| `dependency(package_path, mod_id)` | Links to dependency packages, which stay in the user index |
| `live_winner`, `live_ref` | Winners in project mode: project over dependencies over game |
| `over_user`, `shadowed` | Winners with everything installed: project keys minus those a later user package defines; `shadowed` lists those packages and drives "loses in your game" |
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

**Play** is `plumb game run --project <dir> [--profile game|<id>]`: deploy into a [Plumb Launcher](launcher-mvp.md) profile, then start the game in it. Play always deploys first, since there's no reason to play an older build; the label stays *Play*, as Run does in IDEs, and its tooltip says it deploys. When problems block the build, Play is disabled with the problem count, like Deploy; while the game runs, it's disabled with "The game is running". Its menu, headed *Play in*, chooses the profile, kept per project, and Deploy targets the same one:

- *Dev profile* (the default): the project and its required dependencies, with its own neighbourhoods. The first Play creates it with the game's template neighbourhoods, sharing your game's Config and Cameras as every new profile does, and the Output says so. It's kept between runs. Bringing a neighbourhood in is the launcher's *Copy to profile…*, which lists the custom content it lacks.
- *Your game*: the player's own setup, all their mods and neighbourhoods. Its hint warns "Saved games may come to require this project.": a neighbourhood saved with the project's objects in it breaks without them.

**Several dev profiles** come after the first. A dev profile is a launcher profile marked as one, listed apart in the launcher's profile menu, with its own packs and mod set (base game only, all packs, a CEP setup, the player's usual mods). A project selects the dev profiles it uses; the selection is per machine, in `.plumb/`, since profiles are. The Play menu lists them above *Your game*. Since each profile's packs, mods and load order are known, the live check runs against every selected profile, and a problem names the profiles it occurs in ("BedTweaks.package wins SG - Tuning - General in All packs + CEP"). Testing without a conflicting mod is a dev profile without it, not a Play variant. `plumb game test --project <dir>` builds and places the packages, `ts2test-` prefixed, in a scratch root's `Downloads/` for in-game tests.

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

Global: `-C <project>` (otherwise `mod.toml` is found upward from the working directory), `--game-only`, `--user-dir`. Existing tree commands (`build`, `check`, `fmt`, `set`) accept a project and act on all its packages; `--package <id>` narrows them, and `set --package` picks the copy to edit. The CLI's configuration is the project's defaults, or `--preset <id>`.

```
plumb
  new <dir> [--name]
  import <package> -o <dir>             a package as a project; an installed one is replaced on deploy
  status                               packages, problems, drift, dependencies, deploy state
  diff [<file>|<key>]                  changes against their bases (--fields, --text)
  override <key> [--copy <package>]    "edit this": fork a resource into the project
  edit --set <path>=<value> | --ops <json>   edit operations, journaled when a daemon runs
  add <file> [--as <key>]              an asset into the pool
  undo [<id>], redo
  build [--no-cache]                   every package of the project
  deploy [--preset <id>] [--dry-run], undeploy
  rebase [<file>…] [--take ours|theirs] [--dry-run]
  dep add <pack|package>, dep rm <id>, dep update <id>
  game run --project <dir> [--profile game|<id>]  play: deploy into the profile (default: the project's dev profile) and start the game
  game test --project <dir>              in-game tests on a scratch root
```

Modules under `crates/plumb-cli/src/commands/`: `new.rs` (new, import), `status.rs` (status, diff), `edit.rs` (override, edit, undo, redo), `deploy.rs`, `rebase.rs`, `add.rs` (add, strings), `dep.rs`. Each adds one `main.rs` variant. In the CLI, typing `plumb deploy` is the go-ahead, and it prints the files it copied. Logic lives in `plumb-project` with the plan-then-apply shape of `cloning` (`plan_*`, `--dry-run`, rollback on error).

## Use-case coverage

Status is today's master, with the CLI and API counted (the web UI edits nothing yet).

| Use case | Status | What closes it | Phase |
|---|---|---|---|
| Tuning values (BCON, OBJD, TTAB) | supported in CLI | Edit this, forms, deploy | 1 |
| Localized strings, translations | partial: format done, no grid | String grid with Translate mode, length lint | 1 |
| BHAV edited in VS Code | supported in CLI | Watcher, live check, Problems; buffers and `applyEdit` | 1, buffers 2 |
| Default replacement of a raw resource from another package | partial | *Create override from this…* and *Replace file…* | 1 |
| Global mods and patches over another mod | partial: conflicts and fork from the game | Fork from a mod's version, dependencies, patch load order, three-way view | 2 |
| Compatibility patch for two mods | partial | *Patch these conflicts* in the conflict view | 2 |
| Custom object by cloning | supported in CLI | Clone wizard, inherited and forked parts, fork on edit | 2 |
| Fixing an installed mod: bugs, conflicts, missing translations | partial: fork from a mod's version | *Create override…* from the mod's version, or Import to take the mod over | 2 |
| Moving a SimPE-made mod to Plumb | missing | Import, preserve mode, disabling the original | 2 |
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
4. Web: project picker, Projects page, lock bar with Create override…, the conflict row and the project chooser, Project view, Changes tab and change route, History, forms for OBJD, BCON and string tables, Problems with fixes, deploy chain.
5. Deploy and undeploy with markers and the load-order check; Play (`game run --project`); `game test --project`.

**First milestone, "No nightmares".** On the fixture install, from PlumbEd: open BedGlobals' "SG - Tuning - General" (BCON 0x2000), click *Create override…*, create the project "No nightmares" from the project chooser, which writes the BCON into an override folder, then type 0 into "Nightmare Freq. %" (5 in the base game). The field shows its override bar, Changes lists one change with its field diff, and Ctrl+Z restores the base and Ctrl+Shift+Z brings it back. A fixture mod overriding the same table, as real bed tweaks do, produces the "loses in your game" warning. Deploy writes a temporary user folder's `Downloads/No nightmares/` with a marker, and the deploy chain reads *Deployed*. The same steps work from the CLI (`plumb new`, `plumb fork`, `plumb set`, `plumb deploy --user-dir`) and over MCP up to the build. Gate: project fixture tests, policy refusals for the Documents pattern, and the latency check over `references`, `callers`, `search` and `resources` with a 300-resource fixture project.

**Phase 2: cloning and mod-on-mod.** Clone wizard and object pages with inherited and forked parts; *Create override from this…*, dependencies by digest and patch load order; drift warnings with the drift view and *Mark as updated*; import in preserve mode; VS Code buffers and `applyEdit`; the TTAB editor; career schema view; the agent deploy setting and MCP `deploy`.

**Phase 3: images.** TXTR writer and image import, *Replace image…*, *New colour option*, then walls and floors with the CPF form.

**Phase 4: saves.** Apply with backup and corruption lints, web forms on the sim page. The Changes and History components are shared with projects.

**Phase 5: meshes and CAS.** The glTF source form and import; GZPS, 3IDR and BINX forms, CAS recolours, then CAS meshes.

**Later: rebase.** The explicit three-way rebase of drifted forks, with its three-column view.

## Open questions

1. **Deploying under a running game.** Settled statically ([deploy-live](research/deploy-live.md)): the game keeps every package open for the session with read-only sharing and reads resources from it on demand, so replacing, renaming or deleting a loaded package fails and the game never sees mixed content. Deploy defers while any target is locked ([Build, deploy, play](#build-deploy-play)). Left for the phase 1 in-game test: the lock and an unchanged old package after a failed deploy, a new file not loading until restart, the pending deploy applying when the game exits, and whether the game writes into packages it opened for write during a session.
2. **Materializing the upper layer.** Queries start on the `upper_winner` view. A cache or a materialized overlay of the project's keys follows where the latency check shows the view is too slow.

## Collections

A collection is a `.package` in the user folder's `Collections`, which loads before `Downloads`: one COLL CPF header (type, icon, strings, sort index) plus a BINX CPF and a 3IDR per member, whose second reference names the object (its instance taken to be the GUID, inferred). Names and icons are STR# and IMG in the same package. Collections alone don't make objects buyable: the ModTheSims "buyable rewards" mods also ship patch packages for the install's `TSData/Res/Catalog/Bins`. Loading gives no reason those would fail as overrides from `Downloads`, and CEP's game-folder parts differ only in registering earlier; their authors' reasons and what is untested are in [r3](research/r3-resource-loading.md#game-folder-mods). A project's collection package deploys to `Collections`, with CPF forms for COLL and BINX, and whether the Bins patches work from `Downloads` is checked when Collections are built. Everything deployed under the user folder is custom content to the game, listed in its startup dialog and switched off with it, so a kind that must count as game content (a Bins-style patch) deploys into the install instead ([r3](research/r3-resource-loading.md#the-custom-content-mark)). Of everything a package kind could target, only Lua scripts and Bins-style patches need the install; they deploy there, and Plumb replaces or removes only game-folder files it placed itself that still match their recorded hash ([multi-package design](multi-package-design.md#deploy)). A kind that should load before the user's other mods deploys to a user-root folder that sorts before `Downloads`.
