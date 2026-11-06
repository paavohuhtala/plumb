# R3: TTAB items and interaction flags (Ultimate Collection executable)

How UC's `Sims2EP9.exe` reads TTAB items and what it does with their flags. Behaviour only. **Verified** means read from the code, with the condition; **inferred** means a reading that still needs code or an in-game test; **open** means not found.

Names in quotes are Edith's: the executable contains Edith's tab-separated TTAB item export, which prints every field and flag under its own label next to the getter that reads it. That export gives the label of every bit it prints (**verified** pairing of label and bit).

## Summary

- The item reader stores `flags` and `flags2` as one 32-bit word, `flags | flags2 << 16`. Bit numbers below use that word: bits 0–15 are `flags`, 16–31 are `flags2` bits 0–15.
- On load, formats `0x44`–`0x51` have bits 4 and 6 (children, adults) inverted. Nothing else is converted: bit 5 is not flipped, formats `0x3F`–`0x43` and `0x53` are not flipped, and the old pet bits are not remapped. **Verified.**
- Who may use an interaction: the Sim's age and species select exactly one bit; the interaction is available only if that bit is set. Young adults use the adult bit. **Verified.**
- The field after `ui display type` is "Facial Anim Type" (from `0x46`), then "Mem Iterative Mult" (f32, from `0x4A`), then icon GUID and "Icon table Index" (from `0x4C`). PJSE's order and names after `ui display type` are wrong; see [Item layout](#item-layout). **Verified.**

## Item layout

The reader picks a layout from the TTAB format (header word at `0x44`), comparing unsigned. **Verified.**

Formats up to `0x43`: action (u16), guard (u16), motive entry count (i32), flags (u32), string index, attenuation code, attenuation value (f32), autonomy, join index (each 32-bit), then the motive entries. No flag conversion.

Formats from `0x44`:

| Field | Type | Present | Notes |
|---|---|---|---|
| action | u16 | all | "Action Tree" |
| guard | u16 | all | "Check Tree" |
| motive counts | i32 × N | < `0x54` | N = 7 below `0x53`, 11 at `0x53` |
| flags | u32 | all | `flags` then `flags2`. Below `0x52`, bits 4 and 6 are inverted after reading |
| string index | i32 | all | |
| attenuation code | i32 | all | "Attenuation" |
| attenuation value | f32 | all | "Custom Attenuation" |
| autonomy | i32 | all | "Autonomy Threshold" |
| join index | i32 | all | "Join Index" |
| ui display type | u16 | ≥ `0x45` | "UI Display type"; 0 when absent |
| facial anim type | i32 | ≥ `0x46` | "Facial Anim Type"; 3 when absent, 2 in a new item |
| mem iterative mult | f32 | ≥ `0x4A` | "Mem Iterative Mult"; 0.5 when absent |
| icon GUID | u32 | ≥ `0x4C` | "Icon GUID"; 0 when absent |
| icon table index | i32 | ≥ `0x4C` | "Icon table Index"; 1 when absent |
| motive data | | all | groups below `0x54`, human and animal tables from `0x54` |

Byte sizes are the same as the current spec's, so parsing doesn't change, only the names: PJSE's "model table id" at `0x46`–`0x49` is the facial anim type, at `0x4A`/`0x4B` PJSE reads the mem iterative mult (hence 0.5) as "model table id" and the facial anim type as "facial animation id", and from `0x4C` its "object type" is the icon GUID and its "model table id" the icon table index. **Verified.**

Motive entries are read as min, delta, type, and an entry is stored only if min or delta is nonzero. **Verified.** The tree-table name is read only from format `0x47`; the `0x46` trailer some copies carry is ignored (**verified** for the version check; what the name is used for is open).

## Who may use an interaction

The Sim's age class comes from person data `0x3A` (age), `0xBA` (species) and `0xAF` (young adult). The class maps to one flag bit. **Verified:**

| Sim | Condition | Bit | Flag |
|---|---|---|---|
| baby | human, age < 2 | 16 | `flags2` bit 0 "Babies" |
| toddler | human, age 2 | 9 | "Toddlers" |
| child | human, age 3–15 | 4 | "Children" |
| teen | human, age 16–18 | 11 | "Teens" |
| adult, young adult | human, age 19–50 | 6 | "Adults" |
| elder | human, age ≥ 51 | 10 | "Elders" |
| puppy | big or small dog, age < 19 | 24 | `flags2` bit 8 |
| kitten | cat, age < 19 | 25 | `flags2` bit 9 |
| adult big dog | species 1, age 19–50 | 12 | |
| elder big dog | species 1, age ≥ 51 | 26 | `flags2` bit 10 |
| adult small dog | species 2, age 19–50 | 28 | `flags2` bit 12 |
| elder small dog | species 2, age ≥ 51 | 29 | `flags2` bit 13 |
| adult cat | species 3, age 19–50 | 13 | |
| elder cat | species 3, age ≥ 51 | 27 | `flags2` bit 11 |

