# RefPack / QFS compression (The Sims 2)

Sources: SimPE `fullsimpe/SimPe Packages/PackedFile.cs` (`Uncompress`, `Compress`). Implementation: `crates/plumb-core/src/refpack.rs`.

## Resource header (9 bytes)

| Offset | Size | Field |
|---:|---:|---|
| 0 | 4 | total compressed size including this header (LE) |
| 4 | 2 | signature `10 FB` |
| 6 | 3 | uncompressed size (big-endian, 24-bit) |

The 24-bit size caps compressed resources at 16 MiB − 1 uncompressed. Whether a resource is compressed is decided by the package's compression directory (see `dbpf.md`), not by the signature.

## Command stream

Each command may emit up to 3 literal bytes (copied from the stream right after the command) followed by a back-reference copy from already-decoded output. Copies may overlap the output being written (offset < length), which repeats a pattern.

| First byte | Length | Literals | Copy length | Copy offset |
|---|---:|---|---|---|
| `0xxxxxxx` | 2 | `b0 & 3` | `((b0 >> 2) & 7) + 3` → 3–10 | `((b0 & 0x60) << 3) + b1 + 1` → 1–1024 |
| `10xxxxxx` | 3 | `b1 >> 6` | `(b0 & 0x3F) + 4` → 4–67 | `((b1 & 0x3F) << 8) + b2 + 1` → 1–16384 |
| `110xxxxx` | 4 | `b0 & 3` | `((b0 & 0x0C) << 6) + b3 + 5` → 5–1028 | `((b0 & 0x10) << 12) + (b1 << 8) + b2 + 1` → 1–131072 |
| `0xE0–0xFB` | 1 | `((b0 & 0x1F) + 1) × 4` → 4–112 | none | |
| `0xFC–0xFF` | 1 | `b0 & 3` | none; ends the stream | |

The stream ends with exactly one `0xFC–0xFF` command.

## Compatibility notes

- Decompression of every compressed resource in the UC install (about 2.8 million) succeeds and matches the declared size.
- Our compressor's output decompresses back to the original for every one of those resources. About a third come out byte-identical to the Maxis compressor's output; overall our output is about 3% smaller. Byte-identical recompression is not a goal: unchanged resources are copied through as stored bytes.
- Whether the game accepts every encoding our compressor emits (e.g. maximum-distance long copies) still has to be confirmed in game once `plumb build` exists.
