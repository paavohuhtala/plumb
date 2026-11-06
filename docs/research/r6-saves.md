# R6: neighbourhood sim records (Ultimate Collection executable)

How the neighbourhood package records sims: the sim descriptions (`SDSC`), the NID counter (`SCID`) and genetics (`POPS` and `SDNA`). From UC's `Sims2EP9.exe` and the neighbourhood packages of every pack's templates, plus the user's own neighbourhoods, read in place. Tags as in [save-editing.md](../save-editing.md): **Confirmed** (read in the executable), **Seen** (observed in neighbourhood packages), **Inferred**.

## Summary

- An `SDSC` is a header, the sim's **person data** array, its NID, its sim ID, its relation list and a short tail. It holds **no motive levels**. **Confirmed.**
- SimPE's "decay" block is person data `0x5D`–`0x65`, the *decay per day* fields that SimAntics sets (Init Ghost zeroes them). They are not motive levels. **Confirmed.**
- `SCID` holds the neighbourhood's **next-NID hint**, the point where NID allocation starts. It is not always the highest NID + 1. **Confirmed.**
- Genetics are a table of NIDs in `POPS` (`0x2C310F46`). On load the game reads only the `SDNA`s that `POPS` lists, and it never deletes an `SDNA` resource. A neighbourhood therefore collects `SDNA`s that nothing reads, which is why N001 has 272 `SDNA`s and 138 `SDSC`s. **Confirmed** in code; the counts are **Seen**.

## SDSC

`sdsc_Read` `0x82F360`, `sdsc_Write` `0x82E750`:

| Field | Type | Notes |
|---|---|---|
| Format | u32 | `0x71` written by the final game; base-game templates have `0x70`. Below `0x1E` nothing else is read |
| Person-data version | u32 | `0x36` written. It selects how many person-data words are read: `0x20` → 170 (`0xAA`), `0x22` → 179, `0x29` → 195, `0x2A` → 199, `0x2C` → 200, `0x2E` → 204, `0x33` → 228, `0x36` → 231 (`0xE7`). The full table covers versions 1–`0x36`. The Bon Voyage templates also have `0x2D` → 201 and `0x2F` → 204 (**Seen**: the counts that put the NID and a well-formed relation list at the end) |
| Third word | u32 | Written as `0x36`; templates have values such as `0x1C`–`0x20`. Person data is read only when it is nonzero. Its meaning isn't traced |
| Person data | u16 × count | Index *i* at offset `0x0C + 2i`. Words past the count read as 0 |
| NID | u16 | |
| Sim ID | u32 | The character file's `OBJD` GUID |
| Relation list | | `sdsc_ReadRelationList` `0x913C00`: version u32, then for versions 2 and 3 a count and NIDs (the `SREL`s are separate resources) |
| Format ≥ `0x70` | u8 | |
| Format ≥ `0x71` | u32, u32 | Not traced |

