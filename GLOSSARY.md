# Plumb

Plumb reads The Sims 2's installed content as a database and builds mods from text and asset sources. These are the words its docs, code, UI and agents use for the game's content and for authoring it.

## Where content lives

**Install**:
The game folder, holding the packs. Plumb never writes it.
_Avoid_: game directory (in UI copy)

**Pack**:
The base game or one expansion or stuff pack of the install.
_Avoid_: EP (as a general term), DLC

**User folder**:
The game's folder under Documents, holding `Downloads`, saves and data the game writes.
_Avoid_: user data root (in UI copy), My Documents

**Game setup**:
One install paired with one user folder, which Plumb reads together.
_Avoid_: installation profile

**Scratch root**:
A temporary copy of the user folder that in-game tests, and runs asked to be isolated, start the game on.
_Avoid_: test profile

**Package**:
One `.package` file, the unit the game loads.
_Avoid_: file (alone), plugin

**Resource**:
One entry of a package, named by its key.
_Avoid_: file, record, asset

**Key**:
A resource's type, group, instance and optional resource number; written as a key URI such as `plumb:BHAV/7FD46CD0/2042`.
_Avoid_: ID, TGI (in UI copy)

**Copy**:
One package's resource for a key; several packages may hold copies of one key.
_Avoid_: version (except in pack history)

**Load position**:
Where a package sits in the order the game loads packages; later wins.
_Avoid_: priority

**Override stack**:
A key's copies in load order.

**Winning copy**:
The top of an override stack, the copy the game uses.
_Avoid_: active copy, live copy (in UI copy)

**Pack history**:
Older packs' copies of resources the game reads only from the newest pack; history, never loaded.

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
Third-party content the game loads: one package in the user folder, or a known group of packages in the install (such as CEP).
_Avoid_: hack (as a general term), project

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
A package's own copy of a pool file, made by *Separate copy per package…*; shown in UI as that package's copy.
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
The copy a project file replaces or inherits: the game's, or a dependency mod's.
_Avoid_: master, original

**Override**:
A copy above another copy of the same key, replacing it in game; in a project, a file whose key equals its base's.
_Avoid_: replacement, patch (for a plain override)

**Default replacement**:
An override of a texture or mesh, changing it everywhere it is used.

**Redundant**:
Said of an override identical to the copy beneath it.
_Avoid_: dirty edit, identical to master

**Fork**:
A project file made from a base, recording the base's content hash, so it can be edited.
_Avoid_: extract (for one resource), copy

**Revert**:
Removing a fork so the base applies again.

**Drift**:
A difference between what a project recorded and what is now there: a base that changed under a fork, an installed dependency that differs from its recorded digest, or a deployment that differs from the build.

**Rebase**:
Merging a base's changes into a fork, field by field. An advanced operation run explicitly; drift otherwise ends with *Mark as updated*.

**Clone**:
A new object made from a base object, in a new group with new GUIDs, inheriting what it doesn't fork.
_Avoid_: copy, duplicate

**Inherited part**:
A resource of a clone or override folder taken from its base at build time rather than held as a file.
_Avoid_: linked

**Extract**:
Forking every resource of an object's group at once.

**Dependency**:
A pack or mod a project may use and override; a mod dependency is identified by its package content digest.
_Avoid_: master, requirement

**Package content digest**:
A hash of a package's keys and resource contents, identifying a mod regardless of its file name, place or compression.
_Avoid_: file hash, checksum

**Patch**:
A project that overrides a dependency mod's resources, and so must load after it.
_Avoid_: compatibility mod

**Conflict**:
Two or more mods holding copies of one key, where only one wins.
_Avoid_: collision (in UI copy)

**Import**:
Converting an installed package into a project, one way: a fix on top of it (a patch), or a project whose deployment replaces it.
_Avoid_: adopt, edit in place; import for an asset (that is adding it)

## Working

**Workspace**:
Which copy wins in a client's views: your game (everything installed) or a project (the game, its dependencies and the project).
_Avoid_: profile, layer, project folder

**Your game**:
The workspace that resolves everything installed as the game does.

**Active configuration**:
The configuration a client's views, edits, Play and Deploy use; per client, like the workspace.

**Loaded copy**:
The copy of a key the game loads in the workspace and active configuration; what a resource view shows unless pinned to another copy.
_Avoid_: winning version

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
A resource a project builds that differs from the copy beneath it: added, overriding or cloned.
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
Deploying a project and starting the game.
_Avoid_: test run

**Working copy**:
A copy of a saved neighbourhood that Plumb edits before applying it back; saves only.
_Avoid_: project (for saves)
