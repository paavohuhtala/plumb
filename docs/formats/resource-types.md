# Resource types, groups and instance conventions

Reference table of every resource type SimPE knows, plus the conventions for group and instance IDs that matter when resolving references between coding resources.

Sources: SimPE's type registry `external/SimPE/fullsimpe/__Data/tgi.xml` (145 entries, loaded by `SimPe Helper/TGILoader.cs`), the constants in `SimPe Helper/MetaData.cs`, the semi-global list `__Data/semiglobals.xml`, the hash functions in `SimPe Helper/Hashes.cs`, the local-group handling in `SimPe Scenegraph/FileIndex.cs` and `GroupCacheWrapper.cs`, and PJSE's scope logic in `pjse/pjseCoderPlugin/SimPe BHAV/ExtendedWrapper.cs`. Spot checks against the Ultimate Collection `objects.package` files are marked **UC**.

Type IDs are written as the 32-bit little-endian value in the index. Most coding types are four ASCII characters read big-endian (e.g. `0x42484156` = "BHAV"), so the bytes on disk appear reversed (`56 41 48 42`).

## Coding-relevant types (what `plumb-resources` must parse)

| Type | Short | Name | Spec | Starts with 64-byte filename |
|---|---|---|---|---|
| `0x42484156` | BHAV | Behaviour function (SimAntics tree) | [bhav.md](bhav.md) | yes |
| `0x42434F4E` | BCON | Behaviour constants | [small-resources.md](small-resources.md#bcon) | yes |
| `0x54544142` | TTAB | Tree table: pie-menu interactions | [ttab.md](ttab.md) | yes |
| `0x54544173` | TTAs | Tree table strings (pie-menu text) | [str.md](str.md) | yes |
| `0x53545223` | STR# | String table | [str.md](str.md) | yes |
| `0x43545353` | CTSS | Catalog strings (catalog name/description) | [str.md](str.md) | yes |
| `0x4F424A44` | OBJD | Object definition | [objd.md](objd.md) | yes |
| `0x4F424A66` | OBJf | Object functions (event-hook table) | [small-resources.md](small-resources.md#objf) | yes |
| `0x474C4F42` | GLOB | Semi-global link | [small-resources.md](small-resources.md#glob) | yes |
| `0x54505250` | TPRP | Param/local labels for a BHAV ("Edith Simantics Behaviour Labels") | [small-resources.md](small-resources.md#tprp) | yes |
| `0x5452434E` | TRCN | Constant labels for a BCON ("Behaviour Constant Labels") | [small-resources.md](small-resources.md#trcn) | yes |
| `0xEBFEE342` | VERS | Version information (CPF property set) | [small-resources.md](small-resources.md#vers) | no |
| `0x9012468B` | OLUA | Object Lua (`objLua`) | [objlua.md](objlua.md) | no |
| `0x9012468A` | GLUA | Global object Lua (`globalObjLua`) | [objlua.md](objlua.md) | no |
| `0xE86B1EEF` | DIR / CLST | Compression directory ("Directory of Compressed Files") | [dbpf.md](dbpf.md) | no |

Related types the code touches but that the toolchain probably only passes through:

| Type | Short | Name | Notes |
|---|---|---|---|
| `0x54524545` | TREE | Edith flowchart trees | Editor layout of BHAV graphs from Maxis' Edith tool. SimPE has no wrapper. Not seen in UC `objects.package` files (spot check). |
| `0x534C4F54` | SLOT | Slot file | Routing/container slots. OBJD field 0x14 "slots id" names its instance. Wrapper: `SimPe Scenegraph/SlotWrapper.cs` (filename, id, version, unknown, count, items). |
| `0x4E524546` | NREF | Name reference | SimPE treats it as raw bytes (`SimPe FileHandler/NrefWrapper.cs`). |
| `0x46434E53` | FCNS | Function | "Simulator globals"-style tuning; no SimPE wrapper. |
| `0x4F626A4D` | OBJM | Object material? | Unknown. |
| `0x6F626A74`, `0xFA1C39F7` | OBJT | Object | Two unrelated IDs share the short name. |
| `0x61754C1B` | SLUA | SimPE Object Lua | SimPE's own pre-Nightlife container ("\x1BLua" as the type ID). Obsolete; never produced by the game. |
| `0x504F5349` | POSI | Stack script | Unknown. |
| `0x54415454` | TATT | TATT | Unknown; has an embedded filename. |
| `0x53505232` | SPR2 | Sprites | Sims 1 heritage. |
| `0x50414C54` | PALT | Palette | Sims 1 heritage. |
| `0x44475250` | DGRP | Layered image (draw group) | Sims 1 heritage. |

## Full SimPE type list

`emb` = SimPE expects a 64-byte embedded filename at offset 0 (`<embeddedfilename/>` in `tgi.xml`). `ext` = SimPE's "extension" flag (RCOL-style, extension-aware editing). SimPE's `TGILoader` checks for an element named `know` while the XML uses `known`, so the "known" flag in `tgi.xml` is never actually applied; it is omitted here.

| Type | Short | Name | Flags |
|---|---|---|---|
| `0x00000000` | UI | UI data ([ui-script.md](ui-script.md)) | ext |
| `0x0A284D0B` | WGRA | Wall graph | |
| `0x0B9EB87E` | TRKS | Track settings | |
| `0x0BF999E7` | LTXT | Lot description | |
| `0x0C1FE246` | XMOL | Mesh overlay XML | ext |
| `0x0C560F39` | BINX | Binary index | |
| `0x0C7E9A76` | JPG | JPEG image | ext |
| `0x0C900FDB` | — | unknown | |
| `0x0C93E3DE` | XFMD | Face modifier XML | ext |
| `0x104F6A6E` | BNFO | Business info | |
| `0x1C4A276C` | TXTR | Texture image (RCOL) | ext |
| `0x2026960B` | MP3 | MP3 or XA sound | ext |
| `0x25232B11` | SCEN | Scene node | ext |
| `0x2A51171B` | 3ARY | 3D array | |
| `0x2C1FD8A1` | XTOL | Texture overlay XML | ext |
| `0x2C30E040` | THUB | Fence arch thumbnail | ext |
| `0x2C310F46` | POPS | Popups | |
| `0x2C43CBD4` | THUB | Foundation or pool thumbnail | ext |
| `0x2C488BCA` | THUB | Dormer thumbnail | ext |
| `0x2CB230B8` | XFNC | Fence XML | ext |
| `0x3053CF74` | SCOR | Sim scores | |
| `0x42434F4E` | BCON | Behaviour constant | emb |
| `0x42484156` | BHAV | Behaviour function | emb |
| `0x424D505F` | BMP | Bitmap image | ext, emb |
| `0x43415453` | CATS | Catalog string | |
| `0x43545353` | CTSS | Catalog description | |
| `0x44475250` | DGRP | Layered image | |
| `0x46414345` | FACE | Face properties | |
| `0x46414D49` | FAMI | Family information | |
| `0x46414D68` | FAMH | Family unknown | |
| `0x46434E53` | FCNS | Function | |
| `0x46574156` | FWAV | Audio reference | emb |
| `0x474C4F42` | GLOB | Global data (semi-global link) | emb |
| `0x484F5553` | HOUS | House descriptor | |
| `0x49596978` | TXMT | Material definition (RCOL) | ext |
| `0x49FF7D76` | WRLD | World database | |
| `0x4B58975B` | LTTX | Lot texture | |
| `0x4C158081` | XSTN | Skin tone XML | ext |
| `0x4C697E5A` | MMAT | Material override | |
| `0x4D51F042` | CINE | Cinematic scene | ext |
| `0x4D533EDD` | JPG | JPEG image | ext |
| `0x4DCADB7E` | XFLR | Floor XML | ext |
| `0x4E474248` | NGBH | Neighbourhood / memory | |
| `0x4E524546` | NREF | Name reference | emb |
| `0x4E6D6150` | NMAP | Name map | |
| `0x4F424A44` | OBJD | Object data | emb |
| `0x4F424A66` | OBJf | Object functions | emb |
| `0x4F626A4D` | OBJM | Object material? | |
| `0x4F6FD33D` | INIT | Inventory item | |
| `0x504F5349` | POSI | Stack script | |
| `0x50414C54` | PALT | Image colour palette (v1) | |
| `0x50455253` | — | unknown | |
| `0x50544250` | PTBP | Package text | |
| `0x5452434E` | TRCN | Behaviour constant labels | emb |
| `0x53494D49` | SIMI | Sim information | |
| `0x534C4F54` | SLOT | Slot file | emb |
| `0x53505232` | SPR2 | Sprites | emb |
| `0x53545223` | STR# | Text lists | emb |
| `0x54415454` | TATT | TATT | emb |
| `0x54505250` | TPRP | Edith SimAntics behaviour labels | emb |
| `0x54524545` | TREE | Edith flowchart trees | emb |
| `0x54535053` | GROP | Groups cache (`Groups.cache`) | |
| `0x54544142` | TTAB | Pie menu functions | emb |
| `0x54544173` | TTAs | Pie menu strings | emb |
| `0x584D544F` | XMTO | Material object? | |
| `0x584F424A` | XOBJ | Object XML | ext |
| `0x61754C1B` | SLUA | SimPE object Lua (obsolete SimPE format) | emb |
| `0x6A97042F` | LGHT | Environment cube light | ext |
| `0x6B943B43` | LOTG | Lot terrain geometry | |
| `0x6C4F359D` | COLL | Collection | |
| `0x6C589723` | LOTD | Lot definition | |
| `0x6C93B566` | XFNU | Face neural XML | ext |
| `0x6D619378` | XNGB | Neighbourhood object XML | ext |
| `0x6D814AFE` | WNTT | Wants tree item | ext |
| `0x6F626A74` | OBJT | Object | |
| `0x7181C501` | PUNK | Pet unknown | |
| `0x7B1ACFCD` | — | unknown | |
| `0x7BA3838C` | GMND | Geometric node (RCOL) | ext |
| `0x856DDBAC` | IMG | JPG/TGA/PNG image | ext |
| `0x8A84D7B0` | WLAY | Wall layer | |
| `0x8B0C79D6` | — | unknown | |
| `0x8C1580B5` | XHTN | Hair tone XML | ext |
| `0x8C311262` | THUB | Floor thumbnail | ext |
| `0x8C31125E` | THUB | Wall thumbnail | ext |
| `0x8C3CE95A` | JPG | JPEG image | ext |
| `0x8C870743` | FAMT | Family ties | |
| `0x8C93BF6C` | XFRG | Face region XML | ext |
| `0x8C93E35C` | XFCH | Face arch XML | ext |
| `0x8CC0A14B` | SDBA | unknown | |
| `0x8DB5E4C2` | FXSD | FX sound | |
| `0x9012468A` | GLUA | Global object Lua | |
| `0x9012468B` | OLUA | Object Lua | |
| `0xA2E3D533` | KEYD | Accelerator key definitions | |
| `0xAACE2EFB` | SDSC | Sim description | |
| `0xAB4BA572` | FPST | Fence post layer | |
| `0xAB9406AA` | — | unknown | |
| `0xABCB5DA4` | NHTG | Neighbourhood terrain geometry | |
| `0xABD0DC63` | NHTR | Neighbourhood terrain | |
| `0xAC06A66F` | LGHT | Linear fog light | ext |
| `0xAC06A676` | LGHT | Draw state light | ext |
| `0xAC2950C1` | THUB | Thumbnail | ext |
| `0xAC4F8687` | GMDC | Geometric data container (RCOL) | ext |
| `0xAC506764` | 3IDR | 3D ID referencing file | |
| `0xAC598EAC` | AGED | Age data | |
| `0xAC8A7A2E` | IDNO | ID number | |
| `0xACA8EA06` | XROF | Roof XML | ext |
| `0xACE46235` | RTEX | Road texture | |
| `0xADEE8D84` | NLO | Light override | ext |
| `0xB21BE28B` | WTHR | Weather info | |
| `0xBA353CE1` | TSSG | TSSG system | |
| `0xBC66BAEC` | — | unknown | |
| `0xC9C81B9B` | LGHT | Ambient light (RCOL); SimPE's `MetaData.cs` and `tgi.xml` call it directional, but every resource of this type holds a `cAmbientLight` block (**UC**) | ext |
| `0xC9C81BA3` | LGHT | Directional light (RCOL); every resource holds a `cDirectionalLight` block (**UC**) | ext |
| `0xC9C81BA9` | LGHT | Point light (RCOL) | ext |
| `0xC9C81BAD` | LGHT | Spot light (RCOL) | ext |
| `0xCAC4FC40` | SMAP | String map | |
| `0xCB4387A1` | VERT | Vertex | |
| `0xCC2A6A34` | SCID | Sim creation index | |
| `0xCC30CDF8` | THUB | Fence thumbnail | ext |
| `0xCC364C2A` | SREL | Sim relations | |
| `0xCC44B5EC` | THUB | Modular stair thumbnail | ext |
| `0xCC489E46` | THUB | Roof thumbnail | ext |
| `0xCC48C51F` | THUB | Chimney thumbnail | ext |
| `0xCCA8E925` | XOBJ | Object XML | ext |
| `0xCCCEF852` | LxNR | Facial structure | |
| `0xCD7FE87A` | MATSHAD | Maxis material shader | ext |
| `0xCD8B6498` | — | unknown | |
| `0xCD95548E` | SWAF | Sim wants and fears | |
| `0xCDB467B8` | CREG | Content registry | |
| `0xD1954460` | PBOP | Pet body options | |
| `0xE519C933` | CRES | Resource node (RCOL) | ext |
| `0xE86B1EEF` | CLST | Directory of compressed files (DIR) | ext |
| `0xEA5118B0` | FX | Effects list | ext |
| `0xEBCF3E27` | GZPS | Property set | |
| `0xEBFEE33F` | SDNA | Sim DNA | |
| `0xEBFEE342` | VERS | Version information | |
| `0xEBFEE345` | AUDT | Audio test | |
| `0xEC3126C4` | THUB | Terrain thumbnail | ext |
| `0xEC44BDDC` | — | unknown | |
| `0xED534136` | LIFO | Large image file (RCOL) | ext |
| `0xED7D7B4D` | XWNT | Wants XML | ext |
| `0xFA1C39F7` | OBJT | Object | |
| `0xFB00791E` | ANIM | Animation resource (RCOL) | ext |
| `0xFC6EB1F7` | SHPE | Shape (RCOL) | ext |
| `0xFFFFFFFF` | ---- | User defined (placeholder) | |

Other SimPE lists worth knowing:

- **RCOL types** (`MetaData.RcolList`): GMDC, TXTR, LIFO, TXMT, ANIM, GMND, SHPE, CRES, and the four LGHT types `0xC9C81B9B/A3/A9/AD`.
- **Compression candidates** (`MetaData.CompressionCandidates`): the RCOL list plus STR#, BINX `0x0C560F39` and 3IDR `0xAC506764`. This is the set SimPE compresses by default when saving. Maxis also compresses the coding resources (the UC spot check found compressed BCON, TTAB, STR#, OBJD, OBJf and GLOB), so this list says nothing about what the game requires.

## The DIR (compression directory), `0xE86B1EEF`

One per package, listing every compressed resource and its uncompressed size. Its group and instance are `0xE86B1EEF` / `0x286B1F03` in the UC packages checked (SimPE's `SimPe Clst/ClstWrapper.cs` only cares about the type). Record layout, the short/long variants and the irregularities seen in the wild are in [dbpf.md](dbpf.md). Writers must regenerate it from the actual set of compressed resources.

## Group IDs

| Group | Meaning | Source |
|---|---|---|
| `0xFFFFFFFF` | **Local group**: "this package's own group". The loader substitutes a per-package group at load time (see below). Used by custom content and by every resource in PJSE's test package. | `MetaData.LOCAL_GROUP` |
| `0x7FD46CD0` | **Global group**: home of global BHAVs (instances `0x0000–0x0FFF`), global BCONs, TPRPs and TRCNs, and the global STR# fallbacks. Equals `GroupHash("Global")`. | PJSE `pjse.Group.Global`; hash verified |
| `0x7FE59FD0` | Maxis "behavior" strings in `objects.package`: the STR# tables SimPE and PJSE read for primitive names (`0x8B`), data owners (`0x84`), motives (`0x86`), OBJD field labels (`0xCC`), OBJf hook names (`0xF5`) and so on. Equals `GroupHash("Behavior")`. | `SimPe Name Provider/OpcodeProvider.cs` |
| `0x7Fxxxxxx` | Object and semi-global groups in Maxis packages. A semi-global's group is `GroupHash(semi-global name)`, e.g. `PersonGlobals` = `0x7F01EC29`. All 163 entries of `semiglobals.xml` match this hash. | `Hashes.GroupHash` |
| `0x1C050000` | SimPE's "custom group" for new custom content (`MetaData.CUSTOM_GROUP`; `Hashes.FileGroupHash` now always returns it). | `MetaData.cs` |
| `0x1C0532FA` | SimPE's "global group" for scenegraph resources (`MetaData.GLOBAL_GROUP`). Not the SimAntics global group. | `MetaData.cs` |
| `0xFEEDF00D` | PJSE's private "parsing" group in `GlobalStrings.package`: its own label tables, not game data. | `pjse.Group.Parsing` |

### Group hash

`GroupHash(name) = CRC24(lowercase(trim(name))) | 0x7F000000`, where CRC24 is the OpenPGP CRC-24 (polynomial `0x864CFB`, initial value `0xB704CE`, no reflection, no final XOR) over the name's bytes. `InstanceHash(name)` is the same CRC24 OR'ed with `0xFF000000`. `SubTypeHash(name)` (used for the "resource"/high-instance field) is the CRC-32/MPEG-2 of the lowercased name (polynomial `0x04C11DB7`, initial value `0xFFFFFFFF`, no reflection, no final XOR; **verified** in the executable's `sgres_NameToKey`). Verified: `GroupHash("Global") = 0x7FD46CD0`, `GroupHash("Behavior") = 0x7FE59FD0`, and every semi-global in `semiglobals.xml`.

### Scenegraph names to keys

Scenegraph resources (CRES, SHPE, GMND, GMDC, TXMT, TXTR, LIFO, ANIM and the rest) refer to each other by cSGResource name. The game turns a name into a key with one function (`sgres_NameToKey`, **verified**):

- **Group.** A name without `!` is in group `0x1C0532FA`. Otherwise the part before the first `!` selects the group: empty (`!name`) means `0x1C0532FA`; `#…` or `##…` is a number (`#0x7F123456!name`); `*` means the group of a context name the caller passes (a package's local group); any other text is a group name, hashed with `GroupHash`. The rest of the name, after the `!`, gives the instance.
- **Instance and resource.** `InstanceHash(rest)` and `SubTypeHash(rest)` of the lower-cased name; both 0 when the rest is empty.
- **Type.** From the suffix: `_scen` `0x25232B11`, `_cres` `0xE519C933`, `_shpe` `0xFC6EB1F7`, `_view` `0xBCA76DDC`, `_gmnd` `0x7BA3838C`, `_gmdc` `0xAC4F8687`, `_txmt` `0x49596978`, `_txtr` `0x1C4A276C`, `_anim` `0xFB00791E`, `_ansc` `0x499743E5`, `_lifo` `0xED534136`; `_lght` and anything else give 0, for callers that know the type.
- **Exceptions.** A fixed table of 14 names keeps only the low 24 bits of the instance (no `0xFF`), presumably to avoid key collisions: `paintinghorizontallandscape_canvasback_txmt`, `afhairmeg_black_txmt`, `afhairmeg_blond_txmt`, `ambodysuperchef_japanblack_reflected_txmt`, `afhairhatfirefighter_kinky_red_txmt`, `amhairpgskater_black_alpha3_txmt`, `wall-wallpaperwcoffer-bump_txtr`, `wall-wallpaperwcoffer-bump0_lifo`, `wall-wallpaperwcoffer-bump1_lifo`, `aftophalter-dots0_lifo`, `aftophalter-dots1_lifo`, `a-teach-see_anim`, `o2a-counter-sandwich2tray-door-counter-animation_anim` and `o-accessorytoolswrench-maintain-stop-lhand_anim`. The install's data agrees: of 49,263 LIFOs, the 4 without the `0xFF` high byte are exactly the four LIFOs in this list.

### How a package's local group is derived

The game gives every package's `0xFFFFFFFF` and `0xFFFFFFFE` resources a per-session group `0x6F000000 | n`, one per lower-cased file name without the last extension, so packages with the same file name share it ([r3-resource-loading.md](../research/r3-resource-loading.md#local-group-0xffffffff-and-groupscache)). That includes `objects.package`, `SCObjects` and `*.bundle.package` files.

`Groups.cache` in the user data folder records the assignment: a DBPF holding one resource of type `0x54535053` (group 1, instance 1), version 5, with per package a length-prefixed path (placeholders like `%userdatadir%` and `%gamedatadir1%`), a kind word, the local group, a count and that many group IDs (the groups the package's keys use after the local-group mapping, plus the local group). SimPE (`FileIndex.GetLocalGroup` → `GroupCache.GetItem`) reads local groups from it. The game reassigns the numbers each session by file name, so they aren't stable.

Consequences for the toolchain:

- Key local-group resources (`0xFFFFFFFF` and `0xFFFFFFFE`) by the lower-cased file stem, for every package: key URIs write the group as `local:<stem>` (`local:foo.bundle` for `foo.bundle.package`). Two packages with the same file name conflict on all their local resources, even in different folders.
- Maxis object packages use real `0x7F…` groups, not `0xFFFFFFFF`.

## Instance conventions

### Scope by instance range (BHAV, BCON, TPRP, TRCN)

These four types are resolved by instance range. For BHAV calls the game resolves the range relative to the **running object**, the object definition whose tree table the thread uses ([r3-vm-runtime.md](../research/r3-vm-runtime.md#finding-the-callee)):

| Instance | Scope | Group searched |
|---|---|---|
| `0x0100–0x0FFF` | Global | `0x7FD46CD0` |
| `0x1000–0x1FFF` | Private | The object definition's own group |
| `0x2000–0x2710` | Semi-global | The group named by the first GLOB in the object definition's group (`GroupHash(GLOB name)`); none if there is no GLOB |
| above `0x2710` | — | Nothing: a call raises error 17 |

PJSE (`ExtendedWrapper.Context` and `ResourceByInstance`) resolves relative to the resource that refers to the ID instead: private means the referring resource's own group, the semi-global range is open-ended, and without a GLOB it falls back to the object's own group. That agrees with the game for an object's own trees and differs in two cases: a private ID in a semi-global (or global) tree, which the game resolves in the running object's group (Maxis semi-globals do this), and objects without a GLOB. Static analysis therefore has to resolve such calls once per object that can run the tree.

The same ranges apply to BHAV IDs in TTAB guard/action fields and in OBJf entries, and to BCON references in instructions (for BCONs, the game's rule is not checked yet).

TPRP shares the instance of the BHAV it labels and TRCN shares the instance of the BCON it labels, both in the same group (PJSE's `SiblingResource`).

### Other instance conventions

- **TTAB / TTAs**: a pair sharing group and instance; the instance is OBJD field `0x07` "Interaction Table ID". A TTAB item's string index selects the string in the TTAs with the same instance. UC instances are small numbers (`0x1`, `0x2`, `0x80`–`0x86`).
- **CTSS**: instance is OBJD field `0x29` "catalog strings id", group is the OBJD's group. String 0 is the catalog name, string 1 the description (SimPE's community-pack code also reads string 2 as a tag).
- **OBJD**: in the base-game `objects.package`, 3,287 of 3,314 OBJDs have instances in `0x4000–0x4FFF` (starting at `0x41A7`, one per tile/variant), the rest `0x80`/`0x81`. Groups hold one OBJD (1,183 groups) up to dozens (multi-tile objects).
- **OBJf**: same group and instance as its OBJD.
- **GLOB**: one per group in the packs checked, at instance 1 (40,063 UC copies) or `0x80` (1,112, in two other layouts; see [small-resources.md](small-resources.md#glob)).
- **STR# in object groups**: PJSE's `GS.GlobalStr` lists the well-known instances: `0x81–0x9E` animation and model name lists per age/species (`0x81` adult anims, `0x82` child, `0x83` social, `0x84` locomotion, `0x85` 3D object name, `0x86` object anims, `0x87` mesh group, `0x88` material name, `0x89` toddler, `0x8A` teen, `0x8B` elder, `0x8C` cat, `0x8D` dog, `0x8E` light source, `0x8F` effect, `0x90` bones, `0x91` baby, `0x92` reach, `0x93` career levels, `0x94` sound info, `0x95` balloon icon textures, `0x96` UI effect, `0x97` cinematic camera, `0x98` "cannot place" messages, `0x99–0x9E` pet ages), `0xC8/0xC9` male/female body, `0x100` attribute labels, `0x102` relationship labels, `0x118` array names, `0x12D` dialog strings, `0x12E` make-action strings, `0x12F` named-tree names (for Run Tree By Name), **`0x130` Lua scripts** (primitive 0x7E source; but in some UC groups `0x130` is a Maxis table named "Suit primitive strings"), `0x131` pip messages, `0x132` debug strings, `0x133` Lua properties, `0x190–0x199` object anims per age/species, `0x226–0x233` happiness curves, `0x28A–0x297` interaction curves, `0x2B2` snap failure, `0x2B3` route failure, `0x2BC` environment score curve, `0x3039` hair overrides, `0x4132` sound.
- **Behaviour strings** in group `0x7FE59FD0`: instance numbers listed in [str.md](str.md#behaviour-string-tables).
- **objLua / globalObjLua**: see [objlua.md](objlua.md#keys-and-naming).