Any other species value counts as an adult human. The check is `(bit & flags & 0x3F013E51) != 0`. **Verified.**

Consequences:

- After load-time conversion the bits mean the same in every format. A `0x44`–`0x51` item with neither bit 4 nor 6 set in the file is available to children and adults; a `0x3F`–`0x43`, `0x53` or `0x54`+ item without them is available to neither. **Verified.** UC data agrees for `0x53`: its pet-only interactions carry no human age bit.
- Old formats have no separate pet age bits: bit 12 is adult big dogs and bit 13 adult cats in every format. Elder, small-dog, puppy and kitten bits exist only in `flags2`, so an old-format interaction is never available to those Sims. **Verified.**
- An interaction with no bit for the Sim fails before the guard runs.

The same check gates the pie menu, autonomy and pushes from Push Interaction, which all go through one availability evaluator (below). The autonomous candidate list applies it too, before any evaluation. **Verified.**

## Availability evaluation

One evaluator decides whether an interaction is available. It is used for the pie menu, autonomy, Push Interaction and Idle for Input. In order (**verified**):

1. Fail unless the Sim's who-bit is set (above).
2. If the Sim is a visitor (person data `0x20` person type ≠ 0), fail unless bit 0 "Visitors" is set.
3. Fail if the target object refuses (two target checks, one taking the autonomous flag; meaning not traced).
4. Fail if `flags2` bit 1 "Parental Control" is set and simulator global `0x23` (parental control) is nonzero.
5. Debug-only, bit 7 "Debug Only": an autonomous evaluation always fails it. A user evaluation fails it too, except when an engine debug switch is on and the target has flag `0x2000`, in which case only debug-only interactions stay available. **Inferred:** the switch is the testing-cheats mode and the flag marks a shift-click.
6. If still available and the interaction has a guard, run the guard; its result decides.

Autonomy adds one condition before evaluating: the Sim's person data `0x24` (autonomy level) must be at least the interaction's autonomy threshold. **Verified.**

**Confirmed** in game (suite `ttab`, which reads availability through Push Interaction (`0x0D`): it runs this evaluator and, when the item isn't available, takes its false exit with reason 2 in Me's object data `0x34`):

- An item with the Sim's who-bit is available; without it, it isn't. Formats `0x44`–`0x51` invert bits 4 and 6: there an item with neither stored bit is available to an adult and one with `not_adults` isn't; in `0x53` an item with neither bit isn't.
- A visitor (person type, person data `0x20`, non-zero) needs bit 0; a resident doesn't.
- With simulator global `0x23` set, a Parental Control item isn't available; with it clear it is.
- A Debug Only item isn't available to a push of priority "user" with testing cheats off.
- Push Interaction runs the guard only with its operand flag `force_check_tree` (`b3&0x20`): without it a guard that returns false doesn't stop the push; with it, a false guard does and a true one doesn't.
- The target object can be out of the world, and of type `normal` or `sim_type`.

## Other flags

