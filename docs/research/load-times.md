# Load times (Ultimate Collection executable)

Where the time goes between starting the game and reaching Live mode on a lot, which functions it goes to, and what could make it shorter. Fixes here are candidates only: building a speedup patch needs a proposal first.

Tags:
- **Measured**: timed in the game with the instruments below.
- **Confirmed**: read from the code in Binary Ninja.
- **Inferred**: a reading that still needs a test.

Addresses are `Sims2EP9RPC.exe` (same layout as `Sims2EP9.exe`); names are the Binary Ninja database's.

## Setup

- `plumb game run --hood N004 --lot "Alue 52" --profile <file>` on the test neighbourhood, scratch user data, warm file cache, intro movies and the pack notice skipped.
- `-load:N004` goes straight from startup to the neighbourhood, so the main menu's own UI isn't part of these runs.
- "Empty" runs have no Downloads folder. "Full" runs have a copy of the user's real Downloads: 670 files, 385 MB.
- Test machine: 9800X3D, RTX 4080 Super, NVMe.

## Phases

The plugin timestamps each game state change from the main thread's message pump. Times are seconds since the process was created; CPU and wait are the main thread's (**measured**).

| Phase | Full Downloads | Empty | Main thread (full) |
|---|---|---|---|
| A. Process start → state machine | 3.9–4.3 | 4.1–4.2 | 41% CPU, 48% wait, 9% file I/O |
| B. Startup state (`0xCBEA28F9`) → neighbourhood view (`0xABEA28C7`) | 15.2–15.8 | 15.5 | 69% CPU, 26% wait, 6% file I/O |
| C. Neighbourhood → lot loading (`0x2C1805B0`) | 1.1 | 1.0 | mostly the harness's 0.5 s polling and the `loadLot` cheat |
| D. Lot loading → lot (`0x0BEA28C2`) | 7.0–7.2 | 6.9 | 87% CPU (empty: 55% CPU, 42% wait) |
| E. Lot → Live mode | 1.4–1.5 | 2.0 | 99% CPU |
| **Total to Live** | **28.5–29.9** | **29.5** | |

Notes on these numbers:
- One run of the full set took 41.7 s, with every phase about 1.4× longer; it didn't repeat in two further runs, so it's treated as an outlier. **Inferred** cause: other load on the machine. The profile now records the system-wide CPU load per phase to show such runs.
- The user's ~40 s from a desktop start also includes the main menu and their whole Documents folder (more neighbourhoods, `Thumbnails`), probably a cold cache, and antivirus scanning. These runs cover none of that.

**Downloads costs no wall time once cached (measured).**
- With a warm cache, 670 packages change the total by less than run-to-run noise.
- They do add main-thread CPU: phase B rises from 8.5 s to 10.8 s and phase D from 3.8 s to 6.3 s. That time fills waits that are there anyway (below).
- Fresh after copying, the full set took 32.8 s. The first open of each Downloads package took 10–50 ms, 2.4 s in all, against 0.2 s warm. **Inferred**: antivirus scanning of files that were just written.

## File I/O

Detours on `CreateFileA/W`, `ReadFile`, `SetFilePointer`, `FindFirstFileA`/`FindNextFileA`, `GetFileAttributesA` and `MapViewOfFile` count calls, bytes and time per file and per thread (**measured**, full set, warm):

- **Opens.** 9,200 opens of 2,800 files. Every package is opened three times during a load.
- **Reads.** 300,000 `ReadFile` calls for 274 MB.
  - Most reads are small: `objects.package` alone takes 129,000 reads for 79 MB.
  - Time spent in reads: 0.4 s on the main thread, 0.3 s on others.
- **Mapping.** Packages aren't memory-mapped (57 `MapViewOfFile` calls in all).
- **Directory listings.** 4,700 `FindFirstFileA`/`FindNextFileA` calls, 0.2 s.
- **Groups.cache.** There is none: the user's Documents has none, and neither has the scratch copy. So `TSPersist_LoadGroupsCache` has nothing to read.

