# Metadata inside a package

Whether a package Plumb builds can carry its own metadata (the distributed file name, version, author, dependencies and load-order constraints, install notes) and what the game and SimPE do with it.

Tags: **Confirmed** means tested in the game; **Source** means read in SimPE's sources (`external/SimPE/fullsimpe/`); **Inferred** means neither. Loading behaviour is in [r3-resource-loading.md](r3-resource-loading.md).

## Summary

- No package-wide metadata place exists, and no mod in the sampled Downloads invents one: none of 670 packages holds a resource type the install doesn't use.
- A resource of a new type loads harmlessly, compressed or not (**Confirmed**, suite `tests/in-game/unknown-types`).
- SimPE keeps unknown types and opens one in its property-set editor when its data starts with the binary CPF signature (**Source**).
- So Plumb's record is a binary CPF of its own type in the package's local group.

## What exists

- **DBPF header.** Three reserved words at offset 12, `created` and `modified` at 24 and 28, eight reserved words at 64 ([dbpf.md](../formats/dbpf.md#header-96-bytes)). Maxis writes zeros. In the sampled Downloads 7 packages have a non-zero `created` (two values, from unknown tools) and none use the reserved words. SimPE reads and writes them all back (`SimPe Packages/HeaderData.cs`). 44 bytes of unknown meaning are no place for metadata.
- **Per-resource credits.** SimPE's *Add copyright* tool (`SimPe Copyright Plugin/ActionAddCopyright.cs`) adds a `copyright` string to an MMAT and a `copyright` data-list block (created by, license, release date, version) to a GMND. Both belong to one object's resources, not to the package.
- **Wrappers.** `.sims2pack` and SimPE's `.s2cp` carry an XML header with author, title, description and dependencies by GlobalGUID with an `Optional` flag (`SimPe Sims2CommunityPack/Sims2CommunityPack.cs`). The game ignores these files and installers unwrap them, so the metadata never reaches Downloads.

## The game

**Confirmed.** `tests/in-game/unknown-types` builds a package with a global tree and two resources of type `0x504C4D42` (`PLMB`) in group `0xFFFFFFFF`, both binary CPFs and both stored RefPack-compressed. The game starts, loads Testilaakso and runs the tree from that package.

**Inferred** from the loader: the index takes every entry, lookups are by exact key, and nothing asks for a type the game doesn't know, so such a resource is one unused index entry. The custom-content scan reads only object types (`objdef_ScanCustomContent`), so the record doesn't add to the startup dialog. Group `0xFFFFFFFF` maps to the package's local group like any other. The test deploys to `Downloads`; packages in a pack's `TSData` or the game-side downloads folder go through the same index, so the same holds there.

## SimPE

**Source.** A type with no registered handler is kept as a raw resource and written back unchanged. `SimPe Workspace Helper/ResourceLoader.cs` falls back from the type to the data: `TypeRegistry.FindHandler(byte[])` compares the first bytes with each handler's signature. The CPF handler's is `E0 50 E7 CB 02 00`, so a binary CPF of any type opens as a property set, readable and editable without a plugin. An XML CPF has no signature and would show as hex.

Not checked: merge and compression tools (CCMerger, Compressorizer, Clean Installer). They copy resources by key, so a record survives a merge as long as its key is unique.

## The record

- **Key.** Type `0x504C4D42` (`PLMB`), used by neither the game nor SimPE's `tgi.xml`. Group `0xFFFFFFFF`. Instance derived from the mod and package ids, so a merged package keeps one record per package it was built from.
- **Fields.** The package's entry in `mod.toml`, in the [multi-package design](../multi-package-design.md)'s terms:
  - `format`, the record's layout version;
  - `mod` and `package`: the project's id and the package's `id`, which survives renames, and `output`, the distributed file name;
  - `name`, `version`, `author`, `url`;
  - `requires` (package ids, of this mod or another), the `choice` the package is an option of, and `packs`;
  - `supersedes`: the released file names and retired ids it replaces;
  - `target`: `Downloads`, or for an exported part its install path (`TSData/Res/Catalog/Bins`, CEP-style `Sims3D`), the machine-readable form of install instructions.

  CPF items are flat, so lists are numbered keys (`requires.0`, `requires.1`).
- **Digest.** The [package content digest](../editor-design.md#projects) is taken over `(key, content hash)` pairs without the DIR. Leaving the `PLMB` record out too lets the record hold the digest of the rest, and lets its fields change without changing the mod's identity.
- **Limits.** The record can't change load order by itself, which follows folder and file names. Packages from other tools don't have one, so references to outside packages stay file name plus digest, and the same fields for them could come from a community list keyed by digest, as LOOT's masterlist does for Bethesda games.

## Use in a mod manager

The [mod manager](mod-manager.md) keeps each mod untouched in a library and orders mods by junction names in a profile's `Downloads`. The record lets it install a released Plumb mod without its project:

- **Grouping.** Packages with one `mod` id are one library entry, whatever the archive or folder they came in.
- **Picking.** `requires` and `choice` give the same picker as the editor's, so a player enables a valid configuration of a multi-package mod.
- **Ordering.** `requires` across mods orders the junctions: a required mod gets the lower number. Within one mod's folder, `output` names keep the order the author built.
- **Placing.** `target` sends an exported part into the right overlay (`ep<N>dir`) or the game-side downloads folder instead of `Downloads`, so a game-folder part never touches the install and still loads as game content, not custom content.
- **Updating.** `package` ids and `supersedes` find the old files of a mod in the library and the profile, after a rename or a version bump.

Rejected: bytes after the index or in hole space (invisible to tools and dropped by any SimPE save), the header's reserved words (too small, meaning unknown), and a STR# or other game type (SimPE shows it as game content, and its key could meet a real one).
