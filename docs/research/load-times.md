# Load times (Ultimate Collection executable)

Where the time goes between starting the game and reaching Live mode on a lot, which functions it goes to, and what makes it shorter. On a fast machine the loading screens, not the loading, set most of the wait: each one plays an animation, and the game waits for it at every step ([Loading-screen animation](#loading-screen-animation)). The plugin replaces the game's allocator with mimalloc by default and carries a faster loading-screen animation and a faster RefPack decoder as options ([Load-time patches](#load-time-patches)).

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

With a warm cache, file I/O is a small share of the load.

## Critical path

A WPR trace with context switches and ready-thread stacks shows what the main thread waits for and who wakes it (**measured**, one warm and one cold run under tracing, full set; tracing adds about 3 s):

| Phase | Main thread runs | Waits | Main waits |
|---|---|---|---|
| B. Startup → neighbourhood | 12.0 of 16.8 s | 4.8 s | 2.6–2.8 s in `Present`, woken by `dwm.exe`; 1.75 s in `Mutex_Lock` on the segment lock, woken by the background loader's unlock |
| D. Lot loading | 6.9 of 8.0 s | 0.8 s | 0.45 s in `Present`; 0.5 s in a wait at `0x1EE97DC` |

- **The lot load is CPU-bound** on the main thread. Speeding it up means less main-thread work, not fewer waits.
- **Cold cache** (standby list purged first): 36.5 s against 32.3 s warm under the same tracing.
  - The extra 4.2 s is almost all in phase B.
  - The segment-lock wait grows to 3.1 s, because the background loader holding it reads from disk.
  - The main thread's own reads wait 0.7 s, through SecuROM's `ReadFile` stub at `0x1EBF00F`.
  - The disk serves 99 MB in 1.4 s in phase B, 21 MB in 0.4 s in phase D.

## Loading-screen animation

- **Measured:** with every clock the executable reads (`QueryPerformanceCounter`, `timeGetTime`, `GetTickCount`) running 8 times as fast while loading, the load to Live takes 15.9 s instead of 24.3 s. Scaling only the timer reads of one function, `LoadScreenAnim_Update` (`0x427550`), gives the same: the neighbourhood appears at 11.1 s instead of 16.7 s, and the lot loads in 3.1 s instead of 5.7 s.
- **Confirmed:** the startup, neighbourhood and lot loading screens show a window class of their own (vtable `0x11D5D10`) that plays a frame animation: the tiles revealing the picture and the progress bar.
  - `LoadScreenAnim_Update` adds the time since its last update (`Timer_Elapsed` (`0xEB90AB`), read at `0x427588`) to an accumulator, capped at four frame durations, and decodes one frame per frame duration (`LoadScreenAnim_DecodeFrame` (`0x4273B2`), `frme` chunks of 32×32 block deltas).
  - The progress bar is part of the animation, so it shows time, not progress.
- **Confirmed:** the animation plays at 30 frames a second up to an *end frame* that the screen's controller sets (`LoadScreenAnim_SetEndFrame`, `0x427792`), and stops there (`LoadScreenAnim_IsPlaying`, `0x4277BC`). The controllers wait for it to stop:
  - **Startup screen** (153 frames): its controller (`StartupScreen_OnProgress`, `0x5AF720`) moves the end frame through stages, one per second of its own timer (`StartupScreen_StageEndFrames`, `0x13E4768`). When loading reports done, it sets the end frame to the last frame (`0x5AF93F`). The startup sequence (`Startup_Update`, `0x5AFC63`) then waits at `0x5B0CE4` until the animation stops before it goes on to the neighbourhood.
  - **Neighbourhood and lot screens** (112 frames): the loader posts a progress message (`0x6DA2A629`) at each step and goes on only when it comes back. The screen's controller (`LoadingScreen_OnMessage`, `0x5B1A1F`) passes the first few back at once. After that it holds each one, sets the end frame 9 frames further, and its draw (`LoadingScreen_Draw`, `0x5B1937`) passes the message back once the animation has stopped. Each held step therefore costs at least 9 frames (0.3 s).
- **Measured** (a probe on these functions, one run each, Testilaakso, all Downloads):
  - Unpatched: loading reports done at 9.2 s. The startup animation then plays all 152 remaining frames, and its screen closes at 14.4 s. The neighbourhood screen holds 5 steps, 0.32 s apart, and the neighbourhood view is up at 16.6 s. The lot screen holds 14 steps.
  - Factor 32: done at 9.7 s, startup screen closed at 10.1 s. The neighbourhood screen holds 15 steps, about 50 ms apart (three updates of four frames for nine frames), and the neighbourhood view is up at 11.4 s.
- **Confirmed:** nothing else sees the scaled time. The timer is a member of the animation window (`+0xF8`), and only the window's own update, draw and end-frame methods use it. The patched call's result goes only into the accumulator. Every caller of `LoadScreenAnim_IsPlaying` in a load from launch to Live is one of the above or the window itself (probe, return addresses). The intro movies, travel between lots and Create-a-Sim were not traced.
- **Confirmed:** the main menu's neighbourhood previews (the `.reia` videos) are windows of the same class. Three places create it: the startup screen (`0x5B0459`), the neighbourhood and lot screens (`0x5B1BF2`) and the previews (`HoodPreview_CreateAnimation`, `0x636978`). The two loading-screen controllers set the new window's end frame right after loading its animation (the call returns to `0x5B0495` or `0x5B1C2C`). The previews never set one, so they play to their last frame.
- About 5 s of the neighbourhood load is the startup animation playing out after the loading is done, and 2.6 s of the lot load is held steps. In the unpatched load the process does no file I/O from about 9.5 to 14.5 s. The main thread draws the loading screen and spends the rest of each frame in the prefetch pump's spin ([section 1](#1-resource-prefetch-pump-a-spin-until-the-frames-budget-is-spent)), or waiting in `Present` when the spin is cut. The Present waits in the critical-path table above are the same wait.

## Hotspots

Main-thread shares come from flat sampling at about 470 Hz with no instrumentation (`full-warm-2`, 13,400 samples over 30 s). Function-level times come from the plugin's function timers. Each timed call costs about 0.1–0.5 µs, so a hot leaf function's timer reads high.

| Main thread, whole load (full set) | Time | Share |
|---|---|---|
| Allocator (`Mem_Alloc` (`0x40E923`) alloc, `Mem_Free` (`0x40E934`) free, and the code they jump to) | 4.7 s | 16% |
| Prefetch pump `ResPrefetch_PumpFrame` (`0x7DB670`), inclusive | 4.6 s | 15% |
| of which the request-list scan `ResMgr_RequestListFindKey` (`0x74D330`) | 3.3 s | 11% |
| `TSPersist_FindDBSegmentForKey`, inclusive | 3.2 s | 11% |
| Waiting under the renderer (sampled inside `D3D_DrawIndexedPrimitiveChecked` (`0x6A4ED0`); the ETW trace places it in `Present`) | 2.3 s | 8% |
| `EnterCriticalSection` wrapper `Mutex_Lock` (`0x417A77`), inclusive | 2.2 s | 7% |
| `PersistResMgr_EnumerateDBSegments` | 0.7 s | 2% |
| RefPack decoder `RefPack_Decompress` (`0xEC7728`) | 0.5 s | 2% |

### 1. Resource prefetch pump: a spin until the frame's budget is spent

- **Confirmed:** `ResPrefetch_PumpFrame` is a per-frame method of a large object (vtable slot at `0x121E2B0`).
  - It moves up to 1,000 queued resource keys per frame from a pending list into a request list (`+0x138`), requesting each through the resource manager's slot `0x18` (`ResMgr_RequestResource` (`0x74DDD0`)).
  - It then delivers the head of the request list while it has loaded (slot `0x20`).
  - When the head hasn't loaded and isn't in flight (slot `0x24`), it requests every key in the list again, then checks the head again. It repeats this until 10 ms of the frame have passed (`cmp eax, 0xA` after the elapsed-time call at `0x7DB754`).
- **Confirmed:** each request first asks the resource cache whether the key is loaded, then (`ResMgr_RequestListAddOrMerge`) looks for the key in the manager's request list with `ResMgr_RequestListFindKey`, a linear walk of a linked list comparing 16-byte keys (type, group, instance, high instance).
- **Measured:**
  - With the full set: 1.2 million requests, 3.3 s of main-thread time in the list walk, 3.9–4.6 s in the pump over 1,100 frames; 145 of them run the full 10 ms. With empty Downloads the pump takes 0.3 s: the queue is filled from custom content.
  - 57,000 of the load's 525,000 segment lookups (section 2) come from inside the pump, as many with the spin cut short as without: they come from the first request of each key, not from the re-requests.
- **Measured:** the request list is long. A counting run saw 1.6 million walks, 93% of them finding their key, visiting 1,690 nodes on average and 3,643 at most.
- **Measured:** the spin fills the wait for the loading screen's animation ([Loading-screen animation](#loading-screen-animation)). With the re-requests off, the main thread's CPU time between the second `timeBeginPeriod` and the neighbourhood view drops from 7.9 s to 2.8 s, and the neighbourhood appears at the same time. Cutting the spin (patch 1) gains nothing for the same reason ([Tested patches](#tested-patches)).
- Once the animation no longer holds the load back, the spin takes about 1 s of the neighbourhood load's main thread. Whether requesting only the head shortens the load is still open: the runs that tested it were too noisy ([Load-time patches](#load-time-patches)).

### 2. Segment lookup: every package asked, under a lock

- **Confirmed:** `TSPersist_FindDBSegmentForKey` hashes the key's group (its type for group `0x1C0532FA`) to the list of segments that contain that group.
  - It then asks each segment in turn whether it holds the key (segment slot `0x50`).
  - Each segment's check takes its critical section through `Mutex_Lock`.
- **Measured:** 525,000 lookups. `Mutex_Lock` ran 50 million times, about 95 segments asked per lookup, against 2,276 registered segments.
  - The lookups come mostly through `sub_737740` (167,000 calls), and that cost grows with the number of packages.
- **Measured:** the groups' lists hold up to 628 segments. Of the 370,000 lookups in phase B, 150,000 are of distinct keys; the rest repeat one.
- **Measured:** one lock wait in phase B lasted 1.45 s.
  - The main thread blocks in `TSPersist_FindDBSegmentForKey` while `TSPersist_BackgroundLoadThread` (1.49 s) runs `TSPersist_LoadResourceFolders` and holds the lock.
  - The main thread spends that second idle. The ETW trace puts the segment-lock waits at 1.75 s warm and 3.1 s cold ([Critical path](#critical-path)).

### 3. Allocator

- **Confirmed:** the game allocates through one allocator object (`0x14786D0`) with four methods, each a thunk `jmp [slot]`:

  | Thunk | Slot | Method |
  |---|---|---|
  | `0x41A02D` | `0x1EBD56C` | allocate `(size, flags)`; callers pass flags 0 except a few in the resource code |
  | `0x4194D3` | `0x1EB7AE4` | free `(block)` |
  | `0x41A067` | `0x1EB894C` | aligned allocate `(a, b, 0)`, from `sub_40e94a` only (the GZ allocator service's slot `0x14`) |
  | `0x41961D` | `0x1EBCAA0` | constructor, from a static initializer |

  `Mem_Alloc` (`0x40E923`), `Mem_Free` (`0x40E934`) and the GZ allocator service (vtable `0x1248BB0`) all end in these. There is no realloc or size query, and no other code reads the allocator's state.
- **Confirmed:** the slots point into `.securom` stubs of the form `push <data>; call 0x15539E0`, SecuROM's virtualized code. SecuROM fills the slots at startup, so their values on disk differ from those at run time (**measured**).
- **Measured:** 27.8 million allocations and 25.4 million frees during one load, 16% of the main thread's time. The game's blocks are 8-byte aligned.

### 4. Waits for the display

- **Measured (ETW):** in phase B the main thread waits 2.6–2.8 s in `IDirect3DDevice9::Present` (returning to `0x6A6E2A` in `sub_6a6d20`), about 900 times, each time woken by `dwm.exe`. That is display pacing: the game presents a frame on every pass of its loading loop, and each `Present` waits for the compositor.
- The sampler placed the same waits inside `DrawIndexedPrimitive`, because its heuristic stacks miss the `Present` frame. They aren't shader compiles.
- **Measured:** skipping `Present` while loading (patch 4) removes those waits but doesn't shorten the load: the loading loop then waits elsewhere ([below](#tested-patches)).

### 5. RefPack decoder

- **Confirmed:** `RefPack_Decompress` (`0xEC7728`, cdecl `(src, *consumed, dst, capacity)`) decodes every compressed resource. Its only caller, the resource read wrapper `0xEC7D94`, passes the stream after its 4-byte length and guards the call with SEH.
  - The header is two flag bytes, three more if bit 0 of the first is set, then a three-byte size. The flag for four-byte sizes is ignored.
  - Before each command it subtracts the bytes the command writes from `capacity` and returns -1 if that goes negative. A stop command returns the size from the header.
  - Nothing checks the input's bounds or the back-reference distances, and it copies one byte at a time.
- **Measured:** 172,000–194,000 streams and 600 MB per load to Live, 0.5 s of the main thread's time.

### 6. Startup (phase A)

- **Measured:** about 2 s of the 4 s is Direct3D and driver work (`NtGdiDdDDI*` calls: device, context and queue creation).
- **Measured:** about 1.3 s is a message wait in `sub_dc3dd1` before the state machine exists.

### Ruled out

- **Timer resolution.** The game calls `timeBeginPeriod(1)` itself, from its first second on (**measured**), and a run with an outside process holding 1 ms matched a plain run.
- **Sleeps.**
  - The main thread calls `Sleep(0)` about 70,000 times per load, but they total 0.08 s.
  - Worker threads sleep about 50 s in all, while waiting for work.
- **Bulk I/O when cached.**

## Load-time patches

The plugin (`crates/plumb-debugger/src/patches/`) carries the patches worth keeping, since they speed up test runs too. They belong in a separate plugin later, possibly outside this repository. Each checks the bytes it changes first and stays off on a mismatch. `plumb game run` passes the variables through, `plumb game run --profile` reports each patch's counters under `patches`, and the plugin's log repeats them every 60 seconds.

| Variable | Default | What it does |
|---|---|---|
| `PLUMB_PATCH_ALLOC=mimalloc\|off` | on | The allocate and free slots point at mimalloc. Allocations with flags 0 come from mimalloc, aligned as the game's are (8 bytes at least); flagged and aligned allocations stay with the game's allocator. A free goes to mimalloc when mimalloc owns the block (`mi_is_in_heap_region`) and to the game's free otherwise, so blocks from before the patch are freed where they came from. The slots' run-time values are kept as the originals |
| `PLUMB_PATCH_LOADSCREEN=<factor>` | off | The loading screens' animation (`LoadScreenAnim_Update`) sees the time since its last update multiplied by `<factor>`, so it plays that much faster: the same frames in the same order, at most four per update. Nothing else reads that time. Only windows whose end frame a loading-screen controller set are scaled; the main menu's neighbourhood previews play at their own speed. Each window's scaled and unscaled updates go to the plugin log when it closes. The progress bar is part of the animation, so it no longer spans the wait. 32 is as fast as 1000, because of the four-frame cap |
| `PLUMB_PATCH_REFPACK=1\|verify` | off | `RefPack_Decompress` replaced by a clone with word-sized copies (`decode.rs`) that behaves the same on every input; `verify` runs both and counts differences. Worth more on slower CPUs with less cache and with heavier custom content than measured here |
| `PLUMB_PATCH_MEMORY_LOG=<minutes>` | off | Appends the process's private bytes, address space in use and mimalloc's commit to `plumb-memory.log` next to the plugin |

A game started without the launcher reads the same settings from `plumb-debugger.toml` next to the plugin, keyed by the variable's name without `PLUMB_PATCH_`; a variable in the environment takes precedence:

```toml
[patches]
loadscreen = 32
refpack = 1
memory_log = 1
```

### Tested patches

The A/B runs below number the patches tested. Patches 2, 5 and 6 are the ones above. 1, 3 and 4 gained nothing and aren't kept, and 7 is still open:

1. **Prefetch one pass:** the prefetch pump ends its frame once a re-request pass leaves the head unchanged, instead of spinning to 10 ms.
2. **mimalloc.**
3. **Segment memo:** while loading, `TSPersist_FindDBSegmentForKey` remembers which position in the group's list answered for each key, or that none did, and asks that segment again first while the list is unchanged.
4. **Present throttle:** while loading, presents at most one frame per interval and returns `D3D_OK` for the rest. Presenting with `D3DPRESENT_DONOTWAIT` instead was tried too.
5. **RefPack decoder.**
6. **Loading-screen animation.**
7. **Prefetch head only:** when the head isn't loaded and isn't in flight, the pump requests the head alone and ends its frame, instead of requesting the following keys too and spinning.

### Checks

- **Live:** every run below continued with two minutes of Live at ultra speed (the household's needs filled and their decay off, since nothing is saved), then a state check and a screenshot. No run crashed or left the lot, including the two- and three-minute smoke runs of each patch alone.
- **Allocator:** 30 million allocations from mimalloc per load to Live, and 36 frees routed back to the game's allocator by then (808 after three minutes of Live). The slots still pointed at the patch at the end of every run.
- **RefPack decoder:**
  - In game, `verify` compared 193,724 streams (605 MB) over a load and 90 s of Live: no differences in result, consumed count or output.
  - Offline, the clone matched plumb-core's decoder on all 2,820,121 compressed resources in the install and the Downloads copy (21.7 GB decoded), with the consumed count equal to the stream length every time.
- **Present throttle:** the loading screen still repaints (a screenshot 12 s in shows the animated loading screen), and frames are presented as usual once the neighbourhood view or a lot is up.
- **`nowait`:** `Present` with `D3DPRESENT_DONOTWAIT` never reported the GPU busy, so it presented every frame and waited as before (1.4 s inside it). It is no alternative to the throttle here.

### A/B results

Seconds since process creation, mean and range of three runs each, warm cache, Testilaakso, interleaved round by round on an otherwise idle machine at night (**measured**):

| Configuration | To neighbourhood | Lot load | To Live | Gain |
|---|---|---|---|---|
| Off | 20.4 (20.3–20.6) | 8.2 (8.1–8.3) | 31.6 (31.4–31.8) | |
| 1 Prefetch one pass | 20.5 (20.3–20.6) | 8.1 (8.0–8.3) | 31.6 (31.5–31.6) | none |
| 2 mimalloc | 17.7 (17.6–17.8) | 7.2 (7.0–7.5) | 27.2 (26.9–27.7) | **−4.3 s** |
| 3 Segment memo | 20.5 (20.2–20.6) | 8.0 (7.8–8.2) | 31.4 (31.0–31.7) | −0.2 s, within noise |
| 4 Present throttle, 100 ms | 19.3 (19.2–19.3) | 7.1 (6.9–7.5) | 29.3 (29.0–29.6) | −2.3 s (see below) |
| 5 RefPack decoder | 20.3 (20.2–20.4) | 8.4 (8.3–8.5) | 31.6 (31.4–31.6) | none |
| 1 + 4 | 19.3 (19.2–19.3) | 7.0 (6.9–7.2) | 29.2 (29.1–29.4) | −2.3 s, as 4 alone |
| All five | 16.9 (16.8–16.9) | 5.8 (5.6–6.2) | **25.0 (24.7–25.6)** | **−6.5 s (21%)** |
| Off, no Downloads | 20.3 (20.3–20.4) | 8.0 (8.0–8.0) | 31.2 (31.2–31.3) | |
| All five, no Downloads | 16.8 (16.7–16.9) | 6.1 (6.0–6.3) | 25.3 (25.2–25.4) | −6.0 s |

- **Day and night differ:** see the daytime results below. With the display asleep each `Present` waits longer (**inferred**), which slows the unpatched night runs and gives the throttle its night-time gain.
- **Prefetch one pass:** the pump does end early (870–1,650 frames cut per load), but the segment lookups made inside the pump stay at 57,000, as unpatched. So the spin isn't what takes the segment locks; the pump's first requests are. Nor does it change the main thread's work enough to show.
- **Segment memo:** 207,000–239,000 of 482,000–525,000 lookups are answered from the memo, at 1.6–2.2 s spent in the patch's own path. Its own cost (the hash map and the extra lock) takes most of what it saves, and the lookups that remain are each key's first.
- **RefPack decoder:** 0.26 s for 171,000 streams against 0.45 s for the game's decoder (function timer, same load). That is 1.7 times as fast and 0.2 s of main-thread time, too little to show in wall time.
- **Memory:** with mimalloc the process holds about 560 MB at Live against 500 MB, and 650–670 MB after two minutes of Live against about 480 MB, peaking at 690 MB against 530 MB. mimalloc keeps freed memory for reuse, and these runs allocated 16-byte aligned blocks where the game's are 8, so the game's address space use grew by about a third. The patch now aligns as the game does.

### Daytime results

The same load with the display on and the game window in the foreground (a helper brings it to the front), stopping at Live, after one discarded warm-up run, interleaved, three runs each (**measured**). The mimalloc build here aligns as the game does:

| Configuration | To neighbourhood | Lot load | To Live | Gain |
|---|---|---|---|---|
| Off | 18.8 (18.8–18.9) | 7.0 (6.8–7.3) | 28.3 (28.1–28.7) | |
| 2 mimalloc | 16.2 (16.2–16.2) | 6.3 (6.1–6.4) | **24.5 (24.4–24.6)** | **−3.8 s (13%)** |
| 4 Present throttle, 100 ms | 18.7 (18.6–18.7) | 7.2 (7.0–7.3) | 28.3 (28.1–28.4) | none |
| 4 Present throttle, 33 ms | 18.7 (18.6–18.9) | 7.0 (6.8–7.2) | 28.2 (28.1–28.2) | none |
| 2 + 4 (100 ms) | 16.1 (16.1–16.2) | 6.1 (5.6–6.3) | 24.2 (23.7–24.5) | −4.1 s, as 2 alone within noise |

- The throttle skipped 2,300–2,500 presents per load and gained nothing: with the display on, `Present` doesn't hold the load back.
- mimalloc's process held 546–561 MB at Live against 504–510 MB unpatched (+45 MB).
- The warm-up run, the first load of the morning, took 48.6 s, 20 s more than the warm runs, all of it before the neighbourhood: a partly cold cache.

### Loading-screen results

Seconds since process creation, mean and range of three runs each, interleaved, in the daytime with the display on, the game window in the background and the user at the computer (**measured**):

| Configuration | To neighbourhood | Lot loaded | To Live | Gain |
|---|---|---|---|---|
| Off (mimalloc) | 16.7 (16.6–16.8) | 23.8 (23.7–23.9) | 24.6 (24.5–24.7) | |
| 6, factor 8 | 11.4 (11.1–11.8) | 15.5 (14.7–15.9) | 16.3 (15.6–16.8) | −8.3 s |
| 6, factor 32 | 10.8 (10.6–11.0) | 14.4 (13.8–14.8) | **15.3 (14.6–15.7)** | **−9.4 s (38%)** |
| 6, factor 1000 | 11.1 (10.7–11.4) | 14.3 (13.8–14.7) | 15.2 (14.7–15.5) | −9.4 s |

- The unpatched runs agree within 0.2 s. The patched ones spread by about 1 s: without the animation to wait for, the load is bound by work, which the user's other programs slow down.
- Smoke runs with factor 32: 60 and 90 s of Live at ultra speed after the load, without problems.
- With factor 32 the neighbourhood load is 4.5 s of indexing and reading (with 0.75 s of waiting for the segment lock, section 2) and then 3 s of building the neighbourhood view, of which about 1 s is the prefetch spin.
- **What the animation hid** (screenshots at 0, 1, 3 and 10 s after the lot reports Live mode, unpatched, factor 32 and `skip`, one run each): at 1, 3 and 10 s the lot looks the same in all three, with no objects, sims or textures arriving late. At 0 s all three frames are black, which is the camera fading in. The neighbourhood view was not compared.
- **Catching up at once** (`skip`, tested, not kept): lifting the four-frame cap (`0x4275B0`) and reading exactly the time up to the end frame decodes every frame due in one update. In one run the startup screen closed 0.48 s after loading was done (factor 32: 0.46 s), the neighbourhood screen took 0.8 s instead of 1.05 s, and the neighbourhood view was up at 11.5 s (factor 32: 11.4 s). Factor 32 is within about 0.3 s of the floor the animation sets, below the noise of single runs. An "end when loading is done" mode doesn't fit the neighbourhood and lot screens, which wait at every step, not just at the end.
- Patch 7 on top of 6 couldn't be judged: the machine was busy during those runs (system CPU at 90–100% in one round), and loads to Live ranged from 15 to 50 s.

### Outcome

- **2, mimalloc: on by default.** It is the one patch that saves seconds by day and by night, and it touches no game logic. Memory is watched against the 4 GB that `Sims2EP9RPC.exe` gets (it has the large-address flag; `Sims2EP9.exe` doesn't, and would get 2 GB); mimalloc's purge delay is the knob if memory keeps growing.
- **6, loading-screen animation: an option, the largest gain found.** It saves 9.4 s of 24.6 s to Live and changes only how fast the loading screens' animation plays.
- **5, RefPack decoder: an option.** It is verified equivalent and 1.7 times as fast, but saves only 0.2 s per load here.
- **1, 3 and 4: removed.** None shortens the load with the display on, and the memo would need a correctness argument (first segment wins) for nothing.
- **7, prefetch head only: open.** It needs a benchmark on an idle machine, on top of 6.
- What remains: the segment lock held by the background loader ([Other fixes](#other-fixes)), the prefetch spin and the CPU-bound lot load.

## Other fixes

| Fix | Kind | Gain | Risk |
|---|---|---|---|
| Don't hold the segment lock across `TSPersist_LoadResourceFolders`, or let the main thread work on something else meanwhile | `.asi` | up to 1.75 s warm and 3.1 s cold of main-thread waiting | high: threading |
| DXVK (Vulkan, with its own presentation and pipeline cache) | non-DLL | untested; `Present` doesn't hold back the load with the display on | low to test; changes rendering |
| Stop `AudioRes_FrameSlice` (`0xBE1F96`) spinning: every frame it works through the audio resource queue for 0.5 ms and keeps spinning when the queue is empty, which it was in every load measured | `.asi` | 0.5 ms of main thread per frame: 0.8 s in the neighbourhood load and 0.4 s in the lot load | low |
| Merge Downloads packages (CCMerger) | non-DLL | fewer segments and opens; small warm, more cold | low |
| Exclude the game's Documents and install folders from real-time antivirus scanning | non-DLL | up to 2.4 s the first time after files change | user's choice |

## Community knowledge

- **Shrinking Downloads.** The usual advice is to merge or thin out Downloads, and to remove unused neighbourhoods ([forum thread](https://forums.ea.com/discussions/the-sims-2-en/how-to-make-my-game-running-faster-with-cc/1454339/replies/1454342), [CCMerger](https://modthesims.info/d/648473)). The segment lookup's cost grows with the number of packages, and merging reduces it; the warm-cache measurements show no wall-time effect on this machine.
- **Sims2RPC** has no loading option ([MTS](https://modthesims.info/d/648220/)).
- **TS2 Extender** turns `Groups.cache` off by default ([r4-extender-sims2tools-mermaid.md](r4-extender-sims2tools-mermaid.md)).
- **DXVK** is recommended for long load screens on newer AMD cards ([TS2 Starter Pack](https://voicemxil.github.io/TS2-Starter-Pack)).
- **Graphics Rules Maker** and the 4 GB patch address crashes and texture memory, not load time.
- No existing TS2 plugin replaces the slow paths found here. Sims3SettingsSetter, a TS3 plugin, replaces that game's allocator with mimalloc and its RefPack decoder with a SIMD one ([GitHub](https://github.com/sims3fiend/Sims3SettingsSetter)). TS2's code differs, but the same two ideas apply (patches 2 and 5).

## Still to measure

- **A long mimalloc session:** a play session with `plumb-memory.log`.
- **The main menu.** These runs skip it with `-load`. The startup loading screen comes before it, so patch 6 shortens it too (**inferred**).
- **Patch 6 beyond the first load:** travel between lots, a sub-neighbourhood and Create-a-Sim. `plumb game` can't drive them yet: travel would need the lot-load message posted from a lot, which is untested, and Create-a-Sim a UI message that isn't known.
- **The neighbourhood view after patch 6:** screenshots of the first seconds, as done for the lot.
- **What the prefetch queue holds.** Which resource types it requests, and which object owns `ResPrefetch_PumpFrame`.
- **The lot load's main-thread work.** It is CPU-bound; after the allocator, its largest parts are still to be broken down.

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
- WPR traces (CPU with context switches and ready-thread stacks, file and disk I/O), taken from an elevated shell with the standby list purged for cold runs, read with TraceProcessor: the critical-path table above.
- A/B runs: each run is `plumb game run --profile` with the patch variables set, then two minutes of Live at ultra speed, `plumb game state` and screenshots, then `plumb game stop`. Configurations are interleaved round by round, so drift on the machine spreads over all of them.
