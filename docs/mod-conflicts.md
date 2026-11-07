# Mod conflicts

Two mods conflict when both carry the same resource, so the game can use only one of them. The Mods view lists every such resource, grouped by the mods involved.

## Load order

The game reads every package once at startup and, for each resource, uses the copy in the package it registered last. Packages register in the order the folder listing returns them: depth first, and on NTFS by file name, upper-cased and compared as text, with files and folders mixed. So `a` loads before `B`, `10` before `9`, and `_` after the letters: an `_` prefix makes a package load late. A mod that must win is named to sort after the mods it conflicts with, which is what the `zz` prefixes are for.

The Mods view shows the copy the game loads as **Used** and the others as **Overridden**. The Used copy loads last.

## Conflicts and duplicates

- A **conflict** is a resource whose copies differ. Which copy wins changes what the game does.
- A **duplicate** has identical copies in every mod. The winner makes no difference, so duplicates are listed apart.

Each conflict has a category, from the kind of resource, that says what is likely to change when the other copy wins:

- **Behaviour**: code and tuning. Objects act differently or stop working, so this is the category most likely to break a game.
- **Visual**: meshes, textures and other things you see.
- **Text**: names and descriptions.
- **Other**: everything else.

## Patches

Some mods are written to change another mod, and conflict with it on purpose. A group reads "A patches B" when the index finds that A is built on B. A patch works when it loads after its base, so the base's copies are the ones it replaces. When the base loads after the patch, the patch has no effect on those resources and the group says so: rename one of them so the patch sorts later.

## A resource that replaces the game's

"Replaces a game resource" marks a conflict whose resource the base game or an expansion also has. The game's copy is the one beneath all the mods, so the winning mod replaces the game's version as well.

## Resolving a conflict

- **Compare** shows the Used copy against an Overridden one, as text, so you can see what the loser would have changed.
- **Remove a mod** when one of the two does what you wanted from both.
- **Change the load order** by renaming a package or the folder it is in, so the one you want sorts last.
- Leave it when the winner is the copy you wanted, which is the usual case for a patch.
