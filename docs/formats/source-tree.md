# Source trees

A package as a folder of text and raw files, grouped by meaning. `plumb unpack <package> -o <dir>` writes one; `plumb build <dir> -o <package>` turns it back into a package. A project's source pool has this layout, and a project with several packages builds each from the pool ([multi-package-design.md](../multi-package-design.md)). Implementation: the `plumb-source` crate (`crates/plumb-source`).

## Example

`SimBlender.package` from Downloads, an object with one override of a semi-global tree:

```
simblender/
├── mod.toml
├── objects/
│   └── twojeffs-sim-blender/
│       ├── group.toml                   # group = 0xFFFFFFFF  # the package's own group
│       ├── bhav/
│       │   ├── 1000 function-init.sasm
│       │   ├── 1001 function-main.sasm
│       │   └── …
│       ├── bcon/1007 gender-preference-hood-setup-defaults.toml
│       ├── objd/41A7 twojeffs-sim-blender.toml
│       ├── objf/41A7.toml
│       ├── ttab/0081 sim-blender-interactions.toml
│       ├── str/
│       │   ├── 012D dialog-prim-string-set.toml
│       │   └── …
│       ├── ttas/0081 pie-menu-strings.toml
│       ├── ctss/07D0.toml
│       └── tprp/1058 memory-potty-training.toml
└── other/
    └── 7f1d0f49/
        ├── group.toml                   # group = 0x7F1D0F49
        └── bhav/1002 ….sasm
```

## Build options

