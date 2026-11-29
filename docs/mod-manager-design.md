# Plumb Launcher: design

**Plumb Launcher** is a stand-alone mod manager for The Sims 2, in the spirit of Mod Organizer 2 and Vortex, built on Plumb's core crates. It keeps mods in a library, assembles them into profiles, and launches the game on a profile without changing the install. The mechanisms it relies on are in [research/mod-manager.md](research/mod-manager.md) and [research/package-metadata.md](research/package-metadata.md).

Status: designed far enough to build. Points marked **Open**, and the screens the mockup doesn't draw, are decided against the working launcher.

Built so far (`plumb-mods`, `plumb-launcher`, `plumb mods`): the default profile read in place, with its packages in load order, package digests, duplicates and unreadable packages; one-package mods for found files, *New* after the first scan, *Same folder* and *Shared prefix* suggestions, grouping by hand, *Rename…*, *Ungroup* and *Mark as reviewed*, kept in the profile's `profile.toml` by digest; Home, Mods, Load order, Add mods and Problems; launching and whether the game runs. The launcher writes only its own files (`~/Plumb/Launcher`, the digest cache).

## Audience

Players first: simmers with large Downloads folders who aren't modders. The UI speaks in mods, profiles and neighbourhoods, and keeps Plumb's terms (keys, overrides, digests) behind detail views. Modder features, such as dev profiles and PlumbEd integration, sit on top of the player features.

## Scope

