# Plumb

Plumb reads The Sims 2's installed content as a database and builds mods from text and asset sources. These are the words its docs, code, UI and agents use for the game's content and for authoring it.

## Where content lives

**Install**:
A game folder, holding the packs: Ultimate Collection or Legacy Collection. A machine can have several. Plumb writes into it only for game-folder deploys, through install records.
_Avoid_: game directory (in UI copy)

**Pack**:
The base game or one expansion or stuff pack of the install.
_Avoid_: EP (as a general term), DLC

**User folder**:
The game's folder under Documents, holding `Downloads`, saves and data the game writes.
_Avoid_: user data root (in UI copy), My Documents

**Profile**:
A Plumb Launcher game setup: one install, a user-data root and an ordered set of packages. Each client views one; it's view state and never changes a project. The default profile is the player's own setup.
_Avoid_: game setup, installation profile

**Dev profile**:
A profile marked for testing projects, hidden from the launcher's home by default. A project selects the dev profiles it uses, per machine, and is checked against each.

**Scratch root**:
A temporary copy of the user folder that in-game tests start the game on.
_Avoid_: test profile, scratch copy (in UI copy)

**Package**:
One `.package` file, the unit the game loads.
_Avoid_: file (alone), plugin

**Resource**:
One entry of a package, named by its key.
_Avoid_: file, record, asset

**Key**:
A resource's type, group, instance and optional resource number; written as a key URI such as `plumb:BHAV/7FD46CD0/2042`.
_Avoid_: ID, TGI (in UI copy)

**Version**:
One package's resource for a key; several packages may hold versions of one key, and they usually differ. Unrelated to a mod's version number.
_Avoid_: copy (in UI copy)

**Load position**:
Where a package sits in the order the game loads packages; later wins.
_Avoid_: priority

**Override stack**:
A key's versions in load order.

**Winning version**:
The top of an override stack, the version the game uses, with everything installed and the active configuration; what a resource view shows unless pinned to another version. UI copy says *Wins* where mods compete ("Wins: BedTweaks.package") and *In game* on a resource view.
_Avoid_: loaded version (every package is loaded; records override each other), active version, live version, current version

**Pack history**:
Older packs' versions of resources the game reads only from the newest pack; history, never loaded.

**Provenance**:
Whether an install package is Maxis's own, a Maxis file replaced by a mod, a mod's addition, or unknown.

**Maxis content**:
Install packages whose provenance is Maxis's own.
_Avoid_: vanilla, EA files

**Entity**:
What a person thinks of as one thing (an object, library, tree, string table, career), made of resources.

**Library**:
A semi-global group or the global group of shared code and tuning.
_Avoid_: semiglobal (as a noun in UI copy)

## Mods and projects

**Mod**:
Third-party content the game loads, released as one thing: one package or many, in the user folder or the install. ACR is one mod of dozens of packages; CEP is one mod with packages in both places.
_Avoid_: hack (as a general term), project

**Library** (in Plumb Launcher):
Where the launcher keeps every mod's files as released, shared by all profiles. PlumbEd's *library* is the code sense above; each tool uses the word only in its own sense.

**Save**:
One set of neighbourhoods in Plumb Launcher, with the bins and caches the game keeps beside them. A save belongs to one profile.
_Avoid_: save game, save file (a save is a folder of many files)

**Part**:
A piece of a mod switched on or off as one in Plumb Launcher: a package, or an archive or folder of packages.
_Avoid_: component, option, sub-mod

**Project**:
A folder of text and asset files with a `mod.toml`, often a git repository, which builds one mod as one or more packages.
_Avoid_: mod, workspace, package

