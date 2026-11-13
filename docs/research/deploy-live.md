# Deploying under a running game

What happens when Plumb writes, renames or deletes a package that the running game has loaded, and how deploy handles it. **Confirmed** means read from the code (UC `Sims2EP9.exe`); **measured** means seen on a running game or in a load profile; **inferred** means a reading that still needs a test.

## Summary

- The game opens every package once at startup and keeps the handle for the whole session. It reads resource data from that handle on demand, during lot loads too. **Confirmed** and **measured**.
- The handle shares only `FILE_SHARE_READ`. While the game runs, another process can read a loaded package but can't write, truncate, rename, replace or delete it. **Confirmed**, and **measured** for writes.
- So a package can't change under the game, and stale index offsets can't happen. Every deploy to an existing name fails cleanly with a sharing violation and leaves the old file in place.
- The game doesn't watch package folders. A new file written while it runs loads at the next start. **Confirmed.**
- Deploy checks every target before writing anything. When one is locked it doesn't write, and reports "applies when the game closes"; the daemon applies the deploy when the game exits.

## How the game opens packages

**Confirmed:**

- All package I/O goes through the GZ file class (`cGZFile_Open`, `0x41FD80`): `CreateFileA`, plain `ReadFile`/`SetFilePointer` on one handle, no memory mapping. Its share flag gives `FILE_SHARE_READ` or `FILE_SHARE_READ | FILE_SHARE_WRITE`, never `FILE_SHARE_DELETE`.
- The packed-file segment's open (`DBSegmentPackedFile_Open`, `0x7AAD70`) passes share flag 1, `FILE_SHARE_READ` only. A read-only open uses `GENERIC_READ` and `OPEN_EXISTING`; a writable open uses `GENERIC_READ | GENERIC_WRITE` and `OPEN_ALWAYS`.
- The folder scan (`TSPersist_ScanFolder`) first probes each `.package` with a write open (`GENERIC_WRITE`, `OPEN_EXISTING`, `FILE_SHARE_READ`), closed at once, and hands the result to the segment as its write flag (**inferred** link, `guess_DBSegment_SetAccessFlags`). The probe, the group setup and the final open are the three opens per package in [load-times](load-times.md#file-io).
- A segment opened for write truncates its file when it is longer than its furthest structure (header, index, hole index, last record). Plumb's writer leaves no trailing bytes, so this doesn't touch Plumb builds. Whether the game writes anything else into a writable package during a session is not traced.
- Loose-file segments (`*.files`) open each file per read (`DBSegmentDirectoryFiles_DoReadRecord`) and close it again.
- The directory watcher class (`cGZPersistDirectoryWatcher`, `FindFirstChangeNotificationA`) is created only for the Wants XML folders and two other callers off the package scan path. Nothing watches `Downloads`.

**Measured** (read-only opens from another process while the game ran, plus the [load-times](load-times.md) profile):

- Opening a loaded Downloads package with `GENERIC_READ` and `FILE_SHARE_READ` fails with a sharing violation; with `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE` it succeeds. So the game holds writable packages with write access. A pack's `objects.package`, which has the read-only attribute, opens with `FILE_SHARE_READ`, so the game holds it read-only. Files in Downloads that aren't `.package` aren't held.
- In the lot load the game made 118,000 reads and 15 opens, and Downloads packages were still read 25–30 s into the run. Data is read lazily from the startup handles; the resource cache serves repeats.

## What deploy can do while the game runs

From the sharing rules (Windows behaviour, **confirmed** against the game's share mode above; the in-game check is below):

| Operation on a loaded package | Result |
|---|---|
| Read it (Plumb's index, hashes) | works when Plumb shares read and write; Rust's `std::fs` default shares read, write and delete |
| Overwrite, truncate, `CopyFile` over it | sharing violation (needs write access) |
| Delete, rename, `MoveFileEx(…, MOVEFILE_REPLACE_EXISTING)` onto it, `ReplaceFile` | sharing violation (needs `DELETE` access, which the game's share mode doesn't grant) |
| Rename its folder | fails while a file inside is open (**inferred**) |
| Write a new file beside it | works; the game loads it at the next start |

Consequences:

- **Write beside, then rename.** The temporary file is written, and the rename over the loaded package fails. The old file stays whole, so the rename is still the right primitive: it also keeps a game that starts mid-deploy from opening a half-written package. The temporary name must not end in `.package` (`X.package.plumb-new`), so a leftover one never loads ([r3](r3-resource-loading.md#scanning-a-folder)), and a failed rename deletes it.
- **No alternate file names.** Deploying to a new name while the old one is locked would load both at the next start. The local group also comes from the file name, so the copy under the new name would get a different group ([r3](r3-resource-loading.md#local-group-0xffffffff-and-groupscache)).
- **Import replace.** Renaming `X.package` to `X.package.backup` on the first deploy fails the same way, before anything else changes.
- **Plumb's own handles.** The game's startup probe and open need others to share read and write. Plumb reads packages with full sharing, Rust's default. A handle that shares only read would make the game load that package read-only. A handle that doesn't share read would make the game skip the package.

## Deploy strategy

1. Plan: build, then try to open each existing target, and the backup source of a replacing import, with `DELETE` access and full sharing. The handle is closed at once and nothing is changed. A sharing violation marks the deploy *pending*.
2. A pending deploy writes nothing, so a project's packages never mix builds. The deploy chain reads "applies when the game closes". The daemon, which already tracks "Game running", reruns the deploy when the game process exits, and before Play starts the game.
3. Otherwise apply: write `X.package.plumb-new`, flush, `MoveFileEx(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`. A failure from a game starting mid-deploy rolls the deploy back and leaves it pending.
4. A project's first deploy of a new file isn't locked, but follows the same rule: when any target is pending, the whole deploy waits.

The game process is detected for the status bar only; the lock check is what decides.

## In-game test

With the game on a scratch user folder, a `ts2test-` package deployed and a lot loaded:

1. `plumb deploy` of a changed build: the plan reports the lock, no `.plumb-new` is left, the old package's content is unchanged (hash) and still works in the lot.
2. Write a new `ts2test-` package into `Downloads` and save, then travel to another lot and back: the new package doesn't load until restart.
3. Exit the game: the pending deploy applies, and the next start shows the new build.
4. Rename the deploy folder while the game runs: it fails.
5. Hash every deployed package before and after a play session with saving: any change shows the game writing into writable packages.
