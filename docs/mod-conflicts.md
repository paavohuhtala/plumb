# Mod conflicts

Two mods conflict when both contain a resource with the same key, so the game can use only one of them. The Mods view lists the resources they collide on, grouped by the mods involved. A mod that overrides another on purpose is a patch, not a conflict. The [reference](#reference) below says how the daemon finds them.

## Load order

The game reads every package once at startup and, for each resource, uses the copy in the package it registered last. Packages register in the order the folder listing returns them: depth first, and on NTFS by file name, upper-cased and compared as text, with files and folders mixed. So `a` loads before `B`, `10` before `9`, and `_` after the letters: an `_` prefix makes a package load late. A mod that must win is named to sort after the mods it conflicts with, which is what the `zz` prefixes are for.

The Mods view shows the copy the game loads as **Used** and the others as **Overridden**. The Used copy loads last.

## Conflicts and duplicates

- A **conflict** is a group of mods that contain resources with the same keys but differing contents, so which copy is used changes what the game does. The view counts groups: "15 conflicts" is 15 groups of mods, and each row shows how many resources it holds.
- A **duplicate** is a resource whose copies are identical in every mod. Which one is used makes no difference, so duplicates are counted and listed apart.

Each resource has a category, from its kind, that says what is likely to change when the other copy is used:

- **Behaviour**: code and tuning. Objects act differently or stop working, so this is the category most likely to break a game.
- **Visual**: meshes, textures and other things you see.
- **Text**: names and descriptions.
- **Other**: everything else.

## Patches

Some mods are written to change another mod. That is intended, so it isn't a conflict: the group reads "A patches B" and is counted as a patch. A patch works when its copies are the ones in use, which takes it loading after its base.

When the base loads after the patch, the patch has no effect. That is a problem, not a conflict: the view counts it with the patches ("2 patches, 1 has no effect"), the group says why, and the Problems panel warns of it. Rename one of the two so the patch sorts later.

## A resource that replaces the game's

"Replaces a game resource" marks a resource that the base game or an expansion also has. The game's copy is the one beneath all the mods, so the mod whose copy is used replaces the game's version as well.

## Resolving a conflict

- **Compare** shows the Used copy against an Overridden one, as text or, for a resource without a text form, as bytes, so you can see what the other copy would have changed. Mods whose copy is identical to the Used one are listed apart as "Same copy as used", since overriding them changes nothing; Overridden holds only the mods whose copy loses. Where those copies differ among themselves, "Compare with…" lists each distinct version by the mods that have it.
- **Remove a mod** when one of the two does what you wanted from both.
- **Change the load order** by renaming a package or the folder it is in, so the one you want sorts last.
- Leave it when the Used copy is the one you wanted, which is the usual case for a patch.

## Reference

The daemon computes everything here from the user index at request time (`plumb-server/src/conflicts.rs`, with the keying in `mods.rs`). Collisions between a mod and the game itself are overrides, listed per mod and not as conflicts.

### What collides

Resources are compared by key as the index stores them, with local-group (`0xFFFFFFFF` and `0xFFFFFFFE`) resources keyed by file stem for every package, bonus bundles included. So same-named packages collide on all their local resources, and differently named ones never do ([r3-resource-loading.md](research/r3-resource-loading.md#local-group-0xffffffff-and-groupscache)).

`counts_as_conflict` decides whether a shared key is a conflict at all. Every key found in two or more packages is, except the ones the game reads per package and never by key: NmaP name maps and the `0xCDB467B8` package record in group 3 ([r3-resource-loading.md](research/r3-resource-loading.md#types-that-dont-override-by-key)). Lighting scripts (`0xADEE8D84`), GZPS and 3IDR resolve by key, last loaded wins, and count like any other. Only copies whose contents could be read compete, as in the index's winners: a copy that can't be read is never the one in use and makes no conflict, though it loads last.

### Groups

Conflicts are grouped by the set of packages that contain the key. A group lists its packages in load order (the last one is used), their common folder under Downloads, the categories of its resources and every resource. Groups without an applying patch come first, then by their most severe category, then by size.

Each resource has a category, most severe first:

| Category | Types |
|---|---|
| Behaviour | BHAV, BCON, OBJD, OBJf, TTAB, TPRP, TRCN, GLOB, SLOT, NREF, FCNS, objLua, globalObjLua |
| Visual | GMDC, GMND, CRES, SHPE, TXMT, TXTR, LIFO, MMAT, ANIM, the four light types, lighting scripts (`0xADEE8D84`), 3IDR, GZPS, AGED |
| Text | STR#, CTSS, TTAs, CATS |
| Other | everything else |

### Patch rules

A patch, fix or update mod overrides another mod on purpose; the group shows it as intended instead of as an accident, and says whether the patch actually applies.

The base is the group's package with the most entries in the groups its conflicting keys lie in, then the largest. Every other package is classified against it. It is a patch when it is smaller than the base (at most half its resources and fewer bytes) and either:

- named as a fix: a word of its file name is fix, fixed, fixes, hotfix, bugfix, patch, patched, update, updated, tweak or tweaked (words split at punctuation, case changes and digits, so `BrightCASFix` has the word `fix`); or
- made mostly of its base's resources (at least three quarters of its keys are the base's too), and either most of those lie in a group the base owns (holds most of the user entries in) and the game doesn't have, or its name contains every word of the base's name.

A package with the same file name as its base is not a patch unless named as one: the two share a local group and are usually copies or versions of one download. A shared key in a game group (two global mods changing the same Maxis tree) never counts as being in the base's group.

The patch **applies** when its copies are the ones in use for every resource of the group. The signals are the short reasons that held: "smaller than its base", "named as a fix", "named after its base", "mostly its base's resources", "in its base's own group", "in its base's folder". A group with several patches of its base shows the one that applies, else the one loading last, with "one of N patches of its base here".

### API

- `GET /api/conflicts/groups`: `ConflictGroups { groups, duplicates }`, every group uncut.
- `GET /api/conflicts/duplicates?offset=&limit=`: `ConflictPage { items, total }`, the resources with identical copies, a page at a time.
