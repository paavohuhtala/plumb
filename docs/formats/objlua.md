# objLua / globalObjLua — compiled Lua scripts

Two resource types, introduced with Nightlife:

| Type | SimPE short | Game file extension | Meaning |
|---|---|---|---|
| `0x9012468B` | OLUA | `.objLua` | Object script: a named chunk run on demand (e.g. by primitive 0x7E) |
| `0x9012468A` | GLUA | `.globalObjLua` | Global script: loaded once into the shared Lua state, defines libraries/classes (e.g. `GlobalObjManager`, `Neighbor`, `Motives`) |

The payload is a standard **Lua 5.0** precompiled chunk. The toolchain does not need to decompile it (Lua is handled via externs and `.lua` sources), but it must read the container, list script names for cross-referencing, and round-trip the bytes.

Sources: SimPE `external/SimPE/fullsimpe/SimPe Extended Filehandlers/OLuaWrapper.cs` (container + a full Lua 5.0 chunk parser/disassembler), `ObjLuaLoader.cs` (loose-file loader), `OLuaOperators.cs` (opcode table), and the expansion flags in `fullsimpe/__Data/expansions.xreg`. **UC** marks facts from a spot check of the Ultimate Collection install (3,995 OLUA and 646 GLUA resources in the `ObjectScripts.package` files, plus the loose files in Nightlife).

## Where they live

- **Nightlife** (`Double Deluxe/EP2/TSData/Res/ObjectScripts/` in UC): 37 loose files named `<ScriptName>.objLua` / `<ScriptName>.globalObjLua`, holding the **bare** Lua chunk (they start with `1B 4C 75 61`).
- **Later packs** (Business onward, e.g. `Apartment Life/TSData/Res/ObjectScripts/ObjectScripts.package`): resources inside a package, wrapped in the container below.
- SimPE's `expansions.xreg` marks packs that "come with a Lua folder" (flag bit 2): Nightlife and every later EP. `ObjLuaLoader` scans `TSData/Res/ObjectScripts/*.globalObjLua` and `*.objLua` in each such pack and wraps each loose file in a synthetic resource. It does **not** read `ObjectScripts.package`, which the game evidently also loads.

How the game merges loose files and package resources across packs (override order, name collisions) is an R2/R3 question.

## Container (package resources)

No 64-byte filename header (unlike most coding resources).

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 4 | resource version | UC: always 0 |
| 4 | 4 | name length *n* (i32) | |
| 8 | *n* | script name | No NUL terminator (UC: none of 4,641 names contain a NUL). This is the name scripts are looked up by |
| 8 + *n* | … | Lua 5.0 chunk | to end of resource |

SimPE builds the same container (version 0, name = file name **including** the extension) when it wraps loose files. Real package resources use the bare script name without an extension (UC: e.g. `NoiseCollector`, `Vacation - RemoveSimFromParty`, `GardenClubFunctions`). SimPE shows the name in resource lists.

## Lua 5.0 chunk

All UC chunks share one header, which is the stock Lua 5.0 header for 32-bit little-endian x86 with double numbers:

| Offset | Bytes | Meaning |
|---|---|---|
| 0 | `1B 4C 75 61` | signature `ESC "Lua"` (SimPE stores it as the u32 `0x61754C1B`, also the ID of SimPE's obsolete SLUA type) |
| 4 | `50` | version 5.0 |
| 5 | `01` | little-endian |
| 6 | `04` | sizeof(int) |
| 7 | `04` | sizeof(size_t) |
| 8 | `04` | sizeof(Instruction) |
| 9 | `06` | SIZE_OP (opcode bits) |
| 10 | `08` | SIZE_A |
| 11 | `09` | SIZE_B |
| 12 | `09` | SIZE_C |
| 13 | `08` | sizeof(lua_Number), a double |
| 14 | 8 bytes | test number `31415926.535897933` (`B6 09 93 68 E7 F5 7D 41`) |

Then the main function prototype, recursively: source name (size_t length including NUL, then bytes; length 0 means none), line defined (int), upvalue count, parameter count, is-vararg flag, max stack size (one byte each), then the line-info array, local-variable array, upvalue-name array, constants, nested prototypes and code (each a u32 count followed by entries). Constants are tagged: 0 nil, 3 number (8-byte double), 4 string. This is exactly what SimPE's `ObjLuaFunction.Unserialize` reads and matches the Lua 5.0 `ldump.c` order.

UC observations:

- The source name of the loose Nightlife chunks is `=(none)`, so Maxis compiled from strings rather than files. In the chunk inspected (`AttractionScore.objLua`) the main function has empty line-info and local-variable arrays, i.e. debug info is stripped. Whether that holds for every script is unchecked.
- Instructions are 32-bit: opcode in the low 6 bits, then C (9 bits), B (9 bits), A (8 bits) from low to high; `Bx` = B:C (18 bits), `sBx` = `Bx − 131071` (SimPE's `Bias`).

SimPE writes every string with length `len + 1` and a NUL, even an empty or absent one. Lua 5.0 writes length 0 for an absent string, so SimPE is not byte-exact for stripped chunks. We should treat the chunk as an opaque blob and parse it only for analysis.

## Keys and naming

- **Group:** `0xFFFFFFFF` (local group) for every UC OLUA/GLUA resource.
- **Instance:** has `0xFF` in the top byte, like SimPE's `InstanceHash` (CRC-24 of the lowercased name OR `0xFF000000`), but it does **not** equal `InstanceHash(name)`, nor the hash of the name with either extension, upper-cased or as-is. The algorithm is unknown.
- **Resource ID (high instance):** also a 32-bit value that is not the CRC-32 of the name in any of those variants. Unknown.
- SimPE's synthetic keys for loose files use `InstanceHash(filename)` and `SubTypeHash(filename)` (CRC-32); those are SimPE's own invention.

Since lookups go by the script name inside the resource (primitive 0x7E names the script; Lua code calls global objects by name), the keys may not matter to the game. If they do, mods that add scripts must reproduce Maxis' hash. Open question for R3.

## Relationship to SimAntics

- Primitive `0x7E` (Lua) runs either a named objLua script or Lua source stored in a STR# (PJSE names STR# instance `0x130` "Lua scripts" and `0x133` "Lua properties"). Operand layout: see the primitive catalogue.
- globalObjLua scripts define shared Lua libraries and classes. The full engine API registered into Lua is an R3 deliverable.
