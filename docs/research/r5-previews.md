# R5 — object, floor and wall previews

How the game turns an object, floor or wall covering into pixels, and what PlumbEd needs to draw recognisably the same thing: interactive 3D views and 2D thumbnails. The goal is that the preview is clearly the same object as in game, not pixel-identical.

Sources:
- SimPE's scenegraph code (`external/SimPE/fullsimpe`, GPL; porting is allowed).
- OpenTS2 (`external/r4/OpenTS2` at `bdabb07`, MPL-2.0; reference only, as in [R4](r4-freeso-opents2.md)).
- Sims2Tools' thumbnail code.
- The Ultimate Collection's own data, in particular the material shader text in `Materials.package`.
- Targeted RE of `Sims2EP9.exe`.

Tags:
- **Verified**: checked against UC game files.
- **Source**: read from the game's shader text or a reference implementation.
- **Inferred**: a reading not yet checked.

Exe addresses and per-file citations are in the local notes (`docs/local/r5/`).

## Recommendations

- **Split.** The daemon resolves and decodes everything: the model chain, MMAT choices, TXTR mips and LIFOs, TXMT properties. It hands the browser geometry and material parameters. The browser renders with three.js.
- **Materials.** Write one custom `ShaderMaterial` that implements the game's StandardMaterial formula for the shader-model-2.0 path ([below](#standardmaterial)), and drive it from TXMT properties. Don't use three.js's PBR materials: they make the game's art look wrong.
  - Turn colour management and tone mapping off. The game lights textures as stored values, with no gamma step.
  - Floors and walls outside a lot are the raw texture.
  - Unknown material types fall back to StandardMaterial and never fail the preview.
- **Thumbnails.** Render our own, with the game's thumbnail lighting rig and a three-quarter front-left camera, and cache them in the user index keyed by the content hashes of the resources used.
  - Floor and wall thumbnails are the texture itself, because that is what the game shows.
  - The seed thumbnail caches that ship in each pack's `TSData/Res/UserData/Thumbnails/` are real game renders that can be read in place. They serve two purposes: an instant thumbnail for Maxis content, and a fidelity test, rendering the same object and comparing images.
- **Interchange.** Serve a model as binary glTF (`.glb`): geometry, node tree and skin in standard form, with each material's resolved TXMT type and properties in `extras`, and textures as separate URLs.
  - three.js loads it with `GLTFLoader`, and the client then swaps in the game shader.
  - The same file is a usable export for Blender.
- **Reuse.** Port SimPE's parsers where convenient, but not its renderer. It ignores most material state, and has bugs listed under [SimPE quirks](#simpe-quirks).
  - OpenTS2 is the best reference for GMDC decoding, the scenegraph walk, and laying out floor, wall and terrain textures. Its materials and lighting are not the game's, so don't learn those from it.

## From object to resources

**Verified** on the "Coming Up Roses" loveseat (`OBJD/7F7EDDE7/41DA`) and many others:

1. **Model name.** The object's `STR#` 0x85 (Model Names) in its OBJD's group holds it. Entry 0 is empty and entry 1 is the default model, e.g. `["", "loveseatQuaint"]`. No OBJD field names the model; SimAntics can switch to other entries at run time.
2. **CRES.** `<model>_cres`. Every scenegraph name maps to a key by hashing the lowercased name, type suffix included:
   - instance = `CRC-24/OpenPGP(name) | 0xFF000000`
   - resource (high instance) = `CRC-32/MPEG-2(name)`: poly `0x04C11DB7`, init `0xFFFFFFFF`, not reflected, no final xor. This is not zlib's CRC-32.
   - group = `0x1C0532FA` for Maxis content. A `#0x1c050000!name` or `##0x…!name` prefix sets the group, and the hash covers only the text after `!`.
3. **SHPE.** The CRES links to the SHPE through the RCOL header link list, not by name. Each SHPE part pairs a GMDC group (subset) name with a material name. Each SHPE item names a GMND (`<model>_tslocator_gmnd`) together with a LOD level.
4. **GMND → GMDC.** The GMND links to the GMDC through its header link. GMND extensions carry rendering hints:
   - `tsMaterialsMeshName`: other models whose materials this mesh borrows. The loveseat borrows `sofaQuaint2`'s fabrics.
   - `tsDesignModeEnabled`: the subsets that can be recoloured.
   - `tsDesignModeSlaveSubsets`: master → slave subsets. A slave's TXMT is the master's with `_<master>_` replaced by `_<slave>_`.
   - `tsNoShadow`.