With a warm cache, file I/O is a small share of the load. Cold-cache numbers need an elevated run, which flushes the standby list ([below](#still-to-measure)).

## Hotspots

Main-thread shares come from flat sampling at about 470 Hz with no instrumentation (`full-warm-2`, 13,400 samples over 30 s). Function-level times come from the plugin's function timers. Each timed call costs about 0.1–0.5 µs, so a hot leaf function's timer reads high.

| Main thread, whole load (full set) | Time | Share |
|---|---|---|
| Allocator (`Mem_Alloc` (`0x40E923`) alloc, `Mem_Free` (`0x40E934`) free, and the code they jump to) | 4.7 s | 16% |
| Prefetch pump `ResPrefetch_PumpFrame` (`0x7DB670`), inclusive | 4.6 s | 15% |
| of which the request-list scan `ResMgr_RequestListFindKey` (`0x74D330`) | 3.3 s | 11% |
| `TSPersist_FindDBSegmentForKey`, inclusive | 3.2 s | 11% |
| Waiting inside `DrawIndexedPrimitive` (`D3D_DrawIndexedPrimitiveChecked` (`0x6A4ED0`)) | 2.3 s | 8% |
| `EnterCriticalSection` wrapper `Mutex_Lock` (`0x417A77`), inclusive | 2.2 s | 7% |
| `PersistResMgr_EnumerateDBSegments` | 0.7 s | 2% |

### 1. Resource prefetch queue: quadratic, and fed by custom content

- **Confirmed:** `ResPrefetch_PumpFrame` is a per-frame method of a large object (vtable slot at `0x121E2B0`).
  - It moves up to 1,000 queued resource keys per frame from a pending list into a request list, requesting each through the resource manager's slot `0x18` (`ResMgr_RequestResource` (`0x74DDD0`)).
  - Then, for at most 10 ms per frame, it delivers keys whose resources have loaded. For every key still waiting it requests the whole remaining list again.
- **Confirmed:** each request (`ResMgr_RequestResource` → `ResMgr_RequestListAddOrMerge`) first looks for the key in the manager's request list with `ResMgr_RequestListFindKey`.
  - That function is a linear walk of a linked list comparing 16-byte keys (type, group, instance, high instance).
  - So each frame costs O(pending × requested) key comparisons.
- **Measured:**
  - With the full set: 1.2 million requests, 3.3 s of main-thread time in the scan, 4.6 s in the pump. In the lot load, exactly 1,000 requests per frame.
  - With empty Downloads: the pump takes 0.3 s. The queue is filled from custom content.
- **Inferred:** fixing it frees main-thread time but on this machine shortens the load little, because the time it takes is time the main thread would otherwise spend waiting. It matters more on slower CPUs and with larger Downloads folders.

### 2. Segment lookup: every package asked, under a lock

- **Confirmed:** `TSPersist_FindDBSegmentForKey` hashes the key's group (its type for group `0x1C0532FA`) to the list of segments that contain that group.
  - It then asks each segment in turn whether it holds the key (segment slot `0x50`).
  - Each segment's check takes its critical section through `Mutex_Lock`.
- **Measured:** 525,000 lookups. `Mutex_Lock` ran 50 million times, about 95 segments asked per lookup, against 2,276 registered segments.
  - The lookups come mostly through `sub_737740` (167,000 calls), and that cost grows with the number of packages.
- **Measured:** one lock wait in phase B lasted 1.45 s.
  - The main thread blocks in `TSPersist_FindDBSegmentForKey` while `TSPersist_BackgroundLoadThread` (1.49 s) runs `TSPersist_LoadResourceFolders` and holds the lock.
  - The main thread spends that second idle.

### 3. Allocator

- **Confirmed:** `Mem_Alloc` (`operator new`-style, one argument) calls `sub_41a02d`, and `Mem_Free` (free, skipping null) calls `sub_4194d3`.
  - Both are jumps through pointers that are filled at run time (`0x1EBD56C`, `0x1EB7AE4`).
- **Measured:** the samples under them land in code in the `.securom` section (`0x1EC3B40`–`0x1ED7534`, `0x2450000`–`0x2471603`), where Binary Ninja has no functions.
- **Measured:** 27.8 million allocations and 25.4 million frees during one load, 16% of the main thread's time.
- **Inferred:** this is the CRT or EA heap behind a protection-era redirection. Which allocator it is, and whether the game reads its statistics, is still to be found.

### 4. Waits under the renderer

- **Confirmed:** `D3D_DrawIndexedPrimitiveChecked` calls `IDirect3DDevice9::DrawIndexedPrimitive` (slot `0x148`).
- **Measured:** in phase B the main thread waits inside it for 2–3 s, at 11–14.5 s, while the NVIDIA driver's threads and `nvgpucomp32.dll` (its shader compiler) are busy.
  - **Inferred**: the driver compiling shaders on first use. It repeats on warm runs, so the driver's shader cache doesn't keep them.
- **Measured:** in the lot load with empty Downloads, the main thread spends 36% waiting on an event under the renderer (`sub_e9e864`). The heuristic stacks don't show who signals it, so the lot load's critical path isn't identified yet.

### 5. Startup (phase A)

- **Measured:** about 2 s of the 4 s is Direct3D and driver work (`NtGdiDdDDI*` calls: device, context and queue creation).
- **Measured:** about 1.3 s is a message wait in `sub_dc3dd1` before the state machine exists.

### Ruled out

- **Timer resolution.** The game calls `timeBeginPeriod(1)` itself, from its first second on (**measured**), and a run with an outside process holding 1 ms matched a plain run.
- **Sleeps.**
  - The main thread calls `Sleep(0)` about 70,000 times per load, but they total 0.08 s.
  - Worker threads sleep about 50 s in all, while waiting for work.
- **Bulk I/O when cached.**

## Candidate fixes

Gains are main-thread seconds on this machine (full set, warm). Wall-time gains need A/B runs, because much of the main thread's busy time overlaps waits.

| # | Fix | Kind | Main-thread time | Wall gain here | Risk |
|---|---|---|---|---|---|
| 1 | Hash index for the prefetch request list, so the scan in `ResMgr_RequestListFindKey` is O(1); or skip re-requesting keys already in flight | `.asi` | 3–4.5 s | small (**inferred**), more on slower CPUs and bigger Downloads | low to medium: the list's other insert and remove points must keep the index |
| 2 | Replace the allocator behind `Mem_Alloc`/`Mem_Free` (and realloc, msize) with mimalloc or similar | `.asi` | up to 4.7 s, less the new allocator's own cost | unknown | medium: frees of blocks allocated before the hook, `_msize`/`_expand` callers, any memory statistics the game shows or uses for decisions |
| 3 | Per-key segment index for `TSPersist_FindDBSegmentForKey` (key → segment, rebuilt on segment register and unregister), avoiding one lock per segment | `.asi` | 2–3 s | likely part of phase B | medium: load-order semantics must be kept exactly (first segment in group order wins) |
| 4 | Don't hold the segment lock across `TSPersist_LoadResourceFolders`, or let the main thread work on something else meanwhile | `.asi` | 1.45 s of waiting | up to 1.4 s | high: threading |
| 5 | Persist the driver's shader compiles: DXVK (Vulkan, with its pipeline cache) or the driver's shader-cache setting | non-DLL | 2–3 s of waiting | up to 2–3 s (**inferred**) | low to test; DXVK changes rendering |
| 6 | Merge Downloads packages (CCMerger) | non-DLL | fewer segments for fix 3's cost, fewer opens | small warm, more cold | low |
| 7 | Exclude the game's Documents and install folders from real-time antivirus scanning | non-DLL | | up to 2.4 s the first time after files change | user's choice |

## Community knowledge

- **Shrinking Downloads.** The usual advice is to merge or thin out Downloads, and to remove unused neighbourhoods ([forum thread](https://forums.ea.com/discussions/the-sims-2-en/how-to-make-my-game-running-faster-with-cc/1454339/replies/1454342), [CCMerger](https://modthesims.info/d/648473)). Fix 3's cost grows with the number of packages, and merging reduces it; the warm-cache measurements show no wall-time effect on this machine.
- **Smooth Patch** (LazyDuchess) changes the game's processing speed and claims faster loading in CAS, CAS-style screens and Buy/Build, not in neighbourhood or lot loads ([MTS](https://modthesims.info/d/658759)).
- **Sims2RPC** has no loading option ([MTS](https://modthesims.info/d/648220/)).
- **TS2 Extender** turns `Groups.cache` off by default ([r4-extender-sims2tools-mermaid.md](r4-extender-sims2tools-mermaid.md)).
- **DXVK** is recommended for long load screens on newer AMD cards ([TS2 Starter Pack](https://voicemxil.github.io/TS2-Starter-Pack)).
- **Graphics Rules Maker** and the 4 GB patch address crashes and texture memory, not load time.
- No existing plugin replaces the slow paths found here.

## Still to measure

- **Cold-cache runs and the critical path.** An elevated run (`docs/local/loadtimes/elevated.ps1`) purges the standby list and records WPR traces with context-switch and ready-thread stacks. Those show who wakes the main thread in the lot load, and the cold I/O cost.
- **The main menu.** These runs skip it with `-load`.
- **What the prefetch queue holds.** Which resource types it requests, and which object owns `ResPrefetch_PumpFrame`.
- **The allocator behind the `.securom` redirection.** Find it, and check whether the game reads its statistics.
- **A/B runs for fixes 1–3.** An experimental build of the plugin, behind environment switches, after the proposal is approved.

## Instruments

- `plumb game run … --profile <file>`: the launcher sets `PLUMB_GAME_PROFILE=1`, and the plugin (`crates/plumb-debugger/src/profile.rs`) records:
  - the state timeline with process, main-thread and system CPU times;
  - the file and sleep detours above;
  - calls to `timeBeginPeriod`/`timeEndPeriod`.
  - The control channel's `profile` request returns the report ([debugger.md](../debugger.md#control-channel)), and `plumb game run` writes it and prints the phase table.
- `--profile-function <hex address>[=name]`, repeatable, adds function timers (`crates/plumb-debugger/src/timers.rs`).
  - Each target gets a `push index; jmp` stub as its detour. The stub swaps the return address through a per-thread shadow stack, so a target can use any calling convention.
  - Timers report calls and inclusive time, outermost calls only.
  - Not every function can be hooked: MinHook refuses some, such as `TSPersist_LoadGroupsCache`.
- Flat sampling runs in a separate 64-bit process, so no administrator rights are needed.
  - It suspends each busy game thread about every 2 ms, reads its WOW64 context and a 2 KB stack window, and keeps the stack words that point just after a call instruction in the executable. That gives a heuristic call chain.
  - Samples are bucketed by module, by Binary Ninja function ranges, and for system DLLs by their public symbols (`cdb -z` on the SysWOW64 image).
  - A thread counts as running when its cycle counter moved more than 300,000 cycles since the last tick, and as waiting when its instruction pointer is in a wait system call.