**Source pool**:
A project's text and asset files, each resource once at its canonical path, which every package of the project builds from.
_Avoid_: source tree (for a project's files), unpacked package

**Group folder**:
One group of a source pool.

**Package** (in a project):
One output of a project, built from the pool files its `include` patterns name, with its own id.

**Variable**:
A named field value set per package, made by *Make this a variable*.

**Overlay**:
A package's own copy of a pool file, made by *Separate version per package…*; shown in UI as that package's version.
_Avoid_: diverge, fork (for this)

**Requires**:
A package's rule that enabling it enables the listed packages, which load first.
_Avoid_: needs (a Sim's needs), depends on (for packages within a project)

**Choice**:
A set of a project's packages of which exactly one is enabled, or at most one when it has a None option.
_Avoid_: exclusive group

**Variant**:
One of a choice's packages.

**Configuration**:
A set of a project's packages enabled together, which the rules allow.
_Avoid_: profile, variant (for a set)

**Preset**:
A named configuration in `mod.toml`.

**Base**:
The version a project file replaces or inherits: the game's, or a dependency mod's.
_Avoid_: master, original

**Override**:
A copy of a resource, under the same key, that replaces the original in game. The game loads every package, and of the versions of a key, the one in the package loaded last wins, so an override shows only if its package loads after the original's and after every other mod overriding that key: overrides are where load-order conflicts come from. In a project, a file whose key equals its base's; it starts from the version the view shows, the winning one unless another is picked, and remembers it. PlumbEd's action is *Create override…*, its undo *Delete override…*.
_Avoid_: replacement, patch (for a plain override), fork (in the UI)

**Default replacement**:
An override of a texture or mesh, changing it everywhere it is used.

**Redundant**:
Said of an override identical to the version beneath it.
_Avoid_: dirty edit, identical to master

**Fork**:
The file operation under *Create override…* and clone parts: a project file made from a base, recording the base's content hash, so it can be edited. A CLI and MCP verb (`plumb fork`); PlumbEd doesn't show it.
_Avoid_: extract (for one resource), copy

**Revert**:
The file operation that deletes a forked file, so the part is inherited again or the override goes (`plumb revert`). PlumbEd says *Delete override…*.

**Drift**:
A difference between what a project recorded and what is now there: a base updated after the override was created (UI copy: *Base updated*), an installed dependency that differs from its recorded digest, or a deployment that differs from the build.

**Rebase**:
Merging a base's changes into a fork, field by field. An advanced operation run explicitly; drift otherwise ends with *Mark as updated*.

**Clone**:
A new object made from a base object, in a new group with new GUIDs, inheriting what it doesn't fork. It remembers its base.
_Avoid_: copy, duplicate

**Inherited part**:
A resource of a clone or override folder taken from its base at build time rather than held as a file.
_Avoid_: linked

**Extract**:
Forking every resource of an object's group at once.

**Dependency**:
A pack or mod a project may use and override; a mod dependency is an external package reference. A **required** dependency must be installed. An **optional** one needn't be and only sets load order: the project loads after it when it's installed. The relation is per package.
_Avoid_: master, requirement

**External package reference**:
How a project names a package outside it (dependencies, incompatibilities, load order, mod-manager data): the file name it's distributed under, for people, and its package content digest, the identity.
_Avoid_: mod id, path

**Package content digest**:
A hash of a package's keys and resource contents, identifying a mod regardless of its file name, place or compression.
_Avoid_: file hash, checksum

**Patch**:
A project that overrides a dependency mod's resources, and so must load after it.
_Avoid_: compatibility mod

**Conflict**:
Two or more mods holding versions of one key, where only one wins. Mods that can't work together in any load order are **incompatible**, recorded in `[[conflicts]]`.
_Avoid_: collision (in UI copy)

**Import**:
Unpacking a package into a project, as a new project or a package of the active one, optionally disabling the original in the profile. Afterwards the two are unrelated packages. Fixing a mod without taking it over is overriding its resources, not importing it.
_Avoid_: adopt, edit in place; import for an asset (that is adding it)

## Working

**Active project**:
The project a client's edits go to, picked in the title bar; each PlumbEd window and each agent has its own. Editing needs one.
_Avoid_: current project, target project

**Baseline**:
What a project's own content resolves against: the base game, the project's packs and its dependency mods. Checks, completion and the version an override starts from use it.
_Avoid_: workspace, your game, profile

**Active configuration**:
The configuration a client's views, edits, Play and Deploy use; per client, like the active project.

**Layer**:
Which store a package is in (game, user content, project); a data-model term, never UI copy.

**Edit**:
One operation on a project's files, such as setting a field or forking a resource.
_Avoid_: change (for the operation)

**Transaction**:
The edits one action makes, applied together and undone as one step.
_Avoid_: commit

**Journal**:
A project's list of transactions, including changes made from outside Plumb.
_Avoid_: undo log

**Change**:
A resource a project builds that differs from the version beneath it: added, overriding or cloned.
_Avoid_: diff, modification, pending change

**Live check**:
The build the daemon keeps running in memory on every edit, to report problems.

**Problem**:
An error or warning about a project, with its location and fixes.
_Avoid_: issue, lint (in UI copy)

**Build**:
Turning a project's source pool into its packages.

**Deploy**:
Bringing a project's build up to date and copying the active configuration's packages into the project's folder in the user folder's `Downloads`, marked as the project's.
_Avoid_: install, publish

**Deployment**:
A project's packages as deployed, with the marker naming the project.

**Play**:
Deploying a project into a profile, its dev profile or your game, and starting the game in it.
_Avoid_: test run

**Working copy**:
A copy of a saved neighbourhood that Plumb edits before applying it back; saves only.
_Avoid_: project (for saves)
