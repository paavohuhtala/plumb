# The Scriptorium and the content that depends on it

How custom modular stairs, fireplaces, walls, fence arches and light overrides get into the game, what Numenor's Scriptorium does for them, and what Plumb needs to build such content. **Confirmed** means read from the game's files, the engine or the mod's own files; **tested** means seen in the game; **inferred** means a reading no test has settled; **reported** means a modder's or the mod page's statement that wasn't checked here.

Sources: the Scriptorium v2.2f page and its manual-installation text, the Custom Walls Repository & Index page and its four wall archives, the fence-arch and fence ("Pinegultcher") set, a custom stairs set (Pinegultcher recolorable stairs, Elven stairs), Numenor's fireplace-template thread, Radiance 2.4 and its archive listing (all on ModTheSims, 2008 to 2017, downloaded to scratch and read as data, nothing executed), the install's own `Catalog/Scripts` and `Lights` files, and `Sims2EP9.exe` in Binary Ninja. The user's folder holds none of this content: no Scriptorium folders, no `wildInclude` line in the install, no stair, fireplace, wall or arch from these sets. The scripts are the stock ones, all dated 2015-01-15. Nothing here has run in the game; see [Tests and open questions](#tests-and-open-questions).

## Summary

- **The Scriptorium is not a package.** It adds no content and overrides no resource. It is an installer that edits the game's own text scripts in the install folder (`TSData/Res/Catalog/Scripts/*.txt`, `TSData/Res/Lights/Lighting.txt`) so that they include every file dropped into new `Scriptorium_*` folders next to them. **Confirmed** (manual-installation text; stock scripts show the target files).
- The game defines walls, fences, fence arches, fireplaces, modular stairs, decks, foundations, pools and more as **products in text scripts**, not as resources in packages. A product is an ID plus a block of directives. Packages supply what a product refers to (objects by GUID or name, models by scenegraph name, catalog text by package file name). A package alone can't add a product, which is why custom stairs, chimney fireplaces, walls and fence arches need a script entry. **Confirmed** from the stock scripts and the parser's strings; the engine's lookup code isn't traced.
- Every script file is read from every pack's folder and the union counts. The same file name exists in 17 folders of the UC install. Many packs define the same stairs product again, identically. **Confirmed** (stock files). When two files define one ID, the first one read wins and later blocks are dropped: walls, fences and arches are read oldest pack first, so the base game's block wins; stairs and fireplaces are read newest pack first, so the newest pack's block wins. **Confirmed** (Binary Ninja, [below](#the-engine-side)), apart from the root order, which comes from the path table ([r3](r3-resource-loading.md#load-sequence)).
- Custom content comes as a package for `Downloads` plus a small text fragment for a Scriptorium folder. The fragment is named `<ID>_<Name>.txt` by convention. Nothing in `Downloads` can carry it, because the game reads scripts only from the install: the script paths chain to each pack's `TSData/Res/` and never to the user-data root, so the user folder can neither add nor override a script file. **Confirmed** (path table and loaders).
- Not everything needs it. Chimneyless fireplaces and plain fences (XFNC) are ordinary packages. Fence arches, chimney fireplaces, modular stairs, new wall types and `.nlo` light overrides in the install need a script entry. Light overrides can also ship as a `0xADEE8D84` resource in a package, which needs nothing. **Confirmed** (package contents; Store content and Maxis packs), apart from XFNC-only fences, which are **inferred** from the XFNC's own fields.
- Plumb never writes the install folder ([editor-design.md](../editor-design.md#guard-rails)), so a project that builds this content builds the package and a script fragment, detects whether the Scriptorium is installed and the fragment present, and tells the person what to copy where ([What Plumb needs](#what-plumb-needs)).

## What the Scriptorium is

Author Numenor (MTS 4407), retired; v1.0 2006-09-26, v2.2f 2009-04-30 (bundles Radiance 2.4), freeware, redistribution forbidden. 173,640 downloads of the installer. It replaced an older "Custom Walls" installer and took over the custom-lights support from CEP (the Color Enable Packages, CEP 3 had a `CEP3_CustomLights` folder that the manual renames to `Scriptorium_CustomLights`). **Reported**, from the page.

What it changes, from the manual-installation text (the installer is an Inno Setup executable that wasn't unpacked, so the automatic path is taken to do the same, **reported** by the page):

| Edit | Where (under the newest pack's `TSData/Res/` in the installer's reading of "the game folder") |
|---|---|
| Add `wildInclude "Scriptorium_Fireplaces\*.*"` to `fireplaces.txt` | `Catalog/Scripts/` |
| Add `wildInclude "Scriptorium_ModularStairs\*.*"` to `modularstairs.txt` | `Catalog/Scripts/` |
| Add `wildInclude "Scriptorium_Walls-Fences-Arches\*.*"` to `walls.txt` | `Catalog/Scripts/` |
| Add `wildInclude "Scriptorium_CustomLights\*.nlo"` to `Lighting.txt` | `Lights/` |
| Create the four folders, and shortcuts to them in `Downloads` (the game ignores shortcuts) | |
| Optional: replace the lighting files with Radiance 2.4 | `Lights/` of every pack (its archive holds `Lighting.txt`, `downtown_lot.txt` and `.nlo` files per pack), plus an edit of `userStartup.cheat` |

- v2.2 added decks, foundations and pools (a fourth shortcut, "Decks-Foundations-Pools"); the manual-installation text predates it and doesn't list `deckfoundations.txt`. **Reported.**
- Fence arches share the walls folder: `fencearches.txt` and `fences.txt` aren't included separately, and the folder is named "Walls-Fences-Arches" because the three share one ID space. **Confirmed** for the folder name; that arches are read from the included `walls.txt` fragments rather than from `fencearches.txt` is **inferred**, since the fragment files declare `fenceArch` blocks and the manual only edits `walls.txt`, so the parser accepts fence-arch blocks while reading `walls.txt`.
- The installer doesn't overwrite customized files, and its uninstall keeps the fragments.
- It is not needed for the game to run; a person can paste a fragment at the end of the matching stock script instead. The stairs sets say so ("copy the contents of my text file to the end of your modularstairs.txt"). **Confirmed** (sets' readmes).

### The engine side

`Sims2EP9.exe` (UC) holds one text-script parser with a command table. Each command has a name, a help string and an argument reader. **Confirmed** (Binary Ninja; names recorded in the database):

- `wildInclude` ("Includes multiple files matching names with wild cards. Use 'subfolders' option to scan subfolders.") takes a pattern and an optional `subfolders` option. Maxis uses it in the UL pack's own `Lights/Lighting.txt` (`wildInclude "*.nlo"`), so the directive is stock behaviour, not something the Scriptorium adds. `sinclude` (Lighting.txt, `sinclude "EP9Lights.nlo"`) and `include` are the single-file forms.
- **How `wildInclude` expands** (**confirmed**, `CommandParser_WildIncludeFiles`, `CommandParser_IncludeFile` and the default file interface in the database):
  - The pattern is joined to the folder of the file that contains the line, by plain string concatenation. So `Scriptorium_Walls-Fences-Arches\*.*` in a pack's `walls.txt` names a folder next to that `walls.txt`, and an absolute pattern breaks (it gets the folder prepended). `include` and `sinclude` resolve the same way; `sinclude` only adds "no error if missing".
  - Without `subfolders` only that one folder is listed, files only. With `subfolders`, the matching files of a folder come first, then each subfolder in full, depth first; subfolders are entered whatever their names.
  - Each match is included as if by `include` with its full path, so a fragment's own `include` lines resolve against the fragment's folder. The fragment's blocks join the including file's parse, which is why a walls fragment can hold `fenceArch` blocks.
  - No match is no error: the loop runs zero times.
  - Order: the finder that lists the folder is the one the package scan uses, which returns the raw directory listing without sorting (on NTFS, upper-cased name order, [r3](r3-resource-loading.md#scanning-a-folder)). **Inferred**: the routine that filters the listing into the include list sits in the `.securom` section and wasn't read. Name matching is likewise **inferred** to be the Windows wildcard rules (`*.*` matches every file).
- The product keywords include `wall`, `fence`, `fenceArch`, `fireplace`, `modularStairs`, `deck`, `foundation`, `pool`, `stage`, `awning`, `roof` and others, each with its own "Same … ID used twice in the same … product file" check. The check is per file, so one ID defined by several files isn't an error.
- The script files are path IDs: `Scripts/` (`0x8CC63107`) is a child of `Catalog/` (`0x2BD051F9`), and `fireplaces.txt`, `modularStairs.txt`, `walls.txt`, `wallPatterns.txt`, `fences.txt`, `fenceArches.txt`, `deckFoundations.txt` and the rest are its children. `Lights/Lighting.txt` is registered directly under `Res/`. `Catalog/` and `Res/` hang off the per-pack `TSData` root with a mask of every pack; the user-data root (`0x2BCFCE83`) is the parent only of user folders such as `Downloads`, `Collections` and `Neighborhoods`. **Confirmed.**
- **Loading.** `BuildScripts_LoadAll` resolves each script file's path ID to one path per pack, parses every copy that exists, and inserts a product only if its ID isn't known yet. Walls, fences and arches walk the pack list forwards (base game first), stairs and fireplaces backwards (newest first). `fenceArches.txt` and `fences.txt` are read too, by their own loaders. `Lighting.txt` is read from every pack but the newest, then the newest, and the `0xADEE8D84` package resources run after all of them. **Confirmed.**
- `ignoreErrors true`, in every stock script, makes a malformed block a skipped block rather than a failed load. **Confirmed** as a directive in the stock files; its exact effect is inferred.

## Product scripts

The directive syntax is documented in each stock file's header comment. Only what a package has to agree with is listed here.

### Modular stairs

```
catalogTextResource tb-RecolorableStairs_PineGultcher-Mesh 139
modularStairs 1783
objectID landing     0x0050C1B9
objectID placeholder 0x0050C1B8
objectID step        0x0050C1BA
objectID topStep     0x0050C1B7
objectID bottomStep  0x0050C1AB
catalogTextIndex 0
```

- A product is five OBJD GUIDs, the "selector" of each part. **Confirmed** by resolving the Maxis stairs 8 (`modularStairs 8`) to one group: landing = "Hi Stub" and placeholder = "Hi Cutout" (OBJD type `normal`), step = "Bridge" and bottomStep = "End" (type `modular_stairs`), topStep = "Portal" (type `modular_stairs_portal`). The group also holds "Portal - A", the lead of the multi-tile portal, which no directive names. The OBJD `guid` field is the identity; `proxy_guid` and `original_guid` are not what the script uses.
- A stair set's package is a clone of a Maxis stairs group in the package's own group (`0xFFFFFFFF`): six OBJDs and OBJfs, SLOTs, the TTAB with Go Upstairs/Go Downstairs, BHAVs `0x1000` and `0x1005`, name tables, the scenegraph models and a GLOB naming the Maxis semi-global `StairModularGlobals` (63 trees, used by 23 groups). So a stair mod depends on the Maxis library by name and overrides nothing. **Confirmed** (unpacked Pinegultcher stairs).
- **Catalog text**: `catalogTextResource <package file stem> <STR# instance in decimal>`, and `catalogTextIndex N` selects strings `3N`, `3N+1`, `3N+2` (price, name, description). **Confirmed** both ways: the Pinegultcher package carries `STR# FFFFFFFF 0x8B` ("Stairs info": `80`, name, credit) and the script names the package stem and 139; Maxis's stairs 8 with `catalogTextIndex 9` reads strings 27 to 29 of `Build.package`'s `0x8B` ("45", "Almost Indestructible Stairs in Concrete", description). The stem resolves to the package's local group, which the game derives from the lower-cased file name ([r3-resource-loading.md](r3-resource-loading.md#local-group-0xffffffff-and-groupscache)), which is why the stairs' own OBJDs and strings can all sit in `0xFFFFFFFF`. The engine path from stem to local group is **inferred** from that match.
- **IDs in use.** Stock: 0 to 7 (base game), 8 (concrete; defined identically by 15 pack files), 9 to 14 (Open for Business), 15 to 17 (Pets), 18 (Best of Business SP5), 19 to 22 (Bon Voyage). Community: 801 (Elven), 1783 (Pinegultcher), 2008 (a Crocobaura set), by the numbers in their file names. No registry exists; a modder picks a number. **Reported** for the absence of a registry, **confirmed** for the numbers seen.
- The Elven set's fragment has `catalogTextIndex 801` and no `catalogTextResource` line: the index then refers to whichever resource the previous line named (stock `build 139` here, which has no entry 801), and the set's own instructions say "the price is 0". The package's own text is only read when the line names it. **Inferred.**

### Fireplaces

```
fireplace 6
mantle "Fireplace Hearth - Hobo"
chimneyhearth "Fireplace Hearth - Hobo - Pipe"
chimneytop "Fireplace Hearth - Hobo - Pipe Cap"
ChimneyTopFP "Fireplace Hearth - Hobo - Pipe Cap - FP"
catalogTextIndex 6
```

- The four or five parts are named by OBJD **name**, not GUID: `mantle`, `chimneyhearth`, `chimneytop`, `ChimneyTopFP` and, for chimneys that start on the foundation level, `chimneyFoundation`. **Confirmed**: every name in the stock `fireplaces.txt` files equals a Maxis OBJD name ("Fireplace - Loft - Mantle", "Fireplace Hearth - Hobo - Pipe Cap - FP", …), and the multi-tile sub-objects carry suffixes (`- 0,0`, `- 1,0`) the script leaves out. The lookup being by the OBJD's name field is **inferred** from that match. Numenor's template guide tells makers to give the OBJDs one unique name and use it in the fragment.
- Stock IDs: 0 to 4 (base), 5 (Pets), 6 (Seasons), 7 (Bon Voyage), 8 (BoB SP7), 9 (Apartment Life). The template guide lists 9, 75 and 99 as taken by custom creators and says any number to 65535 works, so ID 9 was claimed by the community before Maxis shipped Apartment Life's fireplace 9. **Reported**; the collision is **confirmed** only as two claims on one number. Nothing says what the game does with a clash.
- Fireplace set packages use text resource `0xFF` (the guide's fix for sets from before 2007-02-25 changed `144` to `255`), in the package's local group.
- **Chimneyless fireplaces need no script**: the template guide has "NoChimney" versions with no text file, "under Buy, Appliances, Misc", and a 2016 wall-fireplace set is plain objects. **Reported.** The chimney is what makes a fireplace a product; the build tool reads `fireplaces.txt`.

### Walls, fences and fence arches (one ID space)

Every stock header says "the IDs here are in the same number space as the IDs in fences.txt and fenceArches.txt. Make sure there are no duplicates within or between these files" and "IDs must be less than 255". Stock then uses 300 and 301, so the limit isn't enforced at 301 at least. **Confirmed.** Numenor's index says any value 1 to 65535 is usable, which is **reported**.

- **A wall product has no mesh.** `walls.txt` is headed "walls with engine-generated geometry": a block gives behaviour flags (`wallThickness`, `mayCutAway`, `requiresFlatBottom`, `requiresFlatTop`, `submersible`, `verticalSpan`, `blocksLight`, `blocksPlacement`, `bearsLoad`, `notRendered`, `deleteTool`, …), `defaultPattern "blank"` (a wall pattern name; textures and patterns are separate, XOBJ-based, and Plumb already reads them), `thumbnailResource N 0x499db772 0x…` (four catalog thumbnails: wall, room, diagonal room, octagonal room, group/instance of an image the game already has) and `catalogTextIndices 0 1 2 3`. So the "custom walls" of the repository are new kinds of wall: unleveled (`requiresFlatBottom false`, `requiresFlatTop false`), invisible (`notRendered`, blocks light), prison (`notRendered`, light passes), no-cutaway (`mayCutAway false`), Snappledude21's walkout basement walls (93, 94) and ClickNPsycho's insulated walls (120 to 126). **Confirmed** (the four fragments).
- A wall package is **one resource**: `STR# FFFFFFFF 0x81`, 12 strings (price, name, description for each of the four tools), named after the package file stem used in `catalogTextResource 90_UnleveledWall 129`. The Maxis table it mirrors is `Build.package`'s `0x81` ("WallTool"). **Confirmed** (the four packages are 894 to 946 bytes).
- **Deck, foundation, pool and stage products** reference wall IDs through `wallStyle` (deck skirts are walls 4, 16, 24; foundation wall 23; pool wall 29; stage wall 301) and floor patterns by name; stock IDs 0 to 5. **Confirmed.**
- Stock walls: 1, 3, 4, 16, 23, 24, 29 (base; fence 2; fence arch 26), 300 (OFB), 301 (stage). Community per the index: 30 to 44 (reserved, pool walls, removed), 80 to 88 (Numenor's fence arches), 90 to 92 and 95 (his four wall types), 93 and 94, 120 to 126, 150 to 175 and 200 to 204 (work in progress). Wall 1 is defined again by 9 later packs with more thumbnails than the base game's block; the walls loader keeps the first block it reads, the base game's, and drops the rest (**confirmed** in the loader, the effect on the catalog untested). `plumb-server`'s pattern reader lets a later block win for pattern names; the pattern loader reads newest pack first, and whether it keeps or replaces a repeated name isn't traced.
- **A wall's ID is persistent.** The game's debug string prints "Wall Style: %d" for a placed wall, and the index says a lot with a missing custom wall loses it (older versions replace it with a black iron fence, newer remove it). So lots store the ID. **Inferred** (string and reported behaviour); the saved lot layout hasn't been read. An ID, once published, can't change.

**Fence arches** (`fenceArch N`), from Numenor's set:

```
fenceArch 80
catalogTextResource Numenor_FenceArch_80_Trellis-LightWood 255
archCenterModel "numenor-fencearch-trellislightwood-center"
archEastModel   "numenor-fencearch-trellislightwood-east"
archWestModel   "numenor-fencearch-trellislightwood-west"
archPostModel   "numenor-fencearch-trellislightwood-post"
catalogTextIndex 0
mayPlaceDiagonally false
```

- The four models are named by their scenegraph names (the CRES resource names), not by key. The package (20 entries) holds the four CRES/SHPE/GMND/GMDC groups, TXMT/TXTR and `STR# FFFFFFFF 0xFF` ("FenceArch info": price, name, credit). The Maxis arch is `fenceArch 26`, models `fenceDeckAgedWoodArchTrellis{Center,East,West,Post}` in `Sims3D`. **Confirmed.** The suspended variants (84 to 88) share the same fragment shape with different models.
- A fence arch has no OBJD. Its catalog entry comes from the script's text index, and the set ships no thumbnail resource, so the game shows its default. **Confirmed** (package contents); the default thumbnail is **inferred**.

**Fences** (`fence N` blocks `railModel`, `diagRailModel`, `postModel`) have one stock block, `fence 2`, hidden from the catalog. The Pinegultcher fences are not scripts: each package holds an `XFNC` (`0x2CB230B8`, a CPF) with `rail`, `diagrail` and `post` model names, `name`, `description`, `guid`, `cost`, `height`, `type = fence`, and the string-set pointers, plus an STR# (`0x7B`, three strings) and the scenegraph. The set's text says the Scriptorium is required, which holds for its arches. Fences needing nothing is **inferred** from the XFNC carrying its own model names and the set shipping no script for them.

### Light overrides

- `.nlo` files are lighting scripts: `create Six(lightingCeilingStylish_light)` and `lightAttribOverride <light name> intensity 1.5`. The install has 35, one or more per pack, pulled in by `sinclude`/`wildInclude` from each pack's `Lighting.txt`. **Confirmed.**
- The same language ships inside packages as `0xADEE8D84` resources, which the game runs for every key ([r3-resource-loading.md](r3-resource-loading.md#types-that-dont-override-by-key)). Store content uses this (`7FC1A1F1:FF49A060`, about 40 packages with their own copy, one runs). So **a custom light needs the Scriptorium only in the older form**, an `.nlo` in `Scriptorium_CustomLights`. A package route exists and needs no install edit. The two are the same text; the `0xADEE8D84` route doesn't give the "wildInclude per file" granularity. **Confirmed** for both mechanisms, the equivalence **inferred**.
- Radiance (GunMod's lighting system, 2.4 by dDefinder) replaces the lighting scripts: `Lighting.txt`, `downtown_lot.txt` and per-pack `.nlo` files, and edits `userStartup.cheat`. It is a game-folder mod in the CEP sense (installed outside the user folder, replacing Maxis files) and is detected today only as changed script files. **Reported** for what it ships (archive listing), **confirmed** for the file names.

## What a dependent mod ships

| Content | Package in `Downloads` | Fragment | Pinned to |
|---|---|---|---|
| Modular stairs | 6 OBJDs and their resources in the local group, GLOB `StairModularGlobals`, models, `STR# 0x8B` | `modularStairs N` + 5 `objectID` GUIDs + `catalogTextResource <stem> 139` + `catalogTextIndex` | file stem, 5 GUIDs, ID N |
| Chimney fireplace | mantle, hearth, chimney top parts as OBJDs (and optional foundation), `STR# 0xFF` | `fireplace N` + 4 or 5 OBJD names + `catalogTextResource <stem> 255` | file stem, OBJD names, ID N |
| Wall type | one STR# (`0x81`) | `wall N` + flags + thumbnails + `catalogTextResource <stem> 129` | file stem, ID N (stored in lots) |
| Fence arch | 4 scenegraph models, textures, `STR# 0xFF` | `fenceArch N` + 4 model names + `catalogTextResource <stem> 255` | file stem, model names, ID N (shared wall space) |
| Fence | XFNC + STR# + models | none | GUID in XFNC |
| Light override | `0xADEE8D84` resource (or an `.nlo`) | `wildInclude` line, only for the `.nlo` form | light names |

The links between the two halves are always **names the package has to carry**: the package file stem (via the local group), OBJD names, scenegraph names, or GUIDs. Renaming the `.package` or an OBJD breaks the product silently, because `ignoreErrors true` skips what it can't resolve. **Inferred** for the silence.

## Related mods and tools

- **CEP** (Color Enable Packages, in the install folder, Plumb already tracks it as a known game-mod) and its `CEP3_CustomLights` folder, the origin of the custom-lights support.
- **Radiance** 2.1 to 2.4 (GunMod, dDefinder); **Smarter Lights**, **Courtesy Lights** (Numenor), companions that lean on it.
- **Custom Walls Repository & Index** (Numenor): the wall/arch ID list and the four wall types; Snappledude21's and ClickNPsycho's walls.
- Fireplace templates (Numenor, thread 194029), stairs sets (Lethe's Elven stairs, tb's Pinegultcher recolorable stairs, Crocobaura's), MadHox's fireplaces (no script), Proteus modular stairs, the MTS threads on designable stone stairs.
- The mods' pages all say "post a link to the Scriptorium thread"; makers hand-number their fragments, which is the only conflict signal users get ("the users will be immediately aware if they have two conflicting scripts" by file name).

## What Plumb needs

### A script layer in the model

1. **A product script is a resource of the project, with a typed form.** Walls, fences, fence arches, fireplaces, modular stairs and decks are TOML in the source tree (`scripts/walls/90.toml` etc.), one product per file, with the same typed keys as the directives and the comments of the stock header as field help. The build writes the fragment text exactly as the game reads it, so it also pastes into a stock script by hand. A raw `.txt` stays valid as a source form for what the form doesn't cover; the existing parser in `plumb-server` for `wallPatterns.txt` and `floorPatterns.txt` is the base for reading products from the install. The analysis input follows the game: every pack's copy of each script, `include`, `sinclude` and `wildInclude` expanded against the including file's folder, duplicates resolved first-read-wins in each loader's pack order, and nothing from the user folder. A product's provenance is the file it came from, so a Scriptorium fragment shows as its own source.2. **The package half is generated from the same file.** A stair product knows its five parts and builds the GUID list from the group's OBJDs by role (OBJD type decides: `modular_stairs`, `modular_stairs_portal`, `normal`), so the fragment can't disagree with the package. A fireplace product's OBJD names are checked against the group. A wall product writes its `STR# 0x81`; a fence arch checks that the four model names exist as scenegraph names. This extends clones: "Clone stairs", "Clone fireplace" start from a Maxis group.
3. **The file stem is part of the product.** `catalogTextResource` names the package, so the deploy never renames or prefixes a package that a script refers to. The "auto" load-order prefix (`zz`) of editor-design's deploy folder rule applies to the folder, never to such a file. A problem is raised when the stem doesn't match the script.
4. **Deploy targets.** The user folder can't carry a product script, so a fragment's target is always an install folder, outside the guard rail; only the package half deploys to `Downloads`. A light override is the exception, as a `0xADEE8D84` resource in its package.

### Dependency handling

- **A game-folder dependency, not a mod digest.** `mod.toml` gains `[dependencies] support = ["scriptorium"]`. The check is read-only: the install's script files contain the `wildInclude` lines for the product kinds the project uses (a hand-pasted fragment inside a stock script counts as installed too), the `Scriptorium_*` folders exist, and a hash of the fragment sits in the folder. The installer writes the newest pack's `Res/` folder, but every pack's copy of a script is read, so the check reads all of them and looks for each `Scriptorium_*` folder next to the file whose `wildInclude` names it. The existing game-mods view is packages only and needs a sibling for text files, "script and lighting files that differ from the manifest", for Scriptorium, Radiance and hand-edited scripts.
- **Problems with fixes that don't write.** "The Scriptorium isn't installed: wall 90 won't exist in the game" with a link to the page, "Fragment missing: copy `build/scriptorium/walls/90_….txt` to `<folder>`" with *Reveal build folder* and *Copy path*, "Fragment differs from the installed one", "Product kinds still hand-pasted". The editor's deploy chain gets one more state, *Scripts pending*, that only a person clears.
- **Which of the two guard-rail options.** The guard rail "never writes the install" stands; the research shows why a project would want to write there (the scripts are read only from the install), so the options for the person to decide are: (a) the instructions above, always available; (b) an opt-in `[agents]`-style setting "Scriptorium folders", allowing deploy to copy fragment files, and only those, into existing `Scriptorium_*` folders, never into stock scripts. Option (b) would be the first install write of any kind and is recorded here as a question, not a design.
- Content that needs the Scriptorium and doesn't ship its fragment (older sets) gets its fragment generated from the package when the project imports it: stairs from the OBJD types and GUIDs, walls and arches from the package's STR# and model names; the numeric ID can't be recovered and is asked for.

### ID allocation

Four numeric spaces plus GUIDs, each with its own source of truth:

| Space | Taken by | Rule |
|---|---|---|
| Modular stairs | stock 0 to 22; community 801, 1783, 2008, … | allocate away from the stock set and from every fragment found installed or in a dependency |
| Fireplaces | stock 0 to 9; community 9, 75, 99 | as above; 9 is claimed twice |
| Walls, fences, fence arches (shared) | stock 1 to 29, 300, 301; Numenor's index | as above, plus the community index, shipped as data with the library (the page is the only registry) |
| Deck, foundation, pool, stage | stock 0 to 5 | as above |
| GUIDs | existing allocator | unchanged |

- The allocator checks the stock scripts of every pack (parsed, not hard-coded), the installed fragments, the dependencies' fragments and the project's own products, and warns on a near claim from the community list. Wall IDs are stable for the life of the product: they're stored in lots (inferred), so *Rename* and *Reallocate* aren't offered for a published wall ID. Stairs and fireplace IDs only ever name catalog entries (inferred), so they can change without breaking a lot.
- Below 255 the free wall and arch numbers are few (1 to 29, 80 to 95, 120 to 126 and 150 to 204 are taken or reserved), and 300 and 301 are Maxis's. Allocation proposes a free number from the community's list and says that values above 301 are reported to work but untested here (open question 1).

### Text forms

- `scripts/<kind>/<ID> <name>.toml`, keys as in the directives (lower snake case), `thumbnail = [0x499db772, 0xe9261348]` lists, and a `[text]` table with `resource`, `index` and the three strings, from which the build writes the STR# and the `catalogTextIndex`. A fireplace lists its parts by OBJD name and a stair lists them by role, each checked against the group.
- A **wall pattern editor** isn't needed here: wall patterns are a separate system (XOBJ and `wallPatterns.txt`), Plumb already reads them, and the editor-design "Walls and floors" row is about those.
- The build output, `build/scriptorium/<kind>/<ID>_<name>.txt`, plus a `README` of the folder to copy to. Its fragment is a content-addressed build artefact like the package.

### Editor use cases

- **Clone stairs / Clone fireplace / New wall type / New fence arch** as presets of the clone wizard, each writing the package half and the product form. Fireplaces and stairs start from a Maxis group (the Maxis stairs set is a ready template: a clone gets new GUIDs for its six OBJDs and a new ID).
- **Import** of an installed or downloaded set recognises the fragment next to the package and puts both into one project.
- **Conflicts view**: two products with one ID across installed fragments (the only place the game won't say), a product whose objects, names or models are missing, and a package renamed away from its stem.
- **Light overrides** are projects with a `0xADEE8D84` resource by default (no install edit), and an `.nlo` fragment as the compatibility option. This is the route that works with the existing deploy guard.

## Tests and open questions

No in-game test was run: reproducing the Scriptorium needs a change in the install's script files, which the project's rules forbid, and the harness only places packages in a scratch user folder. The user's Documents were read in place and nothing was written.

1. **ID range for walls and arches.** The stock comment says below 255, stock uses 300 and 301, and the index says 65535. Untested above 301.
2. **Two blocks for one ID.** Settled statically: the first block read wins, oldest pack first for walls, fences and arches, newest first for stairs and fireplaces; the user-data root is never searched for scripts. What stays open is only whether the catalog shows it that way (test A below).
3. **Lot persistence** of wall IDs and what a missing product does (the repository says the game doesn't crash). Needs a lot with a custom wall and a read of its layout resource.
4. **`ignoreErrors`** and the behaviour for an unresolved OBJD name or model name.
5. **Whether `fences.txt` blocks** can be included from the wall fragments, and whether `deckfoundations.txt` has its own include (v2.2 notes; the installer isn't unpacked).
6. **Radiance's `userStartup.cheat` edit** and whether `.nlo` files change the same state as the package route.
7. **`wildInclude` expansion.** Settled statically ([the engine side](#the-engine-side)): relative to the including file's folder, no recursion without `subfolders`, no error on no match. The include order within a folder and the wildcard rules are inferred (test B).

The tests need the game closed and a scratch install, because they change script files: copy one pack's `TSData/Res/Catalog/Scripts` and `Lights` into a scratch copy of the install (or the whole install, if the launcher can't point a pack slot elsewhere), and run it with `plumb game run`'s scratch user root.

- **A. Which block wins.** In the scratch copy, change wall 1's `catalogTextIndex` in the base game's `walls.txt` only, and stairs 8's in the newest pack's `modularStairs.txt` only. Expected: both changes show in Build mode. Then the reverse (wall 1 changed only in a later pack, stairs 8 only in the base game): neither shows.
- **B. Expansion order and matching.** A `Scriptorium_Walls-Fences-Arches` folder next to the scratch `walls.txt` with `a.txt`, `B.txt` and `_c.txt`, each defining wall 400 with a different `catalogTextIndex`, and a `sub/d.txt` defining wall 401. All fragments join one parse, so the expected result is a "Same wall ID used twice" error for the later two and `a.txt`'s block shown (NTFS order `a`, `B`, `_c`); 401 is missing without `subfolders` and present with it, and an empty folder loads with no error in `Logs`.
- **C. No user-folder route.** A `Catalog/Scripts/walls.txt` with wall 402 in the scratch user root (and one under `Downloads`). Expected: no wall 402.
