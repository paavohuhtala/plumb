# R2: mods in the game folder

Which packages under the install folder are not Maxis's, how Plumb can tell, and how sure it can be. The findings come from a read-only survey of an Ultimate Collection install made with a community repack, plus that install's Downloads folder for comparison. **Verified** means measured on that install or read from the executable; **inferred** is a reading not yet checked on other installs.

## What ends up in the game folder

Four kinds of non-Maxis files turn up, and Plumb has to tell each apart from shipped data:

| Kind | Example | Effect on the game index |
|---|---|---|
| Added packages | CEP's `_EnableColorOptionsMMAT.package` in the base game's `Res/Sims3D`; `CEP-EXTRA_*.package` in `Res/Catalog`; a pie-menu text fix in `Res/UI` | new layers that the game loads like Maxis data |
| Replaced Maxis files | a patched `CAS!.package`, `EPText.package` or lot template with the Maxis name and path | the Maxis copy is gone; the file's resources are partly Maxis, partly the fix |
| Replaced premade neighbourhoods | cleaned hood templates under `Res/UserData/Neighborhoods` and `Res/NeighborhoodTemplate` | none for objects; templates are copied into the user's folder when a neighbourhood is created |
| Tools | Sims2RPC and its `.asi` plugins in `TSBin`, Graphics Rules Maker and the `.sgr` files it rewrites, language `.reg` files | not resources |

Repacks are a large part of how the game is installed now. The repack surveyed here (a community repack) installs CEP, Graphics Rules Maker, Sims2RPC and CroconawSims' Clean Hood Templates, applies a few file fixes, and moves store and bonus content out of the packs into Downloads. An optional cleanup step deletes about 2.4 GB of Maxis files. So a missing Maxis file says nothing about mods, and some Maxis content lives in Downloads.

## Signals and how reliable each is

### Manifests

No manifest of Maxis files exists in the install (**verified**):

- The repack's NSIS uninstaller only removes the pack folders, registry keys and shortcuts by name; it carries no file list.
- `TSData/Control/control0.dat`–`control4.dat` in every pack are a 128-byte hex token, the same in all five files (the executable opens them as `%scontrol%d.dat`); they are not a file list.
- Origin's installer data (`__Installer`) is absent from repack installs, and the Legacy Collection uses different files throughout.

A manifest therefore has to come from Plumb: per edition, the relative path, size and content hash of every shipped file. A file whose hash matches is Maxis with certainty. A Maxis path with another hash is a replaced Maxis file. A path not in the manifest is an addition. The Ultimate Collection's files are byte-identical across installs that come from the same Origin build, so one vetted install yields the manifest for all (**inferred**).

### Timestamps

In the surveyed install every shipped file outside the neighbourhood folders has the modification date 2015-01-15, the Ultimate Collection's build day, except the 2008 executable and two 2006 base-game bundles (`H05.bundle.package`, `Skins.package`) (**verified**). Everything else outside the neighbourhood folders is a mod or a tool:

- files the repack wrote carry its install date;
- zip-extracted mods keep their archive dates, which can be older than the game's (CEP extras from 2008–2009);
- the neighbourhood templates carry a spread of dates from 2004 to 2023, because the clean templates mix original files with re-saved ones.

So on a UC install, "not the build day" finds every added and replaced file outside the neighbourhoods. As evidence it is medium: copying the install with a tool that resets dates destroys it, a mod extracted with the build day's date would pass, and disc installs and the Legacy Collection have other dates. Plumb can generalise it as "outlier from the dominant date of its pack", which needs no per-edition table.

### Identical copies across packs

Many Maxis files ship identically in several packs; for example, every pack's `GlobalLots/CAS!.package` is the same 629,424-byte file. The surveyed install's Mansion & Garden copy is 638,372 bytes and adds one resource (type `B21BE28B`), which identifies it as a replaced file without any manifest (**verified**). This works only for files that have siblings.

### Names and locations

