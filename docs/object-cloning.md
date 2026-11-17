# Object cloning

Making a new object from an existing one. A clone gets its own identity (GUIDs, name, catalog entry) and inherits everything else from its **base** until the author forks a part to change it. The same model later covers CAS items.

Companion documents: [formats/source-tree.md](formats/source-tree.md#inheritance) (the layout clones build from), [ide-design.md](ide-design.md) (projects, entities, transactions), [sima-design.md](sima-design.md) (interactions, `wrap`, library declarations), [research/r5-previews.md](research/r5-previews.md) (the object → model → material chain).

Tags: **Confirmed** means established in RE or in game, with a link; **Inferred** means neither, and needs a test before the design leans on it.

## How the community clones objects

### SimPE's Object Workshop

The Object Workshop is the reference behaviour (`SimPe Toolbox/Workshop.cs`, `SimPe Toolbox Workshops/ObjectWorkshopHelper.cs`, `SimPe Scenegraph/ObjectCloner.cs`, `FixObject.cs`). It has two modes.

**Color Options** builds a recolour: a package of MMATs, TXMTs and TXTRs for the original object. The MMATs keep the original's `objectGUID`, so the swatches appear on the original; each swatch gets a new random `family` UUID.

**Clone** copies every resource in the object's group, then walks the scenegraph from the model names (STR# `0x85`) and copies CRES, SHPE, GMND, GMDC, TXMT, TXTR and LIFO. Options and defaults:

| Option | Default | Effect |
|---|---|---|
| Set custom group | on | Scenegraph resources go to `0x1C050000`, the rest to the package's local group `0xFFFFFFFF` |
| Fix cloned files | on | Renames every scenegraph resource with a unique suffix after the first part of its name, prefixes references with `##0x1c050000!`, recomputes instances from the new names, gives MMATs new `family` UUIDs |
| Remove useless files | on | Deletes duplicate MMATs. It also means to delete MMATs whose TXMT or CRES isn't in the package, but that test (`Length < 0`) never holds |
| Pull only default colour | on | Copies only the MMATs marked `defaultMaterial` |
| Create a stand-alone object | off | Also copies the materials the mesh borrows from a parent model (`tsMaterialsMeshName`) and removes references to them |
| Pull wallmasks, Pull animations | on, off | Copies the wall cutout meshes and the animations named in the object's STR# tables |

The Workshop never changes GUIDs. The author sets them in the OBJD editor, whose *Get GUID* button asks an online registry behind an account (in practice people type random values), and then presses its *Update MMATs* button to point the package's swatches at the new GUID; skipping that step leaves them on the original. SimPE also copies state-matched materials (`_clean`/`_dirty`, `_lit`/`_unlit`, `_on`/`_off`) and the TXMTs of slave subsets.

### Kinds of clone

| Term | Meaning |
|---|---|
| Recolour | New swatches for an existing object: MMAT + TXMT + TXTR naming its GUID. No new object |
| Clone | A new object (new GUID) from an existing one, usually with its own copy of the mesh |
| Standalone | A clone that needs no other package: it carries the mesh and every material, borrowed ones included |
| Recolourable | An object whose subsets are listed in the GMND's `tsDesignModeEnabled` and have MMATs, so players can pick swatches |
| Master/slave subsets | Inside one model, `tsDesignModeSlaveSubsets` maps a master subset to slaves; a slave's TXMT is the master's with `_<master>_` replaced by `_<slave>_` ([r5](research/r5-previews.md#from-object-to-resources)). A swatch for the master needs the slave TXMTs too |
| Master/slave objects ("repository") | Several objects share one master package's mesh and textures: slaves carry no geometry and name the master's resources. How slaves pick up swatches made for the master is community practice not checked here. SimPE's cloner leaves MMATs that name GUIDs outside the package alone, with a comment that rewriting them broke slave objects |

### Pitfalls

| Pitfall | Cause | Plumb's answer |
|---|---|---|
| Clone replaces or hides the original | GUID left unchanged; of OBJDs sharing a GUID the game uses the last loaded, and `Res/Overrides` wins over Downloads ([objd.md](formats/objd.md#objects-sharing-a-guid), **Confirmed**) | GUIDs are allocated at clone time, checked against the game and user-content indexes, and pinned in the files; a clone that inherits its base's GUID fails the build |
| Two creators' objects collide | Random 32-bit GUIDs; with hundreds of thousands of custom objects some collisions are certain | The check covers what is installed; derivation from the name is deterministic, so a rebuild keeps its GUIDs |
| Editing a clone breaks every lamp | The clone package carries an edited semi-global tree, which overrides the library for every object using it | Clones never include semi-global groups unless the author forks the library; a semi-global file in a project is a warning naming the objects it affects |
| Clone has one colour option or none | Swatches name the original's GUID until *Update MMATs* runs; "Pull only default colour", on by default, drops the rest | The build re-keys every swatch of the base to the clone's GUIDs |
| Other creators' recolours are missing | They name the original's GUID | Not inherited ([decisions](#decisions)) |
| Missing or wrong materials | Renamed scenegraph names not updated everywhere (SHPE parts, TXMT texture names, STR# `0x85`/`0x88`); borrowed parent materials missing on a non-standalone clone | Meshes and materials stay shared by name until forked; a reference that resolves to nothing is a build error |
| Clone code still refers to the original | Private trees test or create objects by the original's GUID | Reported per site with a retarget fix ([below](#code-that-names-the-base)) |
| Broken semi-global link | SimPE misreads the C-string GLOB layout (`CurtainGlobals`) and drops the padded layout's filler ([small-resources.md](formats/small-resources.md#glob)) | GLOBs are inherited as bytes |
| Two clones conflict on every private tree | Local-group resources are keyed by the package's file stem, so two packages with the same file name share a group ([resource-types.md](formats/resource-types.md#how-a-packages-local-group-is-derived), **Confirmed**) | Lint against installed packages with the same stem |
| OBJD bytes change on save | SimPE rebuilds the trailing name from the filename and drops trailing bytes ([objd.md](formats/objd.md#round-trip-notes)) | Text forms round-trip exactly |

## What a clone is made of

How the game finds each part of an object decides whether a clone can share it or needs its own copy.

| Part | Found by | A clone |
|---|---|---|
| OBJD and its NREF | GUID; the NREF shares the OBJD's key | Own copy, always: new GUIDs, name, NREF |
| Private BHAVs, OBJf, TTAB/TTAs, STR#, CTSS, BCON, SLOT, TPRP, FWAV, GLOB | The OBJD's group, by instance ([resource-types.md](formats/resource-types.md#scope-by-instance-range-bhav-bcon-tprp-trcn), **Confirmed**) | Copied into the clone's group at build time, byte for byte, unless forked |
| Semi-global trees and constants | The library the GLOB names | Shared by name |
| Global trees | Group `0x7FD46CD0` | Shared |
| Model (CRES → SHPE → GMND → GMDC) | Name in STR# `0x85` entry 1, hashed to a key ([scenegraph.md](formats/scenegraph.md#object-to-mesh), **Confirmed**) | Shared by name |
| Materials (TXMT) and textures (TXTR, LIFO) | Names in SHPE parts and TXMT properties | Shared by name |
| Colour options (MMAT) | `objectGUID` ([small-resources.md](formats/small-resources.md#mmat)) | Copied with the clone's GUID, re-keyed at build time |
| Animations, sounds, effects | Names in STR# tables | Shared by name |

So a clone shares its model, materials, textures, animations and libraries with the base in the game itself, and its group's resources in the source tree only: in the built package those are copies under the clone's group.

## Shallow and deep

### Inheritance in the source tree

A clone is a group folder whose `group.toml` names a base. The files in the folder are the clone's own resources; every other resource of the base's object is inherited.

```toml
# objects/trottco-retro-deluxe/group.toml
group = 0xFFFFFFFF
semiglobal = "TelevisionGlobals"

[inherit]
object = 0x3738A2E9        # the base's lead GUID: Trottco 27" MultiVid IV
recolors = "all"           # "all", "default" or "none"
```

```
objects/trottco-retro-deluxe/
├── group.toml
├── objd/41A9 trottco-retro-deluxe.toml       # new GUID, name, price
├── objd/41A9 trottco-retro-deluxe.toml.meta  # the base copy it was forked from
└── ctss/07D0 catalog.toml                    # name and description
```

The same clone written deep is 27 files: every BHAV, BCON, string table, OBJf, SLOT, TTAB, TTAs and MMAT as text. Both build the same package.

- `object` is the base's lead GUID. It resolves through the project's effective view: the game, the project's dependencies and the project itself, never other installed mods ([ide-design.md](ide-design.md#dependencies)). A base from a pack or a mod needs that dependency, like any other use of its content. A base inside the project gives clone-of-clone chains; a cycle is an error.
- The inherited set is the base object's group minus the OBJDs, OBJfs and NREFs of other objects in that group. For a multi-tile object, every tile comes along; each tile's OBJD must be forked, since it carries a GUID.
- `exclude = ["OBJD/41AB", "MMAT/2E1A4DE8"]` leaves inherited resources out, for a multi-variant group or an unwanted swatch.
- `recolors` picks which of the base's MMATs are re-keyed: all of them, the ones marked `defaultMaterial`, or none.
- A shallow clone needs the base to build: the configured install for game objects, the dependency's package for mod objects. Its repository then holds no game data.

### What the build does

For a group folder with `[inherit]`:

1. **Materialize.** Every inherited resource is copied from the base's effective copy into the folder's group under the same type, instance and resource word, as decompressed bytes. Group resources hold no group IDs (BHAV scope is by instance range, GLOB names its library by name), so the copy needs no change. Copies are keyed by the base's content hash and cached.
2. **Re-key colour options.** Every MMAT in the effective view whose `objectGUID` is a base tile's GUID is copied with the matching clone tile's GUID, into the folder's group under its own instance (the next free one on a clash). Its `family` UUID is derived from the clone's GUID and the old family, so each rebuild gives the same one. Either a fresh or the base's family works: the game keys colour options by `objectGUID` and model name first, so families never meet across objects. A clone whose re-keyed MMATs kept the base's families showed its own default in game, and the base kept its own (**Confirmed**, (research/r7-cloning.md#colour-options)). A fresh one matches what SimPE does. MMATs from a dependency recolour package come along, so a clone can inherit swatches the base gets from a declared mod.
3. **Overlay.** A file in the folder replaces the inherited resource with the same type and instance. Files without an inherited counterpart add resources.
4. **Check.** Errors: a tile whose OBJD is inherited (it would carry the base's GUID), a GUID the game uses, a base that doesn't resolve. `plumb clone` and `plumb fork` also check new GUIDs against user content. Warnings: code naming a base GUID, a fork identical to its base (*Revert*), a fork whose base has changed since (below).

`omit_unchanged` doesn't apply: the clone's group is new, so nothing beneath it would supply the inherited resources.

### Forking

Forking a part writes its text form into the clone's folder, from where it is edited like any file. It is incremental: one resource at a time, whenever the author wants to change it.

- The fork's `.meta` sidecar records the content hash of the base copy it came from: `[fork] base = "…"`. When the base's effective copy changes (a dependency updates, a clone-of-clone's base is edited), the build warns and `lineage` marks the part, and the IDE offers a three-way field diff ([ide-design.md](ide-design.md#fields-and-diffs)): base then, base now, the fork.
- Fork-time fix-ups: an OBJD fork gets its new GUID, filename, NREF and the GUID fields that name the base's own tiles (selectors, proxy, job object); `original_guid` becomes the base's GUID when it is zero. A CTSS fork gets the name as string 0 and the description as string 1 in every language. Other forks are verbatim.
- **Revert** deletes the file, so the part is inherited again.
- **Deep** is everything forked: `plumb clone --deep` at creation, *Make independent* later. Dropping `[inherit]` after that leaves an ordinary source tree. The package doesn't change at any step.

**Parity**: for any clone, the shallow tree, the same tree with every part forked, and the deep tree written at creation build the same resources. Forked name tables are compared by their US English strings, since source trees store them that way ([source-tree.md](formats/source-tree.md#string-tables)).

### Placement

**Own group** (the default): the clone's OBJDs and copies live in the package's local group. It is independent of the base: overrides of the base's group, by the author or another mod, don't reach it. The cost is a copy of every group resource and no inherited fix mods.

**Base group** ("variant", later): the clone adds its OBJD, OBJf, NREF and CTSS under new instances in the base's own group, as Maxis does for multi-variant objects, and shares private trees, TTAB and strings at run time, including fix mods for them. The package is a few resources. Forking a group resource then needs a new instance that only the clone's OBJD names (TTAB through field `0x07`, CTSS through `0x29`, SLOT through `0x14`), and code can't be forked or wrapped without affecting the base. A Downloads OBJD in a Maxis group loads and can be created; it needs its own OBJf to be placed, and takes the colour options naming its own GUID (**Confirmed** in game, (research/r7-cloning.md#base-group-variants)). The model is entry *default graphic* (field `0x48`) of the group's STR# `0x85` (**Confirmed** by RE and corpus). So a variant with its own model overrides the Maxis STR# `0x85` with an extra entry: the variant then shows its model and the base keeps its own. Another mod overriding the same STR# replaces it whole, so the later-loaded package's entries win and the other mod's variant shows the wrong model (**Confirmed** in game, [r7](research/r7-cloning.md#base-group-variants)). A variant sharing the base's model needs nothing.

### Overrides

An override is the same mechanism without a new identity: a group folder in the base's own group, with `[inherit]` naming the base. Most fixes and behaviour mods are overrides, a BHAV under its own key in its own group. The game already holds every inherited resource under the same keys, so the build copies and re-keys nothing: the folder's files are the forks, under the original keys. Forks keep the base's GUIDs, so no tile has to fork its OBJD, and a resource a fork builds as the game has it, such as a BCON's unchanged TRCN labels, is left out of the package. `fork` writes the game's copy verbatim and `revert` deletes the file.

`plumb extract` writes the deep form of an override: every resource of the group as a file, with `omit_unchanged = "game"` leaving the unchanged ones out at build time. A deep and a shallow override with the same forks build the same package, the parity clones have. Overrides of a semi-global or the global group, which no object names, take `[inherit] group = 0x…` in place of `object`.

### Meshes and textures

A clone shares the base's model and materials by name, so the package carries none of them and no texture is copied, let alone recompressed.

- A new colour option is a new MMAT, a TXMT in text form and, when it needs one, a TXTR from an image file, compressed once when its content hash changes. A TXMT may name the base's textures.
- New materials go in group `0x1C050000` with `##0x1c050000!` names and a suffix derived from the clone, as the community does. An MMAT `name` of `##0x1c050000!plumbtest_…` reached a TXMT in group `0x1C050000` from Downloads, and one naming a missing TXMT renders black (**Confirmed** in game, (research/r7-cloning.md#material-names)).
- Forking the model (new CRES, SHPE, GMND, GMDC under new names, STR# `0x85` pointing at them) waits for mesh editing. Forking a TXTR copies its bytes, still compressed.
- *Make standalone* forks the materials the mesh borrows through `tsMaterialsMeshName` and the slave subsets' TXMTs, for a base whose borrowed materials come from a package the players may not have.

## Flow options

### A. Wizard with presets

A dialog: base, identity, preview, create. Creating writes only the identity: the OBJD with the new GUID and the catalog strings with the new name. Every other part is inherited until it's edited ([B](#b-fork-on-edit)), so the wizard asks nothing about parts.

The look isn't a wizard option. A new look is a new model (an import flow on the object page, still to design) whose own resources are added, with the model-name strings forked to point at it and its colour options new materials; copying the base's model, materials and textures would only copy files about to be replaced. A recolour isn't a clone: it adds colour options to an existing object (*New colour option…*, also to design).

- For: one place to learn; maps onto SimPE's Workshop, which modders know; the CLI and MCP take the same options; works before the project layer exists.
- Against: every decision is made up front. Without a way to fork later, changing course means starting over or copying files by hand.

### B. Fork on edit

Cloning writes only the identity. The clone's object page shows every part, inherited ones read-only with the base's content. Editing an inherited part forks it, in the same transaction as the edit, with an undoable notice ("Forked TTAB 0x81"). Code opens in VS Code as the base's read-only `plumb-game:` document, with a *Fork* code action.

- For: the clone grows exactly as far as the author changes it; the repository and its diffs show only what differs from the base; it matches what the IDE already does for game content ("editing it offers to extract it into the project first").
- Against: needs the project layer, inherited parts in the effective view and the build's materialization; an edit silently creating a file can surprise, so multi-file forks need a preview.

### C. Clone manifest

Clones as data, in `mod.toml` or a `clones.toml`; the build generates everything not in files.

```toml
[[clone]]
base = 0x3738A2E9
name = "Trottco Retro Deluxe"
price = 899
recolors = "all"

[[clone]]
base = 0x3738A2E9
name = "Trottco Retro Deluxe Walnut"
price = 949
recolors = "none"
fork = ["TTAB/81"]
```

- For: reviewable in one place; ideal for batches (ten variants that differ in name, price and swatches) and for agents; the GUIDs live beside the names.
- Against: the manifest's field patches (`price`) duplicate the OBJD's TOML form, so a value has two homes and forms must know which one wins; per-clone settings move away from the clone's folder.

### Comparison

| | A. Wizard | B. Fork on edit | C. Manifest |
|---|---|---|---|
| First result | Quick | Quick | Needs the format |
| Changing course later | Manual | Built in | Edit a line |
| Repository size | Depends on preset | Minimal | Minimal |
| Batches of clones | Repeat the dialog | Repeat | Native |
| Needs project layer | No | Yes | No |
| One home per fact | Yes | Yes | No (patches) |

### All three on one model

Plumb has all three, on one model: B's inheritance and forking as the foundation; C's declarative state, kept to the `[inherit]` table in the clone's own `group.toml` where `plumb build` reads it, with no field patches, since a fork's file is the patch; A's wizard as the way in, whose presets are only an initial set of forks. Batches are a wizard option (*More variants*: several names, one base, one `[inherit]` each) and a loop over `plumb clone` for scripts.

## New behaviour

### Interactions

A Sima `interaction` on the clone ([sima-design.md](sima-design.md#interactions)) adds an entry to the clone's effective TTAB, inherited or forked, and its menu text to the TTAs. Adding an interaction doesn't fork the TTAB: the compiler appends its entries after the base's, and the `.meta` sidecar pins their indices, since join indices and Push Interaction name entries by index ([r3-ttab-flags.md](research/r3-ttab-flags.md)).

```sima
// objects/trottco-retro-deluxe/retro.sima
interaction WatchRetro on TrottcoRetroDeluxe {
    guard(sim, tv, autonomous) { tv.is_on() }
    action(sim, tv) { … }
}
```

The clone's object type, `TrottcoRetroDeluxe`, comes from the generated layer: it carries the base's library declarations (attribute fields, private tree bindings, interfaces), re-keyed to the clone's group, since the inherited trees keep their instances. Nothing is copied into the project's library.

### Overriding and wrapping inherited trees

- **Replace**: a Sima function with an inherited tree's ID (`#[bhav(0x1003)]`), or a forked `.sasm`, replaces it in the clone only.
- **Wrap**: `wrap private 0x1003 "Interaction - Watch TV" (…) { … original(…) }` in `impl TrottcoRetroDeluxe` copies the inherited tree to a new private ID and puts the wrapper at `0x1003`. The clone owns its group, so this conflicts with nobody. A variant clone can't wrap.
- Persistent trees ([r3-save-stacks.md](research/r3-save-stacks.md#consequences-for-the-compiler)) keep their IDs and stop points once a build has been played, as for any mod; a fork starts from the base's, so an unreleased clone loses nothing.

### Semi-globals

A clone's semi-global calls reach the base's library, which every object using it shares. Three choices:

| Choice | What it does | When |
|---|---|---|
| **Share** (default) | GLOB inherited; library trees untouched | Almost always |
| **Localize a tree** | Copies a library tree into the clone's private range (`0x1000`–`0x1FFF`) and forks every clone tree, TTAB entry and OBJf hook that calls it, with the calls retargeted. Calls to it from other library trees can't be redirected, so the tool shows the closure it would have to localize and its size | Changing one library behaviour for the clone only |
| **Fork the library** | A new library (new name, so a new group by `GroupHash`) inheriting the base library through its own `[inherit] library = "TelevisionGlobals"`; the clone's GLOB names it | Large changes; rare |

A localized copy still resolves its own semi-global and private calls through the clone, since calls resolve against the running object ([r3-vm-runtime.md](research/r3-vm-runtime.md#finding-the-callee), **Confirmed**). Semi-attributes are per object: the VM reads them from the object's own array (**Confirmed** by RE, (research/r7-cloning.md#semi-globals)). Forking a library leaves other objects on the library their GLOB names, and no *Set to Next* search selects objects by library, so a fork changes nothing for code that looks the clone up by GUID or category (**Confirmed** by RE).

### Code that names the base

Inherited trees that name a base tile's GUID (a `test_object_type`, a `create_object_instance`, a `set_to_next` by GUID) keep naming the base. Some mean "my kind of object" and should follow the clone; others mean the base on purpose. Each site is a warning with *Retarget*, which forks the tree and swaps the GUID. Nothing is retargeted automatically.

## The surface

### PlumbEd

**Entry points**: *Clone…* on an object page (mockup 03), *Clone an object* in New project (mockup 04), *Add object* on the project page, and the command palette.

**The wizard**: one dialog in mockup 04's layout, the form on the left and the files it writes on the right, updated as the form changes from the daemon's dry run.

1. **Base**: an object picker over the catalog and search. Shows the tiles, pack, library and colour options; a base from a pack or mod adds its dependency, and says so.
2. **Identity**: the name, which is the catalog name in the client's language and labelled with it ("Name (Suomi)"). Every other language's catalog name takes the same text and shows as untranslated in Translate, so no language keeps the base's name. The internal name (the OBJD's, in English whatever the language) is its own field, starting from the base's. For a multi-variant group, which variants. The base and the new GUID are shown as facts, not in the file plan; a wrong base means starting again, since the wizard is short. Price and description are left to the object's forms, since not every object is buyable.
3. **Preview**: the file plan, headed *Files* with its count, each file marked added, copied or inherited. Colour options are all inherited, and the clone goes in its own group. *Create* applies it as one transaction.

**The clone's object page** is the object view with a Source column on every part: *Inherited*, *Copied* or *Added*, plain text (the UI says *copied* for forked). Inherited parts open read-only under a bar ("Inherited from Trottco 27" MultiVid IV" with *Copy into this clone*). Form edits on them fork as in [option B](#b-fork-on-edit); an edit that forks more than one file (*Localize*, *Retarget*, *Make standalone*) shows its diff first. A forked part whose base moved shows *Base changed* with the three-way diff. Page actions: *Add interaction…* (a Sima stub, opened in VS Code), *Add colour option…*, *Make independent*.

**Project page**: Changes lists "Adds Trottco Retro Deluxe, cloned from Trottco 27" MultiVid IV" (mockup 04's *Cloned from* column) and each fork as a change against its base.

### CLI

Following [cli-design.md](cli-design.md): project verbs at the top, read queries under `resource` with the MCP tools' names.

```
plumb clone <object> --name <n> -o <dir>     an object as a new object that inherits from it
      --description <t>  --guid <hex>  --group <hex>
      --recolors all|default|none  --deep  --dry-run
plumb fork <folder> <resource>… [--dry-run]  inherited parts into files of the folder (--all)
plumb revert <file|resource>… [--folder <d>] drop the tree's copy; the part comes from beneath again (--dry-run)
plumb resource lineage <folder>              what a clone inherits, forks and adds, and where its base moved
```

- `<object>` is an object query as `plumb extract` takes it, a `plumb:object/<guid>` URI, or a source-tree path holding one object. The clone is a new source tree at `-o`; once projects exist, `-o` is replaced by a new group folder in the current project.
- `<resource>` is `TYPE/INSTANCE` within the folder (`TTAB/81`) or a tree's name. Given a source tree's root, which may be new, `fork` takes full keys (`BHAV/7FD46CD0/105`) and forks the game's resources into folders that override their groups ([source-tree.md](formats/source-tree.md#extract-and-clone)): the first-class way to override a global or library tree. `--private` (localize a semi-global tree, [above](#semi-globals)) comes with the behaviour phase.
- `revert` works on any file of a tree: for a fork it restores inheritance, for an extracted override it restores the game's copy. Parts are named in the `--folder` given.
- `lineage` takes a group folder that inherits, or a tree with one such folder. It prints the base, the tiles with the clone's GUIDs, the library, each forked and added part with the base's key and the first digits of the hashes, whether the base's copy changed since the fork and whether the fork equals what it inherits, the inherited parts by type, and trees naming the base's GUIDs. `--json` prints `Lineage`.
- A dry run lists the files with their text (small plans) or diff, writes nothing, and is what the same request does without it.
- Later, `lineage` also reads installed clones from other tools, judged by `original_guid` and content hashes matching another group's resources.

### MCP

- **Read**: `lineage`, with `plumb resource lineage`, its matching command. `resolve` on a clone object mentions its base.
- **Write**: `clone`, `fork` and `revert`, named as the CLI verbs (a test lets these three be top-level commands in place of `plumb resource` ones), each with `dry_run`, which returns the planned file changes as text and a diff. Agents use the dry run, show it, then apply.

### Daemon API

| Route | Does |
|---|---|
| `GET /api/lineage?folder=<path>` | `Lineage`: base, tiles, parts `{ key, status, file, base_key, base_hash, forked_from, fork_hash, drift, same }`, counts, base-GUID references, library, the build's warnings for the folder |
| `POST /api/clone` | `CloneRequest { base, out, name, description, guid, group, recolors, deep, dry_run }` → `ClonePlan { root, files, base_group, tiles, inherited, recolors, diagnostics, applied }` |
| `POST /api/fork` | `ForkRequest { folder, resources, all, dry_run }` → `Plan { root, files, parts, diagnostics, applied }` |
| `POST /api/revert` | `RevertRequest { paths, folder, dry_run }` → a `Plan` |

- A plan lists `FileChange { path, action, text, diff, bytes }` with the action `create`, `replace` or `delete`. Applying a request checks every path first and puts back the files already written when one write fails; it refuses the game's user folder. Once projects exist it becomes one transaction with undo ([ide-design.md](ide-design.md#files-and-views-stay-in-sync)), and the usual invalidation events update open views.
- Types live in `plumb-api` and are generated for TypeScript. The query layer behind them, `plumb_server::cloning`, is shared by the CLI, which calls it without a daemon.
- Paths are on the daemon's disk; clients send absolute ones. The game and its colour options are loaded once per install and kept.
- The project layer holds the inherited parts in its overlay under the clone's group, so callers, references and search see the clone as it will build.

## CAS items later

The model carries over: a base, inherited parts, forks per resource, re-keying of identity, parity between shallow and deep. What differs:

- **Identity** is the resource key and the `family` UUID of the GZPS property set, not an OBJD GUID: uniqueness means fresh instances and families.
- **References are by key, not name**: a GZPS's 3IDR lists the keys of its mesh and materials positionally, so sharing the base's mesh means keeping those keys. A CAS recolour already is a shallow clone ("mesh-linked"), and the community's norm.
- **More resource types**: GZPS (binary and XML CPF), 3IDR, BINX (catalog bin entries), XMOL and XTOL (mesh and texture overlays for accessories and makeup), XHTN (hair tones), the CAS STR# tables. Most need text forms first.
- **No behaviour**: no BHAVs or TTABs, so the behaviour section doesn't apply.
- **Where they live**: `Catalog/Skins` and bundle packages rather than `objects.package`, with large textures: never recompressed, and a mesh-linked clone depends on the mesh's package.

## Validation and testing

### Tests

- **Unit, no install** (default gate): fixture packages through `plumb-source`: shallow, fully forked and deep trees build the same resources; fork then revert builds what it built before; each re-keyed MMAT differs from its base only in `objectGUID` and `family`; OBJD GUID fields that named the base's tiles name the clone's; GUID derivation is stable.
- **Corpus survey** (`plumb survey clone`, opt-in): clones every object in the game's newest `objects.package` in memory and builds it. Per object: every resource is the base's bytes except the expected fields, checked as field diffs; every reference the base resolves (private calls, TTAB actions and guards, OBJf hooks, GLOB, STR# `0x85` → CRES, MMAT → TXMT) resolves the same for the clone; no GUID collides; base-GUID references are counted. The gate is 0 mismatches.
- **Previews**: Plumb's renderer draws the base and the clone with each colour option; the images must match.
- **In game** (with the user's go-ahead, `ts2test-` packages, a scratch user folder, driven by `plumb game`, [game-automation.md](research/game-automation.md)): a set of clones covering a single-tile object, a multi-tile object, a recolourable object, a light and a TV, plus one with a new interaction. Checks: in the catalog under its name and price, the base's swatches, placed, interactions run, saved and reloaded, base unaffected.

### Phases

1. **Shallow clones in the CLI.** `[inherit]` in `group.toml` (game bases only), build materialization and MMAT re-keying, `plumb clone` shallow with `--deep`, `plumb fork` and `plumb revert`, overrides in the base's group, the parity unit tests and `survey clone`. Specified in [source-tree.md](formats/source-tree.md#inheritance).
2. **Lineage and the API.** `lineage` (CLI, MCP, HTTP), fork sidecars and drift warnings, `[inherit] group` for library and global overrides, MCP `clone`, `fork` and `revert` with dry runs, the daemon routes.
3. **PlumbEd.** The wizard, the clone's object page with fork on edit, after the project layer ([ide-design.md](ide-design.md#order-of-work), step 4).
4. **Behaviour.** Sima interactions on clones, `wrap` in clone groups, *Localize*, *Retarget*.
5. **Materials and bases.** New colour options from images, *Make standalone*, mod bases through dependencies, clone-of-clone, library forks.
6. **Variants and CAS.** Base-group placement; CAS items.

## Decisions

1. **Placement**: a clone goes in its own group by default. A variant in the base's group is allowed, with a warning, since a variant with its own model overrides a Maxis STR# `0x85` that other mods may also override; the conflict view shows it.
2. **Shallow by default.** *Make independent*, at any time, gives a deep clone; the package is the same either way.
3. **Fork on edit**: a form edit of one inherited resource forks it silently, with an undoable notice. An edit that touches several files or code shows a preview first.
4. **The base is named in `group.toml`**, in its `[inherit]` table: it is per group folder, which is what the build reads.
5. **Colour options are copied at build time**, re-keyed to the clone. Nothing lands in the repository, and swatches from dependencies come along; forking one makes it a file.
6. **Third-party recolours of the base are not inherited.** They name the base's GUID, and the game's material store looks colour options up by `objectGUID` and model name (**Confirmed** by RE, [r7](research/r7-cloning.md#colour-options)). A recolour package the project declares as a dependency is re-keyed with the rest.
7. **The proxy GUID is left alone** until an in-game test shows that pointing it at the base makes the base replace an uninstalled clone ([r3-save-stacks.md](research/r3-save-stacks.md#load-time-checks)); then it becomes a wizard option.
8. **GUID references in code are retargeted one site at a time**, since some mean the base on purpose.
9. **Mod objects can be bases** through a declared dependency, with a notice in the wizard, since the built package redistributes the mod's group resources (phase 5).
10. **Batches** use the wizard's *More variants* or a loop over `plumb clone`; a manifest of clones waits until multi-package projects ([ide-design.md](ide-design.md#multi-package-projects)) need one.
