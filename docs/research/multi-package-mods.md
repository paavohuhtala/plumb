# Multi-package mods: how real TS2 mods split across packages

Why released TS2 mods ship as several `.package` files, how those files relate, and what that means for multi-package projects in Plumb ([editor-design.md](../editor-design.md), `[[package]]` in `mod.toml`). Gathered from download pages only (descriptions, file lists, pack tags), no archives opened and nothing tested in game. Statements about why a creator split something are theirs unless marked **Inferred**.

Sample:

- **simler90** on Mod The Sims: all 84 TS2 downloads. 45 have more than one archive; those 45 are the core of this survey.
- Other creators, picked because their pages show a pattern simler90's don't: KittyCarey's *Doctors Need Degrees*, Nopke's *Body Temperature Fixes & Changes*, Gummilutt's *Music autonomy overhaul*, sim2me's *Playable sandbox*, Numenor's *CEP*, and an *Expanded townie pool*. Pescado, Cyjon, Squinge, Twojeffs and Inge Jones appear as dependencies and conflicts on these pages, and Cyjon's *Smarter EP Check* is described from secondary sources; their own sites didn't serve pages to an automated client and weren't surveyed directly.

## Summary

- **Variants are the most common reason by far.** 19 of simler90's 45 multi-archive pages offer mutually exclusive versions of at least one mod. They are rarely different numbers for one tuning value: most are feature tiers (*Regular ⊂ Advanced ⊂ Special*), compatibility versions for another mod, or an older behaviour kept on request. Variant sets combine: *New Turn Ons* has 16 exclusive packages, *Doctors Need Degrees* is a 2 × 2 matrix, *Music autonomy overhaul* another 2 × 2.
- **Families of unrelated fixes are the second.** simler90 publishes by theme (*School Mods*, *Beach Mods*, 17 packages on one *Skills… Mods* page); each package is a separate mod, installed à la carte, sometimes with different pack requirements.
- **Core plus optional add-ons is common and the add-on is usually there for a reason other than "optional feature"**: English-only text that players would have to translate, overlap with another creator's mod, edits to many objects that custom content then has to copy, or plain preference.
- **Packages are split along resource ownership.** A feature goes into whichever package already overrides the resource it needs, so two of one creator's packages don't conflict; simler90 says so twice. Package boundaries follow keys, not features.
- **Bugfixes don't ship as patch packages on the creator's own mods.** They go into the next `UPDATE n` of the same file; add-ons get merged into the core and the old file is to be deleted. Separate fix packages target **someone else's** content: a compatibility patch for another creator's mod, an edited third-party object, a fix for a fix collection.
- **Dependencies cross projects and creators**: shared check libraries (Cyjon's *Smarter EP Check*, HB's *easy Inventory Check*, KittyCarey's token and memory checks), compatibility variants for named mods with a minimum version, explicit "must load after X" rules and `z`/`zzz` file-name prefixes.
- **Not all outputs go to Downloads.** CEP puts packages in Downloads, in the game's `TSData\Res\Sims3D` and in `zCEP-EXTRA` folders under both Documents and the game's `Catalog`; a simler90 add-on goes into another mod's folder in the game's `Overrides`. Some downloads include neighbourhood files, docs and authoring kits that are not to be installed.
- **No case of graphics and behaviour split for its own sake** turned up (hypothesis 6). The closest are object-plus-global pairs (a card object and the global mod it switches), *Controller* packages that must be installed with their object, and CEP, whose split is by install location.

## simler90

All pages are `modthesims.info/d/<id>`. Pack tags are the page's own; most say "guaranteed with AL and/or M&G" rather than a true minimum. *Rel.* uses: **V** exclusive variants, **A** optional add-on of a core, **R** required together, **F** independent members of a family, **X** mutually exclusive without being variants, **D** depends on another mod.

| Page | Packages (archives) | Rel. | Packs | Notes |
|---|---|---|---|---|
| [Romantic Standards](https://modthesims.info/d/609030) | `RegularVersion`, `ChemistryVersion`; `AddOn-AutoSocials` (folder: AutoBedSocials, AutoClothingBoothWoohoo, AutoTentWoohoo, AutoHottubSocials, AutoSofaSocials, AutoSectionalSofaBoothDiningSocials, InviteToBedMod + Controller) | V core, A add-on folder, R InviteToBed pair | AL and/or M&G | Core at UPDATE 193, add-on at UPDATE 41: versioned separately. *AddOn-AttractionCrush* merged into the core at UPDATE 190 ("delete the add-on"); an *OPTIONAL DOWNLOAD* was superseded by an AutoSocials update ("delete it"). Other simler90 mods ship RS-compatible variants. |
| [Be a Vampire Hunter](https://modthesims.info/d/609171) | original, `UPDATE 1`, `UPDATE1-RomanticStandardsVersion`; each archive holds the mod and its *Controller* | V, R, D | NL, Pets (all EPs guaranteed) | Original kept because UPDATE 1 "changes the mod quite a bit". RS version only "if you have Romantic Standards UPDATE 75 or later". |
| [New Turn Ons](https://modthesims.info/d/609675) | 16 packages, e.g. `AliensTravelEyes`, `YoungAdultAliensPetLoverEyesOneBlue` (all `-UPDATE9`) | V | all EPs | Each is a different choice of which turn-ons replace which; package names carry the version. Lua script inside; new turn-on names English-only. |
| [Music and Dance Mods](https://modthesims.info/d/636594) | `DanceMod` Regular / RomanticStandards, `InstrumentWatchMod` Regular / RomanticStandards, `InstrumentSitWatchMod` | V, D, F | AL | RS versions require Romantic Standards. |
| [Business Mods](https://modthesims.info/d/633080) | `BusinessMod-UPDATE39`; `AddOn-ClothingTokenFix`, `AddOn-OfferAtCheapFix`, `AddOn-SelectableMoneyEffectsOnly`; `BusinessSignSendEmployeesHomeFix` | A, F | core AL; sign fix OFB | ClothingTokenFix is an add-on "because [it] also adds a new text notification … [that] has to be translated". A feature that belonged in *Social Auto Mod* went here because there "it would conflict with this mod". An older separate *BarEspressoCostMod* was deleted and merged in. |
| [Utility Mod](https://modthesims.info/d/645259) | Regular, Advanced | V, X | AL and/or M&G | Advanced "specifically made for players who have my Business Mod". Incompatible with *Bills Once a Week*. Auto Lights, Temperature Fan, Wash Dish and Bills Mod each gain a feature when Utility Mod is present. Custom objects need resources copied from it. |
| [Temperature Mods](https://modthesims.info/d/632096) | `TemperatureMod` Regular / Advanced / Special; `TemperatureAdModifierMod` Light / Regular; Fireplace, Fireplace-Radiator-Fan, No Mood Caps, Weather Outfit, Weather Reaction, Sink Drink | V ×2, F, D | BV (AL maybe) | Fan mod "expects you to have Temperature No Mood Caps"; Fireplace and Beach mods get extra behaviour only with Ad Modifier installed. Each variant is a superset of the one before. |
| [Visitor Mods](https://modthesims.info/d/623811) | `LotVisitMod` + `AddOn-WitchFix`; `VisitorArrivalsMod` PedestrianOnly / Taxi; five independent fixes | A, V, F | AL, M&G | WitchFix is separate only because *Outfit Sense* UPDATE 4+ already contains it: "if you have that mod, then you should not get this add-on". |
| [Painting Drawing Mods](https://modthesims.info/d/633474) | `PaintingDrawingMod`; `AddOn-BePaintedRel` Regular / Crush; `ViewPaintingRouteMod` | A, V of an add-on, F | FT | Crush version also honours Romantic Standards when present. Custom easels need resources copied. |
| [Tinkering Mod](https://modthesims.info/d/633791) | `TinkeringMod`; `zzz-simler90-TinkeringMod-KandBCompactorAddOn` | A, D | FT (+AL/M&G) | Add-on patches an object that only LordDarcy's *Stuff Pack Objects Fix Collection* makes tinkerable; installed next to that mod in the game folder's `SP9\TSData\Res\Overrides`, `zzz` prefix to load after it. |
| [Stair Mods](https://modthesims.info/d/654748) | `StairStraightMod`, `StairSpiralMod`, two fixes; edited copies of Marvine's and Salix's ladders | F, D | Pets+ (AL/M&G guaranteed) | The ladders are third-party objects modified to cooperate with Stair Straight Mod, which they require. Updated alongside it. |
| [Butler Mod](https://modthesims.info/d/652887) | `ButlerMod`; `AddOn-FeedPets` | A | AL and/or M&G | Add-on edits every pet bowl; custom bowls need a resource copied in by hand. |
| [Better Ghosts](https://modthesims.info/d/626308) | `BetterGhosts`; `AddOn-SpouseFix` | A | AL, M&G | Reason for the split not given. |
| [Baby, Toddler and Pregnancy](https://modthesims.info/d/650724) | `BabyToddlerMod` (+ `BabyToddlerMod-Required-BabyBreastfeed` in the same archive), Parenting, two pregnancy mods | R, F | AL | "both of which are required"; one upload shipped without the second file and had to be re-uploaded. |
| [Disease Mod](https://modthesims.info/d/617068) | Regular, Advanced; Grandma's Comfort Soup; Throw Up Toilet Apartment Fix | V, F | AL/M&G | Some updates "only for the Advanced Version". |
| [Mood Mod](https://modthesims.info/d/626148) | Regular, Advanced | V | AL, M&G | Advanced was the *Memory Version*, renamed when it grew. |
| [Towel Mod](https://modthesims.info/d/631682), [Auto Lights](https://modthesims.info/d/640671) | Regular, Advanced | V | BV; AL and/or M&G | Advanced = Regular plus extra rules. |
| [Walk to School/Work](https://modthesims.info/d/632081) | Regular, Advanced, Special | V | AL | Advanced was *Downtown version*; Special behaves differently, not a superset. |
| [Homework Assignment](https://modthesims.info/d/632073) | Full, Placement; Homework Help | V, F | AL, M&G | Placement is a subset of Full. |
| [Lot Transition and Vehicle](https://modthesims.info/d/633035) | `WalktoLotMod` Regular / Advanced; three fixes | V, F | BV; **Advanced needs AL** | Variants of one mod with different pack requirements. |
| [Cleaning Mod](https://modthesims.info/d/632984) | `CleaningMod`, `DishwasherMod`, `WashDishMod` Regular / SkillVersion | F, V | OFB | SkillVersion adds an English-only notification. |
| [Party and Celebration](https://modthesims.info/d/615247) | `NewParties` Regular / Pay; Toasting Set | V, F | all EPs | Pay version adds English-only text. |
| [Slower Fitness Gain](https://modthesims.info/d/602836), [Telescope](https://modthesims.info/d/602718) | original + newer version | V | base; FT, AL | Old behaviour kept available after a redesign. |
| [Shower Bath](https://modthesims.info/d/623815) | Community Shower-Bath, Broken Shower Bath Not Usable | F | AL, M&G | The second was the *Advanced Version* of the first, re-released as a separate mod: "delete it and download the Regular Version, and then … this separate mod". |
| [Privacy](https://modthesims.info/d/647295) | Privacy Mod, Privacy Thought Balloon Fix | X | Pets+ | Privacy Mod contains the fix; not to be used together. |
| [Job Mods](https://modthesims.info/d/636811) | three mods | F | AL | *Job Bring Home Friend* shares one resource with *School Bring Home Friend*, as an identical copy, so the override "conflict" is harmless. |
| [Share Hobby Tips](https://modthesims.info/d/643750) | Fix, Rel Mod | F | AL | Rel Mod holds a feature that belongs to *Social Auto Mod* because "it would conflict with this mod". |
| [Electronics](https://modthesims.info/d/654156), [Food](https://modthesims.info/d/656045), [Skills…](https://modthesims.info/d/632985), [School](https://modthesims.info/d/632892), [Phone](https://modthesims.info/d/616681), [Beach](https://modthesims.info/d/646718), [Sleep, Bed, Seating](https://modthesims.info/d/610190), [Dining](https://modthesims.info/d/632800), [Date-Outing](https://modthesims.info/d/632092), [Aspiration…](https://modthesims.info/d/626220), [Fight-Immaturity](https://modthesims.info/d/636810), [Toy and Game](https://modthesims.info/d/633825), [Aging](https://modthesims.info/d/647130), [Social](https://modthesims.info/d/653941), [Apartment](https://modthesims.info/d/602784), [Reputation](https://modthesims.info/d/671238) | 2–17 independent mods each | F | per package | Pack requirement often differs per package on one page (Electronics: two need AL/M&G, one base game; Food: base game and University). Sleep's *Lazy Version* was retired at UPDATE 6. |

The other 39 pages hold a single archive. Archive and package names carry the release (`TowelMod-AdvancedVersion-UPDATE20`), so every update is a new file name the player has to swap for the old one.

## Other creators

**Doctors Need Degrees** (KittyCarey, [d/656998](https://modthesims.info/d/656998)). University plus any later EP.
- Core: one of four, `2YD` / `3YD` × plain / `+morepromotions` (**V**, a 2 × 2 matrix).
- Required: a folder of one package per career (`Medicine.package`, `Law.package`, …), `KittyCarey_easyTokenCheck`, `KittyCarey_easyMemoryCheck`.
- Optional: `Unused Careers` (Adventurer, Criminal, Gamer), `PetJobs`, and `zKittyCarey-…-AskAboutNetworkPromotions`, a compatibility patch for Lamare's *Ask Before Promotion* that must load after it.
- External: Cyjon's *Smarter EP Check* and HB's *easy Inventory Check*.
- Not installed: a *Custom Career Kit* for authors of custom careers; its code "will only be read by the game if the rest of this mod is installed".
- A compatibility table lists the overridden resources, the conflicting mod per resource, and "works provided my mod loads last" or "remove" per mod.

**Body Temperature Fixes & Changes** (Nopke, [d/682047](https://modthesims.info/d/682047)). Seasons.
- Six mods, eleven packages: four single fixes, *Combustion chance changes* in five versions (`no`, chance × threshold), *Visitors may pass out or freeze* in two. "Use only one version of this mod at a time."
- Written to replace Pescado's *Warmth Fixes*. Per package, a table says load after it, don't use with it, or also install another of the pack: with Warmth Fixes the cold disease fix needs the combustion package, because a BCON in Warmth Fixes lacks a value it reads.
- Lists overridden and new resources by type, group and instance.

**Music autonomy overhaul** (Gummilutt, [d/581260](https://modthesims.info/d/581260)). FT plus AL or M&G.
- A global mod plus a card object (`misc/misc`, 0 §) that it checks for in inventories.
- Full overhaul or card only (**V**), each also as a *Cyjon compatible* version (**V**, 2 × 2) that "must load after Cyjon's", installed in the same folder with a `z` prefix.
- Conflicts named with Squinge, Pescado, Cyjon and Boiling Oil mods; "you'll have to choose".
- One pack set supported: "Making versions for all possible setups would take an age … 20+ different versions".

**Playable sandbox** (sim2me, [d/289853](https://modthesims.info/d/289853)). Base game to all EPs.
- 24 versions of one object set, one per combination of OFB, Pets, Seasons, BV and FT (`version03-ofb`, `version14-ofb+p+bv`, `version21-no-ofb`, …), plus residential and community lot collections. A counting guide picks the right one; Seasons counts only with BV.
- Sold only as a complete set because one object hands out the others; deleting one breaks it.

**CEP** (Numenor, [d/92541](https://modthesims.info/d/92541)). Any pack.
- Core: `_EnableColorOptionsGMND` in Downloads and `_EnableColorOptionsMMAT` in the game's `TSData\Res\Sims3D`. Both required.
- *CEP-EXTRA*: optional per-object fixes in two `zCEP-EXTRA` folders, one under Documents and one under the game's `TSData\Res\Catalog`, several in matching pairs (same name in both). Some per pack (`BohemianSetAL`, `BohemianSetMG`, `…-Fix-for-AL`).
- Docs, icons and object lists in the same archive. An auto-installer offers each extra as a checkbox and uninstalls older versions.

**Expanded townie pool** ([d/672816](https://modthesims.info/d/672816)). All packs.
- Not mod packages: neighbourhood template files (`N001_User00000.package` … `N001_Neighborhood.package`) for the default pool, plus an add-on subhood (`B102_*`).
- A later bug was fixed by re-uploading both as `…_HOTFIX` archives; neighbourhoods already made from the old files need a manual SimPE fix.

**Smarter EP Check** (Cyjon). A library: per Cyjon's listing, it "by itself does nothing, but will be required by many of my future mods". Other creators require it too (Doctors Need Degrees). Missing such a file shows up in game as *Bad gosub tree* errors. Sourced from the dependent page and guides; Cyjon's site refused the request.

## Hypotheses

| # | Hypothesis | Verdict |
|---|---|---|
| 1 | Core plus optional add-ons | **Holds.** Business, Butler, Better Ghosts, Lot Visit, Painting, Romantic Standards, Tinkering, Doctors Need Degrees, CEP. Refine the reason: an add-on is often a feature kept out of the core to spare players translation (Business, Wash Dish, Parties), to avoid duplicating another mod (WitchFix), because it touches many objects that custom content must then copy (Feed Pets), or because it bridges to another creator's mod. Add-ons have variants of their own (BePaintedRel, AutoSocials folder) and their own version numbers. |
| 2 | Variants of a simple tuning mod | **Holds and is the most common case, but rarely "simple tuning".** Kinds seen: feature tiers that are supersets (Regular/Advanced/Special), behaviour choices (Turn Ons, Arrivals, Doctors), compatibility versions for another mod (Romantic Standards, Cyjon), a pre-redesign version kept (Fitness, Telescope, Vampire Hunter), language (English text only in one variant), pure tuning (Nopke's combustion chance). Variant axes multiply (16, 2 × 2, 24). |
| 3 | Extra packages for different pack requirements | **Holds two ways.** Per-package requirements inside a family (Electronics, Food, Lot Transition's Advanced). Whole variant sets per pack combination (Playable sandbox, CEP extras). Library checks such as Smarter EP Check exist so one package can adapt at run time instead. |
| 4 | Bugfixes as an extra package on top of an existing mod | **Mostly refuted for a creator's own mods; holds for other people's.** Own fixes ship as the next `UPDATE n` of the same package, and earlier add-ons fold back into the core. Fix packages layered on top target third-party content: the Tinkering compactor add-on on LordDarcy's collection, the edited ladders, KittyCarey's network-promotion patch, Nopke's fixes meant to load after Pescado's. HOTFIX releases replace whole files. |
| 5 | A family of unrelated mods organised together | **Holds.** It is how simler90 publishes. Members are often not fully unrelated: shared identical resources, soft integrations (a feature switches on when a sibling is installed), "delete X, it's now in Y". |
| 6 | Graphics and behaviour in separate packages | **Not seen in this sample.** Object + global and object + *Controller* pairs are required together; CEP splits by install location. A sample of object or build-mode creators is needed to test this. |

New reasons:

- **Resource ownership.** Features go where their resource is already overridden, so a creator's packages don't conflict with each other (Share Hobby Tips, Business). Identical copies of a resource in two packages are treated as harmless (Job / School Bring Home Friend).
- **Third-party integration.** Compatibility variants and patches for named mods, edits of other creators' objects, shared libraries across creators.
- **Install location.** Some packages must go to the game folder (CEP MMAT, CEP Catalog extras, an add-on to a game-folder mod).
- **Localisation.** English-only text keeps a feature in an opt-in package.
- **Per-object granularity.** One package per career, so players and custom-career authors can edit or replace one (Doctors Need Degrees; **Inferred** from its instructions).
- **Required pairs.** Object plus controller, card plus global, core plus required add-on: split, but never installed apart.

## Topologies

The four proposed (base plus dependents, base plus overrides, unrelated family, mixtures) hold. Add:

- **Variant sets**: choose exactly one; may be nested under an add-on, and several sets multiply into a matrix.
- **Required groups**: several packages that only work together (Controller pairs, CEP core, Doctors' career folder).
- **Cross-project dependency with a version bound**: "RS UPDATE 75 or later", Smarter EP Check, HB's inventory check.
- **Bridge / compatibility patch**: a package depending on two mods, usually from different creators, loading after both.
- **Soft dependency**: a feature that works only when another mod is present, without being required (Utility, Ad Modifier, No Mood Caps).
- **Exclusion without variants**: superset mods (Privacy), behavioural clashes (Utility vs Bills Once a Week), named third-party conflicts.
- **Supersession over time**: a package retired and merged into another ("delete the add-on").
- **Load-order edges**: "must load after X", carried by `z`/`zzz` prefixes and folder placement.

## For Plumb

- **Package identity is not the file name.** Creators put the release (`-UPDATE9`) and variant in file names, and players must delete the old file by hand; a rename leaves a duplicate. A project should name each output stably and let deploy replace the previous file of the same output, whatever it was called.
- **Variants are first-class.** Model a variant set as a choice within one output, built from shared source plus per-variant differences (most variants are a superset or differ in a few resources). Build every variant so all are tested; deploy one. Matrices need axes, not a hand-made list of 16 copies.
- **Required groups build and deploy as a unit**, since a missing companion has been a real upload mistake (Baby Toddler).
- **Pack requirements are per package and per variant.** Plumb can derive them from xrefs into pack content rather than relying on the creator's guess ("may need AL").
- **Dependencies on other projects need a version bound and a load-order edge**; bridges depend on two. Shared libraries are ordinary dependencies, often from other creators.
- **Soft dependencies and exclusions are worth recording** even though the build doesn't need them, so deploy and the conflict view can explain them.
- **Deploy targets vary**: Downloads by default, the game's `TSData\Res\…` and Documents subfolders for some. Writing outside Downloads touches the install and needs the same care as CEP's installer (provenance, uninstall).
- **Supersession**: a release that merges or retires a package should say which deployed file to remove.
- **Not everything is deployed**: docs, authoring kits and neighbourhood templates ride along in releases.
- **Creators hand-write conflict tables** (overridden keys, conflicting mod, load-after rule). Plumb's index can generate the first two columns.
- **Versioning**: both per-package (RS core and add-on) and per-project (simler90 pages) occur. A project version plus per-output content digests covers both.
- **Translation**: text-bearing add-ons exist because translating meant SimPE edits; STR# language handling in source removes that reason.
