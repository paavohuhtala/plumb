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
2. **CRES.** `<model>_cres`, after trimming blanks from both ends of the model name, as the game does (**Confirmed** in game). Every scenegraph name maps to a key by hashing the lowercased name, type suffix included:
   - instance = `CRC-24/OpenPGP(name) | 0xFF000000`
   - resource (high instance) = `CRC-32/MPEG-2(name)`: poly `0x04C11DB7`, init `0xFFFFFFFF`, not reflected, no final xor. This is not zlib's CRC-32.
   - group = `0x1C0532FA` for Maxis content. A `#0x1c050000!name` or `##0x…!name` prefix sets the group, and the hash covers only the text after `!`.
3. **SHPE.** The CRES links to the SHPE through the RCOL header link list, not by name. Each SHPE part pairs a GMDC group (subset) name with a material name. Each SHPE item names a GMND (`<model>_tslocator_gmnd`) together with a LOD level. Draw the `lod` 0 item: the game draws every shape at one global LOD level, 0 at default settings, in Buy mode, thumbnails and on the lot alike ([scenegraph.md](../formats/scenegraph.md#shpe-cshape); **RE**, level 0 **confirmed** in game).
4. **GMND → GMDC.** The GMND links to the GMDC through its header link. GMND extensions carry rendering hints:
   - `tsMaterialsMeshName`: other models whose materials this mesh borrows. The loveseat borrows `sofaQuaint2`'s fabrics.
   - `tsDesignModeEnabled`: the subsets that can be recoloured.
   - `tsDesignModeSlaveSubsets`: master → slave subsets. A slave's TXMT is the master's with `_<master>_` replaced by `_<slave>_`.
   - `tsNoShadow`.
5. **Materials.** For each GMDC group, take the SHPE part with the same subset name (compare case-insensitively), then `<material>_txmt`. The TXMT's `stdMatBaseTextureName` (also `stdMatNormalMapTextureName`, `stdMatEnvCubeTextureName`) gives `<texture>_txtr`.
   - The TXMT is looked up in the SHPE's group.
   - OpenTS2 looks textures up by name in any group, and says the engine does too (**Inferred**).
6. **Colour options (MMAT).** An MMAT is a CPF with these fields: `modelName`, `subsetName`, `name` (TXMT without `_txmt`), `family`, `defaultMaterial`, `objectGUID`, `objectStateIndex`, `materialStateFlags`, plus `flags` (0) and `type` (`modelMaterial`).
   - Most MMATs for Maxis objects are in each pack's `Res/Catalog/Materials/Materials.package`: 10,275 binary MMATs in the install.
   - CEP's `_EnableColorOptionsMMAT/GMND` packages add more (they live in the game folder; see the provenance rules in [ide-design.md](../ide-design.md)).
   - SimPE ignores `objectGUID` and the state fields.

   **How they group** (**Verified** over every install MMAT unless marked):
   - **Swatch.** A `family` is one swatch of one subset: 8,919 of 8,930 (object GUID, family) pairs cover a single subset. Applying a swatch replaces that subset's material; `tsDesignModeSlaveSubsets` carries it to slave subsets.
   - **Default.** In 2,697 of 2,730 (GUID, model, subset) groups, exactly one family has an MMAT with `defaultMaterial` set. That family is the subset's default swatch.
   - **State variants.** A family usually holds one MMAT, with `objectStateIndex −1` and `materialStateFlags 0`. Where an object changes material at run time, the family holds one MMAT per state instead, each with its own `objectStateIndex`. `materialStateFlags` marks the state: bit 0 lit, bit 1 dirty.
     - Lamps: `lightingtablebohemian` base `brass_lit` (index 6, flags 1) and `brass_unlit` (7, 0).
     - Counters: `countermission` countertop `slate_clean` (2, 0) and `slate_dirty` (3, 2).
     - Each (GUID, subset, flags) uses one index in 818 of 860 cases.
     - The default flag sits on the clean variant for dirtiable objects and on the lit one for lamps.
   - **For a preview,** show the default family, and within it the variant with `materialStateFlags 0`, or the only one. That is the clean, unlit look, and the variant design mode offers for most objects ([below](#mmat-at-run-time)).
   - `objectStateIndex` is the 0-based index of the object's `STR#` 0x88 (Material Names) entry the variant replaces: `brass_lit` is entry 6, `lightingtablebohemian_base_brass_lit`. The engine doesn't read it; it finds the entry by name ([below](#mmat-at-run-time)).

   **Design mode** (**RE**, `docs/local/r5/`):
   - It offers at most two recolourable subsets, each with its own swatch panel. It walks the object's shapes and their subsets in order and takes those listed in the GMND's `tsDesignModeEnabled` (compared case-insensitively) whose name doesn't contain `shadow`. The first fills panel one; the next subset that panel one doesn't already cover fills panel two.
   - A subset named in the GMND's `tsMaterialsMeshName` takes its MMATs from that model (`<name>_cres`). That is how the loveseat's fabric offers `sofaQuaint2`'s swatches.
   - Which MMATs a panel lists and in what order are under [MMAT at run time](#mmat-at-run-time). How the current swatch is highlighted was not traced.
   - `GET /api/colours?key=<OBJD>` lists an object's MMATs by `objectGUID`, grouped by `family`. It doesn't yet follow `tsMaterialsMeshName`, so objects that borrow another model's materials (the loveseat) show none.

   <a id="mmat-at-run-time"></a>**MMAT at run time** (**RE** of `Sims2EP9.exe`, names in the local notes; **Verified** where a survey is cited):
   - **Per-object material table.** Each object instance holds its own copy of the material names, one slot per `STR#` 0x88 entry, and saves it with the object (object data version 0x81 and later). Primitive `0x6D` with private scope reads the material name from this table (slot `w0`, falling back to `STR#` 0x88 when the slot is empty) and sets it on the subset named by `STR#` 0x87. Global and semi-global scope read the `STR#` directly. `0x6D` never consults the MMAT store. How the table is first filled was not traced (**inferred**: from `STR#` 0x88 when the object is created).
   - **Applying a swatch** (design mode; other callers of this step were not traced):
     1. The clicked MMAT's `name` goes on its subset at once.
     2. The object records the MMAT for that subset (subset → MMAT).
     3. For every MMAT with the same `objectGUID` and the same `family`, the engine finds a slot in the material table and writes the MMAT's `name` there. So every state variant of the swatch (lit and unlit, clean and dirty), and every subset the family covers, replaces the matching material name.
   - **Slot matching** is by name, not by `objectStateIndex`:
     - The MMAT's state suffix is the first of `_dirty`, `_clean`, `_lit`, `_unlit` that its `name` contains, or none.
     - An `STR#` 0x88 entry equal to the MMAT's `name` wins outright (case-sensitive).
     - Otherwise an entry matches if it contains `<model>_` (the `modelName` without `_cres`), `_<subsetName>_` and the suffix, compared case-insensitively. With no suffix, any entry with the model and subset matches. The last matching entry wins.
     - When nothing matches, no slot changes, so the object shows the swatch until a tree calls `0x6D` for that subset and then reverts to the Maxis material (**inferred**).
     - **Verified** over the install's MMATs: the rule picks the entry at `objectStateIndex` for 2,832 of 2,994 state variants. The other 162 are Maxis data mismatches, e.g. `showerstylish_tiles_light_clean` with index 1 (the dirty entry), or match nothing, e.g. the club table lamp's `shade` variants: its `STR#` 0x88 has no `_shade_` entry. CEP's `CEP-EXTRA_ClubTableLamp` replaces that `STR#` with one that has `..._shade_orange_lit`/`_unlit` entries, which is the fix the rule needs.
   - **What dirty and lit mean.** `materialStateFlags` bit 0 lit, bit 1 dirty. The engine reads it only for the swatch panel (next point). The object's trees choose a state by calling `0x6D` with the clean or dirty, lit or unlit material index. No engine code ties `objectStateIndex` or the flags to motives, lighting or object data.
   - **Swatch panel.** For a subset with no `tsMaterialsMeshName`, the panel lists the object's own MMATs (by `objectGUID`) whose `subsetName` matches, case-insensitively. A borrowed model lists the MMATs indexed under that model name. That index points to the list of the `objectGUID` that last added an MMAT for the model, so with several GUIDs on one model only one GUID's MMATs show. Maxis repeats the full set for every GUID sharing a model (52 of 54 such models, **verified**).
     - It keeps the clean, unlit variants (`materialStateFlags & 3 == 0`). For an object whose OBJD field 0x66 (thumbnail flags) has bit 0 set, it first tries the lit, clean variants and falls back to clean, unlit if there are none. Reading 0x66 as the OBJD field is **inferred** from the call shape; 74 MMATs belong to such objects.
     - Order is material-store order, the order MMATs were added. A later MMAT with the same `subsetName` and `name` as a stored one is dropped. The enumerator that decides the load order across packages is not traced ([r3](r3-resource-loading.md#cep)), so the order between Maxis, game-folder and Downloads MMATs is open.
     - With the game option `allowCustomContent` off, MMATs the store marks as custom content are left out (**inferred**: the test's meaning).
     - `family` groups nothing in the panel: one panel entry is one MMAT. Each family has one clean, unlit variant per subset, so it reads as one swatch per family. `defaultMaterial` is not read on any path traced here.
   - **Saving.** Each object saves its subset → MMAT list as (`modelName`, `subsetName`, MMAT `name`) triples (version 0x95 and later), next to its material table. On load the engine looks each triple up in the store and keeps the MMAT whose name matches; a missing MMAT is skipped without error. Loading doesn't re-run the swatch step. The saved material table still holds the recoloured names, so state changes keep the recolour after its MMAT is gone (**inferred**); how the subsets get their materials back right after load was not traced.
   - **For Plumb.**
     - Previews of a placed object (from a save) should read its saved material table and subset → MMAT list, not the catalogue default. `plumb-save` should decode both.
     - Previews of a recolour need only the MMAT's own `name` per subset; the state variants matter for showing an object dirty or lit.
     - A new recolour for a stateful object needs one MMAT per state per subset, all in one `family`. Each `name` must contain the model, `_<subset>_` and the state suffix, so the engine's name rule finds the slot. Plumb should check that rule (and warn when no `STR#` 0x88 entry matches) instead of trusting `objectStateIndex`. Set `objectStateIndex` to the matched entry anyway, for SimPE and other tools.
     - A new state variant (say a dirty look for an object that had none) needs both a new `STR#` 0x88 entry and trees that call `0x6D` with it; MMATs alone can't add a state.
     - MMATs for a shared model must repeat for every GUID on the model, as Maxis does, or the borrowed-model panel shows only the last loader's set.
     - `/api/colours` should list what the panel lists: by `objectGUID`, or by model for `tsMaterialsMeshName` subsets, clean and unlit variants only, in store order.
   - **To confirm in game** (Testilaakso, scratch user data):
     1. Recolour a dirtiable counter and a lamp, let the counter get dirty and switch the lamp, and check the dirty and lit looks keep the recolour.
     2. Recolour the Maxis club table lamp without CEP's `STR#` and switch it: the shade should revert to orange (no slot matched).
     3. A test MMAT whose `name` breaks the rule but whose `objectStateIndex` is right: the state change should drop the recolour.
     4. Two test objects sharing one model with different MMAT sets, one borrowing it through `tsMaterialsMeshName`: only the later-loaded GUID's swatches should show.
     5. Save a recoloured object, remove its MMAT package and reload: the look should stay through state changes and design mode should show no current swatch.
     6. Set OBJD field 0x66 bit 0 on a test lamp: its panel should switch to the lit variants.
     7. Swatch order with Maxis, game-folder and Downloads MMATs on one subset.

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

**CRES, SHPE, GMND and GMDC** are specified in [scenegraph.md](../formats/scenegraph.md), with layouts from SimPE checked by parsing every copy in the install. What matters for previews:

- A CRES places its shapes through cShapeRefNodes, each a node in the transform tree whose shape index selects a SHPE among the header links. Shape vertices are local to their node, so compose the transforms from the root to each shape-ref node: drawers, clock hands and modular stair parts are offset this way (**Verified** by data). Single-shape objects are almost always at identity.
- A SHPE maps subsets to TXMTs and names its GMND; the GMND links to the GMDC.
- GMDC groups are triangle lists named by subset. Their opacity word is `0xFFFFFFFF` on ordinary surfaces and a small value on any translucent part (shadows, glass, glows), so find drop-shadow groups by name (`groundshadow`, `*wallshadow`) or material, not by opacity.
- **Drop shadows** are six named groups (**RE**, `docs/local/r5/`):
  - `groundshadow` and `wallshadow` show by default.
  - `northwallshadow`, `southwallshadow`, `eastwallshadow` and `westwallshadow` are hidden when the model loads. On a lot, each is shown only where a wall runs along every tile its bounds cover.
  - The object thumbnail hides all of them.
  - A preview shows `groundshadow` and `wallshadow` and hides the four directional ones.
- **`tsNoShadow`** lists subsets left out of the engine's rendered-shadow pass. That pass draws the model with every drop-shadow group and the `tsNoShadow` subsets hidden (**RE**). It doesn't affect how the object itself is drawn.
- Stored vertices are the rest pose: morphs and joints are not needed for a static preview.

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

An object's front faces +Y (**Verified**). The object thumbnail camera sits on the +Y side ([Thumbnails](#thumbnails)), and rendering that camera's silhouettes against 120 base-game seed thumbnails matches better than the same camera on the −Y side in 74 objects and worse in 7, decisively for wall-hung paintings, statues and the diving board. After the root rotation, the front faces three.js −Z.

Triangles wind counter-clockwise seen from the side their stored normals point to (right-handed game space). This holds in 5,856 of 5,897 triangle groups across 3,000 GMDCs; 2 wind the other way and 39 are mixed (**Verified** by data). So `stdMatCullMode cullClockwise` (the default) culls back faces and means three.js `FrontSide`, and `none` means `DoubleSide`.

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

One texture covers one wall segment (one tile edge, or one tile diagonal) at 3.0 units of height (**RE**, [Wall geometry](#wall-geometry)).

### Wall geometry

The engine generates wall meshes from the lot's wall graph; no wall has a model (**RE** of the wall geometry builder, `WallGeom_*` in Binary Ninja, unless marked).

- **Segments.** Each wall line is a directed segment from start to end, one tile long, or √2 on a diagonal. A face is built from the segment in its own direction, and the other face is the same build on the reversed segment. The segment's normal `n = d × up` (d = end − start) points to side A, the right-hand side walking from start to end. Materials per wall: side A's pattern, side B's pattern, `wall_top` on the top, each paired with the mask `wallSolid_mask` (or a door or window mask).
- **Thickness.** The two faces sit at ±thickness/2 along `n`. Where walls meet, each face's end point is mitred against the neighbouring wall's face. A segment end with no neighbour gets a cap. The standard thickness is 0.15 (OpenTS2, **Source**). The engine reads it from the wall type (`wallThickness standard|none`), and the value wasn't traced.
- **Face.** 6 vertices: bottom start, mid, end, then top end, mid, start, with triangles (0,1,4) (4,5,0) (1,2,3) (3,4,1). The mid vertex sits at the segment's midpoint, so on sloped terrain the wall bends there. Bottom z is the floor elevation at each vertex.
- **Top z** comes from the wall type's `verticalSpan`, evaluated at each vertex:

  | `verticalSpan` | Top |
  |---|---|
  | `floorToFloor` | floor of the level above |
  | `floorToFloorBasedCeiling` | floor of the level above − 0.15, the underside of its slab |
  | `floorToRoof` | the roof at that point − 0.25 (attic walls) |
  | `fixedHeight` | floor + 1.025 |

  A sixth case gives floor + 0.75, and which wall types use it wasn't traced. When walls are cut down, the faces are built at a constant short height instead (**Inferred** from the switch).
- **Cap.** A quad across the wall end, with normal −d.
- **Top strip.** A 6-vertex hexagon joining both faces' top edges, with normal +Z. Where three or more walls meet, a polygon fan covers the junction.

UVs (UV0 pattern, UV1 mask, UV2 lot light map):
- **Pattern U** is 0, 0.5, 1 from start to end, at the bottom and the top alike, whatever the segment's length. A diagonal wall stretches one texture √2 wide, and mitred corner vertices still get 0 or 1. U runs left to right as seen from either side, so neither face is mirrored.
- **Pattern V** spans 3.0 units per texture height and tiles. The wall type picks the anchor:
  - top-anchored: V = h/3 at the bottom, where h is the wall's height at that vertex, and 0 at the top. On sloped ground the extra height repeats the texture downwards. When walls are cut down, the top's V is (full h − cut h)/3, so the lower part of the pattern shows. `floorToFloorBasedCeiling` walls add 0.05.
  - bottom-anchored: V = 1 at the bottom and 1 − h/3 at the top.

  On a flat full-height wall both anchors give V = 1 at the bottom and 0 at the top. Which wall types anchor at the top isn't mapped; `requiresFlatTop` is the guess (**Inferred**).
- **Cap UVs:** U runs from 1 − thickness to 1, the right edge of the pattern, with the face's V.
- **Mask UVs:** U is the pattern's U extended by the mitre: (mitre offset · d)/|d|² at the start, 1 plus the same at the end. V is always bottom-anchored. The top strip samples the mask 0.01 below the top, so a cut-out that reaches the top also cuts the top strip.
- **Top-strip UVs:** `wall_top` is mapped by world XY, one texture per tile. UV2 is pinned near (1, 1) of the light map.

## Lighting

**Lot daylight** (`Res/Lights/Lighting.txt`, layered pack over pack; final daytime state). Directions point toward the light, in game axes (**Source**):

| Light | Direction | Colour | Intensity |
|---|---|---|---|
| ambient | | (1, 1, 1) | 0.5 |
| sun | (1.5, 1.2, 2) | (0.97, 0.94, 0.83) | 2 |
| sky | (−1.5, −1.2, 2) | (0.8, 0.8, 0.73) | 0.5 |
| fill | (1, 1, −1) | (1, 0.8, 0.9) | 0.5 |

**Shader light colours** (**Confirmed in game**, constants logged at night on a test lot). The vertex shader gets `ambient = skylight colour × skylight intensity` and, for each directional light, `intensity × (colour − ambient)`, so a light adds only what exceeds the ambient. The night state's sun ((0.45, 0.45, 1) × 0.6), sky, `simFill1` and `simFill2` all match to four decimals, with ambient (0.25, 0.25, 0.3) × 0.75. For the daytime rig above that gives ambient 0.5 and a sun of (0.94, 0.88, 0.66) (**Inferred** from the same formula).

Register layout of `allStandardLightData2` (c18–c49, from the StandardMaterial vertex fragments and the logged values), with light slot `i` from 0 to 7:

| Registers | Contents |
|---|---|
| c14 | diffuse coefficient, alpha multiplier |
| c15 | specular colour, adjusted power |
| c16 | ambient |
| c17 | emissive |
| c18 + i | direction, camera space |
| c26 + i | colour; `.w` scales specular |
| c34 + i | position, camera space (point and spot lights) |
| c42–c43 | one value per slot (.x to .w), point lights only: probably squared range |
| c44–c45 | one value per slot, point lights only: probably falloff |

Directional lights come first, then point lights. Indoors the point lights include the synthesised room lights, several slots with the same colour.

With diffuse 0.8, surfaces facing the sun come out brighter than their texture, which is the game's look. Night, seasons and indoor "room lighting" (built from the lot's diffusion maps) are out of scope for previews. This rig is the default for the interactive viewer.

**Thumbnail rig.** `Res/Lights/LightRig.txt` maps the object, fence, roof, pool, stair, dormer, fireplace and foundation thumbnail rigs to the `Thumbnails` rig: a CRES with LGHT resources in `Sims3D/LightRigs.package`. It has five directional lights and no ambient:

| Light | Intensity | Colour | Toward the light (game axes) | Seen from the thumbnail camera |
|---|---|---|---|---|
| key | 1.6 | (1, 1, 0.88) | (0.62, 0.69, 0.37) | upper front, camera's left |
| rightfill | 0.7 | (1, 0.95, 0.85) | (−0.98, 0, 0.19) | camera's right, slightly above |
| bottomfill | 0.8 | (0.9, 0.9, 1) | (0, 0, −1) | below |
| rightrim | 0.5 | (0.88, 0.9, 1) | (−0.24, −0.97, 0) | behind, camera's right |
| eyefill | 0.3 | (0.88, 0.9, 1) | (−0.23, 0.92, −0.31) | front, slightly below |

**The lights are in world space, which is the object's own space**, and do not follow the camera (**RE**, **Verified**):
- The engine attaches the rig to the scene root, not to the camera, and centres the object at the origin without rotating it (`docs/local/r5/`).
- In the CRES, the lights hang from an unrotated node under the root, apart from the camera chain (`camthumbnails_rotz`, `_elevate`, `_dolly`). The engine doesn't use that chain.
- Each light shines along its node's −Z, rotated by the node's stored quaternion as read.
- Measured in the seed thumbnails with the RE'd camera, front faces are brighter than left faces in 36 of 48 objects (median 1.29×) and tops darker than fronts (0.68×). These are the ratios this table predicts. The conjugate reading would make the left side about twice as bright as the front.
- The names fit too: rightfill and rightrim light the camera's right side.

The eyefill's light reference names the light group `Sims` where the others name `Practical`. Whether objects receive it is open; it is the weakest light.

The floor and wall rigs hold one ambient light each, which doesn't matter because those shaders ignore lighting.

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
- **Floor, wall and terrain paint:** both words hash one string, the item's key name: instance = `CRC-32/MPEG-2(name)`, resource = `CRC-24(name)` (**RE**, `docs/local/r5/`). The name is lowercase:
  - an XOBJ pattern's `guid` as 8 hex digits, e.g. `0ec86e7c`. That covers the whole live catalog and custom patterns. **Verified**: 2,148 of the 2,396 floor and wall XOBJs in the install have a thumbnail under this key across the seed caches and a game-written cache, and every non-zero resource word (1,721) is the CRC-24 of the same string. The rest have no cached thumbnail.
  - a script pattern's name (`floorPatterns.txt`, `wallPatterns.txt`);
  - a terrain paint's texture name.
  - Resource words read as 0 in the seed caches that use index 7.1, as for objects.
- **Fence and roof:** instance = the XML `guid`.

**How the game renders them:**
- **Objects:** the thumbnail rig, normal materials and the `lod` 0 item, with this camera (**RE**, `docs/local/r5/`, unless marked):
  1. **Bounds.** Take the box of all the model's geometry, drop-shadow groups included, and raise its bottom to z = 0 if it is below. An empty model gets a 0.5 cube. Move the model so the box centre is at the origin; don't rotate it.
  2. **Size.** With box size (sx, sy, sz): `s = max(sx, sz)`, `d = max(s / (2·tan(fov/2)), 0.01)`, `D = sy/2 + d`.
  3. **Camera.** Put it at `D · (−0.296, 0.814, 0.5)` looking at the origin, with no roll (up is toward +Z). That is 30° above the horizon, on the front (+Y) side, turned 20° toward −X. The engine builds it as the inverse of `rotZ(160°)·rotX(30°)` applied to a camera that starts at −Y looking toward +Y.
  4. **Projection.** Square, `fov` ≈ 19.75° (fitted; **Verified** to ±0.5°), near `0.8·d`, far `1.2·D`. The engine sets the field of view in protected code, so the value comes from fitting silhouettes on 48 flat paintings and posters.
  5. **Shadows.** The drop-shadow groups are hidden before rendering, though they still count in the bounds. The engine hides `wallshadow` and `north`/`east`/`westwallshadow`, plus either `groundshadow` or `southwallshadow` depending on the object's placement flags.
  - A model whose CRES data list has a `thumbnailExtension` entry uses the camera of the CRES it names instead (645 of the 1,789 Buy mode models). That CRES has one cViewerRefNode, whose transform is the camera in the model's own space, looking along its rotation of +Y, with the model not moved; the field of view is a float in the node's opaque tail, 60 bytes before its end, 0.696 rad (39.9°) in the CRESs checked. **Verified** against the seed thumbnails: with it, 72 of 76 such models in a sample of 230 match the silhouette extent within 2%, where the default camera matched half of them. The default camera's `fov` is the fitted 19.75° and this one is the node's 39.9°, so the fit's `s` is not a plain extent, and the two are not interchangeable.
  - **Check:** silhouettes with this camera reach a mean IoU of 0.85 against the ALFA masks of 80 base-game seed thumbnails, and 0.95 to 0.99 on opaque objects. Translucent parts (glass, water) are what's left over.
- **Floors and walls:** a flat swatch of the raw texture.

**PlumbEd:**
- Render with the same rig and angle at 128×128 or a multiple, with a transparent background.
- Read the seed caches from the install, never touching Documents. `GET /api/thumbnail?key=<OBJD key>` serves them; applying the `ALFA` mask gives a transparent background. In the UC install about a third of Buy mode objects have one.
- The user's own cache under Documents is user data. Reading it in place is allowed, but it only covers content the game has displayed, and it goes stale as mods change.

## Floors and walls in the data

- **Script patterns** are defined in `Res/Catalog/Scripts/floorPatterns.txt` and `wallPatterns.txt` (`floorPattern "name"`, `material "…"`, sort, surface type). None of them is both in the catalog and not deprecated, so the live catalog is entirely XOBJ-defined (**Verified**).
- **XOBJ patterns** are XML (`0xCCA8E925`) in `Catalog/Patterns/catpatterns.bundle.package` and `Catalog/Bins/*.bundle.package`. Each is a full catalog record (**Verified**):
  - `type` (floor or wall), `name`, `description`, `filename`, `material`, `guid`, `cost`, `brightness`, `crapscore` (floors only), `nicenessmultiplier`, `routingcost`, `subsort`, `surfacetype`, `deprecated`, `showincatalog`, `version`;
  - `resourcegroupid`, `resourceid` and `resourcerestypeid`, which point at the XOBJ itself.
- **Counts:** the bundles are DBPF 1.1 with index 7.1 (20-byte entries, no resource word). The base game's `catpatterns.bundle.package` holds 476 floor and wall XOBJs, and the 14 packs' bundles 2,185 distinct ones. The UC has 2,354 patterns, of which 2,217 are offered (670 floors, 1,547 walls), and every offered one resolves to a TXTR (**Verified**).
- **Resolution:** `material` → `<material>_txmt` (group `0x1C0532FA`) → `stdMatBaseTextureName` → `<texture>_txtr`.
  - For Maxis content these live in `Sims3D/Objects0x.package` or an EP's `3D/Objects0x.package`.
  - For bundle patterns they live in the same bundle.
  - Example: `floor_carpetleaves_txmt` → `floor-carpetleaves_txtr`.
  - Wall patterns whose name ends in `_base` use TXMTs named `wall_<name>_base`.
- **Floor scales** (offered floors): 619 at 1, 79 at 2, 13 at 5, a few others (**Verified**).
- **Texture sizes:** floors 256² or 512² (one tile at scale 1); walls 256×512; paints 4×4 solid swatches.
- **Floor geometry in a lot:** four triangles per tile, one per quarter, which is how diagonal floors work.
- **Wall geometry:** six vertices per face, bent at the midpoint on slopes, plus caps and a top strip ([Wall geometry](#wall-geometry)).
- **Wall masks:** door and window `_wallmask` TXMTs sit next to their objects, named with tile offsets and directions.

For previews:
- **2D:** the texture, drawn at the floor scale for floors.
- **3D:** a 2×2-tile floor patch, or a short wall corner with the texture on both faces and `wall_top` on top.

Wall preview recipe (flat floor at z = 0, h = 3, thickness t = 0.15, pattern UV0 only):
- **Straight segment** (0,0) → (1,0): `n` = (0,−1,0), so side A lies at y = −t/2.
  - Side A vertices, as (x, y, z) with (u, v): (0,−t/2,0) (0,1); (0.5,−t/2,0) (0.5,1); (1,−t/2,0) (1,1); (1,−t/2,3) (1,0); (0.5,−t/2,3) (0.5,0); (0,−t/2,3) (0,0).
  - Triangles (0,1,4) (4,5,0) (1,2,3) (3,4,1), counter-clockwise seen from −y.
  - Side B is the same recipe on (1,0) → (0,0): y = +t/2, with u = 0 at x = 1.
- **Diagonal segment** (0,0) → (1,1): `n` = (1,−1,0)/√2, faces offset by ±(t/2)·n. The same six u and v values apply, so the texture stretches √2 wide.
- **Free end:** quad (side B bottom, side A bottom, side A top, side B top) with u = 1 − t, 1, 1, 1 − t and the face's v.
- **Top:** hexagon of the six top-edge points at z = 3, with `wall_top` at uv = world xy.
- **Corners:** mitre each face's end point to the intersection of the two faces' offset lines, keeping u at 0 or 1.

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
- **Client:** a three.js viewer component on `WebGLRenderer` (`web/src/views/viewer`), with the game shader as a GLSL `ShaderMaterial` whose lighting maths mirrors a unit-tested TypeScript module. It loads in its own chunk, fetches textures itself because image URLs can't carry the session token, and renders on demand.
  - The game-shader material, the default lot daylight rig, orbit controls, and a tile grid under the object.
  - Toggles for shadow groups and mesh groups, and a colour-option picker.
  - The same component renders thumbnails offscreen with the thumbnail rig and posts them back to the daemon's thumbnail cache.
    - It runs in a Web Worker on an `OffscreenCanvas`, with one WebGL context. Readback and image encoding (`convertToBlob`) are asynchronous, so the editor's main thread does no thumbnail work.
    - Jobs go through a queue: one render at a time, two to four asset fetches in flight. Items on screen go first, and jobs for items scrolled away are cancelled. The queue pauses while the interactive viewer is in use.
    - The daemon gives each missing thumbnail to one client at a time, so two open tabs don't render the same item.
  - A server-side renderer is needed only if CLI or MCP clients need images without a browser. It would use `wgpu`, with the viewer's GLSL shader ported to WGSL.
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

1. Whether the thumbnail rig, which has no ambient light, uses plain `colour × intensity` (the lot formula with ambient 0), and whether objects receive the `Sims`-group eyefill. Settle by logging the constants while a buy-mode thumbnail renders.
2. MMAT run time. Settled statically under [MMAT at run time](#mmat-at-run-time): applying a swatch rewrites the object's per-instance material table by name, `0x6D` reads that table, and the panel lists clean, unlit variants in store order. Still open: the load order across packages, how the current swatch is highlighted, and the in-game checks listed there.
3. Wall UVs and diagonal walls are settled statically ([Wall geometry](#wall-geometry)). Still inferred: which wall types anchor V at the top, the standard thickness value, which wall types use the 0.75 height, and the constant height used when walls are cut down. Settle in one scratch lot that has a sloped foundation wall, an attic wall under a gable, a diagonal wall, a free-standing wall end and a door, all with a gridded test pattern:
   - Dump the 0x2A0-byte vertex block that `WallGeom_BuildSegmentVerts` writes for each wall (debugger breakpoint at its return; addresses in `docs/local/r5/`). It gives positions, thickness and all three UV sets directly.
   - Compare screenshots: does the grid stay aligned with the wall top on the slope and under the gable, stretch √2 on the diagonal, and show the pattern's right edge on the cap? Repeat with walls down.
