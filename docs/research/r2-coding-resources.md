# R2: coding resource corpus survey (Ultimate Collection)

Produced by `plumb survey resources` over every package of a UC install (all 17 packs). It parses each TTAB, TTAs, STR#, CTSS, OBJD, OBJf, BCON, GLOB, TPRP and TRCN with `plumb-resources`, serializes it again and compares bytes. Counts are per stored copy, as in [r2-bhav-corpus.md](r2-bhav-corpus.md). Statistics for the user's Downloads are kept out of the repo.

## Round trip

| Type | Copies | Parse errors | Byte mismatches | Kept opaque |
|---|---:|---:|---:|---:|
| TTAB | 24,401 | 0 | 0 | 68 (4-byte stubs) |
| TTAs | 25,841 | 0 | 0 | |
| STR# | 283,318 | 0 | 0 | 141 (`0xFFF6`) |
| CTSS | 42,614 | 0 | 0 | |
| OBJD | 117,425 | 0 | 0 | |
| OBJf | 116,680 | 0 | 0 | |
| BCON | 199,601 | 0 | 0 | |
| GLOB | 43,032 | 0 | 0 | |
| TPRP | 6,344 | 0 | 0 | |
| TRCN | 2,336 | 0 | 0 | 155 (legacy header) |

Every resource of these types in a local mod collection round-trips too. Together with the BHAV survey this satisfies milestone 1's gate for the coding resources.

"Kept opaque" means the parser recognises the structure but stores the body as bytes. Partly decoded structures that are kept as trailing bytes inside an otherwise parsed resource are listed below.

## Layout variants

All match the specs in `docs/formats/`; the UC-wide counts are larger than the specs' `objects.package` spot checks.

- **TTAB:** formats `0x3F`–`0x55` (no `0x52`). Table name: u32 length 15,029, u8 length 6,419, none 2,885. 17 copies keep unexplained bytes before their name (the format-`0x48` "Reaction Interaction Table" anomaly in [ttab.md](../formats/ttab.md)).
- **STR#:** `0xFFFD` 280,827, `0xFFFF` 2,074, `0xFFFE` 193, `0xFFF6` 141, `0x0000` 83. Every `0xFFFF` table is empty, in mods as well, so its entry layout remains unconfirmed. 5,092 copies end in `0xA3` filler; 138 contain strings that aren't valid UTF-8; 2,318 interleave languages.
- **TTAs / CTSS:** always `0xFFFD`. CTSS has one copy with trailing zero bytes instead of `0xA3` filler.
- **OBJD:** versions `0x8B` 22,843, `0x8C` 88,782, `0x8D` 5,800. 86 copies have a length word that doesn't fit the resource (kept as trailing bytes); in 9 more the trailing name differs from the filename.
- **OBJf:** 235 copies are the all-zero variant (magic 0, count 0, 64 zero bytes kept as trailing).
- **BCON:** the flag bit is set in 70,869 copies (36%). No BCON has bytes after its values.
- **GLOB:** u8-length name at instance 1: 40,483; u8-length name padded with `0xA3` to a 256-byte body at instance `0x80`: 2,355; C string at instance `0x80`: 194. No other combination occurs.
- **TPRP / TRCN:** `objects.package` has none, but UC carries them in the stuff packs' `SPObjects.package`, the `Overrides.package` files and objects embedded in template-neighbourhood lots. TPRP versions `0x3F`–`0x55`, all in the modern layout. TRCN: 155 legacy-header copies, the rest modern with versions `0x3F`–`0x55`.

## Follow-ups

- Decode the legacy TRCN layout and STR# `0xFFF6` only if a tool needs their contents; both round-trip as bytes.
- Compare TPRP label counts with the arg/local counts of the BHAV they label (needs a cross-resource pass over the override database, milestone 3).
- In-game checks: whether GLOB C-string objects resolve their semi-globals, and whether the game shows UTF-8 strings correctly in every language.
