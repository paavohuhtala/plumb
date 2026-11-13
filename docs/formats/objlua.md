# objLua / globalObjLua — compiled Lua scripts

Two resource types, introduced with Nightlife:

| Type | SimPE short | Game file extension | Meaning |
|---|---|---|---|
| `0x9012468B` | OLUA | `.objLua` | Object script: a named chunk run on demand (e.g. by primitive 0x7E) |
| `0x9012468A` | GLUA | `.globalObjLua` | Global script: loaded once into the shared Lua state, defines libraries/classes (e.g. `GlobalObjManager`, `Neighbor`, `Motives`) |

The payload is a standard **Lua 5.0** precompiled chunk. The `lua50` crate reads and writes it byte-exact, disassembles it and decompiles it; `plumb_resources::Olua` is the container. `plumb resource read` shows an OLUA or GLUA resource as decompiled source (`--syntax disasm` for the instruction listing, whose format is in the `lua50::disasm` module docs; the listing is also what a chunk the decompiler cannot read shows, with where it stopped in the note), while `plumb unpack` still writes the resource raw.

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

- Every chunk is stripped the way `luac -s` strips: the main function's source name is `=(none)` (Maxis compiled from strings rather than files), nested functions carry no source of their own, and no function has line-info, local-variable or upvalue-name entries. `plumb survey lua` over all 4,641 package resources and 37 loose files finds 645 distinct chunks (70 to 25,770 bytes), 1,089 functions nested at most 3 deep, and no vararg function. They use 32 of the 35 opcodes; `SETUPVAL`, `POW` and `CLOSE` never occur. Container version is 0 in every package resource.
- Instructions are 32-bit: opcode in the low 6 bits, then C (9 bits), B (9 bits), A (8 bits) from low to high; `Bx` = B:C (18 bits), `sBx` = `Bx − 131071` (SimPE's `Bias`).

SimPE writes every string with length `len + 1` and a NUL, even an empty or absent one. Lua 5.0 writes length 0 for an absent string, so SimPE is not byte-exact for stripped chunks. `lua50` keeps an absent string and an empty one apart, so a chunk reads and writes to the same bytes.

### The `lua50` reader

- It accepts exactly the 22-byte header above, and rejects anything else (another version, byte order or number format) as a bad header.
- A function is the fields of `ldump.c` in order: source, line defined, upvalue count, parameter count, vararg flag (0 or 1), stack size, line info, locals, upvalue names, constants, nested functions, code. Counts are non-negative `i32`s and are checked against the bytes left before anything is allocated; nesting is limited to 200 levels.
- A nested function's source is stored absent when it equals its parent's.
- Instruction words with an opcode of 35 or more are kept as raw words.
- Stripping (`Chunk::strip`) is `luac -s`: sources become `=(none)` and debug arrays are emptied.
- Constant operands (RK) of 250 and above index the constant table at `x - 250`, so a function with more than 250 constants loads the rest with `LOADK`; `SETLIST` stores 32 items per instruction.

### The decompiler

`lua50::decompile` writes source that `luac -s` of Lua 5.0.3 compiles back to the chunk's bytes. `plumb survey lua --oracle <luac>` checks that for every distinct chunk of the install: all 645 compile to identical bytes. Source forms that give the same bytes are interchangeable, so it writes the plainer one.

`luac` is a one-pass compiler, so the decompiler reads the shapes it emits instead of analysing a general control-flow graph:

- **Registers.** The active locals take the first registers and a statement's temporaries the ones above, each freed as the instruction using it is coded. A value written to the first free register is a temporary on a virtual stack until the code shows it is a local: it is read out of stack order, twice or as a copy of a local (which the compiler would not copy), a statement completes above it, the registers the following code uses leave its register occupied, or the block ends.
- **Conditions.** A run of `EQ`, `LT`, `LE` or `TEST` with their `JMP`s is a graph of nodes with two exits each; neighbours sharing exits merge into `and`, `or` and `not` forms. The same run is an `if`, `while` or `until` condition, or an expression computed into a register: tests copy the register they test, the last operand is a leaf, and a comparison becomes a boolean through a `LOADBOOL` pair. Which one it is follows from the registers: a value that lands where the leaf pushes and is used afterwards is an expression.
- **Statements.** `if` with an else is a forward `JMP` ending the block (`luac` emits it even after `return`); `while` is a `JMP` to a condition coded after the body; `repeat` has no marker at its start, only a conditional jump back; numeric `for` is `SUB A A A+2; JMP` to a `FORLOOP`; generic `for` is `TFORPREP` to a `TFORLOOP`; `break` is a jump to the loop's end.
- **Jump threading.** A jump pending at the next emitted `JMP` is sent to that jump's target, so the exits of an `if` that ends a block, or sits before a `break` or a `while`, land past the block. The decompiler ends the block at the `JMP` they were sent past.
- **Constructors.** Fields written `[k] = v` are not counted in the hash size `NEWTABLE` gets, so a table is written with as many `name = v` fields as its size says and the rest as `["k"] = v` or, for a local, as assignments after it.
- **Layout.** `luac -s` keeps each function's starting line, so the text puts every function on the line it started on, adding blank lines where the original had more than the layout needs. When the original packed more lines than the layout can match, tables and the functions in expressions go on one line, then every statement. The header comment (`-- OLUA <name>`) goes first unless a function starts on line one, and last then.

Locals are named `l1`, `l2`, parameters `a1`, `a2`; a nested function appends `_<depth>` to the names it declares so they never shadow the upvalues it uses. Nothing else is prettified: `a.b` for identifier keys, `function T.f(a1)` and `local function`, `elseif` and `a ~= b` are the only forms that differ from the bytes' literal reading.

## Keys and naming

- **Group:** `0xFFFFFFFF` (local group) for every UC OLUA/GLUA resource.
- **Instance:** has `0xFF` in the top byte, like SimPE's `InstanceHash` (CRC-24 of the lowercased name OR `0xFF000000`), but it does **not** equal `InstanceHash(name)`, nor the hash of the name with either extension, upper-cased or as-is. The algorithm is unknown.
- **Resource ID (high instance):** also a 32-bit value that is not the CRC-32 of the name in any of those variants. Unknown.
- SimPE's synthetic keys for loose files use `InstanceHash(filename)` and `SubTypeHash(filename)` (CRC-32); those are SimPE's own invention.

Since lookups go by the script name inside the resource (primitive 0x7E names the script; Lua code calls global objects by name), the keys may not matter to the game. If they do, mods that add scripts must reproduce Maxis' hash. Open question for R3.

## In the index

The index (`plumb-db`) derives from every OLUA and GLUA its script name, as a name of kind `lua`, and what its functions touch, from `lua50::facts`: the globals and fields read and written, the functions called and the SimAntics slots addressed by constant (`GetTemp(3)`). The pass follows which register holds which global or field path inside each function and forgets everything at a jump target, so it reports less than the code does, never more.

- **Scripts are found by name**: `plumb:lua/<script name>` names the script the game's Lua state knows by that name. Only the newest pack's `ObjectScripts.package` loads, and of two scripts with a name the later entry wins, so a name resolves among the game layer's winners alone. A mod's OLUA or GLUA never takes part, and `read`, `resolve`, `overrides`, `references` and the mod listing say it never loads. An OLUA or GLUA key names the same script.
- **Trees run scripts through STR# entries**: primitive `0x7E` names a STR# (usually `0x130`, in the private, semi-global or global group its flags say) and an entry. A tree's reference to the STR# is `lua` when the entry's string names an objLua script, and `lua inline` when the entry's description is the source, which runs as `<entry string>_0x<group>`. The index keeps each entry of those tables, so a tree's reference continues to the script its entry names and a script lists the trees running it.
- **Scripts use scripts through globals**: a script uses another when it reads a global the other assigns, or, for an OLUA, the global of its own name. A script's callees are the scripts defining the globals it reads, then the engine functions it calls (joined with `docs/research/data/lua-api.json`, labelled `Owner.f`); its callers are the scripts reading what it defines and, for an OLUA, the trees running it.
- **Resolved at query time**: references from a tree to its STR# go through the same group logic as other string references, so a private table is the running object's own; a reference from shared code to a private table has no target.

## Relationship to SimAntics

- Primitive `0x7E` (Lua) runs either a named objLua script or Lua source stored in a STR# (PJSE names STR# instance `0x130` "Lua scripts" and `0x133` "Lua properties"). Operand layout: see the primitive catalogue.
- globalObjLua scripts define shared Lua libraries and classes. The full engine API registered into Lua is an R3 deliverable.
