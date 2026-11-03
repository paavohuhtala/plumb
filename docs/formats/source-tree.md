# Source trees

A package as a folder of text and raw files, grouped by meaning. `ts2 unpack <package> -o <dir>` writes one; `ts2 build <dir> -o <package>` turns it back into a package. Implementation: `crates/ts2-cli/src/source.rs`.

## Example

`SimBlender.package` from Downloads, an object with one override of a semi-global tree:

```
simblender/
├── package.toml
├── objects/
│   └── twojeffs-sim-blender/
│       ├── group.toml                   # group = 0xFFFFFFFF  # the package's own group
│       ├── bhav/
│       │   ├── 1000 function-init.sasm
│       │   ├── 1001 function-main.sasm
│       │   └── …
│       └── raw/
│           ├── OBJD-000041A7.bin
│           ├── STR#-0000012E.bin
│           ├── TTAB-00000081.bin
│           └── …
└── other/
    └── 7f1d0f49/
        ├── group.toml                   # group = 0x7F1D0F49
        └── bhav/1002 ….sasm
```

## `package.toml`

```toml
index = "long"    # DBPF index format: "short" or "long" (keys with a resource word)
names = "game"    # names in .sasm resolve against the tree and the game's objects.package
```

`names = "package"` (`ts2 unpack --no-game-names`) resolves names against the tree's own resources only, so the tree builds without a game install. With `"game"`, `ts2 build` reads the newest pack's `objects.package` from the configured install, so calls to global and semi-global trees, their constants and objects referred to by GUID can be written by name.

## Group folders

Every group of the package is one folder holding a `group.toml` with its group ID. The folder name is derived from the group's role:

| Folder | Group |
|---|---|
| `objects/<name>/` | holds at least one OBJD; named after the lowest-instance OBJD's filename |
| `semiglobals/<name>/` | the target of a GLOB in the package or the game, named after it |
| `global/` | `0x7FD46CD0`, the global trees |
| `other/<group>/` | anything else, named by the group in hex (`local` for `0xFFFFFFFF`) |

Names become lowercase ASCII with other characters replaced by `-`, at most 48 characters. A second group with the same folder name gets `-<group>` appended. `ts2 build` reads the group from `group.toml` only, so folders can be renamed and moved freely.

Inside a group folder:

- `bhav/<instance> <name>.sasm`: one BHAV in [`.sasm`](sasm.md). The instance and name in the file name are informational; the `bhav` header inside the file decides. A file may hold several `bhav` blocks.
- `raw/<TYPE>-<INSTANCE>[-<RESOURCE>].bin`: any other resource, decompressed. `TYPE` is the FourCC when it is letters, digits, `#` and `_` only, otherwise 8 hex digits (also used when two FourCCs differ only in case). `INSTANCE` and `RESOURCE` are 8 hex digits; the resource word appears only when it is non-zero. Text forms for the coding resources will replace raw files type by type.

Files and folders whose names start with `.` are ignored. Any other file in a group folder is an error, as is a key that two files define.

## Unpack

- A BHAV whose `.sasm` does not assemble back to its exact bytes is kept as `raw/BHAV-….bin` and reported. No BHAV in the corpus needs this.
- The compression directory (DIR) is not unpacked; `ts2 build` generates it.
- A package that holds the same key twice is refused (6 in the corpus, none of them with BHAVs).

## Build

Every resource is built from its file, and the package is written with entries in key order. A resource is RefPack-compressed when that makes it smaller, except for the types no Maxis package stores compressed (NREF and a few unnamed types). Entry order, compression and the DBPF header therefore follow the writer, not the original package; the resources' contents are identical.

`ts2 survey unpack` checks this over the corpus: it unpacks every package with BHAVs in memory, builds the resources again and compares them with the original's decompressed contents. `--all` includes the packages without BHAVs.
