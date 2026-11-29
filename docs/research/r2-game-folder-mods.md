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

Community repacks of the Ultimate Collection were a common way to install the game while it wasn't sold; today the Legacy Collection on Steam is the main one. Repack installs are still around, and they change what a game folder holds. The surveyed one installs CEP, Graphics Rules Maker, Sims2RPC and CroconawSims' Clean Hood Templates, applies a few file fixes, and moves store and bonus content out of the packs into Downloads. An optional cleanup step deletes about 2.4 GB of Maxis files. So a missing Maxis file says nothing about mods, and some Maxis content lives in Downloads.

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

Maxis file names have no creator names, parentheses or leading `_`/`z`; they do use underscores, spaces and, under `Res/UserData`, dashes. Every added package in the surveyed install breaks that rule, and no Maxis package does: `CEP-EXTRA_…(byHavelock)`, `_EnableColorOptionsMMAT`, `LdDarcy_PieMenuTextStringsFix` (**verified** on this install). Replaced Maxis files keep their names, so names find additions only. A short list of known game-folder mods (CEP's files by name and key, repack tool folders) gives these a name in the UI.

### Package headers

Header traits separate poorly (**verified**):

- Maxis packages already mix DBPF 1.0, 1.1 and 1.2, index versions 7.0–7.2, packages with and without holes, with and without a compression directory, and indexes in or out of data order.
- User-version fields are 0 everywhere. The created-date field is 0 in every Maxis package and in 661 of 668 Downloads packages; a few tools set it (9 of the CEP extras have `0x295E73`). A nonzero value is a strong sign of a non-Maxis writer, but a zero says nothing.
- SimPE writes DBPF 1.1 with the index in data order and no holes (606 of 668 Downloads packages). That layout matches every added package in the game folder, but also 487 of 1,761 shipped packages outside the neighbourhood folders (localised text, sound and lighting). It can't stand alone; it can raise or lower confidence in a file flagged by another signal.
- Replaced Maxis files often show the game's or SimPE's writer traits on a file whose siblings have Maxis ones (the patched `CAS!.package` is DBPF 1.2 with an index version of 7.2; its siblings are DBPF 1.0 with 7.0).

### Resource contents

For a replaced file the useful question is which resources differ from the Maxis copy. With a manifest that keeps per-resource content hashes, the game index can diff the two exactly as it diffs pack history. Without one, sibling copies give the same answer where they exist.

## Detection design

**The game index judges every package on each update** (`plumb-db`, `provenance.rs`) and keeps the verdict on the package row ([ide-design.md](../ide-design.md#index-and-queries)):

- `provenance`: `maxis`, `maxis_replaced` (Maxis path, different contents), `added`, or `unknown` (signs that it isn't Maxis's, too weak to say how); user content has none;
- `confidence`: `high`, `medium` or `low`, and `certain` once a manifest exists;
- `evidence`: the signals that fired: `known_mod:<id>`, `sibling_mismatch`, `date_outlier`, `maxis_path`, `name_pattern`, `writer_created_date`, and with a manifest `manifest_match`, `manifest_mismatch`, `not_in_manifest`;
- the inputs: file size, modification time, the header's created-date field and the whole file's xxh3-128 hash (the hash a manifest compares).

**Signals:**

- **Known mod**: a file or folder name from a table in code of mods known to install into the game folder, taken from the mods' public documentation. CEP: `_EnableColorOptionsMMAT`, `_EnableColorOptionsGMND`, `CEP-EXTRA_*`, `zCEP-EXTRA*`.
- **Date outlier**: a modification day more than a day from its pack's dominant day, the day most of the pack's files outside the neighbourhood folders share. The dominant day is computed per pack from its own files, so no edition's build date is built in. A pack where no day covers more than half its files gives no date signal, so an install copied with reset dates loses the signal instead of flagging everything.
- **Sibling mismatch**: a path under `TSData` that at least three packs ship, where most copies are one file, this copy differs from it and from every other copy, and an older pack has the common file. Maxis changes a file from some pack on and later packs share the change, so a unique copy in the oldest packs or a run of later copies is Maxis's own history, not a replacement.
- **Maxis path**: a date outlier newer than its pack, at a path another pack ships with that pack's dominant date. Older outliers don't count, since Maxis's own pre-build files (`H05.bundle.package`, `Skins.package`) are older.
- **Name pattern**: brackets, a leading `_` or `~`, a sorting `z` (`zCEP`, `zz`), a creator credit (`byName` starting a word), or the word fix, hack, mod or tweak. Maxis names use underscores, spaces and dashes (`SP5-Collection`, `0x…_Create-A-Cat` under `Res/UserData`), so those don't count. A known mod's files skip this signal.
- **Writer created date**: a nonzero created-date field.

**Decision order:**

1. The manifest for the detected edition, when one exists (to come): a hash match gives `maxis`/`certain`, a mismatch at a Maxis path gives `maxis_replaced`/`certain`, and a path missing from the manifest gives `added`/`high`. The repack cleanup means missing manifest entries are normal and are not reported.
2. Without a manifest entry:
   - a known mod gives `added`/`high` with the mod's name;
   - a sibling mismatch gives `maxis_replaced`/`high`, or `medium` when the copy carries its pack's dominant date and so may be Maxis's last change;
   - a date outlier with a name pattern or a nonzero created date gives `added`/`medium`;
   - a date outlier at a Maxis path gives `maxis_replaced`/`low`;
   - a date outlier, a name pattern or a created date alone gives `unknown`/`low`.
3. Everything else is `maxis`/`medium`.

**Neighbourhood folders** (`Res/UserData/Neighborhoods`, `Res/NeighborhoodTemplate`) hold no objects and are judged by date alone: an outlier is `unknown`/`low`, the rest `maxis`/`medium`, and listings report them as one group with a count per pack. The install's thumbnail caches in `Res/UserData/Thumbnails` are indexed as templates so they get a verdict too. Tool folders (`TSBin/mods`, `Graphics Rules Maker`) hold no packages and stay out of the index.

**Where it shows:** the daemon's package rows (`/api/packages`) carry `provenance`, `confidence` and `evidence`, and `?provenance=` filters them. `/api/game-mods`, the MCP tool `game_mods` and `plumb resource game-mods` list the game packages that aren't Maxis's: known mods by name, then replaced Maxis files, added packages, packages that are probably not Maxis's, and the premade neighbourhoods.

**On the surveyed install** this finds all 15 CEP files, the pie-menu text fix (`added`/`medium`), the replaced `CAS!.package` (`maxis_replaced`/`high`) and three other replaced Maxis files by date and path (`low`), and leaves two repack-fixed lot templates and the two 2006 base-game bundles as `unknown`/`low`. Every other package outside the neighbourhood folders is `maxis`. The clean hood templates make most of the neighbourhood packages date outliers.

**How confident the UI can be:** with a UC manifest, Plumb can label every added and replaced package with certainty and say which resources a replaced file changes. Without one, it finds additions reliably on a UC install (names and dates), and replaced files where siblings exist or dates survive, and it should say "probably" for those.

## Open questions

- Whether installs from Origin or the EA app have the same file dates and hashes as the repack's files, which would make one UC manifest valid for all of them.
- The Legacy Collection's file set and dates.
- Which shipped files the repack's cleanup removes; the manifest needs a clean source, not the surveyed install, for those.
- What the repack's one added `CAS!.package` resource (`B21BE28B`) is.