- A separate program that uses Plumb's crates directly and doesn't need the daemon running. It and PlumbEd meet only in files ([architecture](#architecture)).
- Leaves Sims2RPC and TS2 Extender in place. The launcher may handle their settings; their other features are out of scope.
- Player features never write to the install. PlumbEd's game-folder targets are written there only through install records, which never touch a file Plumb didn't place.
- PlumbEd depends on the launcher, never the reverse. What PlumbEd needs first is the [MVP](launcher-mvp.md).

## Concepts

- **Install**: a game folder, such as Ultimate Collection or Legacy Collection, with its packs, game executable and default user folder. A machine can have several, listed in `plumb.local.toml`; most players have one.
- **Library**: every mod the player has, with its files kept untouched, a content hash per file and a digest per package. Profiles choose from it.
- **Mod**: packages and other files released together as one thing, such as one MTS page's downloads or all of ACR. Which packages make one mod follows [grouping](#grouping).
- **Part**: a piece of a mod that is enabled or disabled as one: a package, or an archive or folder of packages, such as one MTS download. A mod's parts can be changed after it is installed. Which parts exclude each other is metadata (a Plumb record, a rule list); without it, every part is enabled and conflicts show as override information.
- **Profile**: an install, a mod set (which of the library's mods are on, their chosen parts and their order) and the launch settings. A profile marked *dev* is a [dev profile](#plumb-and-agents).
- **Save**: one set of neighbourhoods, with the bins and caches the game keeps beside them. A profile has one or more saves, and each belongs to one profile, since removing custom content a neighbourhood uses can break it.

## Use cases

1. **First start.** A player with years of Downloads points the launcher at their game. It reads the user folder, lists the packages as mods with suggested groups, shows conflicts and missing meshes, and offers to import them. The game plays exactly as before.
2. **Install a mod.** Paste an MTS link, tick the files, done: one mod with its source page, sorted into place, with its missing requirements named.
3. **Clean up.** Find what a mod contains, what it conflicts with, what needs it and which neighbourhoods use it, then disable or remove it with that knowledge.
4. **A fresh start.** A new profile with a different mod set and a fresh save, without risk to the main neighbourhoods.
5. **Try a mod safely.** Copy a save into a test profile, add the mod, play; the original save is untouched.
6. **Fix an order problem.** A patch loads before its base: the launcher says so and the fix is one click, kept as a rule.
7. **Game-folder mods.** Install CEP or TS2 Extender's object scripts without editing the install.
8. **Mod development.** From PlumbEd, a dev profile with only the project and its dependencies, Play into it, and have the project checked against every dev profile it selects.
9. **Hand a task to an AI.** Export the new mods' names and groups or a mod's metadata questions as a brief for a chat assistant, and apply its answer.

## Mods and the library

- **Library.** One folder per mod version, holding its files as released and browsable in Explorer. Identical files across versions and mods are hard links to one copy, found by content hash. Original archives are kept optionally. It lives in `~/Plumb/Launcher`, next to Plumb's projects folder and usually on the same volume as Documents; the location is configurable, and on another volume the launcher warns that imports become copies.
- **Parts.** A profile enables a mod and picks its parts; toggling a mod switches all its chosen parts at once. Which parts exclude each other isn't inferred from folder or file names until real mods show that would work, and shared keys don't decide it either, since sub-mods override their base on purpose. Without metadata every part is on, and Plumb's patch heuristics tag packages as patches or overrides of others.
- **Tags.** Plumb tags each mod from its contents (hair, clothing, objects, gameplay, fix, lot, Sim and so on), several per mod, and players add their own. The list filters by tags.
- **Images.** MTS page images for downloaded mods, otherwise an icon of the mod's main tag. Rendered previews need a renderer of the launcher's own, since PlumbEd's is three.js in the web UI; later.
- **Updates.** Manual. A mod can gain new download links, or have its contents replaced with new archives or packages; older versions stay in the library for rollback.

## Getting mods

Every way of getting a mod ends the same way: it is a mod in the library, enabled in the profile it was added from, and marked *New*. Each starts at **Add mods**, a button beside *Play* that opens a dialog with a link field and *Add files…*; dropping files on the window opens it with them. A mod being downloaded is in the Mods list at once, reading *Downloading* with its progress, and the status bar shows the download.

- **First start.** Reading changes nothing: the launcher reads the user folder and lists every package as a mod, with suggested groups, conflicts and missing items. Importing is a separate, explained step that the player can skip. The first window has no header row, since no profile exists yet:
  1. **Finding the game.** The installer's App Paths entry for `Sims2EP9.exe` names the game folder, and the user folder is `Documents\EA Games\The Sims 2 Ultimate Collection`. When either is missing, *Find The Sims 2* asks for the game folder and the user folder, each with *Browse…* and a hint that checks the choice ("The Sims 2 Ultimate Collection: base game and 17 packs", "No Sims 2 packs in this folder.", "Downloads holds 694 packages."). *Continue* is enabled once both are valid. Further installs are added in Settings.
  2. **Reading.** The splash ([plumb-splash.png](../design/brand/plumb-splash.png)) shows with the install's name, a progress bar and "Reading packages 312 of 694", for at least 2 seconds however fast the read is. On later starts the splash shows only when reading takes longer than about half a second. Settings' About section shows it too.
  3. **Welcome.** One page, shown once, that says what the launcher is for. It speaks to the player as *you*, the only place the launcher does:

     > **Welcome to Plumb Launcher**
     >
     > **Profiles**
     > - Use *profiles* to keep separate mods and saves for different playthroughs: your main game, a fresh start, a test game, or mod development.
     >
     > **Mod library**
     > - Your mods are kept in one *library*. Each profile chooses which of them to enable.
     > - Download mods from a link, or add files you already have.
     > - Group packages that belong together into one mod.
     >
     > **Load order and conflicts**
     > - Plumb Launcher sorts your mods into a *load order*, with no renaming or moving files.
     > - Conflicts between mods and missing files are detected and highlighted.
  4. **Import your game.** The choice the welcome leads to, from the player's side: bring the current mods and saves into the launcher. The page lists what was found as label and value (*Mods*: "694 packages in Downloads and zCEP-EXTRA"; *Saves*: the neighbourhoods by name), a *Profile name* field set to *Main game*, and what importing means: the mods are in the library and can be enabled, disabled and sorted; the saves stay in Documents; starting the game from its own shortcut plays this profile. *Import* imports and opens the profile ([the default profile](#the-default-profile)); *Skip* opens the game as it is. With nothing in the mod folders, there is nothing to move, so the page is left out and the profile is set up as imported.

  After *Skip*, the game is a read-only profile: the Mods list shows what the mod folders hold, without checkboxes, under a bar with *Import…*, which opens the same page as a dialog. The profile menu has *Import game…* while it isn't imported.
- **From a link.** Paste or drop an MTS page link: the dialog lists the page's files, the player ticks some, and *Download* makes them one mod that remembers its page, with one part per file. A direct file URL downloads that file. An embedded browser may come later.
- **From files.** Drop archives, packages or Sims2Packs anywhere in the window, or pick them with *Add files…*. Both continue as a finished download does: an archive becomes one mod named after it, and a loose package becomes a mod of its own.
- **Sims2Packs** are unpacked. Their custom content becomes a library mod; a lot or Sim inside becomes a library item that is [added to a save](#profiles-and-saves), with its bundled content listed as its requirement. The wrapper's title, author and dependencies are kept.
- **Found files.** Files that appear in a profile's mod folders outside the launcher (Body Shop exports, Clean Installer output, files dropped by hand) already load, so each package is a mod at once, with the source *Downloads folder*. They need no step of their own: naming, tagging and grouping them is editing a mod.
- **New.** A mod is *New* from when it is added until the player edits it or chooses *Mark as reviewed*. The Mods list filters by it, and *Manage profiles* shows each profile's count.
- **Game-folder mods** are installed as pack overlays (`-ep<N>dir`), never into the install: CEP's base-game part, TS2 Extender's `ObjectScripts.package`, text and lot-template fixes.

### Grouping

Which packages make one mod comes from what the launcher knows. A guess is only ever a suggestion.

- **Grouped without asking**: packages whose Plumb records name one mod; the files ticked on one download page; the packages of one archive. An archive downloaded from a page is one part of the page's mod.
- **Suggested**, and grouped only when the player accepts:
  - **Same folder**: ungrouped packages sharing a subfolder of a mod folder, not its root.
  - **Shared prefix**: ungrouped packages in one folder, added together, whose file names share a prefix ending at a separator (`_`, `-`, a space, a number). A shared prefix alone isn't enough, since creators prefix every file with their name: a prefix that also appears on packages added at other times or in other folders counts as a creator's and is skipped, and the suggestion uses the longer prefix the packages share beyond it, if any. *Added together* is one drop or download, or, for found files, creation times close to each other.
- **Suggested groups** is a tab of its own, shown while there are suggestions, with their count. Its table lists each suggestion's name, reason (*Same folder*, *Shared prefix* with the prefix, or *AI answer*) and package count. Accepting is an action, not a state, so rows have no checkboxes: they are selected like the Mods list's, and *Accept group* is in the detail pane and the row menu. With several selected it reads *Accept 3 groups*, and each becomes a mod of its own. Suggestions are never merged: a wrong one is dismissed, or accepted and fixed in the Mods list. The row menu also has *Show in Mods* and *Dismiss*, which keeps a suggestion away for that set of packages. The detail pane shows a suggestion's reason, folder or prefix and packages, or for several, each one's packages under its name. Grouping by hand or by another suggestion drops the suggestions that shared its packages. The tab goes when the last suggestion is handled.
- **Suggest groups with AI.** For the many packages no rule above groups, a player can ask a chat assistant, with no agent on their computer. The instructions' text and the trial behind them are in [ai-grouping-brief.md](research/ai-grouping-brief.md): on a real Downloads folder of 670 packages, four models gave answers the parser read without a bad id or line, down to the cheapest tiers. *Suggest groups with AI…* is a button in the Mods list's toolbar, always shown, and an item in a selection's context menu. It covers the selected mods when several are selected, and otherwise every mod with a single package, since most loose files are single-package mods. It opens a dialog that states what the feature does, how many mods it covers and what is sent about each, then walks through three steps:
  1. *Save instructions…* writes one Markdown file, `plumb-groups.md`, and reveals the next two steps. A file works in every chat assistant, where a long paste may not, and sending it with no message of its own is enough. It holds the task and its rules, the ungrouped packages, and the answer format. Each package is a line with a short id, its folder under the mod folder, file name, size, date and a summary of its contents ("objects 1, code 178, text 8"). Packages identical to one already listed are left out, since the launcher knows duplicates by digest. No path outside the mod folders is included.
  2. The player sends the file to a chat assistant and copies the answer. The instructions fix the size of a group: one item or one matching set as its creator released it. A furniture set is one group, since a player who wants its pieces apart can disable single parts or use *Ungroup*. All ages of an outfit or hairstyle are one group. The creator's own colours belong with the item, told by their naming pattern; recolours by someone else, usually with another naming pattern, are a group of their own. A folder that collects many items is not a group, and neither is everything by one creator. The assistant leaves out what it can't tell, and answers with one line per group: a name, then the ids.
  3. *Paste answer* reads the clipboard, takes the group lines and ignores everything else. The dialog then reads *Answer read* with the groups found, how many of the packages they cover and what was skipped, or "The clipboard has no group list". Ids the brief didn't contain are dropped, and a group that includes an already grouped package is skipped and counted.

  **The first time**, the dialog opens on an explainer instead of the steps: one paragraph on what happens, the three steps as a diagram, and *What's sent*, the first three package lines of the real file with the number of mods and what each line holds. *Continue* goes to the steps. Later uses open on the steps, and *How it works* in the dialog's footer brings the explainer back.

  **Run with Claude Code.** When `claude` is on the PATH, the steps sit under two headings, *Claude Code* with one button and *Chat assistant* with the three steps. The launcher runs `claude -p --tools "" --strict-mcp-config --no-session-persistence` with the brief on stdin: print mode, no built-in tools and no MCP servers, so it can't read or change files. The answer on stdout goes through the same parser as a pasted one. The first run asks *Run Claude Code?* with the command, the file's size and that it uses the account Claude Code is signed in with; the approval is kept per tool, and Settings lists it with *Revoke*. While it runs the dialog reads *Running Claude Code…* with *Stop*. A non-zero exit shows the CLI's first error line in place of *Answer read*.

  *Add N suggestions* is enabled once an answer is read. Each group becomes a suggestion with the reason *AI answer*, so nothing is grouped until the player accepts it. `plumb mods groups export` and `import` write and read the same brief and answer, for an agent on the player's computer.
- **By hand**: in the Mods list, rows are selected with click, Ctrl and Shift; the checkbox only says whether a mod is enabled. With several selected, the detail pane lists them compactly, each mod a heading over its packages, one package per line, with *Group 3 mods…*, which asks for the new mod's name. The same is in the selection's context menu, with *Enable*, *Disable* and *Delete…*. *Add to mod…* works on one mod, *Ungroup* on a grouped one.
- **Grouping keeps everything.** Each grouped mod becomes a part of the new one and keeps its name and tags as a part, so *Ungroup* gives them back. Rules are keyed by package digest, so they survive both.

## Order, rules and conflicts

- **Two lists**, as in Mod Organizer 2. The **Mods** list is for enabling and browsing: a mod is a set of files switched together, and the list has no order of its own, so it sorts by its columns. The **Load order** list holds every enabled package in the order the game loads it. Conflicts happen between single resources of single packages, so order belongs to packages, and a mod's packages can sit apart when rules need it.
- **Load order** is auto-sorted from rules, and the sort is stable: a package moves only when a rule requires it. Every placement can be explained. Without rules, a mod's packages stay together in file-name order.
- **Rule sources**, strongest first:
  1. **The player's own rules**, from dragging or editing.
  2. **What a mod declares**: its Plumb record's `requires` and `load_after`, for mods that know about each other.
  3. **The shared rule list** (LOOT-style, in a git repo, shipped later), for popular mods whose authors never coordinated. It fills gaps and never replaces a mod's own declaration: where it contradicts one, that's a problem, not applied silently. It can also hold the patch-or-accident classification of overrides.
  4. **Generated rules** from conflict analysis ("looks like a patch for B") and missing-requirement inference, for what no other source covers.

  A stronger source wins a disagreement. The Load order tab's detail pane shows a package's position and its rules as a table of rule, package and source (*Manual*, *Mod*, *Shared list*, *Auto*), with a contradicted rule marked *Unused*. A player's rule that contradicts a generated patch rule is a problem, since the patch's copies then don't apply; *Remove rule* fixes it.
- **Dragging records a rule**, since a drag is the intuitive gesture and a rule is what survives a re-sort. Dragging happens in the Load order list, on one package or several selected ones, such as all of a mod's. The rule depends on what a package shares with the packages it was dragged past:
  - With packages it shares keys with, it records a *loads after* rule with each of them, on whichever side the drag put it ("after BedTweaks"), since only their order matters.
  - With none, the move is cosmetic. It records a weak pin beside its new neighbour, which a re-sort keeps when it can and breaks when a real rule needs it.

  A rule the player made, by drag or *Add rule…*, has *Remove*.
- **Rules** the player makes are stored in the profile, keyed by package digest, so each profile has its own. Shared-list entries name packages by distributed file name and content digest, like dependencies, so a rule applies to the exact version it was written for. Players see and edit *requires* and *loads after*; *incompatible* and *one of* exist in the rule files and come from Plumb records, rule lists, batch imports and agent tasks.
- **Missing requirements** are inferred from references: a package's 3IDR, GZPS, TXMT and cross-group BHAV references show what it needs, such as a recolour's mesh. A missing target is a warning; one found in the library becomes a generated rule.
- **Unchanged copies.** A package whose version is identical to the game's loses to one that changes it, as a generated rule, since an unchanged copy is a leftover of cloning and winning with it would undo the other mod's change. It follows from content hashes, and keeps a conflict the player can't judge out of Problems. The rule shows in Load order with the source *Auto* and the reason *Unchanged from the game*, and as the weakest source it gives way to any rule from the player, a mod or the shared list, which is how a mod that restores the game's version on purpose is handled.
- **Conflicts** follow PlumbEd's conflict model ([mod-conflicts.md](mod-conflicts.md)), computed by the same code. A conflict is the set of packages that hold differing versions of the same keys; identical versions are duplicates and listed apart; patches are classified with their reasons and whether they apply. Every resource type belongs to one category, *Behaviour*, *Visual*, *Text* or *Other*, which says what is likely to change, most severe first.
- **Showing a conflict.** The launcher names packages by their mods. Shared resources show as counts per category ("Behaviour 2, Text 1"), and in *Resolve…* as a list under a heading per category, each resource with its name and type. A mod's detail pane lists the mods it conflicts with, a package's lists the packages, and Problems has one conflict per set of packages, ordered by its most severe category. Deeper analysis opens in PlumbEd.

## Files that aren't packages

Most mods are packages only ([research](research/non-package-mod-files.md)). The other files a mod can ship have no place in the load order. Each kind is handled in its own way:

| Kind | Handling |
|---|---|
| Sims2Pack | Unpacked by the launcher, never by the game's installer. Its packages become a mod, and its lot or Sim a library item added to a save. |
| Readmes, previews, a placeholder `empty.package` | Kept with the mod, not installed. |
| SC4 terrains, music, `.asi` plugins | Collide only by file name. The launcher renames one when two mods use the same name. |
| Neighbourhood folders | Kept in the library and added to a save as a copy ([neighbourhoods](#profiles-and-saves)). Never enabled like a mod. |
| Camera files (`Cameras/*.txt`) | Built per profile. Mods that change different camera files combine. For the same file, one mod wins. |
| `userStartup.cheat` | Written by the launcher for each profile, from the mods' lines and the profile's own options. |
| `Graphics Rules.sgr`, `Video Cards.sgr` | One per profile, and one mod wins. No merge. |
| Lighting and catalogue scripts | Fragments are included the way the Scriptorium does it: the launcher writes the `wildInclude` lines into the pack overlay and collects each mod's fragments ([research](research/scriptorium.md)). A mod that replaces a whole script wins or loses that file. |
| Packages that replace a Maxis file in the install | Placed in the pack overlay. Two mods replacing the same file is a conflict over that file, not over resources. |
| Executable patches, ASI loaders | One of each per profile: a choice in the profile, not a conflict. |

- **Three strategies.** Every such file has a target path, and its kind decides what the profile's build does when several enabled mods provide it:
  - **Separate**: each mod's file gets a path of its own. The profile records the name it gave each file, so the name stays the same from one build to the next.
  - **Combine**: the launcher generates the file from every mod's contribution, in the order the mods were added to the profile. Nothing is recorded, since the result follows from the enabled mods. Two contributions that set the same thing differently fall back to *choose* for that file.
  - **Choose**: one mod's file is used. The profile records, per target path, the competing files in order of preference, each by mod and content digest, and the first enabled one wins. Until the player chooses, the most recently added mod's file is used and the conflict shows in Problems, where *Resolve…* sets the order. A changed file no longer matches its entry, so the conflict is asked again.
- **Built files** are the launcher's own, recorded in the install records and rebuilt when the profile's mods change. The mods' files in the library are never edited.
- **Names that can't change.** A catalogue script fragment names its package by file stem, so the launcher never renames a package a fragment refers to.
- A neighbourhood's folder name is free: the `N001` pattern is a convention, and longer names work (reported in community discussions; to be confirmed in game).
- **Open**: parsing camera files to merge two mods' changes to one file; where the game restores a missing camera file from.

## Profiles and saves

- **Packs.** A profile loads every pack its install has. **Open**: letting a profile leave packs out (`-ep:`, with Mansion & Garden always on, since Sims2RPC and TS2 Extender need it).
- **Neighbourhoods, lots and Sims are added to a save.** They sit between a mod and a save: a downloaded one goes into the library, in no save, and is never enabled like a mod.
  - *Add neighbourhood…* on a save lists the library's neighbourhoods and the game's own, from the install's templates, each with its source. It copies the chosen one in under a free prefix, renaming the folder and its files when the prefix is taken. One neighbourhood can be added several times and to several saves, the game's own included: a second Pleasantview is a copy under another prefix.
  - A lot or Sim from a Sims2Pack is added the same way, to a save's `LotCatalog` or `SavedSims`.
  - Each copy is the save's own from then on. Adding first lists the mods the item uses that the profile lacks, as *Copy to profile…* does.
- **Saves are sandboxed** to their profile. *Copy to profile…* first lists the custom content the neighbourhoods use that the target profile lacks; the original stays.
- **Removing content in use.** Disabling or deleting a mod whose content a profile's neighbourhoods use warns with the neighbourhoods, lots and Sims that use it, and still allows it. The check runs in the background, so toggling stays instant.
- **Launching** goes through the profile's install: its `Sims2RPC.exe` when present, which passes switches through, else its game executable. Game state is per install, and switching an install's profile is blocked while its game runs.

### The default profile

Each install has a default profile, whose first save is the install's real user folder, in place. Until it is imported it is read-only: the game loads its mod folders as they are, and the launcher only reads them.

*Import* makes it a profile like any other. The files of its profile-owned folders (`Downloads`, `zCEP-EXTRA` and the like, `SC4Terrains`) move into the library, with each file's original path recorded, and those folders are then built like every profile's ([profile folders](#architecture)). Launching the game any way, from a desktop shortcut too, plays the profile's current set. Neighbourhoods never move. The real folder also stays the home of the shared folders, which other saves link to. *Restore*, in Settings and run by the uninstaller, turns the built folders back into real ones: imported files return to their recorded paths, and mods added since stay in the library.

## Interface

- **Slint**: one native Rust binary, drawn with Slint's software renderer by default, which keeps memory near 35 MB. The Pearl style is restyled in Slint rather than shared, and conflict and compare views are rebuilt and simplified for players. Context menus and dropdowns are Pearl overlays drawn in the window: Slint's native menus block rendering while open and, like its standard combo box, can't take the style.
- **The window** keeps the system's title bar, naming the app and the open profile. The launcher opens on the profile last used.
- **One header row** holds the profile menu, the tabs (Mods, Load order, Saves, Problems, and Suggested groups while there are any), *Add mods* and *Play*. The selected tab names the view, so views have no heading of their own. *Play* names and starts the save last played; its arrow lists the profile's saves, and with one save it is a plain button.
- **The profile menu** is the profile's name in the header. It lists the profiles, with dev profiles under their own heading when there are any, then *New profile…*, *Manage profiles…* and *Settings*. With several installs, each profile names its install.
  - *New profile…* asks for a name and the mods: *None*, or *Copy mods from* a chosen profile. The profile starts with a new save.
  - *Manage profiles…* replaces the tabs with a table of the profiles, with *Back*: mods enabled, saves, last played, and the Problems and New counts, plus the install when there are several. A row's context menu has *Open*, *Rename…*, *Dev profile* and *Delete…*, and double-clicking a row opens it.
- **The Mods list is the library.** It lists every mod the player has; a row's checkbox says whether the mod is enabled in this profile, and its detail pane sits beside the list. The filter has *All mods*, *Enabled*, *Disabled*, *New* and *With problems*. Before it is imported, the default profile is read-only: the list shows what the mod folders hold, without checkboxes, under a bar offering *Import…*.
- **Saves** lists each save as a heading row over its neighbourhoods, with Families, Lots and Last saved; a heading's arrow collapses or expands its neighbourhoods. Rows have no *Play*, since *Play*'s arrow chooses the save.
  - A neighbourhood's detail pane shows its save, source (*Base game*, a pack, or where it was downloaded), folder, families and lots, and the mods it uses with the lots and Sims each one is used by. A save's shows its neighbourhood count, size and folder, and the mods in use across its neighbourhoods.
  - *New save…* and *Import save…* are in the toolbar. A save's menu has *Add neighbourhood…*, *Rename…*, *Duplicate…*, *Copy to profile…*, *Show in folder* and *Delete save…*; deleting is disabled for the save that is the install's own user folder. A neighbourhood's menu has *Show in folder* and *Delete neighbourhood…*.
- **Copy states what the launcher can derive**: the source of a package's position (*Manual*, *Mod*, *Shared list*, *Auto*, or its pack for an overlay), a heuristic named as one ("Looks like a patch for…"), saves listed by name. No advice the data can't support. Problem and new-mod summaries are counts, shown on the profile they belong to, and a section with nothing to say is left out. The exception is *Used in saves*, which always shows: "None detected" is what a player cleaning up looks for, and it reads *Checking…* while the background check runs.
- **A mod's actions** are in its row's context menu, with the mod's own actions first and *Delete…* last: *Open page*, *Show in folder*, *Show in load order*, *Rename…*, *Tags…*, *Add requirement…*, *Add to mod…*, *Ungroup*, *Mark as reviewed*, *Disable*. Only those that apply show. The detail pane keeps one button, *Open page* or *Open in PlumbEd*. A package's row in Load order has *Add rule…*, *Show mod* and *Show in folder*. The launcher has no command palette.
- **Undo.** Everything the launcher records about mods is its own files: groups, names, tags, which mods are enabled, rules, dismissed suggestions. Every such edit is kept in a journal, and Ctrl+Z steps back through it. Since the launcher has no menu bar or palette to hold it, the notice after an action carries *Undo* ("Grouped 3 mods as brick_walls_set").
- **Deleting.** Disabling a mod keeps it in the library. *Delete…* deletes its files from the library, naming first the profiles it is enabled in and the saves that use it, and is the one action that can't be undone.
- **Problems** lists errors (a missing requirement), warnings (contradicting rules) and conflicts, with a filter by kind. The tab's count is errors and warnings. Each problem has its one fix as a button (*Open page*, *Remove rule*, *Resolve…*); its context menu has *Details* or *Compare*, and *Ignore*, which hides that problem for those package digests until the *Ignored* filter brings it back.
- **Resolving a conflict** is a decision, never only silence. *Resolve…* lists the shared resources by category and asks one question, *Wins*: one of the conflict's packages, each named by its mod with the current winner first, or *Either order works*.
  - Under the chosen winner, a line states the consequence ("ACR's versions of the 3 resources are not used.") and a checkbox can mark the winning package as a patch for the other mod ("GentlerAging.package is a patch for ACR"). The mark belongs to the package, never to its whole mod: a compatibility patch is often one optional package of a larger mod.
  - A winner without the checkbox is the common case: a player who can't judge the conflict picks an order to try. Nothing asks them to say so.
  - The result is a rule from the player in the profile: *After* for a winner, *Patch for* when marked, *Any order* for either. A resolved conflict leaves Problems and shows as that rule in Load order; removing the rule brings the conflict back, as does a change to either package or to the resources they share.
  - A patch mark and *Any order* are what the shared rule list can carry. *Compare in PlumbEd* is where a conflict can be understood in depth.
  - A file conflict uses the same dialog with the file's path and only the winner.
- Mockup: [08-launcher.html](../design/mockups/08-launcher.html).

## Plumb and agents

- **PlumbEd** shares the profiles. It reads a profile as a game setup, and Deploy and Play target a chosen profile.
- **Deployed projects are mods.** A project's first deploy into a managed profile adds it to that profile as a mod with the source *PlumbEd project*, enabled. Its files live in the project's deploy folder, owned by the install records, not in the library. Later deploys update its files and keep the player's choice: a project disabled in the launcher stays disabled, and PlumbEd's deploy status reads *Deployed, disabled in this profile* with *Enable*. In the launcher its source is *PlumbEd project*, with *Open in PlumbEd* instead of *Delete…*, and its parts and rules come from the project. Undeploy removes the mod. In the default profile before it is imported nothing is enabled or disabled: deployed files load.
- **Dev profiles** are profiles marked *dev*, each with its own install, mod set and saves: a CEP setup, the modder's usual mods, Legacy Collection to test another edition. A project selects the dev profiles it uses and PlumbEd checks it against each. The profile menu lists them under their own heading. They can be created from either tool.
- **Agents** read and edit the library, profiles and rules as files, through the same crate the app uses: a `plumb mods` command group and the daemon's MCP tools. For players without a local agent, tasks such as labelling imported mods or writing their rules get *Copy instructions for an AI* or *Export task file* actions, producing a Markdown brief for a chat assistant.

## The user folder

Every user-data folder has an owner, since `-activeUserDataDir` moves them all together. From a real Ultimate Collection user folder:

| Folder | Holds | Owner |
|---|---|---|
| `Downloads`, `zCEP-EXTRA` and any other folder of packages | Mods | Profile, built from the library |
| `SC4Terrains` | Neighbourhood templates | Profile, built from the library |
| `Collections` | Catalogue collections, some from mods | Profile |
| `Config`, `Cameras` | Options, `userStartup.cheat`, camera settings | Shared; a profile can have its own copy |
| `Neighborhoods`, `LotCatalog`, `SavedSims`, `Storytelling`, `Thumbnails` | What the game saves | Save |
| `PetBreeds`, `PetCoats` | Seeded by the game, plus the player's own | Save |
| `Music`, `Paintings`, `Movies`, `Screenshots` | The player's own media | Shared by all profiles |
| `Logs`, `*.cache`, `ContentRegistry` | Rebuilt by the game | Save, disposable |

Each save is its own user-data root: real folders for what the save owns, and junctions for what the profile or every profile shares.

## Architecture

```
plumb-core, plumb-db, plumb-save ─→ plumb-mods ─→ plumb-launcher (Slint app)
                                              ├─→ plumb-cli (plumb mods …)
                                              └─→ plumb-server (MCP, PlumbEd's profiles)
```

- **`plumb-mods`** holds everything but the UI: installs, library, mods, parts, profiles, saves, rules, grouping, sorting, install records, and building a profile's folders. The app, the CLI and the daemon call it alike; none needs another running.
- **Files are the truth, and the only meeting point.** A `mod.toml` per library mod, a `profile.toml` and `installs.toml` (install records) per profile, and rules files, all read directly and watched; writes take a short file lock. Each profile's inventory generation is a file either side watches. A per-install state file holds the running game's process id and profile: whichever side starts the game or sees it running writes it, and the other checks that the process is alive. Pending changes are in the files, and whichever side sees the game exit applies them under the lock. HTTP or MCP between the launcher and PlumbEd is a later convenience.
- **The daemon** is one per machine, serves every install and profile, and follows the same files.
- **One index entry per package digest.** The package index is SQLite in WAL mode, opened by the app, the CLI and the daemon alike. It indexes each distinct package once (entries, content hashes, references, GUIDs) with `plumb-db`'s code; whoever needs a package first indexes it, and the index can be rebuilt from the files. The base game and packs are indexed per install, with identical pack files indexed once. A profile's override stacks are computed from its ordered mods, so a new profile costs no indexing.
- **Profile folders.** A profile's mod folders are built from the library: folders whose names set the load order in the game's NTFS listing order, holding a hard link to each enabled package. Hard links need no administrator rights and keep the library's files untouched. A mod with every part enabled and its packages in one run of the order can be a single junction to its library folder instead. Hard links need the library on the profile's volume; elsewhere the files are copied. The game caches each folder's listing by the folder's timestamp, so a rebuilt folder gets a new timestamp ([research](research/mod-manager.md#load-order-by-junction-names)).
- **Changes apply immediately.** Every change is written to the profile's folders at once, so they always match the profile and an outside launch sees the current set. While the game runs, changes wait for it to exit, and the status bar says so. A changed folder behind a junction gets its listing cache invalidated ([research](research/mod-manager.md#load-order-by-junction-names)).

## Phases

1. **Foundation.** Library with adding files, found files and grouping, default-profile takeover and *Restore*, profiles with saves, mods and parts, auto-sort with pins, a player-level conflict view, several installs, launching.
2. **Getting mods.** MTS links and archives, Sims2Packs, missing-requirement inference, the usage check on disable, *Copy to profile…* with its content check, manual updates.
3. **Plumb integration.** Game-folder overlays, PlumbEd's shared profiles and dev profiles, `plumb mods` and MCP, AI task exports.
4. **Later.** Library neighbourhoods and *Add neighbourhood…*, with extra copies of the game's own, per-profile pack selection, the shared rule list, an embedded browser, per-profile plugin sets (mirrored `TSBin`), a core-mods folder (`-TS2DownloadsDir`).

## Open questions

- Testing cheats on by default in dev profiles, as a structured profile option rather than an edit to `userStartup.cheat`, possibly set by the [debugger plugin](debugger.md).
- How real mod downloads are structured (options, sub-mods, readme conventions), from a survey of MTS archives, before any inference of exclusive options.
- The thresholds for *Shared prefix* suggestions (shortest prefix, how close creation times must be), from a survey of real Downloads folders.
- *Run with Codex* beside *Run with Claude Code*: the `codex` command line with no tools and no file access isn't verified yet.
- Finding a Legacy Collection install and its user folder, which detection doesn't cover.
- A grouping mode that selects rows without Ctrl and Shift, if players don't find multi-selection and the context menu.
- How the AI instructions do on an unsorted folder, which the trial's folder was not.
- How MTS categorises and tags mods, for ideas for automatic tags.
- Updates in detail: versions, replacing contents, what a profile pinned to an old version sees.
- Which tasks get AI exports, and the brief's format. The exports are for work a player can check by reading the answer: names, groups, tags. Problems has none.
- Merging conflicting packages for a player who doesn't use PlumbEd, as a generated patch package. Three routes, none designed: a mechanical merge where two mods change different fields of a resource, which needs no AI; an agent on the player's computer with PlumbEd and Plumb's MCP tools; and a pasted brief for a web chat assistant, carrying the conflicting trees as Sima or `.sasm` with the game's version. The last is the only one the core audience can use, and the one least likely to work: the answer can be assembled but not checked for what it does.
- Whether PlumbEd's conflict view should say *Wins* where it says *Used* and *Overridden*. The two tools may use different words when their audiences differ.
- Save backups: the launcher should back up saves. What that covers (when, how many, restoring a neighbourhood or a whole save) is undecided.
- Whether the game loads hard-linked packages as it does ordinary files (expected, since a hard link is one), and whether a built folder's new timestamp is enough to refresh its cached listing.
- From the research: whether a listing cached at a clean exit goes stale behind a junction; loading a neighbourhood saved with packs a profile leaves out.