- The person-data array is indexed like SimAntics person data. Indices line up with the names in `simantics-asm`'s person-data table: nice `0x02` at `0x10`, cleaning skill `0x09` at `0x1E`, family number `0x3D` at `0x86`, gender `0x41` at `0x8E`. **Seen.** SimPE's fixed offsets are this array plus `0x0C`.
- The "decay" words SimPE reads at `0xC6` are person data `0x5D` hunger, `0x5E` comfort, `0x5F` bladder, `0x60` energy, `0x61` hygiene, `0x63` social, `0x64` shopping and `0x65` fun. SimPE skips `0x64`. They hold negative per-day rates (−120 to −500 in N001's first sim), and BHAVs write them as person data (`Sub - Init Ghost - Motive Decay`, group `0x7F38B8A7`, `0x2027`).
- The reader has no motive block. A sim's motive levels live with its object on the lot (`PERS`, [r3-save-stacks.md](r3-save-stacks.md)). **Inferred**, since `PERS` isn't decoded.
- Older formats (below `0x6F`) read an extra block before the person data. It isn't traced.

## SCID and NID allocation

`SCID` (`0xCC2A6A34`, instance 0) is written by `hood_WriteSCID` `0x829370` and read by `hood_ReadSCID` `0x82A8D0`. It is 14 bytes:

| Field | Type | Value |
|---|---|---|
| Type | u32 | `0xCC2A6A34` |
| Version | u32 | `0xCB` written. Older saves carry the pack's neighbourhood version (`0x6F`, `0x70`, `0xBE`, `0xC2`, `0xCB`, as in `NGBH`) |
| | u32 | 0 |
| Next-NID hint | u16 | The sim-description manager's `+0x18`; its constructor sets it to 1 |

A new sim description gets its NID from `hood_CreateSimDescription` `0x82CEE0`. Let *hint* be the value from SCID and *count* the number of `SDSC`s:

1. Start at *n* = *hint* and step past NIDs that already have an `SDSC`.
2. If *n* ≤ *count*, take *n* and set *hint* to *n* + 1.
3. Otherwise, if *n* moved past *hint*, start again at 1 and take the lowest free NID. *hint* becomes *n* + 1 if *n* ≥ *hint*.

So freed NIDs are reused. Only `SDSC`s count as taken: `SDNA`, `SREL` and memory references to a free NID don't. **Confirmed.**

**Seen:** in the Maxis-built N001–N003, *hint* is one more than the highest NID any resource uses, and every hood the final game has saved has version `0xCB`. Many templates (A001, V001, F002, G002, P001, D001) and played hoods have a *hint* below their highest `SDSC`. The allocator handles that.

## POPS and SDNA

Genetics belong to a separate manager (vtable `0x121EBC8`) whose table maps a NID to its `SDNA`. It is saved as `POPS` (`0x2C310F46`, instance 0):

| Field | Type |
|---|---|
| Version | u32, 1 |
| Count | u32 |
| NIDs | u32 × count |

- `genetics_ReadPOPS` `0x7F9B50` opens `SDNA` (`0xEBFEE33F`, the hood's group, instance = NID) for each listed NID and skips the ones it can't find. `SDNA`s that aren't listed are never read. **Confirmed.**
- `genetics_WritePOPS` `0x7F8E10` writes the table and saves each listed `SDNA`. It deletes nothing. `genetics_Remove` `0x7F9190` only drops the table entry. **Confirmed.**
- `genetics_GetOrCreateSDNA` `0x7F9F70` opens the `SDNA` for a NID, or creates one when it is missing. **Confirmed.**

**Seen** across 20 install neighbourhoods and the user's 8:

- Orphans: `SDNA`s that `POPS` doesn't list (105 of N001's 272). The small templates have the most: 160–254 in E002, A001, M001, D001, F002, P001 and G002.
- A played copy of N001 keeps exactly the template's orphans.
- `POPS` also lists NIDs with no `SDSC` (37 in N001) and NIDs with no `SDNA` (up to 64 in E001).
- B001 has 20 `SDNA` keys that appear twice in the package index, with different contents.

## Sub-neighbourhoods

**Seen** with `plumb survey saves` over the user's 8 neighbourhoods (30 sub-hood packages, 1,351 `SDSC`s), read in place:

- Each sub-hood package has its own `SDSC` set and NID space. 683 of its descriptions have a NID the main package also has, but only 66 of those are the same sim.
- A sim in both packages is the same sim ID under its own NID: 220 sub-hood descriptions name a sim the main package has, 154 of them under another NID.
- The copies differ. None of the 66 same-NID copies is byte-identical to the main one, and only 10 of the 220 have the main copy's person data.

So a sim's copies are matched by sim ID, and each is a separate record. Which copy the game reads when, and whether it copies person data between them when a sim travels, isn't traced.

## NGBH items

**Seen** in the Apartment Life template (`NGBH` `0xCB`): every memory has inventory number 0 (837 of them); 8 of 274 tokens have one, all unique within their slot. A memory is therefore found by its position in its sim's list, not by an inventory number.

## Consequences for save editing

- A sim's `SDSC` edit can't reach its motives. The SimPE "decay" fields are rates, so editing them changes how fast motives fall, not where they are.
- Plumb's invariants should check `POPS` against `SDNA`, not `SDNA` against `SDSC`. Orphan `SDNA`s are normal and harmless.
- A tool that adds a sim must give it a NID that is free in the `SDSC` set and leave `SCID` consistent with the allocator. A stale orphan `SDNA` at that NID is a risk (below).

## Live checks

On a scratch copy of Testilaakso loaded with `plumb game test --keep` and `--reuse`, never saved.

- **`PERS` doesn't override `SDSC` person data.** With the game closed, the household sim's cooking skill (person data `0x0A`) was patched from 400 to 777 in the scratch neighbourhood's `SDSC`. On the household's own lot, a test tree reading the sim's person data returned 777. Before the patch it returned 400, which also confirms the `SDSC` index mapping. **Confirmed** in game.
- **The lot name comes from the neighbourhood `STR#`.** `lot_ReadNameStrings` (`0x820180`) reads `STR#` instance `0x8000 | lot` from the neighbourhood package and sets the lot's name from entry 1 and its description from entry 2 in the current language, each only when non-empty; `lot_WriteNameStrings` (`0x81ED50`) writes them back. **Confirmed** by RE. With that `STR#`'s name set to one string and the `LTXT`'s to another, `loadLot` found the lot by the `STR#` name and not by the `LTXT` one. **Confirmed** in game.

The scratch packages were rewritten with the edited resource stored uncompressed and the directory entry and hole index dropped, and the game loaded them. **Confirmed** in game.

## Open

- When a new sim takes a NID whose orphan `SDNA` is still in the package, `genetics_GetOrCreateSDNA` opens the old resource. Whether CAS or birth then overwrites its genes isn't traced. It needs a code trace or a live test.
- Which code calls `genetics_Remove`, and whether deleting a sim in game removes its `POPS` entry.
- Which sub-hood copy of a sim the game reads while the sim is there, and whether travel copies person data between copies.
- What the third `SDSC` header word means. The format-`0x71` tail words and the pre-`0x6F` block aren't traced.
- Which copy of a key listed twice in the index the game reads (B001).
- Which language entry the lot name uses when the game's language has none.
