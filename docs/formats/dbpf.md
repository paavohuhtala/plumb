# DBPF package format (The Sims 2)

All integers are little-endian unsigned 32-bit unless stated. Sources: SimPE `fullsimpe/SimPe Packages/` (`HeaderData.cs`, `File.cs`, `PackedFileDescription.cs`), `fullsimpe/SimPe Clst/` (compression directory), verified by reading every package of an Ultimate Collection install with `ts2 inventory`.

Implementation: `crates/ts2-core/src/dbpf.rs`.

## Header (96 bytes)

| Offset | Field | Notes |
|---:|---|---|
| 0 | magic | ASCII `DBPF` |
| 4 | major version | always 1 for TS2 |
| 8 | minor version | 0, 1 or 2 (see below) |
| 12 | reserved ×3 | zero in all observed packages |
| 24 | created | zero in all Maxis packages observed |
| 28 | modified | zero in all Maxis packages observed |
| 32 | index major version | always 7 |
| 36 | index entry count | |
| 40 | index offset | absolute file offset |
| 44 | index length | bytes; equals count × entry length in all observed packages |
| 48 | hole count | |
| 52 | hole index offset | |
| 56 | hole index length | count × 8 |
| 60 | index minor version | only meaningful when minor version ≥ 1; 1 = short entries, 2 = long entries |
| 64 | reserved ×8 | zero, except some DBPF 1.2 thumbnail packages have `0x00010007` at offset 64 (meaning unknown) |

Observed versions in the UC install:

- **1.0** (index 7.0, short entries): a handful of old packages per pack (`effects.package`, `FaceInfo.package`, `CAS!.package`). The field at offset 60 is zero.
- **1.1** with index minor 1 (short) or 2 (long): the bulk of all packs and every Downloads package seen.
- **1.2**: appears from Pets (EP4) onward, with index minor 1 or 2. No structural difference found yet; treat as 1.1 for reading.

## Index entries

Short form (20 bytes): `type, group, instance, offset, size`.
Long form (24 bytes): `type, group, instance, resource, offset, size`.

`resource` is SimPE's "sub type" / "instance (high)". It is zero for packages with short entries. A resource key is `(type, group, instance, resource)`.

`offset`/`size` point at the stored (possibly compressed) bytes. Resources may appear in any order; the index is usually at the end of the file.

Duplicate keys occur: in neighborhood packages (type `0xEBFEE33F`, a few dozen per neighborhood) and rarely in mods. Which duplicate the game uses is not yet known (R3).

## Hole index

`hole count` records of `(offset, size)` marking free space left by editors. Maxis packages in the UC install have none. Readers can ignore holes; writers should not emit them.

## Compression directory (DIR, type `0xE86B1EEF`)

A resource listing every compressed resource in the package with its uncompressed size. Records:

- short index: `type, group, instance, uncompressed size` (16 bytes)
- long index: `type, group, instance, resource, uncompressed size` (20 bytes)

A resource is compressed if and only if it is listed here; the stored data then begins with a RefPack header (see `refpack.md`). Packages without compressed resources have no DIR.

SimPE handles directories written in the "wrong" record size for the package's index format (it re-parses with the other size if the third record doesn't resolve). The reader does the same; no package in the UC install or the sampled Downloads needed it.

Observed irregularities, all outside object/code packages:

- Neighborhood packages: the directory lists a key once while the index holds it twice, one copy compressed and one not.
- One custom-content package in the install folder: directory sizes disagree with the RefPack headers for duplicated keys.
- One EP1 sound resource whose uncompressed data happens to contain `10 FB` at offset 4; it is not in the directory and must not be decompressed. Detecting compression by signature alone is therefore wrong; the directory is authoritative.

## Writing (not yet implemented)

Determinism requirements for `ts2 build`: fixed resource order, zero timestamps, no holes, DIR regenerated from the actual compressed set. Default format to emit: DBPF 1.1 with index minor 2 (long), which is what Maxis object packages and nearly all mods use.