5. **Materials.** For each GMDC group, take the SHPE part with the same subset name (compare case-insensitively), then `<material>_txmt`. The TXMT's `stdMatBaseTextureName` (also `stdMatNormalMapTextureName`, `stdMatEnvCubeTextureName`) gives `<texture>_txtr`.
   - The TXMT is looked up in the SHPE's group.
   - OpenTS2 looks textures up by name in any group, and says the engine does too (**Inferred**).
6. **Colour options (MMAT).** An MMAT is a CPF with these fields: `modelName`, `subsetName`, `name` (TXMT without `_txmt`), `family` (a GUID tying one swatch's subsets together), `defaultMaterial`, `objectGUID`, `objectStateIndex`, `materialStateFlags`.
   - A swatch = one family. Applying it replaces each listed subset's material.
   - Most MMATs for Maxis objects are in `Res/Catalog/Materials/Materials.package` (2,869 of them).
   - CEP's `_EnableColorOptionsMMAT/GMND` packages add more (they live in the game folder; see the provenance rules in [ide-design.md](../ide-design.md)).
   - SimPE ignores `objectGUID` and the state fields. The game's selection rules are open.
   - `GET /api/colours?key=<OBJD>` lists an object's MMATs by `objectGUID`, grouped by `family`. It doesn't yet follow `tsMaterialsMeshName`, so objects that borrow another model's materials (the loveseat) show none.

Lookups go through Plumb's effective view (override stacks, [r3-resource-loading.md](r3-resource-loading.md)), not through SimPE's folder-order search.

## Formats

All scenegraph resources are RCOL containers. In each layout below, a named sub-block is embedded as `string className; u32 id; body`. Strings are .NET style: a 7-bit varint length, then the bytes.

| Type | ID | Contents |
|---|---|---|
| CRES | `0xE519C933` | resource node tree: cTransformNode (bones, slots, routing points), cShapeRefNode (places SHPEs), cLightRefNode, cDataListExtension |
| SHPE | `0xFC6EB1F7` | LOD list, items (LOD, GMND name), parts (subset → material) |
| GMND | `0x7BA3838C` | header link to the GMDC, extension blocks |
| GMDC | `0xAC4F8687` | the mesh |
| TXMT | `0x49596978` | material type string plus string properties |
| TXTR | `0x1C4A276C` | texture with mips |
| LIFO | `0xED534136` | one large mip level of a TXTR, referenced by name |
| LGHT | `0xC9C81B9B` ambient, `0xC9C81BA3` directional, `0xC9C81BA9` point, `0xC9C81BAD` spot | lights (SimPE's type table swaps the first two; the block class names in UC data settle it, **Verified**) |
| MMAT | `0x4C697E5A` | material override, CPF |
| XOBJ | `0xCCA8E925` | catalog object CPF/XML; floors and walls use it with `type = floor` or `wall` |

**RCOL.** The container is laid out as follows:
- `u32 linkCount`. The value `0xFFFF0001` means extended form; a second `u32` then holds the count.
- The links, each `group, instance, [resource if extended], type`. Note that the type comes last.
- `u32 blockCount` and the block type ids.
- The blocks, each `className, u32 id, body`.

The resource's own name is the cSGResource inside block 0.

**cTransformNode.** In order:
- the composition and object-graph sub-blocks (the latter holds the node name)
- the children
- translation `x y z`
- quaternion `x y z w`
- `jointReference` (`0x7FFFFFFF` = none, otherwise a GMDC joint index)

**cShapeRefNode** embeds a full transform node, followed by fields nobody has decoded: probably shape link indices and morph channel names (**Inferred**). OpenTS2 and SimPE draw only the first shape. Whether multi-shape objects need the shape-ref transforms is open.

**SHPE** (version > 6):
- A LOD level list.
- Items, each `i32 lod, u8 flag, string gmndName`. Versions 6 and 7 have no name.
- Parts, each `string subset, string material, 9 unknown bytes`.

OpenTS2 always draws the first item. Which item the game picks at full detail is open.

**GMDC** (version 4 in UC data) has five sections in order:
- **Elements** are vertex attribute arrays, tagged by identity:
  - position `0x5B830781`, normal `0x3B83078B`, UV `0xBB8307AB` (up to four sets)
  - bone indices `0xFBD70111` (4 bytes, `0xFF` = none), bone weights `0x3BD70105`
  - tangent `0x89D92BA0`, colour `0xDB830795`
  - morph delta `0x5CF2CFE1`, morph map `0xDCF2CFDC`
- **Links** are vertex streams: element indices, plus optional alias lists for the first three elements, which index de-welded attributes.
- **Groups** are draw calls. Each holds a primitive type (2 = triangle list), a link index, the subset name, u16 indices (i32 below version 4), an opacity word and a bone palette.
  - Opacity `0xFFFFFFFF` is a normal mesh.
  - Opacity `0x03` is a drop-shadow quad (`groundshadow`, `*wallshadow`) drawn with a blended `_alpha` TXMT.
- **Model:** per-joint inverse bind transforms, morph channel names (e.g. seat indents) and a bounding mesh.
- **Joints:** per-joint collision meshes.

Real object GMDCs carry several placeholder elements, several UV sets and morph targets. All are at rest in the stored mesh, so a static preview needs no animation.

**TXMT** (version 11): `cSGResource`, description, material type, `n × (name, value)` string pairs, and a texture name list. Property names match case-insensitively. Colours are comma-separated floats.

**TXTR and LIFO** are specified in [txtr.md](../formats/txtr.md). That layout is read from the game's own `cImageData` and `cLevelInfo` reader and writer and checked against all 31,875 TXTRs and 13,111 LIFOs in the install, so it is **Verified** in full. What matters for previews:

- Mip levels are stored smallest first, and the largest one or two are usually LIFOs, decoded with the TXTR's format.
- Formats: 1 BGRA8, 2 BGR8, 3 alpha-only A8, 4 DXT1, 5 DXT3, 6 L8 height map, 7 L16 height map (unused), 8 DXT5. Format 9 (BGR8 normal map) is what the game builds from a height map at run time; it doesn't occur in files.
- The game decodes no DXT itself; it hands DXT levels to Direct3D. DXT1 needs the 1-bit-alpha mode, which SimPE drops.
- Height maps become normal maps scaled by the TXTR's bump scale (10.0 in all data).
- Cube maps (`*-envcube`) are one TXTR with six textures.
- Desktop browsers take DXT directly through `WEBGL_compressed_texture_s3tc`. The daemon can decode for the rest.

## Coordinates

**Verified** from bounds: GMDC space is right-handed and Z-up, with 1 unit = 1 tile. The origin is the centre of the lead tile at floor level, and multi-tile objects extend along +X from it (the 1×2 loveseat spans x −0.46…1.47).

Walls are 3.0 units high per storey and 0.15 thick, and floor slabs are 0.15 (OpenTS2 constants, **Source**).

UVs are Direct3D style, with v growing downward. Use them with `texture.flipY = false`.

For three.js, build the node tree in game space and put one rotation of −90° about X on the root. That maps (x, y, z) to (x, z, −y), is a proper rotation, and keeps triangle winding.

`stdMatCullMode cullClockwise` (the default) then means three.js `FrontSide` and `none` means `DoubleSide`. This is **Inferred**: check it on an object with text on it. Which way an object's front faces (±Y) is also to be checked.

## Materials

### The game's material shader text

All material behaviour is defined in text, not in the exe. Every pack ships a complete `Res/Materials/Materials.package`: type `0xCD7FE87A` ("MATSHAD"), group `0x1C0532FA`, plus an NmaP naming each entry. `Materials/` is read from the newest pack only, so the game uses Mansion & Garden's copy, which is identical to Apartment Life's. The root is `config.matShad`, which `include`s the rest.

The language is a macro system, parsed by the engine's `GZSceneGraphShader`:
- **Variables and control flow:** variables (`set`, `seti`, `setf`, `setb`, `setc`, `sete`), expressions, `if`/`else`.
- **Macros and definitions:** `define … enddef` macros invoked with `create`, and `materialDefinition` / `setDefinition` / `addParam`.
- **Inside a definition:** a `material` holds one or more `shader` blocks. The first whose capability checks pass is used; the others are fallbacks. Each shader holds `pass` blocks, and a pass is either:
  - fixed-function state and texture stages (`alphaBlend`, `alphaTest`, `cullmode`, `textureBlend multiplyScale2(texture diffuse)`, …), or
  - `shaderProgram` blocks: D3D assembly, HLSL, or vertex fragments joined by the D3DX fragment linker, with `bindConstants` naming engine-supplied values.

A TXMT is a `materialDefinition` in binary form. Its type string names the macro, and its properties override the macro's `set*` defaults. So reading the shader text gives every material type's defaults and render state. The extracted text is in `docs/local/r5/scratch/matshad_final/`.

**Which path runs.** With Graphics Rules' `useShaders` on (any modern NVIDIA or AMD card), the game takes the DX9 path: VS 2.0 + PS 2.0, at most 4 lights per pass with a second pass for lights 5 to 8, and bump mapping at high material detail. That is the path to match. The fixed-function fallback computes the same formula but saturates lighting at twice the texture.

**What TXMTs use** (survey of 40,237 distinct UC TXMTs):

| Material type | Count |
|---|---|
| StandardMaterial | 19,550 |
| SimStandardMaterial | 7,550 |
| SimSkin | 6,956 |
| Null | 2,213 |
| WallMask | 1,136 |
| Wallpaper | 908 |
| Floor | 851 |
| WallpaperBump | 313 |
| other | ~40 types, under 200 each |

The `Phong*`, `BaseTexture*`, `Diffuse*` and `AnimatedTexture` types are wrappers over StandardMaterial (`deprecated.matShad`). There is no glass type: glass is StandardMaterial with `blend` and usually an env cube. `Null` draws nothing (hidden and shadow-only parts); skip it.

### StandardMaterial

The DX9 path. Lights are in camera space, and L points toward the light (**Source**):

```
vertex:  diffuse = (Σ max(N·L_i, 0)·att_i·lightColor_i + ambient) · stdMatDiffCoef + stdMatEmissiveCoef     # not clamped
         point and spot att_i = [d² ≤ range²] / (1 + C·d²)
         spec    = Σ pow(max(R·L_i, 0), stdMatSpecPower·0.4) · lightColor_i.w · lightColor_i · stdMatSpecCoef
pixel:   base    = tex(stdMatBaseTextureName, uv0), or (1,1,1,stdMatUntexturedDiffAlpha) untextured; base.a *= stdMatAlphaMultiplier
         out.rgb = base.rgb · diffuse + spec·[specPower ≠ 0] + texCUBE(env, reflect)·stdMatEnvCubeCoef
         out.a   = base.a
```

- **Blend modes** (`stdMatAlphaBlendMode`):
  - `blend` = SrcAlpha / InvSrcAlpha with depth writes off
  - `additive` = SrcAlpha / One, unlit
  - `addNoSrcAlphaScale` = One / One
- **Alpha test** (`stdMatAlphaTestEnabled`) passes at `alpha ≥ stdMatAlphaRefValue/255`. 127 is typical.
- **Draw order:** `stdMatLayer·18 + stdMatAddLayer + (blended ? 17 : 0)`, higher drawing later. GMDC groups also carry a per-group order, e.g. shadow, then water, then foam in hot tubs. These map to three.js `renderOrder`.
- **Unlit materials:** with `stdMatLightingEnabled false`, no normals, or diffuse and specular both black, the output is `tex · (diffCoef + emissiveCoef)`.
- **Optional textures:**
  - Normal maps light up to three lights per pixel.
  - `stdMatSpecMaskTexture*` masks specular.
  - `stdMatCutoutTextureName` discards pixels where its alpha is below 0.5.
  - `stdMatBaseTextureAlphaReplicate` uses a grey texture as RGBA.
- **Typical values:** `stdMatDiffCoef 0.8` (13,808 of the StandardMaterials). Specular is 0 or 0.5, with power 20. Env cubes run 0.05 to 0.5, most often `reflectionkitchenhighcontrast-envcube` from `Sims3D/Textures.package`. Blend: none 15,054, blend 3,971, additive 450. 2,765 materials use alpha test.
- **UV animation:** `stdMatTextureCoordAnimMode tile|transform` (176 TXMTs). It can wait.
- **Bump maps** are 8-bit height maps. Convert them to normal maps in the daemon using the TXTR's bump scale.

### Floor

`Floor` TXMTs carry `stdMatBaseTextureName`, `stdMatDiffCoef` (0.8), `floorMaterialScaleU/V` (1 in 711 of 851; 0.5 to 5 otherwise) and an optional normal map.

- **UVs:** `uv = tileUV / floorMaterialScale`, so a scale of N makes one texture repeat span N tiles.
- **In a lot:** `tex · lightmap · diffCoef · 2`, where the light map is the engine's per-lot diffusion map, pre-scaled by 0.5. Floors are not lit by the standard lights at all.
- **Outside a lot** (thumbnails, previews): the raw texture (**Source**).

### Walls

`Wallpaper` and `WallpaperBump` TXMTs (a base texture, usually 256×512) and `WallMask` TXMTs (door and window cut-outs). In a lot, the engine merges a wallpaper and a mask into one `WallpaperAndMask` material:

- **Formula:** `base · lightmap · 2`, killing pixels where the mask's alpha is below 0.5. Diffuse coefficient and specular are ignored on DX9.
- **Addressing:** U clamps and V tiles.
- **Outside a lot:** the raw texture.

One texture covers one tile-wide segment at full storey height. OpenTS2 maps it that way, and the 256×512 aspect agrees; the engine's wall UV generator was not traced (**Inferred**).

## Lighting

**Lot daylight** (`Res/Lights/Lighting.txt`, layered pack over pack; final daytime state). Directions point toward the light, in game axes (**Source**):

| Light | Direction | Colour | Intensity |
|---|---|---|---|
| ambient | | (1, 1, 1) | 0.5 |
| sun | (1.5, 1.2, 2) | (0.97, 0.94, 0.83) | 2 |
| sky | (−1.5, −1.2, 2) | (0.8, 0.8, 0.73) | 0.5 |
| fill | (1, 1, −1) | (1, 0.8, 0.9) | 0.5 |

With diffuse 0.8, surfaces facing the sun come out brighter than their texture, which is the game's look. Night, seasons and indoor "room lighting" (built from the lot's diffusion maps) are out of scope for previews. This rig is the default for the interactive viewer.

**Thumbnail rig.** `Res/Lights/LightRig.txt` maps the object, fence, roof, pool, stair, dormer, fireplace and foundation thumbnail rigs to the `Thumbnails` rig: a CRES with LGHT resources in `Sims3D/LightRigs.package`. It has five directional lights and no ambient:

| Light | Intensity | Colour | From |
|---|---|---|---|
| key | 1.6 | (1, 1, 0.88) | upper front-left |
| rightfill | 0.7 | (1, 0.95, 0.85) | left, slightly above |
| bottomfill | 0.8 | (0.9, 0.9, 1) | below |
| rightrim | 0.5 | (0.88, 0.9, 1) | behind |
| eyefill | 0.3 | (0.88, 0.9, 1) | front |

The directions come from the rig's node tree. Whether they are relative to the camera is open. The floor and wall rigs hold one ambient light each, which doesn't matter because those shaders ignore lighting.

## Thumbnails

**Storage.** The game renders thumbnails on demand and caches them in five packages in the user's `Thumbnails/` folder: `ObjectThumbnails`, `BuildModeThumbnails`, `DesignModeThumbnails` (per colour option), `CASThumbnails` and `CANHObjectsThumbnails`. Each pack ships seed copies with the same names in `TSData/Res/UserData/Thumbnails/`; the base game seeds 531 objects, 2,833 design-mode, 311 floors and 424 walls. No catalog or object package carries thumbnails.

**Format.** Each thumbnail is a baseline JPEG, 128×128 for objects and build and design mode, 256×256 for CAS and 512×512 for family thumbnails. An extra APP0 segment (`FF E0`, big-endian length) after the JFIF one carries the alpha mask:

- the segment data starts with the tag `ALFA`, followed by the mask;
- the mask is one byte per pixel, width × height bytes, rows top to bottom like the image; 255 is opaque, 0 transparent, and edges are antialiased;
- it is run-length coded like PackBits: a control byte `n` below `0x80` is followed by `n + 1` literal bytes, and `n` of `0x80` or more by one byte repeated `257 − n` times (so `0x80` repeats 129 times, where PackBits would skip).

The mask always fits one segment (at worst about 1/128 larger than the raw mask). **Verified** by decoding every thumbnail in the shipped seed caches and a game-written cache: all 82,386 have the segment and decode to exactly width × height bytes, and applying the mask cuts the object out of the white render background. The reader in the executable was not located.

**Types:**

| Thumbnail | Type |
|---|---|
| object | `0xAC2950C1` |
| floor | `0x8C311262` |
| wall | `0x8C31125E` |
| terrain paint | `0xEC3126C4` |
| fence | `0xCC30CDF8` |
| fence arch | `0x2C30E040` |
| foundation and pool | `0x2C43CBD4` |
| modular stair | `0xCC44B5EC` |
| dormer | `0x2C488BCA` |
| roof | `0xCC489E46` |
| chimney | `0xCC48C51F` |
| CANH object | `0x4D533EDD` |
| CAS | `0x0C7E9A76` |
| family (in each neighbourhood's `Thumbnails/`) | `0x8C3CE95A` |

**Keys:**

- **Object:**
  - instance = `CRC-32/MPEG-2(lower("{OBJD group in decimal}{STR# 0x85 entry as stored}"))`, with no `_cres` suffix
  - resource = the OBJD group. The base game's and University's seed caches use index version 7.1, which has no resource word, so their entries read as resource 0; look those up by instance alone (the instance already hashes the group).
  - **Verified:** 526 of the base game's 531 seed entries match this instance. Across all 17 seed caches, 1,729 of the 2,878 object groups in the newest `objects.package` that have a model name get a seed thumbnail, base-game objects 526 of 968. Matching on instance and resource alone finds none of the base game's.
  - Whether the game itself uses the 7.1 seeds, given that its own key includes the resource, is open.
  - `Res/Overrides` copies live in other groups than the pack originals, so their own key finds no seed. The seed exists under the key of the copy with the same GUID in the stuff pack's `StuffPack/Objects/SPObjects.package` (30 of the 34 Buy mode overrides objects).
  - Of the other Buy mode objects in the shipped game, only Kitchen & Bath objects (SP7 seeds 23 of its 40), the base game's holiday bundle `H06.bundle.package` and the diner counter have no seed.
- **Maxis floor and wall:** instance = `CRC-32/MPEG-2(lower(pattern name))`, resource 0 (**Verified** against a cache).
  - Terrain paints use the texture name, with resource = CRC-24 of the same name.
  - Custom floors and walls have a non-zero resource word whose input is open.
- **Fence and roof:** instance = the XML `guid`.

**How the game renders them:**
- **Objects:** the thumbnail rig, normal materials, a three-quarter view from the front-left and above, fitted to the frame (from the sample images). Field of view, fitting and LOD are open.
- **Floors and walls:** a flat swatch of the raw texture.

**PlumbEd:**
- Render with the same rig and angle at 128×128 or a multiple, with a transparent background.
- Read the seed caches from the install, never touching Documents. `GET /api/thumbnail?key=<OBJD key>` serves them; applying the `ALFA` mask gives a transparent background. In the UC install about a third of Buy mode objects have one.
- The user's own cache under Documents is user data. Reading it in place is allowed, but it only covers content the game has displayed, and it goes stale as mods change.

## Floors and walls in the data

- **Base patterns** are defined in `Res/Catalog/Scripts/floorPatterns.txt` and `wallPatterns.txt` (`floorPattern "name"`, `material "…"`, sort, surface type).
- **Newer and custom patterns** are XOBJ XML (`0xCCA8E925`) in `Catalog/Patterns/catpatterns.bundle.package` and `Catalog/Bins/*.bundle.package`. Their keys include `type` (floor or wall), `material`, `guid`, `subsort` and `surfacetype`.
- **Resolution:** `material` → `<material>_txmt` (group `0x1C0532FA`) → `stdMatBaseTextureName` → `<texture>_txtr`.
  - For Maxis content these live in `Sims3D/Objects0x.package` or an EP's `3D/Objects0x.package`.
  - For bundle patterns they live in the same bundle.
  - Example: `floor_carpetleaves_txmt` → `floor-carpetleaves_txtr`.
- **Texture sizes:** floors 256² or 512² (one tile at scale 1); walls 256×512; paints 4×4 solid swatches.
- **Floor geometry in a lot:** four triangles per tile, one per quarter, which is how diagonal floors work.
- **Wall geometry:** six vertices per segment, bent at the midpoint on slopes.
- **Wall masks:** door and window `_wallmask` TXMTs sit next to their objects, named with tile offsets and directions.

For previews:
- **2D:** the texture, drawn at the floor scale for floors.
- **3D:** a 2×2-tile floor patch, or a short wall corner with the texture on both faces and `wall_top` on top.

## Proposed design

- **Daemon:**
  - A model endpoint resolves an OBJD (or a CRES key, for bare models) through the effective view and returns `.glb`. Inputs: model index, colour-option family, LOD. Output:
    - nodes in game space
    - meshes per GMDC group (shadow groups flagged)
    - skins from transform nodes
    - morph targets
    - material extras: the TXMT type, its properties merged over the MATSHAD defaults, and texture URLs
  - A texture endpoint serves a TXTR: DXT as-is (KTX container) or decoded to RGBA PNG, with a mip selection. Bump maps are converted to normal maps.
  - Both endpoints are keyed by content hash, so the browser caches them.
- **Client:** a three.js viewer component on `WebGPURenderer`, with the game shader written in TSL. TSL compiles to WGSL on WebGPU and to GLSL on WebGL2, so one shader covers both backends.
  - The game-shader material, the default lot daylight rig, orbit controls, and a tile grid under the object.
  - Toggles for shadow groups and mesh groups, and a colour-option picker.
  - The same component renders thumbnails offscreen with the thumbnail rig and posts them back to the daemon's thumbnail cache.
    - It runs in a Web Worker on an `OffscreenCanvas`, with one WebGL context. Readback and image encoding (`convertToBlob`) are asynchronous, so the editor's main thread does no thumbnail work.
    - Jobs go through a queue: one render at a time, two to four asset fetches in flight. Items on screen go first, and jobs for items scrolled away are cancelled. The queue pauses while the interactive viewer is in use.
    - The daemon gives each missing thumbnail to one client at a time, so two open tabs don't render the same item.
  - A server-side renderer is needed only if CLI or MCP clients need images without a browser. It would use `wgpu`, with the WGSL that TSL generates as the starting point for its shader.
- **Order of work:**
  1. TXTR/LIFO decode and a 2D texture view, which already covers floor and wall previews.
  2. Static meshes with StandardMaterial and alpha modes.
  3. Colour options and thumbnails, with seed-cache image comparisons as the fidelity test.
  4. Env cubes, normal maps, drop shadows, multi-shape objects.
  5. Joints, morphs and animation, if ever.

## SimPE quirks

Avoid these when porting:
- It matches material subset names case-sensitively against lowercased keys.
- Its DXT1 decoder drops 1-bit alpha.
- TXTR version 8 mip blocks throw.
- The LGHT ambient and directional ids are swapped.
- The MMAT cache keys on the unnormalised model name.
- Its texture finder searches only the GMDC's own package, so borrowed materials are missed.
- Its two thumbnail key functions disagree about `_cres`; the form without `_cres` is correct.

## Open questions

Each with what would settle it:

1. Whether a light's shader colour is `colour × intensity`, and whether thumbnails get an implicit ambient. Settle with a D3D9 capture, or by logging vertex shader constants from `plumb-live` during a thumbnail render.
2. The thumbnail camera: field of view, how the object is fitted, which LOD, and whether rig lights follow the camera. Settle with RE of the thumbnail render setup, or by fitting against seed thumbnails.
3. Which SHPE item and LOD the game draws at full detail, and whether `cShapeRefNode` transforms place multi-shape objects. Settle by RE or by comparing a multi-shape object.
4. MMAT selection rules: `objectGUID`, state index and flags, `defaultMaterial`, `flags`. Settle with RE of the design-mode code and an in-game check.
5. Object front direction (±Y) and cull winding after the root rotation. Settle by rendering an object with text on it.
6. The wall UV generator and diagonal walls; how drop-shadow quads are placed and what `tsNoShadow` does. Settle with a capture of a wall's vertex buffer.
7. The resource word hashed into custom floor and wall thumbnail keys. Settle with a breakpoint on the hash call.
8. What the TXTR header float (1 for objects, 2 for Sims, 3 for UI) controls. Its only reader is the material texture compositor, which reports the maximum over its layers, along with their smallest width and height, through an info method; nothing that calls that method was found statically. Settle by editing the value on a test texture and comparing in game, or with a breakpoint on the getter.