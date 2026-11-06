# R7: clones, variants and colour options (Ultimate Collection executable)

What the game does with a cloned or variant object's definition, model and colour options, for [object-cloning.md](../object-cloning.md). From UC's `Sims2EP9.exe` and in-game tests with `plumb game test` ([in-game-tests.md](../in-game-tests.md)): `ts2test-` packages in the scratch user data's Downloads, the scratch copy of Testilaakso, never saved, with screenshots as evidence for the visual results. Tags: **Confirmed** (RE, or in game where it says so), **Seen** (corpus), **Inferred**.

## Summary

- The game keeps all colour options in one **material store**, keyed by `objectGUID` and then model name. `family` only groups swatches; it is never a key, so families shared between objects don't collide. **Confirmed** by RE and in game.
- A Downloads OBJD in a **Maxis group** loads, can be created and uses the MMATs naming its own GUID. Placing it needs its own OBJf. **Confirmed** in game.
- An object's model is entry *default graphic* of its group's STR# `0x85`. **Confirmed** by RE and in game; **Seen** in the corpus. A variant gets its own model by overriding that STR# with an extra entry, and another mod overriding the same STR# replaces it whole. **Confirmed** in game.
- An MMAT `name` of the form `##0x1c050000!…` reaches a TXMT in that group, and a name that resolves to nothing renders black. **Confirmed** in game.
- Semi-attributes are per object, and forking a library affects only objects whose GLOB names the fork. **Confirmed** by RE.

## Colour options

The material store is a game service (ID `0xAC6965BC`). At startup it registers the MMAT (`0x4C697E5A`) resource factory and loads `Materials.package` from every catalog materials path. Downloads MMATs reach the same store: the tests below used no other route.

- *Add* keys an MMAT by `objectGUID`, then `modelName`. Within one key it drops a new MMAT whose `subsetName` and `name` both equal (case-insensitively) those of one already stored, so the first loaded wins. **Confirmed** by RE.
- *Get* takes an object GUID (0 for all), an optional model name, and optionally a subset and family filter. **Confirmed** by RE.
- Two MMATs are the same swatch when their `name` or their `family` matches. **Confirmed** by RE.
- Read fields: `objectGUID`, `modelName`, `materialStateFlags`, `objectStateIndex`, `family`, `subsetName`, `defaultMaterial`, plus the base's `type`, `flags`, `name` and `creator`. **Confirmed** by RE.

In game: base *Table - End - Mission* (GUID `0x306BB902`, model `tableEndMission`, four wood MMATs) and an own-group clone whose MMATs were re-keyed to the clone's GUID with the base's `family` UUIDs unchanged. The clone placed with its own default (a test TXMT), and the base next to it kept light wood. **Confirmed** in game.

Not traced: which GUID design mode passes for a multi-tile object or one with an original GUID, and how it orders swatches and picks the default.

## Base-group variants

A test package added an OBJD under a new instance and GUID in the Mission table's group `0x7F8CE2B3`, with its own MMAT, beside the Maxis object.

- The OBJD loads, and Create New Object makes it. Placing it in the world failed until it had its own OBJf. **Confirmed** in game.
- It shows the material of the MMAT naming its own GUID, not the base's. **Confirmed** in game.
- A second variant whose MMAT named a nonexistent TXMT rendered black. **Confirmed** in game.

The model name comes from the object's current graphic index, or the definition's default graphic (OBJD field `0x48`) when it has none, used as a 0-based index into the group's STR# `0x85`. Entry 0 is blank in the corpus and default graphic N selects entry N. **Confirmed** by RE; **Seen** in the corpus. A variant with its own model therefore overrides the Maxis STR# `0x85` with an extra entry. In game, a test package overrode the Mission table's STR# `0x85` with entries `tableEndMission` and `tableEndOctagonal`, and added a variant with default graphic 2. The variant showed the octagonal table's model, with that model's own materials, and the Maxis Mission table beside it kept its own model. **Confirmed** in game.

A second package, listed later in Downloads, overrode the same STR# with `tableEndClub` as entry 2. The variant then showed the Club table, and the base was unchanged. STR# overrides don't merge: the package registered last wins whole ([r3-resource-loading.md](r3-resource-loading.md)), so two mods adding models to one Maxis group break each other's variants unless they agree on the entries. **Confirmed** in game.

## Material names

The variant's MMAT named `##0x1c050000!plumbtest_mission_red`, a TXMT from Downloads in group `0x1C050000`; the variant showed that TXMT's diffuse colour. The scenegraph name rule (`##0x…!` sets the group, [resource-types.md](../formats/resource-types.md)) applies to MMAT names. **Confirmed** in game.

Open: a plain-named test TXMT (group `0x1C0532FA`) from Downloads rendered a saturated blue or navy whatever its `stdMatDiffCoef`, while the `##`-named one showed its colour. Not explained; it may be a cache of the scenegraph group or the material's other properties.

## Semi-globals

- Data owner `0x02` (my semi-attribute) reads the running object's own array; an index past its count raises VM error 6. Attributes (owner `0x00`) use a second per-object array. Semi-attributes are therefore per object, not per library. **Confirmed** by RE.
- An object's semi-global calls go to the library its GLOB names ([r3-vm-runtime.md](r3-vm-runtime.md#finding-the-callee)). No *Set to Next* search type selects objects by library, so forking a clone's library doesn't change what other objects find. **Confirmed** by RE.

## Open

- The swatch order and default in design mode.
- The blue plain-named TXMT.
