# DBPF package format (The Sims 2)

All integers are little-endian unsigned 32-bit unless stated. Sources: SimPE `fullsimpe/SimPe Packages/` (`HeaderData.cs`, `File.cs`, `PackedFileDescription.cs`), `fullsimpe/SimPe Clst/` (compression directory), verified by reading every package of an Ultimate Collection install with `plumb survey inventory`.

Implementation: `crates/plumb-core/src/dbpf.rs`.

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

Duplicate keys occur: in neighborhood packages (type `0xEBFEE33F`, a few dozen per neighborhood) and rarely in mods. The game uses the first index entry ([r3-resource-loading.md](../research/r3-resource-loading.md#which-copy-wins), tested in game).

No package in the UC install or the sampled Downloads has entries that share stored bytes, at the same range or overlapping. The reader reports them as anomalies.

## Decompression budget

Entries that share one compressed blob let a small file declare gigabytes of resources: 2,000 entries over one blob make 153 KB expand to 32 GB. `Package::check_budget` therefore caps what reading every resource gives, counting a compressed resource at its RefPack header's size and any other at its stored size, at 512 times the file's size and at most 4 GiB. `plumb unpack` refuses a package over it, and indexing records the package as an error without reading its resources.

RefPack expands at most about 257 times. Over the UC install, the sampled Downloads and their saves the largest ratio is 177 (a 1.8 KB Sims3D package) and the largest total 629 MB (`Sims13.package` of the base game).

## Hole index

`hole count` records of `(offset, size)` marking free space left by editors. 537 packages in the UC install and 62 in the sampled Downloads have holes, mostly neighbourhood and other in-game-saved packages. Readers can ignore holes; writers should not emit them.

## Compression directory (DIR, type `0xE86B1EEF`)

A resource listing every compressed resource in the package with its uncompressed size. Records:

- short index: `type, group, instance, uncompressed size` (16 bytes)
- long index: `type, group, instance, resource, uncompressed size` (20 bytes)

A resource is compressed if and only if it is listed here; the stored data then begins with a RefPack header (see `refpack.md`). Packages without compressed resources have no DIR.

Some tools write the directory in the other record size than the package's index format. The reader uses the other size when it divides the directory's length evenly and either the header's size doesn't or the other size's records resolve to more index entries, and reports that as an anomaly; otherwise it uses the header's. No package in the UC install or the sampled Downloads needed it.

Observed irregularities, all outside object/code packages:

- Neighborhood packages: the directory lists a key once while the index holds it twice, one copy compressed and one not.
- One custom-content package in the install folder: directory sizes disagree with the RefPack headers for duplicated keys.
- One EP1 sound resource whose uncompressed data happens to contain `10 FB` at offset 4; it is not in the directory and must not be decompressed. Detecting compression by signature alone is therefore wrong; the directory is authoritative.

## Writing

`PackageWriter` in `crates/plumb-core/src/dbpf.rs` emits DBPF 1.1 with index minor 2 (long, the default for object packages and nearly all mods) or 1 (short):

- Resources are laid out from offset 96 in the order they were added, followed by the compression directory (key `0xE86B1EEF`, group `0xE86B1EEF`, instance `0x286B1F03`, the key Maxis and SimPE use) when any resource is compressed, then the index. Timestamps are zero and there are no holes. The output depends only on the resources and their order.
- This is the layout SimPE writes and most Downloads packages have: 595 of 665 sampled Downloads packages repack byte-identical. Maxis packages use other orders (directory first or in the middle of the index, data not in index order), so they don't.
- A resource is either compressed by the writer (only if that makes it smaller and it fits RefPack's 24-bit size) or copied through as stored, so repacking never recompresses unchanged resources.
- The writer refuses duplicate keys, a caller-supplied compression directory, and a nonzero resource word in a short index.

`plumb survey packages` repacks every package of the install and Downloads and checks that every resource keeps its stored bytes and compression flag. All resources survive; the only packages refused are the six with duplicate keys (neighbourhood packages and two custom-content packages).