Unpack writes a `mod.toml` ([editor-design.md](../editor-design.md#projects)) whose `[build]` table holds the build options. A package can override any of them in its `[[package]]` table.

```toml
[build]
index = "long"    # DBPF index format: "short" or "long" (keys with a resource word)
names = "game"    # names in .sasm resolve against the tree and the game's objects.package
```

`names = "package"` (`plumb unpack --no-game-names`) resolves names against the tree's own resources only, so the tree builds without a game install. With `"game"`, `plumb build` reads the newest pack's `objects.package` from the configured install, so calls to global and semi-global trees, their constants and objects referred to by GUID can be written by name.

`omit_unchanged = "game"`, written by `plumb extract`, leaves out of the package every resource whose bytes equal the game's `objects.package` copy under the same key, so an override replaces only what was edited. The comparison is always against the game, never against installed mods, so a tree can't come to depend on another mod by accident. Without the key every resource is built.

## Group folders

Every group of the package is one folder holding a `group.toml` with its group ID and, if the group has one, its GLOB: the semi-global library its objects call ([small-resources.md](small-resources.md#glob)). A folder that clones or overrides a game object also names it there ([below](#inheritance)).

```toml
group = 0x7F03B3AF  # Lamp - Table - Art Nouveau
semiglobal = "LampGlobals"
```

`semiglobal` is the library's name when the GLOB has the usual layout (instance 1, filename `semi global file`, the name as a length byte and characters, 40,483 of 43,032 in the game). The other two Maxis layouts are a table: `{ name = "DoorGlobals", instance = 0x80, filename = "Semi-global file", padding = 244 }` for the name followed by `0xA3` filler, and `{ name = "CurtainGlobals", instance = 0x80, filename = "", layout = "c-string" }` for a NUL-terminated name; `trailing` (hex) holds bytes after a C-string name. A group with more than one GLOB, or one in no known layout, keeps them raw.

The folder name is derived from the group's role:

| Folder | Group |
|---|---|
| `objects/<name>/` | holds at least one OBJD; named after the lowest-instance OBJD's filename |
| `semiglobals/<name>/` | the target of a GLOB in the package or the game, named after it |
| `global/` | `0x7FD46CD0`, the global trees |
| `other/<group>/` | anything else, named by the group in hex (`local` for `0xFFFFFFFF`) |

Names become lowercase ASCII with other characters replaced by `-`, at most 48 characters, and a name Windows reserves for a device (`con`, `nul`, `com1` and so on) gets `_` appended. A second group with the same folder name gets `-<group>` appended, and `-<group>-2`, `-<group>-3` and so on while that is taken too. Unpacking fails rather than write two files to one path. `plumb build` reads the group from `group.toml` only, so folders can be renamed and moved freely.

Inside a group folder:

- `bhav/<instance> <name>.sasm`: one BHAV in [`.sasm`](sasm.md). The instance and name in the file name are informational; the `bhav` header inside the file decides. A file may hold several `bhav` blocks. A new tree can leave out its instance, which build then allocates and records in `<file>.meta` ([below](#allocated-instances)).
- `bhav/<instance> <name>.sima`: the same in [Sima](../sima-reference.md), functions in place of `bhav` blocks ([below](#trees-as-sima)). A tree has one source, its `.sasm` or its `.sima`; two files building the same tree is a problem.
- `objd/<instance> <name>.toml`: object definitions with their name references ([below](#object-definitions)).
- `objf/<instance> <name>.toml`: function tables ([below](#function-tables)).
- `tprp/<instance> <name>.toml`: a tree's parameter and local labels ([below](#tree-labels)), named after the tree when the TPRP has no name of its own.
- `slot/<instance> <name>.toml`: slots ([below](#slots)).
- `fwav/<instance> <sound>.toml`: sound references, `sound = "lamp_turnon_click"` and any `trailing` bytes (hex), named after the sound.
- `ttab/<instance> <name>.toml`: interaction tables ([below](#interaction-tables)).
- `bcon/<instance> <name>.toml`: constant tables with their TRCN labels ([below](#constant-tables)).
- `str/`, `ttas/`, `ctss/<instance> <name>.toml`: string tables ([below](#string-tables)).
- `mmat/<instance> <name>.toml` or `.xml`: material overrides, the object's colour options ([below](#material-overrides)).
- `txmt/<key> <name>.toml`: materials ([below](#materials)).
- `lighting/<key>.txt`: lighting scripts ([below](#lighting-scripts)).
- `<key>` is the instance (4 hex digits up to `FFFF`, otherwise 8), then `-` and the resource word in 8 hex digits when that is non-zero.
- In every TOML form the `instance` key inside the file decides which resource it is; the file name is informational.
- `raw/<TYPE>-<INSTANCE>[-<RESOURCE>].bin`: any other resource, decompressed. `TYPE` is the FourCC when it is letters, digits, `#` and `_` only, otherwise 8 hex digits (also used when two FourCCs differ only in case). `INSTANCE` and `RESOURCE` are 8 hex digits; the resource word appears only when it is non-zero. Text forms for the coding resources will replace raw files type by type.

Files and folders whose names start with `.` are ignored.

## Object definitions

An OBJD ([objd.md](objd.md)) is its 108 data fields by name, in field order:

```toml
instance = 0x41A7
name = "Twojeffs - Sim Blender"
version = 0x8C
type = "normal"
guid = 0x00006F3B
interaction_table_id = 0x81
price = 10
catalog_strings_id = 0x7D0
original_guid = 0xECC4FD04
```

- Field names are [objd.md](objd.md#all-fields)'s labels in snake case; fields without a known use are `unused_NN` by field number. A field that is zero is left out, except `version`, `type` and `guid`.
- The 32-bit fields stored as two words (`guid`, `diagonal_selector_guid`, `grid_aligned_selector_guid`, `proxy_guid`, `job_object_guid`, `original_guid`, `default_graphic`, `unused_5c`) are one hex number each.
- `type` is a name (`normal`, `person`, `door`, `window`, `stairs`, `vehicle`, `outfit`, `memory`, `template`, `tiles`, …) or a number. IDs and flag words are written in hex, counts and prices in decimal, ratings and a few other fields signed; build accepts any 16-bit spelling for any field.
- The name stored after the fields normally repeats the filename and is left out; `stored_name` gives a different one and `has_stored_name = false` marks the copies without one. `trailing` holds any bytes after it (hex).
- `name_reference` is the object's NREF, the plain name stored under the OBJD's own key (`lamp_table_ArtNouveau`). Every NREF in the corpus has one.

## Function tables

An OBJf ([small-resources.md](small-resources.md#objf)) names the trees the game runs for an object's events, by event:

```toml
instance = 0x41A7
init = 0x1000  # Function - Init
main = 0x2007  # Function - Main
clean = { action = 0x2015, guard = 0x2016 }  # Interaction - Dispose; guard: Interaction - Dispose - TEST
utility_state_change = 0x201A  # Function - Utility Change
```

- Event names are Maxis' (STR# `0xF5`) in snake case, `init` (0) to `on_click` (`0x3A`); later events are `event_N`. A hook is the action tree's instance, or a table with `action` and `guard` when it has a guard. Unpack writes the trees' names as comments. Build also accepts a [tree name](#allocated-instances) for any instance.
- `events` is the number of event slots the table stores, when that is more than the last hook needs: Maxis tables end at the last event their pack knew, so most carry empty slots after the last hook.
- `magic` (when not `OBJf`), `unknown` (the two words before it, when not zero) and `trailing` (hex) cover the odd copies, e.g. the 232 all-zero ones.

## Slots

A SLOT ([small-resources.md](small-resources.md#slot)) is its version and one `[[slot]]` table per item:

```toml
instance = 0x0080
version = 0x44

[[slot]]  # 0
type = "routing"
standing = 1
flags = ["north", "north_east", "east", "south_east", "south", "south_west", "west", "north_west"]
min_proximity = 0.5625
max_proximity = 0.5625
optimal_proximity = 0.5625
unknown_1 = 0x0
resolution = 9
unknown_2 = -1
unknown_3 = 1
```

- `type` is `container`, `location`, `routing`, `target` or a number. `offset` is `[x, y, z]`. `flags` names the routing flag bits (`bit_N` for the unnamed ones); `facing` is `anywhere`, `towards_object`, `away_from_object` or a number.
- A field is left out when it has the value nearly every TS2 slot has: offset 0, `standing`, `sitting`, `ground`, `flags`, `max_size`, `height` and `unknown_2` 0, `snap_target` and `unknown_3` −1, the proximities and `resolution` 1.0, `unknown_1` `0x20000`, `gradient` 0.1875, `facing` `towards_object`.
- TS2 stores some fields as floats in one copy and integers in another (`resolution = 1.0` and `resolution = 9` above). A value is written as a TOML float when its bits are one and as an integer otherwise, and build stores whichever it reads, so the text always says what the bytes hold.
- The version decides which fields exist; giving a field an older version doesn't have is an error. Versions below `0x40` use the Sims 1 header order unless `legacy_header = false` says otherwise.

## Tree labels

A TPRP ([small-resources.md](small-resources.md#tprp)) holds the labels of the parameters and locals of the BHAV with the same instance:

```toml
instance = 0x1058
name = "Memory - Potty Training"
version = 0x4E
params = ["Toddler Obj Id", "Adult Obj Id"]
locals = ["Local 0", "Local 1", "Local 2", "Local 3"]
```

- The `.sasm` of the tree spells these as identifiers (`args toddler_obj_id, adult_obj_id`, [sasm.md](sasm.md#names)), the way it spells a BCON's TRCN labels; renaming a label renames the identifier, so the code using it must follow.
- `version` is the version of the editor that saved the TPRP, written always since it varies (`0x3F`–`0x56`). A label that isn't UTF-8 is `{ hex = "…" }`.
- The rest is written only when it differs from what nearly every TPRP has: `param_data` (one number per parameter, normally all 1), `trailer` (normally `[5, 0]`), `zero`, `reserved` and `trailing` (hex). A TPRP in the legacy layout (24 PJSE label copies, none in the game or Downloads) stays raw.

## Interaction tables

A TTAB ([ttab.md](ttab.md)) is its header keys and one `[[interaction]]` table per pie-menu entry, in order:

```toml
instance = 0x0081
name = "Sim Blender Interactions"
format = 0x54
table_name = "Arch Interactions"

[[interaction]]  # 1: Temperature.../Normalize (MA)
action = 0x102E  # Interaction - Temperature - Normalize
guard = 0x102D  # Interaction - Temperature - Normalize - Test
string = 36
flags = ["visitor", "run_immediately", "children", "two_way", "adults", "toddlers", "elders", "teens"]
attenuation = "moderate"
autonomy = 100
facial_anim_type = 2
mem_iterative_mult = 0.5
icon_table_index = 1
human.adult = { fun = { min = 45, delta = 25, type = 35 }, social = { min = 10, delta = 20 } }
human.child = {}
animal.animal_0 = { count = 16, scratch_chew = [{}, { min = 20, delta = 50, type = 35 }] }
```

- Header: `format` (the TTAB layout version, required), `legacy`, `table_name` (the trailer; `table_name_length = "u8"` for the one-byte length prefix of formats `0x46`–`0x4B`), `unknown` when non-zero, `trailing` (hex).
- `action` and `guard` are BHAV instances, or [tree names](#allocated-instances); `guard` is left out when 0 (none). `string` indexes the TTAs strings. The comments, menu text and tree names, are written by unpack and ignored by build.
- `flags` and `flags2` are lists of bit names ([ttab.md](ttab.md#flags)). Formats `0x44`–`0x51` store bits 4 and 6 inverted, so there they are `not_children` and `not_adults`; elsewhere `children` and `adults`. Bits without a name are `bit_N`.
- `attenuation` is `custom`, `none`, `low`, `moderate` or `high`; `attenuation_value`, `autonomy`, `join` (left out when none), `ui_display_type`, `facial_anim_type`, `mem_iterative_mult`, `icon_guid` and `icon_table_index` are left out when zero. Build rejects fields the format doesn't have.
- Motive advertisements: one line per group. Formats below `0x54` have `motives.<group>` (one group `all` below `0x44`; `adult`, `child`, `toddler`, `teen`, `elder`, `cat`, `dog`, plus `group_7`–`group_10` in `0x53`). Later formats have `human.<group>` (`adult` … `elder`, then `group_N`) and `animal.animal_N`. A group names its non-zero entries by motive (`shopping`, `scratch_chew`, `mood`, `mood_memory`, `energy`, `comfort`, `hunger`, `hygiene`, `bladder`, `sleep_state`, `environment`, `social`, `fun`, others `motive_N`), each `{ min, delta, type }` with zeros left out; animal groups give a list of entries per motive. `count` is written when the group declares more entries than its last non-zero one needs.
- `legacy = true` marks a table in the game's legacy layout without the magic ([ttab.md](ttab.md#overall-layout)), such as Maxis' 68 empty controller tables; its `format` is 8 or more.

## Constant tables

A BCON ([small-resources.md](small-resources.md#bcon)) and the TRCN with the same group and instance, which labels its values, share one file:

```toml
instance = 0x1004
name = "SG - Tuning - Play"
labels = { version = 0x4E }
values = [
    { value = 25, label = "W-0-A-Good" },             # 0
    { value = -12, label = "W-S-A-Bad", max = 0 },    # 1
    35,                                               # 2
]
```

- `values` lists the constants in order; the `# N` comments are the entry numbers BHAVs read. An entry is a number (−32768…32767), or a table with `value` and the TRCN label of that entry. Entries past the last value carry only a label, entries past the last label only a value.
- Label fields: `label` (or `label_hex`), and only where they differ from what the editors write by default: `description`, `used` (1), `id` (entry number + 1), `default` (0), `min` (0), `max` (100). `.sasm` writes constants by the identifier derived from the label.
- `flag = true` sets bit 15 of the count word (meaning unknown, set in about a third of Maxis BCONs); `trailing` holds bytes after the values (hex).
- `labels` holds the TRCN's own fields: `version`, `name` / `name_tail`, `zero` when non-zero, `trailing`. A file without `labels` and without labels builds no TRCN; labels without `labels` build a version `0x4E` TRCN. Version `0x53` and below store no descriptions, later versions only one-byte defaults.
- A TRCN in the legacy layout ([small-resources.md](small-resources.md#trcn)), or one without a BCON, stays raw. The game's own packages have no TRCNs; they come from mods and PJSE label packages.

## String tables

STR#, TTAs and CTSS ([str.md](str.md)) share one TOML form:

```toml
instance = 0x012D
name = "Dialog prim string set"

en-us = [
    "Change First Name of Which Sim?",                       # 0
    { value = "Eat", description = "a comment" },           # 1
    """
$Object is pregnant.

The father is $fullnamelocal:1.""",                          # 2
]
sv = [
    { value = "Gå hit", encoding = "windows-1252" },         # 0
]
```

- One array per language, keyed by language code: `en-us` (1), `en-gb`, `fr`, `de`, `it`, `es`, `nl`, `da`, `sv`, `no`, `fi`, `he`, `ru`, `pt`, `ja` (15), `pl`, `zh-hans`, `zh-hant`, `th`, `ko` (20), `hi`, `ar`, `bg`, `uk` (25), `cs`, `el`, `hu`, `is`, `ro` (30), `pt-br` (35); other IDs as `lang-N`. The position in the array is the string index the game uses; the `# N` comments are written by unpack and ignored by build.
- A string is a TOML string, or a table with `value`, `description` (a comment in most tables, Lua source in Lua tables), `encoding` and the hex fallbacks `value_hex` / `description_hex`. Text with line breaks is written as a multi-line string; every other control character is escaped, so a CRLF line-ending conversion of the file doesn't change the strings.
- Strings are UTF-8. A string in a legacy code page ([str.md](str.md#text-encoding)) is decoded with its language's code page (`windows-1252` for Western languages, `shift_jis` for Japanese, …) and `encoding` names it; bytes no code page reproduces exactly are written as hex.
- **`all`:** the list most languages share is written once as `all`, and only the languages that differ from it get their own arrays. It is often not US English: the other languages commonly share a stale or placeholder list while US English has the real one. `languages` lists the languages the table has, when that isn't IDs 1–44 (every standard language, most tables' set); a language with its own array is included either way. This halves the corpus' STR# text.
- **English only:** in a group with an OBJD, the tables that name models, animations, effects and other resources (STR# `0x81`–`0x9E` except career levels `0x93` and messages `0x98`, and `0x190`–`0x199`) are unpacked with their US English strings only, since the game reads nothing else ([str.md](str.md#english-only-tables)), and build writes them that way. This is the one place a tree doesn't reproduce a resource: `plumb survey unpack` and `omit_unchanged` compare these tables by their US English strings.
- Tables whose entries are not grouped by ascending language (a few hundred Maxis tables) use one `entries` array in stored order, each entry with a `language` key.
- Table keys: `name` (or `name_hex`) and `name_tail` (bytes after the name's NUL) for the 64-byte filename; `format` when not the usual language-coded one: `value-comment`, `plain` or `pascal`; `trailing` for padding after the last entry (hex). Build rejects strings a format can't store (other languages, descriptions, NUL bytes, more than 255 Pascal strings).
- Format `0xFFF6` (141 Maxis "Suit primitive strings" tables) has no TOML form and stays raw. Any other file in a group folder is an error, as is a key that two files define.

## Material overrides

A binary MMAT ([small-resources.md](small-resources.md#mmat)) is its properties in stored order, named after its `name` property:

```toml
instance = 0x2E1A4DE8

[properties]
creator = "00000000-0000-0000-0000-000000000000"
defaultMaterial = false
family = "1fd4ecb6-8394-4d5d-a7b3-9a4c6614d242"
flags = 0
materialStateFlags = 0
modelName = "lightingtableartnouveau_cres"
name = "lightingtableartnouveau_glassshade_pink_unlit"
objectGUID = 0xB8945590
objectStateIndex = 4
subsetName = "glassshade"
type = "modelMaterial"
```

- The order of the keys is the order of the properties. Maxis MMATs use one of two: the one above (alphabetical) or `flags`, `name`, `creator`, `type`, `objectGUID`, … .
- A string is a TOML string, a bool a boolean, a float a float. A plain integer is a uint32, except `objectStateIndex`, which is an int32; a value of the other type is written `{ i32 = … }` or `{ u32 = … }`. The rest have typed tables too: `{ hex = "…" }` for a string that isn't UTF-8, `{ bool = N }` for a bool byte other than 0 or 1, `{ f32_bits = … }` for a float TOML can't hold exactly, `{ type = …, bytes = "…" }` for an unknown type code. `version` (when not 2) and `trailing` are top-level keys.
- An XML MMAT (271 in the game, 770 in Downloads) is the XML verbatim in `mmat/<instance>.xml`. XML can't carry the instance, so for these the 8-digit hex at the start of the file name decides.
- An MMAT with a non-zero resource word stays raw.

## Materials

A TXMT ([scenegraph.md](scenegraph.md#txmt-cmaterialdefinition)) is named after its material name without any `##0x…!` group prefix and the `_txmt` suffix, as in `txmt/FF003B4A-A755F04D chairdiningloftfork-seat-tan.toml`:

```toml
instance = 0xFF003B4A
resource = 0xA755F04D
name = "chairdiningloftfork_seat_tan_txmt"
description = "chairdiningloftfork_seat_tan"
type = "StandardMaterial"
textures = ["chairdiningloft-seat-tan"]

[properties]
reflectivity = "0.2"
stdMatAlphaBlendMode = "none"
stdMatBaseTextureEnabled = "true"
stdMatBaseTextureName = "chairdiningloft-seat-tan"
stdMatDiffCoef = "0.8,0.8,0.8"
stdMatSpecPower = "15"
```

- `resource` is the resource word, left out when it is 0. The keys inside the file decide; the file name is informational.
- Properties are in stored order; a value that isn't UTF-8 is `{ hex = "…" }`, as are textures. `name_hex`, `description_hex` and `type_hex` hold names that aren't UTF-8.
- A material that ends early leaves out the fields it lacks, from the last: `textures`, then `[properties]`, `type` and `description`.
- Container fields every Maxis material shares are written only when they differ: `version` (11), `extended_links = false`, `links` (each `[group, instance, resource, type]`, or three words without the resource), `block_type` and `block_id` (`0x49596978`), `resource_class` (`cSGResource`), `resource_id` (0), `resource_version` (2) and `trailing` (hex).

## Lighting scripts

A lighting script ([small-resources.md](small-resources.md#lighting-scripts)) is its text in `lighting/<key>.txt` with LF line endings; build writes CRLF, whichever line endings the file has, so git's line-ending conversion can't change the resource. A script that isn't UTF-8 or has line endings other than CRLF stays raw (none in the game or the surveyed Downloads).

## Allocated instances

A new tree can leave out its instance, `bhav "Interaction - Wave" { … }`, and `plumb build` gives it the lowest one free in its group's range: `0x1000`–`0x1FFF` in an object's group (one with an OBJD), `0x2000`–`0x2710` in a semi-global's (one a GLOB names). Free means no tree of the source tree has it and, when the build reads the game, no tree of the same group in the game's `objects.package`. Global trees always need their instance, since every object and mod shares that range.

Build records the instance in a sidecar next to the file, `bhav/wave.sasm.meta`, and reads it back on later builds, so the tree keeps its instance:

```toml
# Instances plumb build allocated for this file's trees. Keep this file next to it.
[bhav]
"Interaction - Wave" = 0x1007
```

- Entries are by tree name. A renamed tree keeps its instance when it is the file's only tree without an entry and exactly one entry names no tree in the file; otherwise it gets a new one. Entries for trees no longer in the file are dropped, and a sidecar left empty is deleted.
- Move or copy the sidecar with its file. Two files claiming the same instance, such as a file copied with its sidecar, fail the build; deleting the entry from one sidecar gives that tree a new instance.
- Writing the instance in the `bhav` header pins it, for example to keep the numbering of a released mod.
- Nothing else needs the number. Calls name the tree (`call private "Interaction - Wave" …`), and TTAB `action` and `guard` and OBJf hooks accept the name of a tree in the same group in place of an instance. Unpack always writes instances.
- Saved lots refer to running trees by instance ([r3-save-stacks.md](../research/r3-save-stacks.md)), so an instance shouldn't change once a build has been played with. The sidecar is what keeps it stable.

## Trees as Sima

A tree can be Sima instead of `.sasm`. `plumb unpack --sima` writes `.sima` for each tree that builds back from it to an equivalent tree, and `plumb convert <dir> [<path>…]` turns a tree's `.sasm` files into `.sima` the same way: all of them, or those at or under the paths. The other trees stay `.sasm`, listed with why. A `.sasm` file holding several trees stays as it is.

- **Equivalent, not identical.** A `.sima` tree builds through the compiler, which writes format `0x8009` at the newest node versions, lays the nodes out itself, shares identical nodes and leaves out unreachable ones. The built tree does what the original does, but its bytes differ, so `.sasm` stays the byte-exact form and the one unpack writes by default. Equivalent means what `plumb survey decompile` gates on: the same primitives and calls along the same paths, with the same values flowing. Nodes where a thread can stop keep their indices through anchors (`@n17`), so a lot saved with a Sim inside the tree loads into the built one.
- **Names.** A file's functions resolve names as its first tree does: a private tree with its object's semi-global and the globals, a semi-global tree with its library and the globals. So a file's trees share a scope. Calls name trees, as in `.sasm`.
- **Instances.** `#[bhav(0x1002)]` gives a tree its instance. A function without one is allocated like a `.sasm` tree and recorded in `<file>.meta`. Converting deletes the `.sasm` file's sidecar, since the `.sima` file writes the instance.
- **Results.** A call binds its callee's results: `let x = f();`. A `.sima` tree's results are the ones its `#[results]` and signature declare. A tree that declares none, and every `.sasm` tree, returns the temps its callers read, so the build compiles the `.sima` trees, works out the results over every BHAV of the tree and compiles again until they settle. Until its callers show them, a tree returns as many results as its calls bind, in temps 0, 1, … Unpack and convert decide by building, so a tree whose conversion would change another's results stays `.sasm`.
- **Declarations.** Trees decompile with the package's semi-globals as types, and without library declarations or annotations.
- **Comments.** Converting keeps the comments written in a `.sasm` file, beside the notes its disassembly writes: those before the `bhav` line above the function, those after the last node above its `}`, and the rest above the statement that shows their node. A node that no statement shows passes its comments on along its true, then false successors to the first one that does; an unreachable node, which Sima leaves out, to the nearest node before it.

`plumb fmt <dir> [<path>…]` formats a tree's `.sima` files, or those at or under the paths, in the printer's canonical form, with the names and types the build reads them with. It keeps every comment ([sima-reference.md](../sima-reference.md#lexical-structure)) and refuses a file whose formatted text would read differently. `--check` lists the files that aren't formatted instead and fails if there are any. A file formats wherever it parses, whatever problems the tree has once its other files are read.

## Unpack

- A BHAV whose `.sasm` does not assemble back to its exact bytes is kept as `raw/BHAV-….bin` and reported. No BHAV in the corpus needs this.
- The compression directory (DIR) is not unpacked; `plumb build` generates it.
- A package that holds the same key twice is refused (6 in the corpus, none of them with BHAVs).

## Build

Every resource is built from its file, and the package is written with entries in key order. A resource is RefPack-compressed when that makes it smaller, except for the types no Maxis package stores compressed (NREF and a few unnamed types). Entry order, compression and the DBPF header therefore follow the writer, not the original package; the resources' contents are identical, except the [English-only name tables](#string-tables).

A tree with problems builds nothing: `plumb build` lists every problem with its file and, where it has one, line and column: the `.sasm` token, the TOML key or value. Trees are allocated and assembled only when every `group.toml` and `.sasm` header reads, so one broken file doesn't also turn every call to its trees into a problem.

`plumb check <dir>` builds a tree without writing the package and lists its problems the same way. It also warns about guards that may yield, reaching a yielding primitive through the tree's own trees: the game runs a guard at once, so a yield there raises error 1105. Calls into the game's trees count as not yielding, since whether one yields can turn on its arguments.

`plumb survey unpack` checks this over the corpus, and counts the raw files left by type: it unpacks every package with BHAVs in memory, builds the resources again and compares them with the original's decompressed contents. `--all` includes the packages without BHAVs. `--sima` unpacks [trees as Sima](#trees-as-sima) and checks those for equivalence instead, counting how many are also the same bytes: every one of the corpus's 554,235 trees builds back from Sima to an equivalent tree, and 25,966 of them to the same bytes.

## Editing values

`plumb set <file> <key> <value>` sets one value in a TOML file of a tree, and `--remove` removes the key. The key is a path into the file (`price`, `interaction[2].flags`, `labels.version`), the value is TOML (`120`, `'"Lamp"'`, `'["adults", "teens"]'`). Only the value's text changes: comments, layout and line endings stay, an integer written in hex stays hex, and a missing key is added at the end of its table. The edit is refused if the file would no longer read as its form; interaction and function tables, which can name trees, are checked by `plumb build`.

## Variables and overlays

In a project with several packages ([multi-package-design.md](../multi-package-design.md)):

- Any value a TOML form takes can be `{ var = "name" }`, a variable from `mod.toml`'s `[vars]` or the package's `vars`. Build substitutes it per package and checks it against the field's range. Unpack never writes one.
- `variants/<package id>/<pool path>` is that package's own copy of a pool file, in the same form. Its `.meta` sidecar records the hash of the pool file it was copied from.

## Inheritance

A group folder can inherit from an object in the game: its `group.toml` names the base's lead GUID in an `[inherit]` table, and every resource of the base's group the folder has no file for comes from the base. The design is [object-cloning.md](../object-cloning.md).

```toml
group = 0xFFFFFFFF  # the package's own group
semiglobal = "TelevisionGlobals"

[inherit]
object = 0x3738A2E9  # Television - Floor - Moderate
recolors = "all"
exclude = ["OBJD/41AB", "MMAT/2E1A4DE8"]
```

- `object` is the lead GUID of an object in the game's `objects.package`. The object is its lead OBJD and, for a multi-tile object, the OBJDs of its group with the same multi-tile master ID.
- `group` in place of `object` names a game group no object does, a semi-global library or the global trees (`group = 0x7FD46CD0`). The folder must be in that group, so it is an [override](#inheritance) of it; `recolors` and `exclude` are errors with it. A group that has an object is overridden through the object's `object`, which `plumb fork` writes for it.
- `recolors` picks which of the base's colour options a clone gets: `all` (the default), `default` (those with `defaultMaterial` set) or `none`.
- `exclude` leaves inherited resources out, by `TYPE/INSTANCE`; an MMAT by its instance in the base's colour options.
- Building such a tree needs the game, whatever the manifest's `names`.

**Clones.** A folder in a group other than the base's is a clone. Its files are its own resources; the build copies each inherited resource into the folder's group under the same type, instance and resource word, byte for byte, before trees are allocated and assembled, so the folder's `.sasm` can name inherited trees and new trees get instances the inherited ones don't use. The inherited set is the base's group without the OBJDs, OBJfs and NREFs of the group's other objects. A file replaces the inherited resource with its key; a file with no inherited counterpart adds a resource. `omit_unchanged` doesn't apply to a clone's group, since nothing beneath it supplies the inherited resources.

- **Colour options.** Every MMAT of the game's colour options (each pack's `Res/Catalog` and, with CEP installed, `Res/Sims3D/*MMAT*.package`, a later pack's copy of a key replacing an earlier one's) whose `objectGUID` is a base tile's GUID is copied into the folder's group with the GUID of the clone's tile at the same instance. It keeps its instance, or takes the next free one on a clash; its `family` becomes a UUID derived from the clone's GUID and the old family, so every build gives the same one. Nothing else in it changes. Downloads are not read, so other creators' recolours are not inherited.
- **Checks.** A tile whose OBJD is inherited would carry the base's GUID, and a clone OBJD with a GUID the game uses would replace or hide that object: both fail the build, as does a base that isn't in the game.
- **Warnings.** A fork that builds what it inherits (name tables compared by their US English strings), unless every part is forked, a fork whose base has moved ([below](#fork-sidecars)), and a clone tree that names a base tile by GUID: such code still means the base, and is left for the author to retarget.

**Overrides.** A folder in the base's own group is an override: it keeps the base's identity, and the game supplies every inherited resource under the same keys. The build copies and re-keys nothing and leaves out any resource a file builds as the game has it, so the package carries only what differs. An extracted tree with `omit_unchanged` is the same override written out in full. With `group` the override is of a library or the global trees, and a tree of one folder with a single edited BHAV builds a package of that BHAV alone.

### Fork sidecars

A fork's `.meta` sidecar records the base copy it was made from, beside any `[bhav]` instances ([allocated instances](#allocated-instances)):

```toml
# The base copy plumb fork made this file from. Keep this file next to it.
[fork]
base = "7b469c1d0f6ae83c2a45b0d91e7f3342"
```

- `base` is the content hash (xxh3-128, 32 hex digits, the hash the indexes store) of the game's copy of the file's resource; for a file holding several (a BCON with its TRCN, an OBJD with its NREF) the hash of their hashes in key order. A re-keyed colour option records its source swatch's hash, so a new GUID is not a change.
- The build compares it with the base's copy now and warns when they differ: "the base's copy has changed since this was forked". `plumb resource lineage` lists the parts that moved. Identity forks (a clone's OBJDs and catalog strings) have sidecars too; a GLOB forked into `group.toml` has none.
- `plumb revert` deletes the sidecar with the file; `plumb convert` moves it to the `.sima` file.

## Extract and clone

The object workshop, the SimPE features for modifying and cloning objects, works on source trees. Behaviour, strings and colour options are covered; meshes and textures stay in the game's packages and are found by name. The commands below are clients of `plumb_source::workshop`, which computes the files and leaves writing them to its caller.

`plumb extract <query> -o <dir>` finds an object in the game's `objects.package` by OBJD filename or catalog name (an exact match wins; several partial matches are listed, unless they are objects of one group, and `--group` narrows the search to a group) and unpacks its group: OBJDs, private BHAVs, string tables, TTAB, BCONs, GLOB and the rest. `--semiglobal` also unpacks the semi-global group the GLOB names; building that overrides the semi-global for every object using it. The manifest gets `omit_unchanged = "game"`, so `plumb build` makes an override of only the edited resources, under the object's own keys.

`plumb clone <object> -o <dir> --name <name> [--description <text>] [--guid <hex>] [--recolors all|default|none] [--deep]` makes a source tree whose one folder, `objects/<name>/` in the package's own group `0xFFFFFFFF`, [inherits](#inheritance) from a game object. `<object>` is a query as `plumb extract` takes it (`--group` narrows it), `plumb:object/<guid>`, or a source tree holding one game object, whose resources that differ from the game's are forked into the clone.

- The clone forks its identity at creation: every tile's OBJD, the catalog strings they name, and the GLOB as `semiglobal` when `group.toml` can say it. Everything else is inherited. `--deep` forks every part, giving the same package with all of it in files.
- Every tile gets a new GUID, derived from the name and the tile's position (FNV-1a) and checked against every OBJD GUID in the game and in user content, so cloning again under the same name gives the same GUIDs. The GUIDs come from the game and user-content indexes; a package in Downloads that the index doesn't hold as it is now is read, and without an index all of Downloads is. A GUID held in user content by an object with the tile's own new filename counts as an earlier build of the same clone and is reused, so rebuilding an installed clone keeps the objects placed in saved lots. `--guid` sets the lead tile's.
- An OBJD fork points the selector, proxy and job-object GUIDs that name one of the base's tiles at the clone's, and a zero `original_guid` becomes the base tile's GUID. The lead tile's filename becomes the name; other tiles whose filename starts with the lead's get the new name as prefix. `name_reference` (the NREF) is the name with underscores. A fork of the catalog strings gets the name as string 0 and the description, if given, as string 1 in every language. Other forks are verbatim.

`plumb fork <folder> <resource>…` writes inherited resources of a folder into files of it, to edit them there: `TYPE/INSTANCE` (`TTAB/80`) or a tree's name; `--all` forks everything still inherited. A clone's OBJD and catalog string forks take its identity as above; in an override every fork is the game's copy. Resources folded into one file are forked together (a BCON with its TRCN, an OBJD with its NREF, a GLOB into `group.toml`). Every file gets a [sidecar](#fork-sidecars).

Given a tree's root, which may be new, `plumb fork <dir> BHAV/7FD46CD0/105` forks the game's resource by full key (`TYPE/GROUP/INSTANCE`): the key's group gets a folder that overrides it (named as `plumb unpack` names the group, inheriting from the lead object for an object's group and `group = …` for any other; the manifest is `names = "game"` with the game's index format), and the tree builds a package of what was edited.

`plumb clone`, `fork` and `revert` take `--dry-run`, which lists the files they would create, replace and delete, with the text of small plans and the diff of replaced files, and writes nothing. `plumb resource lineage <folder>` lists what a group folder inherits, forks and adds, with each fork's base and hashes and the parts whose base moved.

`plumb revert <file>…`, or `plumb revert --folder <folder> <resource>…`, deletes a fork's file and its sidecar, so the resource is inherited again; for a GLOB it removes `semiglobal` from `group.toml`. A clone's tile OBJD can't be reverted, nor a file that builds something not inherited. In a tree without `[inherit]` that overrides the game, such as an extracted one, it deletes files whose resources the game has, so the game's copies apply again.

`plumb survey clone` clones every object of the game's `objects.package` in memory, shallow and deep, builds each and checks the clone against its base ([object-cloning.md](../object-cloning.md#tests)). All 5,168 objects of the UC's newest `objects.package` clone with no mismatch; 1,085 of their trees name the base by GUID.
