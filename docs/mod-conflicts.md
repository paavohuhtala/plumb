# Conflicts between mods

A conflict is a resource key that two or more installed user packages carry. The game uses the copy in the package that loads last ([r3-resource-loading.md](research/r3-resource-loading.md)), so the others are hidden. Collisions between a mod and the game itself are overrides, listed per mod and not here. The daemon computes everything below from the user index at request time (`plumb-server/src/conflicts.rs`, with the keying in `mods.rs`).

## What collides

Keys are compared as the index stores them, with local-group (`0xFFFFFFFF`) resources keyed by file stem, so same-named packages collide on all their local resources. Two exceptions:

- A `*.bundle.package` keeps `0xFFFFFFFF`, but the game resolves its local resources per package: EA's bonus bundles carry the same OBJD, GLOB, STR# and TTAB keys and work side by side. So each bundle's local resources are its own and never collide. **Inferred**; the mechanism is not traced yet. Bundles' resources in real groups follow the normal rules.
- `counts_as_conflict` decides whether a shared key is a conflict at all. Today every key carried by two or more packages is; the CAS types the game may merge or read per package (NmaP, `CDB467B8`, `ADEE8D84`, maybe 3IDR and GZPS) are being checked.

Keys whose copies are all byte-identical change nothing and are listed apart as duplicates, a page at a time.

## Groups

Conflicts with differing copies are grouped by the set of packages carrying the key. A group lists its packages in load order (the last one wins), their common folder under Downloads, the categories of its keys and every key. Groups without an applying patch come first, then by their most severe category, then by size.

Each key has a category, most severe first:

| Category | Types |
|---|---|
| Behaviour | BHAV, BCON, OBJD, OBJf, TTAB, TPRP, TRCN, GLOB, SLOT, NREF, FCNS, objLua, globalObjLua |
| Visual | GMDC, GMND, CRES, SHPE, TXMT, TXTR, LIFO, MMAT, ANIM, the four light types, 3IDR, GZPS, AGED |
| Text | STR#, CTSS, TTAs, CATS |
| Other | everything else |

## Patches

A patch, fix or update mod overrides another mod on purpose; the group shows it as intended instead of as an accident, and says whether the patch actually wins.

The base is the group's package with the most entries in the groups its conflicting keys lie in, then the largest. Every other package is classified against it. It is a patch when it is smaller than the base (at most half its resources and fewer bytes) and either:

- named as a fix: a word of its file name is fix, fixed, fixes, hotfix, bugfix, patch, patched, update, updated, tweak or tweaked (words split at punctuation, case changes and digits, so `BrightCASFix` has the word `fix`); or
- made mostly of its base's resources (at least three quarters of its keys are the base's too), and either most of those lie in a group the base owns (holds most of the user entries in) and the game doesn't have, or its name contains every word of the base's name.

A package with the same file name as its base is not a patch unless named as one: the two share a local group and are usually copies or versions of one download. A shared key in a game group (two global mods changing the same Maxis tree) never counts as being in the base's group.

The patch **applies** when its copies are the ones in use for every key of the group. The signals are the short reasons that held: "smaller than its base", "named as a fix", "named after its base", "mostly its base's resources", "in its base's own group", "in its base's folder". A group with several patches of its base shows the one that applies, else the one loading last, with "one of N patches of its base here".

## API

- `GET /api/conflicts/groups`: `ConflictGroups { groups, duplicates }`, every group uncut.
- `GET /api/conflicts/duplicates?offset=&limit=`: `ConflictPage { items, total }`, the identical-copy keys by key.
