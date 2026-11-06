# TXTR and LIFO: textures

TXTR (`0x1C4A276C`, RCOL block `cImageData`) is a texture with its mip chain. LIFO (`0xED534136`, RCOL block `cLevelInfo`) holds one large mip level of a TXTR, which the TXTR names instead of storing it inline. Both are [RCOL containers](scenegraph.md#rcol-container); this page describes the block bodies. Integers are little-endian, strings are .NET style (7-bit varint length, then bytes).

Sources: the game's reader and writer (`txtr_cImageData_Read` and `txtr_cImageData_Write` in the Binary Ninja database, with `txtr_ReadMipBlock`, `txtr_cLevelInfo_Init_ComputeSize` and `txtr_GetPixelFormat`), checked against every TXTR in the Ultimate Collection install: 31,875 resources in `Sims3D`, `3D`, `Catalog` and `Objects` packages parse to the last byte, with every inline level the size the game computes. Facts are **RE** (read in the exe) unless marked **UC** (seen in the data only).

## cImageData (TXTR)

Block version 9 in all Maxis data except 68 `_cmpt_txtr` thumbnails in `objects.package` (version 7). The game reads versions up to 9.

| Field | Type | Notes |
|---|---|---|
| resource | cSGResource | the TXTR's name, e.g. `floor-carpetleaves_txtr` |
| width | u32 | of level 0 |
| height | u32 | |
| format | u32 | [Formats](#formats) |
| mip levels | u32 | levels in the chain, see [Mip chain](#mip-chain) |
| detail priority | f32 | How strongly the texture keeps its resolution when texture memory runs short, see [Detail priority](#detail-priority). UC: 1.0 for objects, floors and walls; 2.0 for Sim textures; 3.0 for some UI textures |
| texture count | u32 | 1, or 6 for a cube map (`*-envcube_txtr`) |
| unused | u32 | Read and written back unchanged. UC: always 0 |
| file name | string | Versions > 6 only. UC: always empty |
| textures | | `texture count` × [texture](#texture) |

### Texture

| Field | Type | Notes |
|---|---|---|
| levels | | [Level block](#level-block) |
| colour | u32 | Versions > 5. Four bytes, most significant first, each divided by 255 into the texture's colour (c0, c1, c2, c3). Versions ≤ 5 use (1, 1, 1, 1) |
| bump scale | f32 | Versions ≥ 8. Default 10.0. Scales height maps when the game turns them into normal maps (format 6 or 7 to 9). UC: always 10.0 |

### Level block

Version 9:

| Field | Type | Notes |
|---|---|---|
| count | u32 | Equal to `mip levels` in all UC data |
| levels | | `count` × level, **smallest first** |

Each level is `u8 isLifo`, then:
- `isLifo = 0`: `u32 size` and `size` bytes of pixel data;
- `isLifo = 1`: a string naming the LIFO that holds the level, e.g. `floor-carpetleaves-010_lifo`.

File level *k* is chain level `count − 1 − k`, so the last level in the file is level 0, the full-size image. Typical layout (UC): the largest two levels are LIFOs and the rest inline (22,226 TXTRs); all inline (4,981); only the largest level a LIFO (4,553).

Versions < 9 store `u32 byteCount` followed by every level's bytes back to back, **largest first**, with no per-level headers. The game sizes the levels itself and ignores `byteCount`, which equals the total.

A level the chain doesn't have (beyond `mip levels`) is skipped. If a named LIFO can't be opened, the game discards the levels and keeps a single full-size level in format 1.

### Mip chain

Level 0 is `width × height`. Each further level halves both sides, with a minimum of 1, until `mip levels` levels exist. A chain stops early at a side that is not a power of two, or once both sides are 1 (`txtr_BuildMipChain`).

### Formats

The pixel format and the byte size of a `w × h` level (`txtr_GetPixelFormat`, `txtr_cLevelInfo_Init_ComputeSize`):

| Format | Pixel format | Level size | UC count |
|---|---|---|---|
| 1 | ARGB 8:8:8:8, 32 bits | `4wh` | 339 |
| 2 | RGB 8:8:8, 24 bits, no alpha | `3wh` | 402 |
| 3 | alpha only, 8 bits | `wh` | 1,892 |
| 4 | DXT1 | `8 · ⌈w/4⌉ · ⌈h/4⌉` | 14,261 |
| 5 | DXT3 | `16 · ⌈w/4⌉ · ⌈h/4⌉` | 13,677 |
| 6 | luminance, 8 bits | `wh` | 603 |
| 7 | luminance, 16 bits | `2wh` | 0 |
| 8 | DXT5 | `16 · ⌈w/4⌉ · ⌈h/4⌉` | 701 |
| 9 | RGB 8:8:8, 24 bits, no alpha | `3wh` | 0 |

- Uncompressed pixels are stored in Direct3D byte order: B, G, R (, A) for formats 1, 2 and 9 (UC: blue textures have the high first byte, red ones the high third byte).
- Format 3 textures have no colour channels; their names end in `-alpha` (drop shadows, glows). A material that samples one as RGB gets black, which is why such materials set `stdMatBaseTextureAlphaReplicate` (inferred).
- Formats 6 and 7 are height maps (`-bump` textures). The game can convert them only to format 9, which builds a normal map scaled by the texture's bump scale. Format 9 is that normal-map form; it doesn't occur in files.
- The game decodes no DXT itself: DXT levels go to Direct3D as they are. DXT1 blocks may use the 1-bit-alpha mode, so decoders must support it.

### Load-time size reduction

The Graphics Rules value `imageDataSizeReductionOnLoad` (default 0) makes the game drop that many of the largest levels while loading, halving the image each time. Textures of 1,024 pixels or fewer (`w·h ≤ 1024`) are never reduced, and the boolean `ignoreImageDataSizeReductionOnLoad` turns reduction off. This only changes what is uploaded; previews should use the full chain.

### Detail priority

When the game creates the Direct3D texture for a TXTR, it passes the detail priority along and keeps it with the texture. Its only reader is the texture memory manager. **Confirmed in game**: every TXTR texture created on the way to the neighbourhood view carries its file's value, and the manager is the only caller of the getter. What the manager does with it is **RE**:

- While texture memory is over budget, it collects every managed 2D texture with weight `1 / priority`, orders them, and drops mip levels from them through `SetLOD` until usage is back under budget.
- With the UI property `modulateClampedTextureDim` on, a texture stops being reduced once its next level's width or height times the weight would fall below the minimum texture dimension. So a texture's smallest allowed size scales with its priority: UI textures (3) keep the most detail, Sim textures (2) the next most, objects (1) the least. With the property off, every texture gets weight 1.

Nothing else reads the value, so it doesn't affect what a texture looks like at full detail, and previews can ignore it. Compositor textures (a material's layered textures) report the highest priority among their layers.

## cLevelInfo (LIFO)

Block version 9 (UC: all 13,111 LIFOs in the base game's `Sims3D`).

| Field | Type | Notes |
|---|---|---|
| resource | cSGResource | the LIFO's name |
| width | u32 | |
| height | u32 | |
| pitch | u32 | bytes per row, or per row of 4×4 blocks for DXT (`2·w` for DXT1) |
| size | u32 | byte count of the data |
| data | `size` bytes | the level, in the referencing TXTR's format |

A LIFO has no format of its own: it is decoded with the format of the TXTR that names it.

A TXTR names its LIFOs by their cSGResource name, and the game opens each through its key: group `0x1C0532FA`, instance `InstanceHash(name)` (with the high byte `0xFF`), resource word `SubTypeHash(name)`, type LIFO ([scenegraph names to keys](resource-types.md#scenegraph-names-to-keys); **verified**, `txtr_ReadMipBlock` → `sgres_NameToKey`). Four LIFO names are in the game's exception list and use the instance without `0xFF`; they are the only such LIFOs in the install.
