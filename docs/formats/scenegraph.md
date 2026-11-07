# Scenegraph resources: RCOL, CRES, SHPE, GMND, GMDC, TXMT

An object's 3D model is a chain of scenegraph resources: the CRES (`cResourceNode`) is the node tree that places shapes, each SHPE (`cShape`) maps mesh groups to materials and names a GMND (`cGeometryNode`), and the GMND links to the GMDC (`cGeometryDataContainer`) that holds vertices and triangles. All four are RCOL containers. TXMT, the materials ([below](#txmt-cmaterialdefinition)), and TXTR, the textures ([txtr.md](txtr.md)), are RCOL containers too.

Integers are little-endian. Strings are .NET style: a 7-bit varint length, then that many bytes (Latin-1).

Sources and tags:

- **SimPE** marks a layout or meaning taken from SimPE's readers (`external/SimPE`, the `SimPe RCOL` and `SimPe GMDC Exporter Base` projects). The game's own readers for these blocks have not been traced.
- **UC** marks what a whole-install survey of the Ultimate Collection confirmed: every CRES, SHPE, GMND and GMDC parsed to its last byte with the layouts on this page, with the counts given.
- **RE** marks facts read in the game executable.
- **Inferred** marks conclusions that neither the data nor a reader settles.

Survey coverage (UC): CRES 21,708 of 21,711 (the 3 failures are copies of one malformed CRES, `FFFB4CD4/CE62C04D` in group `0xFFFFFFFF`, in lot packages of the replaced neighbourhood templates); SHPE 24,051 of 24,051; GMND 28,575 of 28,711 (see [GMND](#gmnd-cgeometrynode)); GMDC 29,103 of 29,103.

`plumb-resources` reads and writes all four ([`scenegraph::Rcol`](../../crates/plumb-resources/src/scenegraph.rs)); `plumb survey resources` checks that every copy in the install and Downloads writes back to the same bytes (0 mismatches). A block of a class it doesn't know, which only the 136 mesh-builder GMNDs have, is kept with everything after it as raw bytes.

## RCOL container

| Field | Type | Notes |
|---|---|---|
| link count | u32 | `0xFFFF0001` means the extended form: the real count follows, and each link carries a resource word |
| count | u32 | Extended form only |
| links | | `count` × link |
| block count | u32 | |
| block types | u32[] | One type ID per block |
| blocks | | `block count` × block |

A **link** is `group, instance, [resource], type`, each u32, in that order; `resource` is present only in the extended form. Links are the container's references to other resources by key. All Maxis CRES, SHPE, GMND and GMDC use the extended form (UC).

A **block** is a class name (string), a u32 ID equal to its entry in `block types`, then the body. The class name selects the reader. The first block is the resource itself and embeds its cSGResource name. No Maxis mesh resource has bytes after its last block (UC).

Composite blocks embed their base classes the same way, as name, ID and body. An embedded block's ID is 0, except that of an embedded cTransformNode, which is its class's own `0x65246462` (UC, all 140,000 or so).

### Common embedded blocks

| Block | Body |
|---|---|
| cSGResource | `u32 version` (2), `string name`. The resource's own name, e.g. `loveseatQuaint_cres`, which hashes to its key ([resource-types.md](resource-types.md#scenegraph-names-to-keys)) |
| cObjectGraphNode | `u32 version`, `u32 n`, `n` × `{u8 enabled, u8 dependent, u32 block index}`, then `string name` when version is 4. The items point at other blocks in the same container (extensions, children); the name is the node name |
| cCompositionTreeNode, cRenderableNode, cBoundedNode, cReferentNode, cViewerRefNodeBase | `u32 version` only |

### Block type IDs

| Block | ID | Block | ID |
|---|---|---|---|
| cResourceNode | `0xE519C933` | cTransformNode | `0x65246462` |
| cShape | `0xFC6EB1F7` | cShapeRefNode | `0x65245517` |
| cGeometryNode | `0x7BA3838C` | cLightRefNode | `0x253D2018` |
| cGeometryDataContainer | `0xAC4F8687` | cDataListExtension | `0x6A836D56` |
| cBoneDataExtension | `0xE9075BC5` | cTagExtension | `0x9A809646` |
| cViewerRefNodeRecursive | `0x0C152B8E` | | |

## CRES (cResourceNode)

Type `0xE519C933`. The node tree of one model. The header links list the SHPEs it places (and, rarely, other resources); the blocks are the root `cResourceNode`, then transform, shape-ref, light-ref and viewer-ref nodes and extensions. Block kinds and versions seen (UC): cResourceNode 7, cTransformNode 7, cShapeRefNode 20 and 21, cLightRefNode 10, cViewerRefNode 13 and 14, cViewerRefNodeRecursive 1, cDataListExtension 3, cBoneDataExtension 3, cTagExtension 2.

### cResourceNode

| Field | Type | Notes |
|---|---|---|
| version | u32 | 7 |
| type code | u8 | 1 in all UC data. SimPE also reads 0: a bare cObjectGraphNode and one child item |
| resource | cSGResource | the model name + `_cres` |
| | cCompositionTreeNode | |
| graph node | cObjectGraphNode | |
| child count | u8 | |
| children | | `child count` × `{i16, i32 v}`; the child's block index is `(v >> 24) & 0xFF` (SimPE; UC: every value indexes a node block) |
| unknown | i32 | |
| unknown | i32 | Present for both type codes |

### cTransformNode

| Field | Type | Notes |
|---|---|---|
| version | u32 | 7 |
| | cCompositionTreeNode | |
| graph node | cObjectGraphNode | Its name is the node name: a joint (`root_trans`, `drawer_trans`), slot (`slot_0`), route point (`route_0_n`) or the object root |
| child count | u32 | |
| children | | `child count` × `{u16, i32 block index}` |
| translation | f32 × 3 | |
| rotation | f32 × 4 | Quaternion x, y, z, w |
| joint | i32 | Index into the GMDC joint list; `0x7FFFFFFF` means none |

### cShapeRefNode

Places shapes. Its embedded transform node is a full cTransformNode body (translation, rotation, joint and children), so a shape-ref node is also a tree node.

| Field | Type | Notes |
|---|---|---|
| version | u32 | 20 or 21 (`0x15`) |
| | cRenderableNode | |
| | cBoundedNode | |
| transform | cTransformNode | Embedded with name and ID |
| kind | i16 | UC: always 1 |
| unknown | i32 | |
| name | string | UC: always `Practical` |
| unknown | i32 | |
| unknown | u8 | |
| shape count | u32 | |
| shapes | | `shape count` × `{u16, i32 index}`. The index selects a SHPE among the container's header links (UC: 4,337 of 4,337 in the object chain). UC: 1 shape in 24,581 nodes, 0 in 764, 2 in 94 |
| unknown | i32 | |
| blend count | u32 | |
| blend values | i32[] | UC: 0 |
| blend names | string[] | Version 21 only, `blend count` names of the form `group::channel`: `doorblend::doortarget`, `chairlivingindents::slot_0_indent`, `faceblends::l_growl`. These are morph channels (UC); compare the GMDC [blend names](#model) |
| data length | i32 | |
| data | u8[] | UC: empty in 22,359 nodes, 16 zero bytes in 2,657, longer in 423 |
| unknown | i32 | |

### cLightRefNode

| Field | Type | Notes |
|---|---|---|
| version | u32 | 10 |
| | cRenderableNode, cBoundedNode | |
| transform | cTransformNode | Embedded |
| unknown | i16 | |
| light count | u32 | |
| lights | string[] | LGHT names |
| unknown | u32 | |
| unknown | u8 | |
| flag | u8 | |
| extra | u8, u32 | Only when `flag` is nonzero (UC) |
| unknown | u8 × 2 | |

SimPE reads a fixed 13 bytes after the names, which is right only when the flag is set.

### cViewerRefNode and cViewerRefNodeRecursive

Both start with `u32 version`, cViewerRefNodeBase, cRenderableNode, cBoundedNode, an embedded cTransformNode, `i16`, `i32 n` and `n` strings.

- cViewerRefNode then has an opaque tail of `0xA0` bytes in version 13 and `0xA1` bytes in version 14 (UC: all 1,127 version-14 blocks). SimPE reads `0xA0` for both.
- cViewerRefNodeRecursive then has `i32`, `i16`, `string`, and 64 bytes (SimPE, UC).

### Extensions

cDataListExtension and cBoneDataExtension are `u32 version` and an embedded cExtension. cExtension is `u32 version`, `u8 type code`, then:

- type code < 7: a fixed blob. Its size is 16 bytes, plus 15 unless the type code is 3 (or the outer version is 4); type codes ≤ 3 with cExtension version 3 use 15 bytes (31 when the outer version is 5), and with outer version 4 31 bytes (SimPE; UC parses with these sizes).
- type code ≥ 7: `string name`, `u32 n`, `n` items. An item is `u8 type`, `string name`, then a value: 2 i32, 3 f32, 5 f32 × 3, 6 string, 7 `u32 n` + `n` items, 8 f32 × 4, 9 `i32 length` + bytes.

The named lists carry object data. Those that matter for rendering (SimPE, seen in UC data):

- `tsMaterialsMeshName`: other model names whose materials this mesh uses (the loveseat's GMND lists `sofaQuaint2`).
- `tsDesignModeEnabled`: the recolourable subsets.
- `tsDesignModeSlaveSubsets`: master subset → comma-separated slave subsets.
- `tsNoShadow`.

cTagExtension is `u32 version`, string, u32, u32, string (SimPE, UC).

### Placement

Shape vertices are local to their shape-ref node, so a renderer must compose the node transforms from the root down to each shape-ref node (UC). Examples: the drawer of `dresserMediumCountry` hangs from a node at z = 0.85 while its GMDC vertices span z −0.11 to 0.09; the mantel clock's hands sit at a node at z = 0.103 with vertices at z ≈ 0.

Of 25,439 shape-ref nodes (UC), 9,382 are children of the root, 13,275 of a transform node and 2,782 of another shape-ref node. 4,831 have a non-identity transform, almost all (4,585) in CRESs with several shapes, and 2,753 hang under a non-identity transform node. Single-shape objects are nearly always at identity.

A node's local transform is presumably rotation then translation, `v' = R·v + t` (Inferred; the samples above have identity rotations).

Shape-ref nodes with a joint index (14,350 of 25,439) are the moving parts (`*_rot`, `*_trans`). Their GMDCs have no joints of their own, so an animation moves the part by moving the node (Inferred from the data).

## SHPE (cShape)

Type `0xFC6EB1F7`. Versions 6 (102), 7 (136) and 8 (23,813) (UC).

| Field | Type | Notes |
|---|---|---|
| version | u32 | |
| resource | cSGResource | `<model>_<node>_shpe`, e.g. `loveseatQuaint_chairliving_shpe` |
| | cReferentNode | |
| graph node | cObjectGraphNode | |
| LOD count | u32 | Not in version 6 |
| LODs | u32[] | Usually empty; otherwise values like 90, (15, 90), 18, (30, 90) (UC) |
| item count | u32 | |
| items | | `item count` × item |
| part count | u32 | |
| parts | | `part count` × part |

An **item** is `i32 lod`, `u8 flag`, then in versions 6 and 7 `i32` and `u8`, and in version 8 `string gmnd` (the GMND name, with its `_gmnd` suffix). UC: `lod` is 0 or 90 and matches the LOD list; `flag` is 1.

**Choosing an item** (RE; LOD 0 confirmed in game):

- The engine draws every shape at one global LOD level: the `systemSpecifiedPreferredLOD` property when it is set, otherwise the value of a graphics service (−1 counts as 0), otherwise 0. The game sets the property by screen, not by distance: 90 on entering the neighbourhood view and −1 on leaving it, so a lot draws at level 0 and the neighbourhood at 90 (RE: `gamestate_EnterNeighbourhood` `0xEEE2A4`, `gamestate_LeaveNeighbourhoodLOD` `0xEECB05`). The same switch turns `ignoreImageDataSizeReductionOnLoad` on in the neighbourhood and off on a lot.
- A shape with one item always draws that item.
- Otherwise the shape draws the item whose `lod` equals the level, or failing that the item with the largest `lod` below it. Level 0 therefore selects the `lod` 0 item, which is full detail.
- When a shape's LOD list has more than one entry, loading drops every item except the one for the chosen level.
- Buy mode, thumbnails and the lot all go through the same lookup; none of them chooses a LOD of its own. There is no distance LOD on a lot.

**`LOD90` models** are separate CRESs named `<model>LOD90_cres`, drawn only in the neighbourhood view (RE):

- Loading a neighbourhood preloads `<model>LOD90_cres` for each model in its set, when that CRES exists (`models_PreloadLOD90` `0x9E9800`). In the corpus they are neighbourhood decorations, cars, columns, fountains and staircases.
- A lot's neighbourhood imposter (`imposter_BuildLot` `0xA073F0`, render context `neighbourhoodImposter`) builds its scene from `LOD90` models. Architecture pieces such as staircases and columns use `<name>LOD90` (`imposter_FindLOD90Models` `0xB35E30`). An object qualifies when one of its CRESs lists LOD 90 (`obj_HasShapeLOD` `0x9C0B80`), and then draws `<model>LOD90_cres`, or its own model when there is none (`imposter_LoadModelLOD` `0xB33270`). How objects without LOD 90 data reach the imposter is not traced.
- Shapes with `lod` 90 items cover the same case inside one model: at level 90 they draw those items.

A **part** is `string subset`, `string material`, `u8[9]`. The subset names a GMDC group; the material is a TXMT name without `_txmt`. The subsets are the GMDC's group names in 4,332 of 4,342 SHPEs in the object chain; the rest are LOD variants and one fountain (UC).

## GMND (cGeometryNode)

Type `0x7BA3838C`. Versions 11 (87) and 12 (28,488) parse (UC); the 136 that embed mesh builders are version 5.

| Field | Type | Notes |
|---|---|---|
| version | u32 | |
| graph node | cObjectGraphNode | Items point at extension blocks in the same container |
| resource | cSGResource | `<model>_tslocator_gmnd` |
| unknown | i16 | Version 11 only |
| unknown | i16, u8 | Versions 11 and 12 |
| block count | i32 | |
| blocks | | `block count` × `{u32 type, embedded block}` |

The GMDC is found through the container's single header link, not by name (UC: 4,342 of 4,342). The GMND's extensions (`tsDesignModeEnabled`, `tsMaterialsMeshName`, `tsNoShadow`) are usually top-level cDataListExtension blocks in the container.

136 GMNDs (version 5) embed mesh-builder blocks (`cIndexedMeshBuilder`, `cTSFaceGeometryBuilder` and others) whose layouts are not known. Treat those as opaque: their geometry is in the linked GMDC like everyone else's.

## GMDC (cGeometryDataContainer)

Type `0xAC4F8687`. Versions 1 (136), 2 (121) and 4 (28,846) (UC).

| Field | Type | Notes |
|---|---|---|
| version | u32 | |
| resource | cSGResource | `<model>_tslocator_gmdc` |
| element count | i32 | |
| elements | | [Elements](#elements) |
| link count | i32 | |
| links | | [Links](#links) |
| group count | i32 | |
| groups | | [Groups](#groups) |
| model | | [Model](#model) |
| joint count | i32 | |
| joints | | `joint count` × [hull](#hulls) |

An **index list** is `i32 count`, then `count` values: i16 when the GMDC version is 4, i32 otherwise. Face lists, joint lists, link element lists, aliases and hull indices all use it.

### Elements

One vertex attribute array.

| Field | Type | Notes |
|---|---|---|
| count | i32 | Number of values: `length / (4 × components)`. An empty element (length 0) keeps a nonzero count (UC) |
| identity | u32 | Attribute kind, table below |
| repeat | i32 | Set index for repeated identities: UV set 0–3, morph target 0–3 |
| block format | u32 | 0 = 1 float, 1 = 2 floats, 2 = 3 floats, 4 = 1 dword |
| set format | u32 | 0 main, 1 normals, 2 mapping, 3 secondary (SimPE) |
| length | i32 | Bytes of data |
| data | u8[] | |
| items | index list | Usually empty |

| Identity | ID | Format seen (UC) |
|---|---|---|
| vertex | `0x5B830781` | 3 floats |
| normal | `0x3B83078B` | 3 floats |
| UV | `0xBB8307AB` | 2 floats |
| UV delta | `0xDB830795` | dword |
| bone assignment | `0xFBD70111` | dword: 4 bytes, each an index into the group's joint list, `0xFF` unused |
| bone weights | `0x3BD70105` | 1–3 floats |
| blend index | `0x1C4AFC56` | 3 floats |
| blend weight | `0x5C4AFC5C` | 1 float |
| target index | `0x7C4DEE82` | 3 floats |
| normal morph delta | `0xCB6F3A6A` | 3 floats |
| colour | `0xCB7206A1` | |
| colour delta | `0xEB720693` | |
| binormal | `0x9BB38AFB` | |
| bump normal | `0x89D92BA0` | 3 floats |
| bump normal delta | `0x69D92B93` | |
| morph vertex delta | `0x5CF2CFE1` | 3 floats |
| morph vertex map | `0xDCF2CFDC` | dword |

Object GMDCs often start with empty placeholder elements (vertex, normal, four UV sets, deltas, targets) before the real ones.

### Links

A vertex stream: the elements one group draws from.

| Field | Type | Notes |
|---|---|---|
| elements | index list | Indices into the element list |
| size | i32 | Vertex count of the stream |
| active | i32 | Usually the number of elements |
| aliases | 3 × index list | Optional remaps for the first three elements |

Vertex `i` of the stream takes element `elements[n]` at index `aliases[n][i]` when `n < 3` and that alias list is not empty, else at index `i` (SimPE). Aliases let positions, normals and UVs have different counts. UC: 90 of 3,641 links in a 3,000-GMDC sample have aliases.

### Groups

One triangle list with one material.

| Field | Type | Notes |
|---|---|---|
| primitive | u32 | 2 = triangle list; the only value in UC data |
| link | i32 | Index into the link list |
| name | string | The subset name, matched to a SHPE part |
| faces | index list | Indices into the link's vertices, three per triangle |
| opacity | u32 | Not in version 3 |
| joints | index list | Not in version 1. The group's bone palette: bone assignment bytes index this list, which indexes the GMDC joints |

**Opacity** is not a shadow flag. It is `0xFFFFFFFF` on ordinary surfaces and a small value on translucent ones (UC): ground and wall shadows use 0, 3, 5, 7, 9, `0x15` and `0x1D`; glass uses 1, 3, `0xD` and `0x1B`; glows and bulbs 7, 9, `0xB` and `0x1F`. Perhaps bit 0 marks alpha blending and the higher bits a sort layer (Inferred). Identify shadow groups by name (`groundshadow`, `*wallshadow`) or by their material.

### Model

| Field | Type | Notes |
|---|---|---|
| transform count | i32 | |
| transforms | | `count` × `{f32 × 4 quaternion x, y, z, w; f32 × 3 translation}`, one per joint (SimPE: the joint's inverse bind transform). UC: 23 GMDCs have a count different from their joint count |
| blend count | i32 | |
| blend names | | `count` × `{string group, string channel}`, e.g. `('chairlivingindents', 'slot_0_indent')`; the first is often empty. Morph target `k` presumably uses pair `k` (Inferred) |
| bounding hull | [hull](#hulls) | Whole-model hull |

### Hulls

| Field | Type | Notes |
|---|---|---|
| vertex count | i32 | When ≤ 0, nothing else follows |
| index count | i32 | |
| vertices | f32 × 3 × `vertex count` | |
| indices | `index count` values | i16 or i32 by GMDC version |

The bounding hull and the per-joint hulls are collision and bounds meshes, not rendered. A joint's transform and name come from the CRES transform node whose `joint` field equals the joint's index (SimPE).

### Coordinates

GMDC space is Z-up, one unit per tile, with the origin at the centre of the lead tile at floor level; multi-tile objects extend along +X (UC, from bounds: the 1×2 loveseat spans x −0.42 to 1.41). UVs use the Direct3D convention, v growing downward. Stored vertices are the rest pose; morph deltas are zero at rest.

## TXMT (cMaterialDefinition)

A material: a shader type, string properties and the textures it uses. One block, `cMaterialDefinition` with ID `0x49596978`. Survey (UC and Downloads): 62,608 in the install and 5,199 in Downloads parse to their last byte and write back the same; all have one block and no bytes after it, and all but 298 install copies use the extended link form, with no links.

| Field | Type | Notes |
|---|---|---|
| version | u32 | 11 in all but 307 install copies: 8 (269), 9 (25), 10 (13) |
| cSGResource | | Name, ID and body ([above](#common-embedded-blocks)): the material's name, `chairdiningloftfork_seat_tan_txmt`, version 2 |
| description | string | In Maxis materials, the name without `_txmt` |
| type | string | The shader, such as `StandardMaterial` |
| property count | u32 | |
| properties | | `count` × `{string name, string value}`: every value is text, `stdMatDiffCoef` = `0.8,0.8,0.8` |
| texture count | u32 | Version 9 and later (SimPE); none of the 269 version 8 copies has bytes after its properties |
| textures | string[] | Texture names |

Plumb's reader stops at the end of the data after any field from the description on, so a material that ends early still reads and writes back; none in the surveyed corpus does.

## Object to mesh

The chain from an object definition to its meshes (UC: newest `objects.package`, 4,819 OBJD groups):

1. **Model name.** `STR#` instance `0x85` in the OBJD's group, English entry 1, e.g. `loveseatQuaint` ([objd.md](objd.md)). 2,878 groups have one.
2. **CRES** = key of `<model>_cres` ([names to keys](resource-types.md#scenegraph-names-to-keys)). 2,844 of 2,878 found as stored. The engine trims blanks from both ends of the name before using it (confirmed in game), so `' accessoryCoin'` and `'foodFruitBowl '` resolve. It then appends `_cres` unless the name already ends with it. `noModel` means the object has no model (RE). `sgres_NameToKey` itself does not trim. The remaining misses are the placeholder `null` and `counterDiner`.
3. **SHPEs** = the CRES header links, chosen per shape-ref node by its shape index. 1,963 models have one SHPE, 541 have two, the largest 38.
4. **GMND** = key of each SHPE item's name: 4,342 of 4,342 found.
5. **GMDC** = the GMND's header link: 4,342 of 4,342.
6. **Materials.** For each GMDC group, the SHPE part with the same subset name gives the TXMT: key of `<material>_txmt`. 11,354 of 11,401 found; the misses are mostly bounding-box and window-diagonal materials. GMND `tsMaterialsMeshName` names further models whose materials apply. Compare subset names case-insensitively.
7. **Textures.** TXMT properties name the TXTRs ([txtr.md](txtr.md)).

Material overrides (MMAT) and recolours change step 6; they are covered with the object preview design in [r5-previews.md](../research/r5-previews.md).

For a static preview: take the `lod` 0 SHPE items, as the game does at default settings, compose each shape-ref node's transform chain, draw every group whose material is not a shadow, and ignore joints, morphs and hulls. The daemon serves this chain as binary glTF: [model-api.md](../model-api.md).

## Open questions

- How objects without LOD 90 data appear in a lot's neighbourhood imposter.
- What the opacity bits mean in the renderer.
- The cShapeRefNode, cResourceNode and SHPE part fields marked unknown.
