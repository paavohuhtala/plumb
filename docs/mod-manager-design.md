# Plumb Launcher: design

**Plumb Launcher** is a stand-alone mod manager for The Sims 2, in the spirit of Mod Organizer 2 and Vortex, built on Plumb's core crates. It keeps mods in a library, assembles them into profiles, and launches the game on a profile without changing the install. The mechanisms it relies on are in [research/mod-manager.md](research/mod-manager.md) and [research/package-metadata.md](research/package-metadata.md).

Status: being designed. Sections marked **Open** are still being decided.

## Audience

Players first: simmers with large Downloads folders who aren't modders. The UI speaks in mods, profiles and neighbourhoods, and keeps Plumb's terms (keys, overrides, digests) behind detail views. Modder features, such as development profiles and PlumbEd integration, sit on top of the player features.

## Scope

- A separate program that uses Plumb's crates directly and doesn't need the daemon running.
- Leaves Sims2RPC and TS2 Extender in place. The launcher may handle their settings; their other features are out of scope.
- Player features never write to the install. PlumbEd's game-folder targets are written there only through install records, which never touch a file Plumb didn't place.
- PlumbEd depends on the launcher, never the reverse. What PlumbEd needs first is the [MVP](launcher-mvp.md).

## Concepts

- **Library**: where the manager keeps every mod's files, untouched, with a content hash per file and a digest per package.
- **Mod**: a family of packages and other files released together, such as one MTS page's downloads or ACR's parts. Imported packages can be grouped into one mod, and an MTS download groups a page's files into one mod automatically.
- **Component**: a part of a mod that can be switched on or off: one MTS download, or one package of a download. A mod's components can be changed after it is installed. Which components exclude each other is metadata (a Plumb record, a rule list); without it, every component is on and conflicts show as override information.
- **Profile**: a mod set (enabled mods, their chosen components and their order), the enabled packs and the launch settings.
- **Save**: one set of neighbourhoods, with the bins and caches the game keeps beside them. A profile has one or more saves, and each belongs to one profile, since removing custom content a neighbourhood uses can break it.

## Use cases

1. **First start.** A player with years of Downloads points the launcher at their game. It reads the user folder, groups the packages into mods, shows conflicts and missing meshes, and offers to take over the mod folders. The game plays exactly as before.
2. **Install a mod.** Paste an MTS link, tick the files, done: one mod with its source page, sorted into place, with its missing requirements named.
3. **Clean up.** Find what a mod contains, what it conflicts with, what needs it and which neighbourhoods use it, then disable or remove it with that knowledge.
4. **A fresh start.** A new profile with a different mod set and a fresh save, without risk to the main neighbourhoods. Optionally fewer packs.
5. **Try a mod safely.** Copy a save into a test profile, add the mod, play; the original save is untouched.
6. **Fix an order problem.** A patch loads before its base: the launcher says so and the fix is one click, kept as a rule.
7. **Game-folder mods.** Install CEP or TS2 Extender's object scripts without editing the install.
8. **Mod development.** From PlumbEd, a development profile with only the project and its dependencies, Play into it, then check it against the full mod set in another profile.
9. **Hand a task to an AI.** Export the unlabelled imports or a mod's metadata questions as a brief for a chat assistant, and apply its answer.

## Mods and the library

- **Library.** One folder per mod version, holding its files as released and browsable in Explorer. Identical files across versions and mods are hard links to one copy, found by content hash. Original archives are kept optionally. It lives in `~/Plumb/Launcher`, next to Plumb's projects folder and usually on the same volume as Documents; the location is configurable, and on another volume the launcher warns that imports become copies.
- **Components.** A profile enables a mod and picks its components; toggling a mod switches all its chosen components at once. Which components exclude each other isn't inferred from folder or file names until real mods show that would work, and shared keys don't decide it either, since sub-mods override their base on purpose. Without metadata every component is on, and Plumb's patch heuristics tag packages as patches or overrides of others.
- **Tags.** Plumb tags each mod from its contents (hair, clothing, objects, gameplay, fix, lot, Sim and so on), several per mod, and players add their own. The list filters by tags.
- **Images.** MTS page images for downloaded mods, otherwise an icon of the mod's main tag. Rendered previews need a renderer of the launcher's own, since PlumbEd's is three.js in the web UI; later.
- **Updates.** Manual. A mod can gain new download links, or have its contents replaced with new archives or packages; older versions stay in the library for rollback.

