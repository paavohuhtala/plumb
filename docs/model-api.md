# Model API: an object's static model as glTF

The daemon resolves an object to its meshes and materials through the effective view and serves them as binary glTF, for the 3D viewer in PlumbEd and for Blender. What the game does with the resources is in [r5-previews.md](research/r5-previews.md#from-object-to-resources); the formats are in [scenegraph.md](formats/scenegraph.md) and [txtr.md](formats/txtr.md). The resolver is `crates/plumb-server/src/model.rs`, the glTF writer `glb.rs`.

## `GET /api/model`

| Argument | Meaning |
|---|---|
| `key` | An OBJD key URI (`plumb:OBJD/7F7EDDE7/41DA`), or a CRES key for a bare model |
| `model` | The entry of the object's model names (`STR#` 0x85) to draw, 1 by default. Ignored for a CRES |
| `colour` | A colour option: the `family` of a swatch from `GET /api/colours` |
| `lod` | The level of detail, 0 by default |

The answer is `model/gltf-binary`, with an `ETag` of the glTF's content hash and `Cache-Control: private, no-cache`; a request with a matching `If-None-Match` gets 304. Built models are kept until the index next changes. A bad key, an unknown colour family or a CRES key with a colour is 400, a model that can't be resolved is 404 with the reason. The same arguments are the MCP tool and `plumb resource model` (with `-o file.glb` to write the glTF), which answer with the text summary of the shapes, subsets, materials and textures (`plumb-api`'s `ModelInfo` with `--json`).

## Space

- Nodes are in game space: right-handed, Z up, 1 unit = 1 tile, the origin at the centre of the lead tile at floor level. The glTF carries no axis conversion; the client puts a rotation of −90° about X on its root, which maps game (x, y, z) to (x, z, −y), keeps handedness and triangle winding. An object's front faces +Y in game space, so −Z in three.js after that rotation.
- The node tree is the CRES tree, one glTF node per transform, shape-ref, light-ref and viewer-ref node, with the node's translation and rotation as stored (glTF composes translation · rotation, **inferred**: 87 nodes of 33 Buy mode objects rotate, 69 of them also translate). A shape-ref node carries the mesh of the shapes it places, so a drawer's vertices sit in its own node. Nodes that are joints have `extras.plumb.joint`. Stored vertices are the rest pose; there are no skins or morph targets.
- UVs are Direct3D style, `v` growing downward: do not flip them (`texture.flipY = false`).
- Triangles are written as stored. They wind counterclockwise seen from the side their vertex normals point to: 99.67% of 2.5 million triangles of the Buy mode objects, 4 of 8,823 groups mostly clockwise, 693 groups mixed (one-sided scraps). So `stdMatCullMode cullClockwise`, the default, is `FrontSide`, and `none` is `DoubleSide`.

## Meshes and materials

One glTF mesh per shape-ref node, one primitive per GMDC group (subset) with `POSITION`, `NORMAL` when stored, `TEXCOORD_0` and `TEXCOORD_1` when stored. Groups that share a vertex stream share its accessors. The SHPE item drawn is the one for `lod`, as the game picks it. Each primitive has its own material, `materials[i].extras.plumb`:

| Field | Meaning |
|---|---|
| `subset` | The group's name; `group` is its index in the GMDC |
| `materialName` | The TXMT's name without `_txmt`, after any colour swap |
| `txmt` | `{ key, type, name, properties }`: the TXMT's key, its shader family (`StandardMaterial`, `Null`, ...) and its properties by their original names with string values. The MATSHAD defaults are not merged in |
| `order` | `stdMatLayer · 18 + stdMatAddLayer + 17 if blended`, higher draws later; with `group`, ties draw in group order |
| `opacity` | The group's opacity word (`0xFFFFFFFF` ordinary, small on translucent parts) |
| `shadow`, `shadowKind` | A drop shadow, by its group name or a `…shadow…_alpha` material name. Kinds: `ground` (`groundshadow`), `wall` (`wallshadow`), `directional` (`north/south/east/westwallshadow`), `other` |
| `hidden` | A `Null` material: nothing draws it |
| `helper` | A group that is no surface of the object, or null: `null` (a Null material), `bounds` (a mirror's reflection volume, whose `mirrorboundingboxmaterial` is no TXMT: 48 of the Buy mode objects have one) or `unresolved` (no SHPE part names the group, or its TXMT is not in the install: 19 groups). Drawn untextured they are an opaque white box or sheet, so a viewer hides them by default |
| `defaultVisible` | Whether the game shows it without a wall along its edge: not a `helper`, not `directional` |
| `recoloured` | A colour option replaced the material |
| `cull` | `stdMatCullMode`, `cullClockwise` when the TXMT has none |
| `textures` | By TXMT property (`stdMatBaseTextureName`, `stdMatNormalMapTextureName`, `stdMatSpecMaskTextureName`, `stdMatCutoutTextureName`, `stdMatEnvCubeTextureName`, ...), only those that are named and loaded |

The standard `pbrMetallicRoughness`, `alphaMode` (BLEND for a blended TXMT, MASK for alpha test) and `doubleSided` are hints for viewers that don't know the game's shader. `asset.extras.plumb` holds `model`, `cres`, `key`, `guid`, `models` (the model names), `modelIndex`, `lod`, `colour`, `borrowed`, `recolourable`, `thumbnailCamera` and the space and UV conventions above. Bounds are left to the client.

`thumbnailCamera` is the camera of a model that names one for its thumbnail with a `thumbnailExtension` in its CRES (645 of the 1,789 Buy mode models): `{ cres, node, translation, rotation, fov }` from the viewer-ref node of the CRES it names. It is in the model's own space and looks along the rotation of +Y; `fov` is the vertical field of view in radians (about 0.696, 39.9°), null where the node gives no plausible one. The game frames the thumbnail with it instead of the default camera (r5-previews.md, Thumbnails). Without it a client frames the model's bounds with the default camera. Checked against the seed thumbnails: of 76 such models in a sample, the silhouette extent matches within 1.3% for 3 in 4, and with the default camera only 1 in 2 are within 10%.

Textures are URLs, not embedded, since a browser can send the session token only with `fetch`:

- A texture entry is `{ key, name, width, height, format, url, ktx?, normalMap? }`. `url` is `/api/image?key=<TXTR key>&v=<hash>` and answers a decoded PNG: RGBA, `v` down as stored, the largest mip level (`mip=N` for another). `ktx` is the same with `&fmt=ktx` for DXT textures: a KTX 1 container of every stored level, in the S3TC RGBA internal formats (DXT1 keeps its 1-bit alpha). The content type (`image/png`, `image/ktx`) tells which came back.
- `stdMatNormalMapTextureName` names a height map; its `url` has `&normal=true` and answers an RGB tangent-space normal map built with the TXTR's bump scale (the slope along U and along V, `v` down; the construction follows Direct3D's and is **inferred**).
- A cube map (`*-envcube`) has `faces`, six URLs (`&face=0..5`: +X, −X, +Y, −Y, +Z, −Z), and `ktxFaces` for DXT.
- `/api/image` has an `ETag` and `Cache-Control: private, no-cache` as well; the `v` in the URL is the TXTR's content hash, so it changes with the texture.

## Colour options

`colour` takes a swatch's `family`. The family's MMATs replace the materials of the subsets they name (case-insensitively); of a subset's state variants (`materialStateFlags` bit 0 lit, bit 1 dirty) the plain one with flags 0 is used. A master subset's slaves (`tsDesignModeSlaveSubsets`) take the master's material with `_<master>_` in its name replaced by `_<slave>_`. An object that borrows another model's materials (`tsMaterialsMeshName`: the loveseat borrows `sofaQuaint2`'s fabrics) also gets the MMATs of the borrowed models, in `/api/colours` as well.

## Failures

`plumb survey model` resolves every Buy mode object of the Ultimate Collection, builds one colour option of each object that has any, and measures the meshes. Of 1,791 objects 1,789 resolve (126 MiB of glTF, 5 s), 1,684 with colour options all build one. The two that don't:

- Fat City Counters: its model name `counterDiner` has no CRES in the install.
- Porcelain Oval Mirror: its GMND is the CEP replacement in Downloads (`_EnableColorOptionsGMND.package`), whose GMDC link into a local group matches no loaded package.

The meshes: 4,022 of 8,844 groups are drop shadows, 126 `Null`, 67 have no loaded material (48 mirror `bounds` volumes, 19 `unresolved`), 7 of 9,288 named textures are not loaded. Every object keeps a group to draw once the helpers and shadows are set aside. Shader families: StandardMaterial 8,408, Null 126, VertexAlpha 114, SimpleMirrorReflection 48, WaterAnimatingTextures 46, the deprecated `Phong*`, `Diffuse*` and others fewer.