Maxis file names have no creator names, parentheses or leading `_`/`z`. Every added package in the surveyed install breaks that rule, and no Maxis package does: `CEP-EXTRA_…(byHavelock)`, `_EnableColorOptionsMMAT`, `LdDarcy_PieMenuTextStringsFix` (**verified** on this install). Replaced Maxis files keep their names, so names find additions only. A short list of known game-folder mods (CEP's files by name and key, repack tool folders) gives these a name in the UI.

### Package headers

Header traits separate poorly (**verified**):

- Maxis packages already mix DBPF 1.0, 1.1 and 1.2, index versions 7.0–7.2, packages with and without holes, with and without a compression directory, and indexes in or out of data order.
- User-version fields are 0 everywhere. The created-date field is 0 in every Maxis package and in 661 of 668 Downloads packages; a few tools set it (9 of the CEP extras have `0x295E73`). A nonzero value is a strong sign of a non-Maxis writer, but a zero says nothing.
- SimPE writes DBPF 1.1 with the index in data order and no holes (606 of 668 Downloads packages). That layout matches every added package in the game folder, but also 487 of 1,761 shipped packages outside the neighbourhood folders (localised text, sound and lighting). It can't stand alone; it can raise or lower confidence in a file flagged by another signal.
- Replaced Maxis files often show the game's or SimPE's writer traits on a file whose siblings have Maxis ones (the patched `CAS!.package` is DBPF 1.2 with an index version of 7.2; its siblings are DBPF 1.0 with 7.0).

### Resource contents

For a replaced file the useful question is which resources differ from the Maxis copy. With a manifest that keeps per-resource content hashes, the game index can diff the two exactly as it diffs pack history. Without one, sibling copies give the same answer where they exist.

## Detection design

**Record per package in the game index** (adds to the package row in [ide-design.md](../ide-design.md#index-and-queries)):

- `provenance`: `maxis`, `maxis_replaced` (Maxis path, different contents), `added`, or `unknown`;
- `confidence`: `certain`, `high`, `medium` or `low`;
- `evidence`: the signals that fired, e.g. `manifest_match`, `manifest_mismatch`, `not_in_manifest`, `known_mod:cep`, `date_outlier`, `sibling_mismatch`, `name_pattern`, `writer_created_date`;
- file size, modification time and whole-file hash (the hash the manifest compares).

**Decision order:**

1. The manifest for the detected edition: a hash match gives `maxis`/`certain`, a mismatch at a Maxis path gives `maxis_replaced`/`certain`, and a path missing from the manifest gives `added`/`high`. The repack cleanup means missing manifest entries are normal and are not reported.
2. Without a manifest entry, or for an edition without a manifest:
   - a known game-folder mod by name and key gives `added`/`high` with the mod's name;
   - a sibling copy mismatch gives `maxis_replaced`/`high`;
   - a date outlier from its pack's dominant date combined with a name pattern or a nonzero created date gives `added`/`medium`;
   - a date outlier alone gives `unknown`/`low`.
3. Everything else is `maxis`/`medium` when no manifest exists.

The neighbourhood folders are reported as their own group ("premade neighbourhoods replaced"), not file by file, and only from manifest mismatches or date outliers; they hold no objects. Tool folders (`TSBin/mods`, `Graphics Rules Maker`) can be listed as such but stay out of the resource index.

**How confident the UI can be:** with a UC manifest, Plumb can label every added and replaced package with certainty and say which resources a replaced file changes. Without one, it finds additions reliably on a UC install (names and dates), and replaced files where siblings exist or dates survive, and it should say "probably" for those.

## Open questions

- Whether installs from Origin or the EA app have the same file dates and hashes as the repack's files, which would make one UC manifest valid for all of them.
- The Legacy Collection's file set and dates.
- Which shipped files the repack's cleanup removes; the manifest needs a clean source, not the surveyed install, for those.
- What the repack's one added `CAS!.package` resource (`B21BE28B`) is.