| Bit | Mask | Label | What the engine does | Status |
|---|---|---|---|---|
| 0 | `flags` `0x0001` | Visitors | Required when the Sim is a visitor | **Verified** |
| 1 | `0x0002` | Can Join | When a Sim's active interaction has it, other Sims get a join entry (pie menu and autonomy) running the item at that interaction's join index. In group autonomy it also multiplies the score by the leader or member joinable tuning | **Verified** |
| 2 | `0x0004` | Run Immediate | Push Interaction skips its queue-limit checks for it. Push Interaction's operand bit `b3&0x04` has the same effect and also lets Idle for Input start the interaction at once; this TTAB bit doesn't | **Verified**; other effects open |
| 3 | `0x0008` | — | No getter, not in Edith's export, no test found. Doesn't change availability (**confirmed**, suite `ttab`) | likely unused |
| 5 | `0x0020` | — | Has a getter (`ttabItem_GetFlagBit5` `0x874E10`); not in Edith's export. No virtual call through its slot on a TTAB item and no inlined test of the bit was found. UC sets it on receiving or joining halves of socials ("Be Called Over", "Answer", "Join …", "Watch …"). Doesn't change availability (**confirmed**, suite `ttab`), and its getter wasn't called once in about 600 frames of autonomy at ultra speed with two Sims, while the Allow On Self getter ran 40,756 times (**confirmed**, breakpoint count) | likely unused |
| 7 | `0x0080` | Debug Only | See step 5 | **Verified** |
| 8 | `0x0100` | Auto First Select | Copied onto the queue entry; use not traced | partly |
| 14 | `0x4000` | Allow SubQueue | Copied onto the queue entry. Nested interactions are offered only while the Sim's active interaction has it | **Verified** |
| 15 | `0x8000` | Type SubQueue | The interaction goes to the sub-queue: offered only when the active interaction allows it and the sub-queue holds fewer than 5. Other interactions need a main queue under 7 entries, unless a queued entry has priority below 50 | **Verified** |
| 17 | `flags2` `0x0002` | Parental Control | See step 4 | **Verified** |
| 18 | `flags2` `0x0004` | Affects Ownership | When the interaction runs on a non-Sim object whose OBJD field `0x19` (ownership flags) has bit 0, the Sim's ownership of the object goes up by 1, to at most 100 | **Verified** |
| 19 | `flags2` `0x0008` | Reset Motive Decay | Starting an interaction from the main queue always empties the Sim's list of motive changes, the per-hour deltas that Set Motive Change (`0x1D`) adds (`person_StartMainInteraction`). Starting one from the sub-queue empties it only when the item has this bit (`person_StartSubQueueInteraction`) | **Verified** |
| 20 | `flags2` `0x0010` | Allow On Self | Autonomy skips a candidate whose target object is the Sim itself unless the item has it (`autonomy_EvaluateCandidates`). Whether the pie menu checks it too was not traced | **Verified** for autonomy |
| 21 | `flags2` `0x0020` | Override Disable | Getter exists (`ttabItem_GetOverrideDisable` `0x874F70`); no virtual call through its slot on a TTAB item and no inlined test of the bit was found. Doesn't change availability, and the getter wasn't called during the same autonomy run as bit 5 (**confirmed**) | likely unused |
| 22 | `flags2` `0x0040` | — | The icon GUID and icon table index apply only when it is set | **Verified** |
| 23 | `flags2` `0x0080` | Preferred by Furious | If the Sim is furious, autonomy multiplies the score by "autonomy preferred furious interaction tuning" (default 2) | **Verified** |
| 30–31 | `flags2` `0x4000`, `0x8000` | — | No getter, outside the who mask | open; likely unused |

## Fields

- **Attenuation:** code 0 uses the stored value, 1 a constant, 2–4 engine tuning values. Moderate and high have separate values for visitors. **Verified.**
- **Autonomy threshold:** autonomy considers an interaction only when the Sim's autonomy level (person data `0x24`) is at least this. A getter also tests it for > 99, use not traced. **Verified** for the first part.
- **Join index:** used for join entries (Can Join above). `0xFFFFFFFF` means none. **Verified.**
- **UI display type** and **Auto First Select:** copied onto the queue entry; their use is open.
- **Facial anim type** and **mem iterative mult:** read and exported; their users are not traced.
- **Human motive groups:** groups are indexed by age class (0 adult, 1 child, 2 toddler, 3 teen, 4 elder). Babies and young adults use group 0. **Verified** for the lookup; the animal table index is presumably class − 5 (open).

## Legacy layout

A TTAB without the `0xFFFF 0xFFFF` magic is read in an older layout: i16 item count, i16 format, then a u32 if the format is 9 or more, then the items, read with that format (so through the `≤ 0x43` item layout). Formats below 8 make the read fail. **Verified** (`ttab_Read`).

UC has 68 such resources, four per pack: the tree tables of `Controller - Light`, `Controller - NPC`, `Controller - Scenarios` and `Job Finder` (instance `0x81`). Each is the 64-byte filename followed by `00 00 08 00`, an empty table of format 8. These are the only TTABs the source-tree form can't express, which is why they stay raw.

## Next steps

- Bit 5 and Override Disable: no reader in autonomy or Push Interaction. The pie menu itself (a user click) wasn't exercised, since the harness can't click.
- Whether the pie menu checks Allow On Self.
- The queue-entry use of Auto First Select and UI display type.
- What the target-object checks in the evaluator test, and whether the debug switch is the testing-cheats mode.
