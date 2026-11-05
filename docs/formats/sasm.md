# `.sasm` — SimAntics assembly

A lossless text form of BHAV resources ([bhav.md](bhav.md)). `plumb package disasm` writes it and `plumb package asm` reads it; assembling the disassembly of any BHAV gives back the identical bytes. Implementation: `crates/simantics-asm`.

The syntax is a conventional one-instruction-per-line assembly, written to look like the Sima language where the two overlap (`me`, `.field[…]` access, `=`/`+=`/`==` operators, `//` comments, `true`/`false` exits). It is specific to BHAVs: other coding resources get TOML text forms.

## Example

```
bhav 0x0119 "Wait For Notify" {
    format 0x8009
    args 2
    locals 0
    tree_version 0x00000008

    param[1] == 0                                else n5  unused(b8: 0x11, b10: 0x02, b11: 0xFD)
    me.data.hurry_speed > 0                      -> true else n9
n2:
    idle_for_input(ticks: param[0])
n3:
    me.data.flags.has_flag(notified_by_idle_for_input) else n6
    me.data.flags.clear_flag(notified_by_idle_for_input) -> true
n5:
    idle_for_input(ticks: param[0], block_push: 1) -> n3
    …
n9:
    me.motive.hunger < -99                       -> true else n10
    …
}
```

With the object's resources at hand, attributes, constants and calls read by name too:

```
    call.v1 semiglobal "Function - Init - Television" temps
    me.data.category = category[0]
    me.semi_attr.base_break_percentage = tuning_repair[0]
    me.semi_attr.fun_inc_mod = private.tuning[3]
    animate_sim(anim: 124, table: global_adult, ik_object: stack.id) -> n9 else n9  // "a-react-annoyed-sigh-standing"
```

## Lexical rules

- Free-form: whitespace and line breaks separate tokens anywhere. `//` starts a comment that runs to the end of the line.
- Integers are decimal or `0x` hexadecimal, optionally negative. Fields accept any spelling in range; 16-bit words accept −32768…65535.
- Byte strings are `[` two-digit hex bytes `]`, e.g. `[04 00 1A]`.
- Quoted strings hold printable ASCII; `\"`, `\\` and `\xNN` (any other byte) are the escapes.

## Blocks and header