## Getting mods

- **First start.** Two steps. Reading changes nothing: the launcher scans the user folder and proposes groupings, conflicts and missing items, all browsable, and can launch the real folder unmanaged. *Manage my mods* is a separate, explained action that takes over: it moves the mods into the library and leaves junctions (see [the default profile](#the-default-profile)).
- **Downloading.** Paste or drop an MTS page link: the launcher lists the page's files, the player ticks some, and they become one mod that remembers its page. Other sites: a direct file URL or a local archive. An embedded browser may come later.
- **Sims2Packs** are unpacked. Their custom content becomes a library mod; a lot or Sim inside is offered for a chosen save's `LotCatalog` or `SavedSims`, with its bundled content listed as its requirement. The wrapper's title, author and dependencies are kept.
- **Inbox.** Files that appear in a profile's mod folders outside the launcher (Body Shop exports, Clean Installer output, files dropped by hand) load as they are and show in the Inbox, where the player makes them a mod, adds them to one, or deletes them.
- **Game-folder mods** are installed as pack overlays (`-ep<N>dir`), never into the install: CEP's base-game part, TS2 Extender's `ObjectScripts.package`, text and lot-template fixes.

## Order, rules and conflicts

- **Load order** is auto-sorted from rules: `requires`, Plumb records, conflict analysis ("A patches B") and the local and shared rule lists. Otherwise the order stays stable. Moving a mod by hand pins it after or before another as a local rule. Every placement can be explained, and nothing is reordered silently after a manual change. Inside a mod, packages follow their file names.
- **Rules** for mods without a Plumb record are stored locally, keyed by package digest, and generated or written by a person or an agent. A shared community list (LOOT-style, in a git repo) is designed in and shipped later. Players see and edit *requires* and *loads after*; *incompatible* and *one of* exist in the rule files and come from Plumb records, rule lists, batch imports and agent tasks.
- **Missing requirements** are inferred from references: a package's 3IDR, GZPS, TXMT and cross-group BHAV references show what it needs, such as a recolour's mesh. A missing target is a warning; one found in the library becomes a generated rule.
- **Conflicts** are shown per mod: "Mod B overrides 12 things from Mod A (behaviour)", with patches shown as intended and only problems flagged. A row expands to its resources and Compare; deeper analysis opens in PlumbEd.

## Profiles and saves

- **Packs.** A profile chooses its packs (`-ep:`); Mansion & Garden is always on, since Sims2RPC and TS2 Extender need it.
- **Saves are sandboxed** to their profile. *Copy to profile…* first lists the custom content the neighbourhoods use that the target profile lacks; the original stays.
- **Removing content in use.** Disabling or removing a mod whose content a profile's neighbourhoods use warns with the neighbourhoods, lots and Sims that use it, and still allows it. The check runs in the background, so toggling stays instant.
- **Launching** goes through the install's `Sims2RPC.exe` when present, which passes switches through, else the game executable. Switching profiles is blocked while the game runs.

### The default profile

The real user folder is the default profile's first save, in place. Its profile-owned folders move to the launcher's storage and are replaced by junctions, so launching the game any way, from a desktop shortcut too, plays the managed set. *Restore*, also run by the uninstaller, puts real folders back. Neighbourhoods never move. The real folder also stays the home of the shared folders, which other saves link to.

## Interface

- **egui**: one native Rust binary. The Pearl style is restyled for egui rather than shared, and conflict and compare views are rebuilt and simplified for players.
- **Home** shows profile cards with their saves and a Play button. Opening a profile gives its **workspace**: the ordered mod list with a detail pane, and tabs for Saves, Downloads, Inbox and Problems.
- Components are called **parts** in the UI.
- **Copy states what the launcher can derive**: the source of a mod's position (default, your rule, generated, rules list, pack overlay), a heuristic named as one ("Looks like a patch for…"), saves listed by name or "None detected". No advice the data can't support. Problem and inbox summaries are counts by kind, shown on the profile they belong to, and a section with nothing to say is left out.
- Mockup: [08-launcher.html](../design/mockups/08-launcher.html).

## Plumb and agents

- **PlumbEd** shares the profiles. It reads a profile as a game setup, and Deploy and Play target a chosen profile. A development profile (a project, its dependencies and a scratch save) can be created from either tool.
- **Agents** read and edit the library, profiles and rules as files, through the same crate the app uses: a `plumb mods` command group and the daemon's MCP tools. For players without a local agent, tasks such as labelling imported mods or writing their rules get *Copy instructions for an AI* or *Export task file* actions, producing a Markdown brief for a chat assistant.

## The user folder

Every user-data folder has an owner, since `-activeUserDataDir` moves them all together. From a real Ultimate Collection user folder:

| Folder | Holds | Owner |
|---|---|---|
| `Downloads`, `zCEP-EXTRA` and any other folder of packages | Mods | Profile, built from the library |
| `SC4Terrains` | Neighbourhood templates | Profile, built from the library |
| `Collections` | Catalogue collections, some from mods | Profile |
| `Config`, `Cameras` | Options, `userStartup.cheat`, camera settings | Shared; a profile can have its own copy (a development profile with cheats on) |
| `Neighborhoods`, `LotCatalog`, `SavedSims`, `Storytelling`, `Thumbnails` | What the game saves | Save |
| `PetBreeds`, `PetCoats` | Seeded by the game, plus the player's own | Save |
| `Music`, `Paintings`, `Movies`, `Screenshots` | The player's own media | Shared by all profiles |
| `Logs`, `*.cache`, `ContentRegistry` | Rebuilt by the game | Save, disposable |

Each save is its own user-data root: real folders for what the save owns, and junctions for what the profile or every profile shares.

## Architecture

```
plumb-core, plumb-db, plumb-save ─→ plumb-mods ─→ plumb-launcher (egui app)
                                              ├─→ plumb-cli (plumb mods …)
                                              └─→ plumb-server (MCP, PlumbEd's profiles)
```

- **`plumb-mods`** holds everything but the UI: library, mods, components, profiles, saves, rules, import grouping, sorting, and building a profile's folders. The app, the CLI and the daemon call it alike; none needs another running.
- **Files are the truth.** A `mod.toml` per library mod, a `profile.toml` per profile, and rules files. A SQLite database indexes them and can be rebuilt. The CLI and agents edit the files, and the app watches them.
- **One index entry per package digest.** The library indexes each distinct package once (entries, content hashes, references, GUIDs) with `plumb-db`'s code. A profile's override stacks are computed from its ordered mods, so a new profile costs no indexing. The daemon reads the same index.
- **Changes apply immediately.** Every change is written to the profile's folders at once, so they always match the profile and an outside launch sees the current set. While the game runs, changes wait for it to exit, and the status bar says so. A changed folder behind a junction gets its listing cache invalidated ([research](research/mod-manager.md#load-order-by-junction-names)).

## Phases

1. **Foundation.** Library with import and grouping, the Inbox, default-profile takeover and *Restore*, profiles with saves, mods and components, auto-sort with pins, a player-level conflict view, pack selection, launching.
2. **Getting mods.** MTS links and archives, Sims2Packs, missing-requirement inference, the usage check on disable, *Copy to profile…* with its content check, manual updates.
3. **Plumb integration.** Game-folder overlays, PlumbEd's shared profiles and development profiles, `plumb mods` and MCP, AI task exports.
4. **Later.** The shared rule list, an embedded browser, per-profile plugin sets (mirrored `TSBin`), a core-mods folder (`-TS2DownloadsDir`).

## Open questions

- How real mod downloads are structured (options, sub-mods, readme conventions), from a survey of MTS archives, before any inference of exclusive options.
- How MTS categorises and tags mods, for ideas for automatic tags.
- Updates in detail: versions, replacing contents, what a profile pinned to an old version sees.
- Which tasks get AI exports, and the brief's format.
- From the research: whether a listing cached at a clean exit goes stale behind a junction; loading a neighbourhood saved with packs a profile leaves out.

