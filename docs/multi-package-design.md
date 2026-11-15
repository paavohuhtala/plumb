# Multi-package projects: design

How one project builds several packages: a core and its add-ons, variants to choose from, a family of fixes, a base with dependents. It builds on [editor-design.md](editor-design.md) (projects, overrides, deploy) and the survey of released mods in [research/multi-package-mods.md](research/multi-package-mods.md), whose cases are cited by name. Terms are in [GLOSSARY.md](../GLOSSARY.md); new ones are listed at the [end](#glossary-additions).

Questions this doc doesn't settle are marked **Q** and collected in [Open questions](#open-questions).

## Principles

- **One project, one source pool.** A project holds each resource once, at the path [extraction](formats/source-tree.md) gives it. Packages are compositions over the pool, not separate trees.
- **Single-package projects never see it.** A package without `include` takes the whole pool, and a project without `[[package]]` has one package named after the project.
- **Editing never asks which package.** *Edit this* writes into the pool. Putting a resource in some packages and not others, or giving it different values per package, is a deliberate operation in the project: *Make this a variable* for a field, *Separate copy per package…* for a whole resource.
- **Variants are built, configurations are deployed.** Every package is built and checked. A configuration (a set of enabled packages) is what the editor shows, Play runs and Deploy installs.
- **Two rules, one picker.** A package can require others, and a choice enables one of several packages. Both live in `mod.toml`, are checked like problems, and map to picker controls that only reach valid configurations.
- **Deploy stays in the user folder.** Content that must go into the install (Bins patches, Lua, CEP-style `TSData` files) is exported as files, never deployed.

## The model

### Layout

```
utility-mod/
├── mod.toml
├── objects/                  # the pool: canonical extraction paths
├── semiglobals/
├── global/
├── other/
├── assets/
├── variants/                 # separate copies per package
│   └── advanced/global/bhav/2A10 sub-track-utility.sasm
├── docs/                     # release payload, not built
├── .plumb/
└── build/
    ├── UtilityMod.package
    └── UtilityMod-Advanced.package
```

`package.toml` goes away; its options (`index`, `names`, `omit_unchanged`) move to `[build]` in `mod.toml`, overridable per package. This replaces editor-design.md's one-tree-per-package `[[package]] tree =`.

### Packages

```toml
name = "Utility Mod"
id = "utility-mod"
version = "11.0"

[build]
names = "game"
omit_unchanged = "base"

[[package]]
id = "regular"                    # stable; deploy markers, rules and overlays use it
name = "Regular"
output = "UtilityMod.package"

[[package]]
id = "advanced"
name = "Advanced"
output = "UtilityMod-Advanced.package"
vars = { track_community_lots = 1 }

[[choice]]
name = "Edition"
packages = ["regular", "advanced"]
```

- **`include`** lists what a package builds, and **`exclude`** removes from it. Both are path patterns over the pool (`objects/retro-tv`, `global/bhav/2*`). A package without `include` takes the whole pool. Keys (`BHAV/7FD46CD0/2042`) are accepted as a fallback. The UI edits includes by entity: a *Packages* column on the Files tree, and a package page listing its entities. Renaming or moving a folder rewrites the patterns that name it.
- **Not in any package**: a resource file (one that build turns into a resource, by the [source tree](formats/source-tree.md) layout) that no package includes is a problem with fixes *Add to {package}* for each enabled package, *Add to every package*, *New package from this* and *Delete file*. Other files, such as docs, readmes, images and notes outside resource folders and `[release] include` payload, are never checked. Play still runs, and the Play button shows "1 file not in any package" with the same fixes.
- **Shared files**: a file may be included by several packages, and each builds its own copy. A choice's packages usually share most files this way.
- **The local group can't be split.** Resources in group `0xFFFFFFFF` take the package's file stem as their group at load, so they resolve only within their own package ([r3](research/r3-resource-loading.md#local-group-0xffffffff-and-groupscache)). A local group folder (a clone, a new object) is included whole or not at all; including part of one is an error. Folders in a game group (an object override, a library, `global/`) can be split per file, since their keys are global.
- **Overlays**: `variants/<package id>/<pool path>` replaces the pool file of the same key in that package only. An overlay without a pool file adds a resource only that package has. An overlay's `.meta` sidecar records the hash of the pool file it was copied from (and, for a fork, its own fork data), so a later change to the pool file shows on the overlay ([below](#which-copy-a-view-shows)).

### Variables

A field value can be a variable, the lightest way to make a resource differ between packages:

```toml
# semiglobals/bedglobals/bcon/2000 sg-tuning-general.toml
instance = 0x2000
name = "SG - Tuning - General"
values = [
    25,
    { value = { var = "nightmare_freq" }, label = "Nightmare Freq. %" },  # 1
]
```

```toml
[vars]
nightmare_freq = 5                # the default every package gets

[[package]]
id = "easy"
output = "NoNightmares-Easy.package"
vars = { nightmare_freq = 0 }

[[package]]
id = "hard"
output = "NoNightmares-Hard.package"
vars = { nightmare_freq = 20 }
```

- A variable is a scalar of the field's type: integer, flag list, string, key. `{ var = … }` is accepted wherever a form takes a value; build substitutes and checks the range per package.
- A var without a project default must be set by every package that includes the file, otherwise it's a problem.
- Variables apply to TOML forms. Code differs between packages by overlay only; variables in `.sasm` and Sima may come later, with Sima's syntax decided by the language lane.
- **Make this a variable** on any field writes the `{ var }`, adds `[vars]` with the current value, and opens the per-package values. **Separate copy per package…** copies the file into an overlay for the chosen packages. **Use one value for all** and **Use one copy for all packages** undo them, offered when every package has the same value or content.
- Variables also cover the survey's English-text variants: a string table entry can be `{ var = "pay_notice" }`, with an empty value in packages without the feature.

### Configurations and rules

A **configuration** is a set of enabled packages. Two rules decide which sets are valid:

```toml
[[package]]
id = "core"

[[package]]
id = "auto-socials"
requires = ["core"]               # enabling auto-socials enables core; core loads first
default = false                   # starts unticked

[[package]]
id = "invite-to-bed"
requires = ["invite-to-bed-controller"]

[[package]]
id = "invite-to-bed-controller"

[[package]]
id = "regular"
requires = ["core"]

[[package]]
id = "chemistry"
requires = ["core"]

[[choice]]
name = "Romance rules"
packages = ["regular", "chemistry"]
none = "No romance changes"       # adds a None option

[[preset]]
id = "recommended"
name = "Recommended"
packages = ["auto-socials", "chemistry"]
```

- **`requires`**: a package is enabled when it's ticked or when an enabled package requires it. A required package loads before the packages that require it.
- **`[[choice]]`**: exactly one of its packages is enabled. `none` adds a None option with that label, so zero or one. A package is in at most one choice.
- **`default`**: whether a package starts ticked in a new configuration (ticked unless set). A choice's `default` names its starting option, its first package unless set, or `"none"`.
- **A preset** lists the packages it ticks and the options it picks; their requirements follow. A project without presets starts from the defaults, and a project with one package has one configuration.

The rules are plain data, so an installer or mod manager can read them as well as PlumbEd.

**The picker** (status bar and project page) shows presets first, then each package nested under what it requires, and each choice as a radio group:

```
Recommended ▾
☑ Core                        🔒 needed by Auto socials
    ☑ Auto socials
    Romance rules   ○ Regular  ◉ Chemistry  ○ No romance changes
☑ Invite to Bed Controller    🔒 needed by Invite to Bed
    ☑ Invite to Bed
```

- Ticking a package locks what it requires on, "needed by …". Unticking it releases each one to its own tick, so nothing the user ticked is unticked for them.
- Requiring one of a choice's packages picks it and locks the choice: "Chemistry 🔒 needed by Pay notices".
- A package that would need a different option than an enabled package already locked (it requires Chemistry while another requires Regular) is greyed, with the reason.
- So every configuration the picker reaches is valid, and every valid one is reachable.

**Rule problems** are checked on `mod.toml`: a `requires` cycle, a package in two choices, a package that requires two packages of one choice, a choice package that requires another package of the same choice, a preset whose requirements pick two options of one choice, an output name used twice.

The **active configuration** is per-client UI state beside the workspace. It decides:

- **which copy wins** in views, search and cross-references (the project's enabled packages, in their load order, over dependencies and the game);
- **which copy a view shows and edits** unless the view is pinned to one ([below](#which-copy-a-view-shows));
- **what Build and Play run**: Play deploys the active configuration;
- **the Changes default** ([below](#changes-and-problems)).

Two PlumbEd windows, or an agent and a person, can hold different configurations of one project. The live check doesn't depend on any of them.

## Editing

### Which copy a view shows

A resource view shows either the loaded copy or one specific copy, and edits go to the copy it shows:

- **The loaded copy** is the default when browsing, following a reference or searching. It's the copy the game loads in the active configuration: Advanced's when Advanced overrides Core and both are enabled. Switching configuration changes the copy the view shows.
- **A specific copy** stays the same whatever the configuration. It can be any layer of the key's override stack: a package of this project, a dependency mod, or a pack's copy down to the base game's. Copies from outside the project are read-only, with *Edit this* as for any game resource.

The view's header names the copy: "Loaded: Advanced's copy ▾". Its menu is the key's override stack in load order (Advanced, Core, a dependency mod, Apartment Life, base game), with the project's copies the active configuration doesn't enable dimmed. Picking one pins the view to it, and the tab title carries the package name; *Follow loaded copy* unpins it. A resource that doesn't differ has one copy, and the header names the packages that build it.

Per kind of difference:

- **An overlay** is its package's copy; the pool file is the copy of every package without one. An overlay whose pool file changed since it was made shows "Core's copy changed since this copy was made", with *Compare* and *Apply to this copy*. *Use one copy for all packages* removes the overlays.
- **A variable**: the copies share the file, and the field shows the copy's value with "Varies: Easy 0, Normal 5, Hard 20". Typing sets the value for that copy's package; *Use one value for all* removes the variable.

Agents and the CLI address copies the same way: `EditOp::SetField { target, path, value, package? }` and `plumb set --package core`. Without `package`, an edit goes to the loaded copy in the client's active configuration, and the result names the copy it edited.

### Two enabled packages with the same key

| Relation | Allowed | Shown |
|---|---|---|
| One requires the other | Yes: the dependent overrides its base, and load order (from `requires`) decides | The override stack lists both project packages as rows, the dependent on top: "Advanced (this project) over Core (this project) over Maxis" |
| Same content (a shared pool file) | Yes, a duplicate | One row, "Core and Advanced, same copy" |
| Options of one choice | Never enabled together | Not applicable |
| Neither | Problem: "Core and Fixes both build BCON 0x2000; the game uses whichever loads last". Fixes: *Make Fixes require Core*, *Move to one package* | Both rows; the later file name wins |

The survey's "a feature goes where its resource is already overridden" (Share Hobby Tips, Business Mod) is this problem's fix, done by hand today.

### Using a base package's resources

A dependent may use what its base builds: call its library trees, name its objects by GUID, use its BCONs. The live check resolves each package's references against the package itself, what it requires (directly or through others), the project's dependency mods and the game.

- A reference resolved only by a package outside that set is a problem: "Auto Socials calls `Sub - Check Attraction`, which only Core builds". Fix: *Make Auto Socials require Core*.
- A reference into another package's local group is an error whatever the dependencies, since the game can't resolve it. Fix: *Move to a library group* (re-keys the folder into a named group), or *Include in this package*.

## Changes and problems

- **Problems cover every package.** The live check builds each package once. Packages share their resources' build cache (content-addressed by input), so 24 variant packages cost about one build plus their differences. Same-key and reference checks run per pair of packages that can be enabled together, which the rules give without enumerating configurations: the sandbox's 24 versions, options of one choice, form no pairs at all. A problem names its package ("in Hard") when it isn't in every package.
- **Changes defaults to the active configuration**, one row per change with package chips when the project has several packages ("Easy Hard"). The filter gains **All packages**, which lists every variant's copy, and **Differs between packages**, which lists only resources that differ between packages: variables and overlays, the variant review.
- **Pack requirements** are a per-package column of the project page ([below](#pack-requirements)).

## Identity, versions and release

- **A package's identity is its `id`.** `output` is only its file name and can change. The deploy marker (`plumb-deploy.toml`) records `id → file, build hash` per package, so a redeploy after a rename or a version bump removes the old file by marker, never leaving a duplicate.
- **Local group follows the file stem**, so renaming an output with local resources changes their group at load. That is harmless for the game (local groups are reassigned each session), but two outputs with one stem would merge local groups: an error.
- **Version**: `version` in `mod.toml` is the project's. A package may set its own (`version = "41"` on an add-on released separately, as Romantic Standards' add-on is). The version is not put into deployed file names. **Q1**: whether release archives use `{name}-{version}`.
- **Supersession**: a package that replaces released files names them, so a deploy or a player's install can be checked for leftovers:

  ```toml
  [[package]]
  id = "core"
  output = "RomanticStandards.package"
  replaces = ["RomanticStandards-AddOn-AttractionCrush*.package", "RomanticStandards-RegularVersion-UPDATE*.package"]
  ```

  Deploy treats a match in the project's own deploy folder as its own file to remove, and reports matches elsewhere in `Downloads` as a problem with *Show in folder*: it never deletes files it didn't write. A retired package id stays listed as `[[retired]] id = "attraction-crush"` so old markers resolve.
- **Release**: `plumb release` writes a folder (and archive) with every package, the export files and the payload. A readme is the developer's own, shipped as payload.

## Pack requirements

Each package's packs are derived from what it builds and references:

- a key it overrides that only a pack has (an Apartment Life tree);
- a reference to a pack's resource: a call, a GUID, a GLOB to a pack's library;
- a game-group override of a resource that changed between packs (the content baseline is the base game, so overriding a later pack's copy needs that pack).

`[dependencies] packs` in `mod.toml` stays the project's declaration; a package can add its own (`packs = ["apartment-life"]`). A derived pack missing from the declaration is a problem with *Add Apartment Life*, naming the resource that needs it. Project page: "Regular: Bon Voyage. Advanced: Bon Voyage, Apartment Life", which is the survey's Walk to Lot case. Per-pack variants (Playable sandbox's 24) are options of one choice with different `packs`; the picker filters presets by the user's packs.

## Deploy and export

- **Deploy** installs the active configuration's packages (or a named preset: `plumb deploy --preset recommended`) into the project's deploy folder, in file names that keep `requires` order, and records the configuration in `.plumb/deploys.toml`. The deploy chain compares against it: switching configuration makes it *Deployed configuration differs*. A redeploy removes packages that are no longer enabled.
- **Export** writes what can't be deployed: files for the install (`TSData/Res/Catalog/Bins` patches, Lua, CEP-style `Sims3D` and `Catalog` parts), as plain files in `build/export/`. The export dialog (and `plumb export`) tells the developer where each goes. Never written into the install.

  ```toml
  [[export]]
  package = "bins-patch"             # a package built normally, then exported instead of deployed
  target = "TSData/Res/Catalog/Bins"
  note = "Copy into each pack's Bins folder you own."
  ```

- **Payload** that is neither built nor deployed (docs, an authoring kit such as Doctors Need Degrees' *Custom Career Kit*, neighbourhood templates) is listed in `[release] include = ["docs/", "kits/"]` and goes only into releases. **Q2**: whether hood templates get their own kind with an export target (`Neighborhoods/` is never written).

## The survey's topologies

| Topology (survey case) | In this model |
|---|---|
| Core + optional add-ons (Business, Butler) | Packages with `requires = ["core"]`; presets for common picks |
| Variant tiers Regular ⊂ Advanced ⊂ Special (Temperature, Towel) | One choice; the tiers' extra behaviour as vars or overlays. **Q3**: tier inheritance (`extends = "advanced"`) to avoid repeating overlays |
| Variant matrix, 2 × 2 or 16 (Doctors, New Turn Ons) | One package per cell with vars, all options of one choice; two choices don't express a matrix of single files, so cells are packages. **Q4**: a `[[matrix]]` that generates the cells from axes |
| Variant of an add-on (BePaintedRel Regular / Crush) | A choice whose packages each `requires = ["core"]` |
| Required pair (Controller packages, BabyBreastfeed) | The mod `requires` its controller, which the picker locks on with it; usually better as one package unless the split is the point |
| Family of independent fixes (simler90's pages) | Packages with no rules and their own `include`; all ticked by default |
| Base + overrides, multi-level | `requires` chains; same-key overrides allowed along them |
| Per-pack variants (Playable sandbox, CEP extras) | One choice whose packages differ in `packs` |
| Cross-project dependency with a version bound ("RS UPDATE 75 or later") | `[[dependencies.mod]]` per package (`package = "rs-compatible"`) with the digest of the minimum known version; **Q5**: digests can't express "or later" |
| Bridge patch for two mods (KittyCarey's network patch) | A package with both mods as `[[dependencies.mod]]`; loads after both |
| Soft dependency (Utility-aware mods) | `[[dependencies.mod]] optional = true`: not required, recorded so the conflict view can explain it. The game-side detection stays the mod's code |
| Exclusion with an external mod (Privacy vs Thought Balloon, Utility vs Bills Once a Week) | `[[conflicts]] mod = "…", package = "regular", note = "…"`, reported when that mod is installed |
| `z`/`zzz` load order (Gummilutt after Cyjon) | `load_after = ["cyjon-no-home-busker"]` per package; deploy derives the file-name or folder prefix, as editor-design's load-order check already proposes |
| Localisation-only add-ons (Business ClothingTokenFix) | Not needed inside a project: translations are languages in the pool's tables. A translation of someone else's mod is a patch project |
| Supersession ("delete the add-on") | `replaces` and `[[retired]]` |
| Patch on a third-party object (edited ladders, zzz compactor add-on) | A package depending on that mod; one in the install (LordDarcy's) is exported, not deployed |

## Changes to existing docs

When this is accepted:

- [editor-design.md](editor-design.md): Projects (`[[package]] tree` and `package.toml` become the pool and package compositions), the Workspace section (active configuration), Deploy (configuration recorded), the Changes tab filters, the resource view header (loaded or pinned copy, over the override stack), `EditOp::SetField.package`, the project index's `package` table (one row per package, not per tree).
- [formats/source-tree.md](formats/source-tree.md): `package.toml` options moved to `mod.toml`; `{ var }` values in every TOML form; `variants/`.
- [GLOSSARY.md](../GLOSSARY.md): *Source tree* becomes the pool; the terms below.

## Glossary additions

- **Source pool**: a project's files, each resource once at its canonical path, which every package builds from. _Avoid_: source tree (for a project's files)
- **Package** (in a project): one output of a project, a composition over the pool with its own id.
- **Variable**: a named field value set per package, made by *Make this a variable*.
- **Overlay**: a package's own copy of a pool file, made by *Separate copy per package…*. _Avoid_: diverge, fork (for this)
- **Configuration**: a set of a project's packages enabled together. _Avoid_: profile, variant (for a set)
- **Preset**: a named configuration in `mod.toml`.
- **Requires**: a package's rule that enabling it enables the listed packages, which load first. _Avoid_: needs (a Sim's needs), depends on (for packages within a project)
- **Choice**: a set of a project's packages of which exactly one is enabled, or at most one when it has a None option. _Avoid_: exclusive group
- **Variant**: one of a choice's packages.

## Open questions

1. **Version in release names.** Archive `{name}-{version}.zip` with stable package file names, or versions in package names as creators do now (and Plumb's markers make that safe).
2. **Neighbourhood templates** as a payload kind with an export target, or out of scope.
3. **Tier inheritance.** `extends = "advanced"` (overlays and vars of the parent apply first) keeps tiers DRY but adds an ordering to learn. Overlays alone work without it.
4. **Matrices.** Explicit cell packages, or a `[[matrix]]` with axes (`years = ["2yd", "3yd"]`, `promotions = [false, true]`) generating ids, outputs and vars.
5. **Version bounds on external mods.** A digest names one version. "This version or later" needs known later digests (a list), or a version read from the mod (most have none), or is a note only.