A file is a sequence of `bhav <instance> "<name>" { … }` blocks. The instance is the resource instance (u32); the group is not part of the block and comes from the context (the `--group` of `plumb package asm`, or the source tree). In a [source tree](source-tree.md#allocated-instances) a block can leave out the instance, `bhav "<name>" { … }`, and `plumb build` allocates one; `plumb asm` needs it. The name is the 64-byte filename field up to its first NUL.

Header fields come first, each at most once:

| Field | Default | Notes |
|---|---|---|
| `format` | `0x8009` | Decides target width, operand count and which other fields exist ([bhav.md](bhav.md#format-versions)) |
| `args`, `locals` | 0 | A count, or names: `args sim, _, target` declares three parameters, the first and last named ([Names](#names)) |
| `tree_version` | 0 | u32 |
| `tree_type` | 0 | |
| `header_flag` | 0 | |
| `cache_flags` | 0 | Only in format 0x8009 and later |
| `filename_tail` | none | Bytes stored after the name's NUL, trailing zeros omitted |
| `trailing` | none | Bytes after the last node, exactly as stored |

The disassembler always prints `format`, `args`, `locals` and `tree_version` and the others only when they are not at their default.

## Nodes

```
[label:] instruction [-> true_target] [else false_target] [unused(bN: 0xVV, …)]
```

- **Order** is meaningful: nodes are numbered in the order they appear, and node 0 is the entry point. The numbering is part of the BHAV, because error dialogs and saved games refer to node indices, so the disassembler keeps the stored order.
- **Targets**: without `->` the true branch falls through to the next node; without `else` the false branch goes to `error`, the usual target of a primitive's failure branch. A target is a label, one of the exits `true`, `false`, `error`, or `invalid(0x…)`, which stores any other value verbatim: an index past the last node, or a value the format gives no meaning (8-bit `0xFC`, 16-bit `0xFFFF`). The last node can't fall through.
- **Labels** go on the line before a node, or before the instruction on the same line. The disassembler labels only nodes that an explicit target names, as `n<index>`, so the index of every jump target stays visible. `true`, `false`, `error`, `invalid`, `else` and `unused` can't be labels.
- **Node versions** follow the mnemonic directly: `call.v1`, `dialog.v2`, `expr.v1 …`. Version 0 is not written; formats below 0x8005 have no version byte.
- **`unused(b3: 0x20, …)`** keeps the operand bits a decoded form doesn't cover, by operand byte (`b0`–`b15`, within the node's 16-byte operand block), listing only bytes where such bits are set. Bits a field covers read as 0 there. For Expression and calls these are positions the interpreter never reads; editors leave earlier operands behind when a node changes primitive. For primitives they are bits no known field describes, which can include fields the game reads but no decoder knows yet (`plumb survey sasm` lists them per primitive and byte).

### Instructions

| Form | Meaning |
|---|---|
| `<lhs> <op> <rhs>` | Expression (primitive 0x02) |
| `expr.vN <lhs> <op> <rhs>` | Expression with a node version |
| `call <scope> <opcode> <args>` | BHAV call (opcodes ≥ 0x100) |
| `<mnemonic>(name: value, flag, …)` | A primitive with a decoded form (see [Primitives](#primitives)) |
| `<mnemonic> [..]` | Any primitive with raw operand bytes |
| `prim 0xNN [..]` | A primitive without a mnemonic |
| `call <scope> <opcode> [..]`, `expr [..]` | Raw operands for a call or Expression whose bytes don't fit the decoded form |

Raw operands give the operand bytes in order; omitted trailing bytes are zero. Formats below 0x8003 have 8 operand bytes, later ones 16.

Mnemonics are snake_case forms of Maxis' primitive names (STR# 0x8B), listed in `crates/simantics-asm/src/mnemonic.rs`: `sleep`, `random`, `find_best_object`, `set_to_next`, `dialog`, `animate_sim`, `lua`, … Obsolete primitives that still occur in Maxis code are `old_relationship`, `old_set_balloon` and `old_animate_sim`.

## Primitives

Primitives with a decoded form take named arguments, so a line reads without a reference at hand:

```
run_tree_by_name(name: 92, strings: global, how: push, skip_global, args: (local[3], local[4])) -> n37 else true
set_to_next(search: object_of_type, guid: 0x2CDBAC3A) else done
manage_inventory(counted_op: add_count_to_token_of_guid, inventory: neighbor, id: me.person[31], guid: 0x6C6CE31F, count: 1, visible) -> true
dialog.v1(type: text_notification, message: 5, title: none, icon: neighbor, timeout: 20) -> true
animate_sim(anim: 1, table: adult, speed: -1, priority: medium, ik_object: stack.id, no_blend_out, no_blend_in, sync) -> n1 else n1
```

- Arguments are `name: value`; flags are written by name when set and left out when clear. Optional arguments are left out at zero; the others are always printed.
- Values are numbers, names from a fixed list (`how: push`, `table: adult`; the number is accepted too), data-owner values in the usual spelling, `param[i]` where a primitive can take its value from a parameter instead of a literal, and `(v, …)` lists of data-owner values with trailing zeros left out.
- `none` or a 0-based entry index for string references that are stored 1-based (`name:` of `run_tree_by_name`, the strings of `dialog`).
- Some numbers have a usual value they are left out at, and take when not given: animation `speed` is 1 and `weight` is −1 (the game's default, 100%).
- Animation speeds are stored in 1/32 steps and written as decimals: `speed: 0.5`, `speed: -1` (backwards). Other signed values are written with a sign over their own width, so a byte `0xFF` reads `-1`.
- An argument with its own flag bit and a usual value is left out at that value: `set_to_next` stores its result in the stack object by default, so `into: stack.id` is not printed, and `into: none` means the bit is clear.
- Some arguments only exist for certain values of another one (`guid` only for the `object_of_type` and `neighbor_of_type` searches) or for certain node versions (`set_to_next.v1` adds `include_disabled` and the `data_field`/`data_value` filter). Others carry their own flag bit: giving `args` to `run_tree_by_name` sets the bit that tells the game to read them. The assembler rejects an argument that has no effect with the others given.
- Argument order is free; the disassembler prints them in the order of the description.

The descriptions are data in `crates/simantics-asm/src/prims.rs`: per field, the operand bits it occupies, how it prints, and when it is present. Enumerated values take their names from the behaviour string tables (`crates/simantics-asm/src/names.rs`). Every primitive in use has a description except the obsolete `old_relationship`, `old_set_balloon` and `old_animate_sim`. The animation primitives follow the game's handlers rather than PJSE: they add speed, weight and several flag bits PJSE doesn't show, and keep the event-tree scope bytes and `animate_sim`'s `to_idle` flag, which the game stores but doesn't read. Argument meanings are in [primitives.md](../research/primitives.md#catalogue).

A few descriptions have fixed encodings: `alter_budget` writes its amount as an explicit owner (mode 3, as Maxis does), so nodes using the short literal/param/local modes print raw.

Operand bits that are set in most Maxis nodes but that no description covers point at fields neither PJSE nor this toolchain knows yet; they stay in `unused` until the game's handlers are read:

| Primitive | Bits | Set in |
|---|---|---|
| `random` | b8 (always `0x01`) | 97% |
| `effect` | word at b7 | 94% |
| `snap_into` | word at b7 | 91% |
| `want_satisfy` | b0–b2 (looks like an object reference) | 99% |
| `find_location` | b12, b13 | 86%, 73% |
| `look_at` | words at b6 and b12 | 73%, 46% |
| `change_material` | word at b11 (`0xFFFF` mostly) | 30% |

## Values (data owners)

| Spelling | Owner | Spelling | Owner |
|---|---|---|---|
| `-5`, `0x10` (literal) | 0x07 | `local[i]` | 0x19 |
| `param[i]` | 0x09 | `temp[i]` | 0x08 |
| `temp[temp[i]]` | 0x0B | `global[i]` | 0x06 |
| `me.attr[i]` | 0x00 | `stack.attr[i]` | 0x01 |
| `me.semi_attr[i]` | 0x02 | `stack.semi_attr[i]` | 0x05 |
| `me.data[i]` | 0x03 | `stack.data[i]` | 0x04 |
| `me.motive[i]` | 0x0E | `stack.motive[i]` | 0x0F |
| `me.person[i]` | 0x12 | `stack.person[i]` | 0x13 |
| `me.person[temp[i]]` | 0x1E | `stack.person[temp[i]]` | 0x1F |
| `me.slot[i]` | 0x14 | `stack.slot[i]` | 0x10 |
| `me.slot[temp[i]]` | 0x30 | `stack.slot[temp[i]]` | 0x31 |
| `me.type_attr[i]` | 0x24 | `stack.type_attr[i]` | 0x25 |
| `me.token[i]` | 0x27 | `stack.token[i]` | 0x28 |
| `me.array[a].index` | 0x29 | `stack.array[a].index` | 0x2A |
| `me.array[a].data` | 0x2B | `stack.array[a].data` | 0x2C |
| `me.array[a][temp[0]]` | 0x2D | `stack.array[a][temp[0]]` | 0x2E |
| `stack.id` | 0x0A | `stack.temp[i]` | 0x0D |
| `stack.motive[temp[i]]` | 0x11 | `stack.attr[param[i]]` | 0x16 |
| `stack.semi_attr[param[i]]` | 0x32 | `stack.def[i]` | 0x15 |
| `stack.master_def[i]` | 0x33 | `stack.function[i]` | 0x23 |
| `room.data[i]` (room in temp 0) | 0x17 | `hood.data[i]` | 0x22 |
| `neighbor.data[i]` | 0x18 | `neighbor.person[i]` | 0x20 |
| `neighbor.def[i]` | 0x26 | `job.data[i]` | 0x21 |
| `advert.range[i]` | 0x0C | `advert.variance[i]` | 0x1C |
| `advert.min[i]` | 0x1D | `owner(0xNN, v)` | any |

- `stack` is the thread's stack-object register; `me` is the object running the thread.
- Constants: `const(<scope> <instance>, <entry>)` (owner 0x1A) and `const(<scope> <instance>, temp[t])` (owner 0x2F, entry index in temp *t*). The scope is `private`, `semiglobal`, `global` or `unscoped` (scope code 3, no instance offset); the instance is the BCON instance the reference reads. Owner 0x1A reaches 128 instances per scope with entries 0–127, owner 0x2F 2048 instances with temps 0–7 ([primitives.md](../research/primitives.md#constant-references-owners-0x1a-and-0x2f)).
- `owner(0xNN, v)` writes any owner byte and value; the disassembler uses it for owners without a spelling (0x1B, 0x34 and up) and for `stack.id` with a non-zero value.
- Indices print as unsigned decimal, literals as signed decimal.

## Names

Indexed values can be written by name, and the disassembler uses a name wherever one is known. Both spellings assemble to the same bytes.

**Engine fields** have fixed names, from the behaviour string tables (`crates/simantics-asm/src/fields.rs`):

| Spelling | Instead of | Table |
|---|---|---|
| `global.hour` | `global[0]` | simulator globals (STR# 0x81) |
| `me.data.category`, `stack.data.flags` | `me.data[59]`, `stack.data[8]` | object data (0x8D) |
| `stack.person.person_age` | `stack.person[58]` | person data (0xC8); also `neighbor.person` |
| `me.motive.hunger` | `me.motive[7]` | motives (0x86); also `advert.*` |
| `stack.def.price` | `stack.def[18]` | object definition fields (0xCC); also `neighbor.def`, `stack.master_def` |
| `room.data.area`, `neighbor.data.house_number`, `job.data.*`, `hood.data.*`, `me.token.guid_low`, `stack.function.init` | | room, neighbor, job, neighborhood and token data, entry points |

Flag fields name their bits in the flag methods: `me.data.flags.has_flag(in_use)` for flag 6 of object data field 8. Names come from PJSE's tables, snake_cased; entries without a usable name (`unused`, duplicates) stay numbered.

**Names from the object's resources** need those resources, so the disassembler and assembler take them from a context: the package being disassembled, `plumb package asm --context <package>`, or the object a `plumb browse` page shows.

| Spelling | Instead of | Source |
|---|---|---|
| `me.attr.power` | `me.attr[0]` | the object's attribute labels (STR# 0x100 in its group) |
| `me.semi_attr.min_break_chance` | `me.semi_attr[1]` | the semi-global's attribute labels |
| `param.sim`, `local.count` | `param[0]`, `local[2]` | the tree's TPRP, declared in the header: `args sim, target` |
| `tuning.max_balls`, `tuning[2]`, `tuning[temp[1]]` | `const(private 0x1000, 2)` | BCON name, entry labels from its TRCN |
| `semiglobal.tuning[0]` | `const(semiglobal 0x2008, 0)` | a table name that more than one scope uses |
| `call semiglobal "TV - Is TV on?" temps` | `call semiglobal 0x202A temps` | BHAV names |

- Labels become identifiers: lower case, words joined by `_`, notes in brackets or after `--` dropped (`Power (Off/On)` → `power`), at most six words. A label that gives no identifier, repeats another one in the same table, or would read as a keyword, mnemonic or owner stays numbered.
- A tree is called by name only when the name is unique in its scope; otherwise the call keeps its opcode and the name follows as a comment.
- `stack.attr` and `stack.semi_attr` stay numbered: the stack object's type isn't known.
- Which objects' names apply depends on the tree. Disassembling a package, a private tree runs for its group's object, so its attributes, constants and calls of all three scopes resolve; a semi-global tree runs for objects not known there, so only its semi-global and the global names resolve, and private references stay numbered. On a `plumb browse` page every tree runs for the page's object, so everything resolves.
- `objects.package` ships no TPRP or TRCN resources, so Maxis objects' parameters and locals stay numbered and their constants are written `table[i]`. Stuff-pack objects, overrides and mods often have both.

**Notes.** After an instruction, a `//` comment says what its numbers refer to: the animation name for `animate_*` (the anim table in the tree's group; `global_adult` is STR# 0x81 of the global group), the dialog message, the tree a `run_tree_by_name` names, and the object a `guid` names. The assembler ignores them.

## Expressions

| Spelling | Operator | Spelling | Operator |
|---|---|---|---|
| `a > b` | 0x00 | `a %= b` | 0x0C |
| `a < b` | 0x01 | `a &= b` | 0x0D |
| `a == b` | 0x02 | `a >= b` | 0x0E |
| `a += b` | 0x03 | `a <= b` | 0x0F |
| `a -= b` | 0x04 | `a != b` | 0x10 |
| `a = b` | 0x05 | `--a > b` | 0x11 |
| `a *= b` | 0x06 | `a \|= b` | 0x12 |
| `a /= b` | 0x07 | `a ^= b` | 0x13 |
| `a.has_flag(b)` | 0x08 | `a = abs(b)` | 0x14 |
| `a.set_flag(b)` | 0x09 | `wide(a) = wide(b)` | 0x15 |
| `a.clear_flag(b)` | 0x0A | `a op(0xNN) b` | any |
| `++a < b` | 0x0B | | |

Semantics are in [primitives.md](../research/primitives.md#expression-operators-0x02-str-0x88): flag numbers are 1-based, `%=` is |a| mod |b|, `wide` copies two adjacent words. Unused positions: byte 4 and bytes 8–15. Byte 4 may be a signedness flag (as in Sims 1); nothing in TS2 is known to read it.

## Calls

```
call global 0x0123 (param[0], 5)         // values
call global "Wait" (param[0], 5)         // the same, by name
call global 0x0123 literals(1, -1)       // literal words
call semiglobal 0x2005 temps             // callee's params = caller's temps 0–7
call private 0x1004 params               // caller's params passed on
call 0x7FFF temps                        // no scope: never resolves (error 17)
```

The scope keyword is the one the opcode's range implies (`global` 0x0100–0x0FFF, `private` 0x1000–0x1FFF, `semiglobal` 0x2000–0x2710, none above) and the assembler checks it. The argument form selects the encoding the interpreter decodes ([r3-vm-runtime.md](../research/r3-vm-runtime.md#calls-and-arguments)):

| Form | Encoding | Unused positions |
|---|---|---|
| `temps` | bytes 0–7 all `FF` | 8–15 |
| `(v, …)` | up to 4 owner/value triples at bytes 0, 3, 6, 9; byte 12 = 1 | 13–15 |
| `params` | byte 12 = 2 | 0–11, 13–15 |
| `literals(w, …)` | up to 8 words at bytes 0, 2, …, 14 | none |

Omitted trailing arguments are zero (for values that is `me.attr[0]`). Values and params need format 0x8003 or later. Because byte 12 is also literal 6's low byte, the assembler rejects arguments that the game would read in a different mode than written, for example `literals(0, 0, 0, 0, 0, 0, 1)`. A call whose byte 12 holds other flag bits prints with raw operands.

With a context, the disassembler writes the callee by name when that name is unique in its scope, and otherwise adds it as a comment ([Names](#names)).

## Round trip

`plumb survey sasm` disassembles and reassembles every BHAV of the install and the Downloads folder and compares bytes; see [r2-bhav-corpus.md](../research/r2-bhav-corpus.md#assembly-round-trip).
