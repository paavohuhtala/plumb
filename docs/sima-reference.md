# Sima reference

The specification the Sima parser, formatter and compiler implement. It covers the **core language**: the constructs that map one to one onto SimAntics nodes, which is everything the level-1 decompiler emits ([sima-design.md](sima-design.md#decompiler)). The core stays part of Sima for good. It is what higher-level code falls back to wherever analysis can't say more, and how hand-written code reaches anything the higher-level constructs don't cover. Where the language is going (types, `Option`, `impl`, interfaces, effects) is in [sima-design.md](sima-design.md#language); this reference grows as those constructs land.

The meaning of a construct is the nodes it lowers to ([Lowering](#lowering)). Those nodes have executable semantics in `simantics-vm`, so the interpreter is the reference semantics, and the behavioural round trip compares programs there.

## Lexical structure

Source files are UTF-8 and use the `.sima` extension. Whitespace and line breaks separate tokens and are otherwise insignificant.

**Comments.** `//` runs to the end of the line. `/* … */` nests. `///` is a doc comment on the item that follows, `//!` a doc comment on the file.

Comments are part of the source, not of the tree: `plumb fmt` and every printout keep them where they were written. A comment goes above a statement or function, after one on its last line, after a `{`, above a `}`, above or after a `match` arm, or after a piece of a condition broken a piece a line. One written elsewhere, inside an expression, moves above its statement. Blank lines between statements stay, at most one in a row.

**Identifiers.** `[A-Za-z_][A-Za-z0-9_]*`, other than keywords. `_` alone is a placeholder, not an identifier.

**Keywords.** Reserved for the whole language, including constructs the core doesn't have yet:

```
as assert await break const continue defer else enum extern false fn for goto if impl in
interaction interface let loop match me mod mut object pub return self Self semiglobal
static struct table test true type use where while wrap
```

**Labels** are `'` followed by an identifier: `'next`. **Anchors** are `@n` followed by a decimal node index: `@n17`.

**Integers** are decimal (`120`, `-5`), hexadecimal (`0x7F92832C`) or binary (`0b0110`), with optional `_` separators. A leading `-` belongs to the literal. The range depends on where the literal stands: a 16-bit value takes decimal −32768…32767 or a hexadecimal or binary pattern up to `0xFFFF`; an operand field takes what its width allows.

**Decimals** (`0.5`, `-1.25`) appear only as primitive arguments that are stored in fractional steps, such as animation speed.

**Strings** are `"…"` with the escapes `\"`, `\\`, `\n` and `\u{…}`. Where a string becomes a game byte string, such as a tree name, it is stored in the game's 8-bit encoding as `.sasm` does. A character the encoding can't hold is an error, and `\xNN` writes a byte directly.

## Files and functions

A file holds functions. Which group its trees belong to (an object's, a semi-global's, or the global group) comes from where the file sits in the source tree, as for `.sasm` ([source-tree.md](formats/source-tree.md)).

```sima
#[bhav(0x0119, name = "Wait For Notify", tree_version = 0x8)]
fn wait_for_notify(me, _: i16, _: i16) -> bool {
    …
}
```

**`#[bhav(id, …)]`** gives the tree's ID, which decides its scope (global 0x0100–0x0FFF, private 0x1000–0x1FFF, semi-global 0x2000–0x2710). Without it the compiler allocates an ID into `.meta`. Optional fields:

| Field | Default | Meaning |
|---|---|---|
| `name` | the function's name | The BHAV's name, shown in the game's error dialog |
| `locals` | 0 | The local count. Raw `local[i]` slots must lie below it |
| `tree_type` | 0 | 4 makes a switch tree, which starts at the node its first argument selects. No other value changes how a tree runs |
| `tree_version`, `header_flag`, `cache_flags` | 0 | Header fields with no known effect, carried verbatim |

The compiler always writes format `0x8009`.

**Signature.**
- **Parameters** each take one argument slot. A parameter is `name: T`, or `_: T` for a slot without a name. The name reads and writes the slot wherever no variable has it, and `param[i]` reaches slot *i* whether or not the slot has a name.
- **`me`** comes first when the function reads or writes Me's data. It takes no slot. Its type, `me: Person`, defaults to `Object`.
- **`-> bool`** is the true/false exit, the tree's raw ABI.
- **Results.** `-> i16` or a tuple `-> (i16, i16)` returns values in temps 0, 1, … and exits true. `-> Option<…>` also exits false, which is `None`. `#[results(temp[1], temp[2])]` names other temps, one per result, to keep an existing tree's layout. Exits give the values: `return Some((x, y));`, `return None;`, or a tail `Some((x, y))`. A result written as its own temp (`return Some((temp[1], 5));`) keeps what the temp holds. In a function with results, every exit gives them; `f()?;` returns `None`.

```sima
#[bhav(0x2016, name = "Channel - Get Fun", locals = 1)]
#[results(temp[1], temp[2])]
fn channel_get_fun(_: i16) -> (i16, i16) {
    …
    (tv_channel_tuning_defaults[3], tv_channel_tuning_defaults[8])
}
```

**Types** are `i16`, `bool`, `Object`, `Person`, `NeighborId`, the names declarations give (objects, semi-globals, interfaces, enums), `Option<T>`, and tuples in results. A type changes no node: every value is a word, and the type says what the word is. Parameters, `me`, results and variables take one; without one a value is an `i16`. A variable of an object type that can hold no object is an `Option` of it, and `None` is its 0: `let mut tv: Option<Channel> = None;`, `if tv == None { … }`.

- **`bool`:** a place alone is a condition, `x` for `x != 0` and `!x` for `x == 0`, and `true` and `false` are the values 1 and 0. The decompiler writes them for `bool` places.
- **Enums:** `Like::Love` is its variant's value. The decompiler writes a literal as a variant where the other side has the enum's type: a comparison, an assignment, an argument, a result or a `match` arm. Where two variants share a value, the first one prints; a value no variant has stays a number.

**Declarations.** A library file ([annotated-decompile.md](annotated-decompile.md)) declares existing trees without bodies. Calls use the declared names, and the decompiler names the tree, its parameters and its results by them:

```sima
impl TVGlobals {
    /// The channel `me` likes most.
    #[bhav(0x200A)]
    extern fn find_max_fun_channel(me: Person, _: i16) -> Option<(Like, Channel)>;
}

#[bhav(0x0123)]
extern fn get_motive(sim: Person, motive: Motive) -> i16;
```

- A private or semi-global tree goes in the `impl` block of its group, named by type or with `#[group(0x…)]`; a global tree goes outside `impl` blocks.
- `self` first says the tree reads the stack object it starts with; `me` takes no slot.
- Object types name attributes: `semiglobal TelevisionChannelGlobals { requires_satellite_dish: bool, … }`, `#[group(0x…)] object Television: TVGlobals { power: bool @ 2 }`, `interface Channel: TelevisionChannelGlobals {}`. A field is the attribute after the one before, or `@ n`. Attributes a declaration leaves out keep their labels. A semi-global type is the group its name resolves to, or `#[group(0x…)]`; an object type needs `#[group(0x…)]`. Every semi-global has a type named by its GLOB's name, letters and digits only.
- A literal enum names values: `enum Like { Hate, Dislike, Neutral, Enjoy, Love }`, each variant the value after the one before, from 0, or `= n`.
- An enum over a BCON names its entries: with `#[bcon(TVGlobals, 0x2002)]`, each variant is the entry after the one before, or `@ n`, and `Like::Love` is a reference to its entry. A table lays fields over a BCON's entries: `#[bcon(TVGlobals, 0x2001)] table ChannelTuning { fun_max: [i16; Like], fun_inc: [i16; Like], extra: i16 @ 12 }`. A field is one entry, or `[T; n]` entries; `[T; Like]` has one entry for each of the enum's positions (entries of an enum over a BCON, values from 0 of a literal one) and is indexed by its variants: `ChannelTuning.fun_max[Like::Enjoy]`. `#[bcon(…)]` names the group as `impl` does, by number, or as `global`. No entry is two declarations'. References to entries the declarations name print by those names in every tree, typed or not.
- `#[inline] fn name(…) { … }` is a [wrapper](#wrappers), which has a body.
- An interface's methods are the trees Run Tree by Name finds by name in the stack object's tree table: `interface Channel: TelevisionChannelGlobals { #[tree_name("CT - Get Like Value", private)] fn like_value(me: Person) -> Like; }`. The scopes after the name are the ones searched, private always among them; without them every scope is. A method declares up to 4 parameters after `me`.
- `#[effects(yield)]` or `#[effects(!yield)]` on an `extern` or a method says whether the tree can yield. Inference decides where it can see the tree, so the declaration speaks for trees it can't: a call through a dynamic or unresolved callee, or a method. Calling a `yield` method pushes its tree onto the thread (`await stack.wait()`); calling any other method runs the tree at once, where a yield raises error 1105. A declared `!yield` that inference contradicts, as when a mod's override yields, is a diagnostic, and the declaration is left out.
- A declaration that doesn't describe the tree is left out: another parameter count, a name another tree has, results the tree doesn't write on every path that returns true, or a missing `Option` where the tree can return false.

## Values

A value is a literal, a place, or a name that resolves to one. The **places** are SimAntics' data owners, spelled as in `.sasm` ([sasm.md](formats/sasm.md#values-data-owners)): `temp[0]`, `param[1]`, `local[2]`, `me.attr[3]`, `stack.data[8]`, `stack.id`, `global[0]`, `me.person[temp[1]]`, `stack.array[2][temp[0]]` and the rest of that table.

- `stack` is the thread's stack-object register and `me` is the object running the thread.
- **Constants** are `bcon(<scope> <instance>, <entry>)`, with `private`, `semiglobal`, `global` or `unscoped` as the scope, and an entry that is a number or `temp[t]`.
- `owner(0xNN, v)` writes any owner byte and value. It covers owners without a spelling and `stack.id` with a non-zero value.
- Indices are part of the place, not computed values: the owner table lists every indexed form, and anything else is an error.

**Names** come from the program context: the generated bindings for the game and installed mods, library declarations, and the annotation layer ([sima-design.md](sima-design.md#primitives-and-the-standard-library)). They follow the rules `.sasm` names use ([sasm.md](formats/sasm.md#names)).
- **Engine fields:** `me.data.category`, `me.motive.hunger`, `global.hour`.
- **Flag bits:** `has_flag(in_use)`.
- **Attribute labels:** `me.attr.power`.
- **Fields of typed objects:** with `me: Television` or `for o: Channel in …`, an attribute the type names reads as `me.power` or `o.requires_satellite_dish`. A semi-global type's fields are its attributes (`semi_attr`), an object type's its own and its semi-global's, and an interface's those of its semi-global. A name two attributes of the type share names neither. `me` with a type prints attributes it doesn't name by index, since the code owner's labels describe another object.
- **Constant tables:** `tuning[2]`.

Every named form has its raw equivalent, and both lower to the same operand. `temp`, `param`, `local`, `stack`, `global`, `room`, `hood`, `neighbor`, `job`, `advert`, `owner` and `bcon` are prelude names, not keywords, so a later `let room = …` can shadow one (with a lint).

## Variables

A variable is a word in a local slot the compiler picks, an `i16` unless it has a type.

```sima
let mut best = -5;
while set_to_next(search: category_in_param0) {
    let roll = random(below: 100);
    if roll > best {
        best = roll;
    }
}
```

- `let name = value;` declares a variable and assigns it. `let mut name = value;` allows later writes, and `let mut name;` declares one without assigning it. A type may follow the name: `let best: Like = -5;`.
- A variable is a place. It goes wherever `local[i]` can, including intrinsic arguments that write, and the left side of a primitive's output (`roll = random(below: 100)`). Writing it anywhere but its `let` needs `mut`.
- `let roll = random(below: 100);` declares a variable and puts a primitive's output in it ([Primitives](#primitives)).
- Its scope runs from the `let` to the end of the block. A later `let` of the same name shadows it.
- Reading a variable that some path reaches unwritten is an error.
- `#[slot(n)] let …` pins the variable to slot *n*.

## Node expressions

Each of these lowers to exactly one node, which exits true or false:

| Form | Node |
|---|---|
| `a > b`, `a < b`, `a == b`, `a != b`, `a >= b`, `a <= b` | Expression comparison |
| `a.has_flag(n)` | Expression flag test; flags are numbered from 1 |
| `a.inc_lt(b)` | Expression `++a < b`: reads `b`, increments `a`, then compares |
| `a.dec_gt(b)` | Expression `--a > b` |
| `f(…)`, `bhav(0x2016)(…)` | Tree call ([Calls](#calls)) |
| `set_to_next(search: object_of_type, guid: 0x2CDBAC3A)` | Primitive ([Primitives](#primitives)) |

Assignments are Expression nodes too, but they always exit true, so they are statements, not conditions:

| Form | Expression operator |
|---|---|
| `a = b`, `a += b`, `a -= b`, `a *= b`, `a /= b`, `a %= b`, `a &= b`, `a \|= b`, `a ^= b` | 0x05, 0x03, 0x04, 0x06, 0x07, 0x0C, 0x0D, 0x12, 0x13 |
| `a = abs(b)` | 0x14 |
| `wide(a) = wide(b)` | 0x15: copies two adjacent words |
| `a.set_flag(n)`, `a.clear_flag(n)` | 0x09, 0x0A |
| `expression(a, 0xNN, b)` | any operator code; codes above 0x15 raise error 1 |

A primitive that always exits true and writes one place is a statement too: `temp[0] = random(below: 100)` ([Primitives](#primitives)).

Arithmetic wraps at 16 bits, division by zero raises error 38, and `%=` is |a| mod |b| ([primitives.md](research/primitives.md#expression-operators-0x02-str-0x88)). `abs`, `wide` and `expression` exist only in these forms.

`a.inc_lt(b)` is not `a += 1;` followed by `a < b`: it reads `b` before the increment, and on a motive it compares the truncated value where a plain read rounds half away from zero. Where `a` is a temp, param or local and `b` doesn't read it, neither difference arises: the decompiler writes the two statements, and the compiler fuses `a += 1;` that only leads on to `a < b` (or `a -= 1;` and `a > b`) into the one node ([sima-design.md](sima-design.md#compiler)).

A **comparison never has side effects**, so `!(a > b)` and `a <= b` mean the same and either may lower to the other. Both still read their operands, which can raise a VM error (error 8 past a slot count, error 46 for a missing constant), so a comparison is never dropped, even when its result is unused.

## Conditions

A condition combines node expressions with `!`, `&&` and `||`, which short-circuit, and parentheses. `true` and `false` are conditions too. `!` binds to a call, a method form or a parenthesised condition, so a comparison under `!` takes parentheses: `!(a > b)`.

Conditions lower onto node targets and add no nodes of their own ([Lowering](#lowering)), except `chance(p%)`: `temp[0] = random(below: 100)`, then `temp[0] < p`, so true with probability *p* percent. *p* is any value, and the roll stays in temp 0.

## Calls

A call names its callee:
- by a function name, declared in the file or in the generated bindings (`channel_get_fun(…)`), or
- by ID (`bhav(0x2016)(…)`).

A name is a compile-time alias for the ID. At run time a call resolves by ID against the running tree table, as every SimAntics call does, so `channel_get_fun` from a semi-global tree reaches whatever tree 0x2016 the running object's semi-global holds.

Arguments:

| Form | Meaning | Encodings the compiler may use |
|---|---|---|
| `f(a, b, …)` | The callee's parameters get the listed values, then 0 | Values (at most 4 arguments), or literals (at most 8, all literal) |
| `f(..temps)` | The callee's parameters are the caller's temps | Temps |
| `f(..params)` | The callee's parameters are the caller's parameters | Params |

The core never writes temps to pass arguments, so a list that fits neither the values nor the literals encoding is an error. The values encoding pads missing arguments with literal 0, and the game passes 0 for parameters past the fourth ([r3-vm-runtime.md](research/r3-vm-runtime.md#calls-and-arguments)), so both encodings mean the same for any list that fits. The game's own default triple would read `me.attr[0]`, which the decompiler writes out where a callee can read it.

### Wrappers

A library file's `#[inline]` function is a wrapper: a call of it is its body, with the arguments in place of the parameters. It is no tree.

```sima
/// Plays an animation on the stack object from its own animation table.
#[inline]
fn animate_stack_object(anim: i16) {
    animate_object(anim: anim, object: stack.id, use_tree_owner_anims);
}
```

- **Parameters** stand for the places a call passes, read wherever the body reads them, and for the numbers it passes where a primitive's field takes a number. A parameter can't index a place (`stack.attr[param[0]]`).
- **The body** holds assignments, primitives, calls, `assert`s, `error()` and `if`s of those, and declares no variables. Without `->` a wrapper is a statement: `animate_stack_object(12);`. With `-> bool` its body ends in a condition and a call is one: `if is_on(x) { … }`. A wrapper whose condition is one node is also a statement.
- **A call's false exit** goes to the body's last node: `f()?;` returns false where that node exits false. A body ending in `_ = prim(…);` is called plainly.
- **`await` and `@n`:** a call is written with `await` where its body is. Its anchor goes to the body's node that waits, or to its one primitive or call.
- **Recognition.** The decompiler writes a node as a call of a wrapper whose body is that one node: a primitive with the same fields, its parameters' places and numbers aside, or an assignment or comparison of the same form (a negated comparison as `!f(…)`). The fewest parameters win, then the most fields. A wrapper whose primitive writes a temp or a local of its own isn't recognised, since a caller may read the value afterwards, and neither is a body of several nodes; both still compile.
- A wrapper and a tree can't share a name, and a call of a name some tree has calls the tree.

## Primitives

Every primitive is an intrinsic named by its `.sasm` mnemonic and taking its `.sasm` fields as named arguments ([sasm.md](formats/sasm.md#primitives)). The descriptions in `crates/simantics-asm/src/prims.rs` are the single source for both languages.

```sima
set_to_next(search: object_of_type, guid: 0x2CDBAC3A)
animate_sim(anim: 1, table: adult, speed: -1, ik_object: stack.id, no_blend_out, sync)
run_tree_by_name(name: 92, strings: global, how: push, skip_global, args: (local[3], local[4]))
```

- **Argument values:**
  - `name: value`; values are numbers, decimals, places or lists `(v, …)`.
  - An identifier value resolves first among the field's named values (`how: push`).
  - A flag is set by writing its name alone; leaving it out clears it.
  - Optional arguments are left out at their usual value, as in `.sasm`.
- **`unknown(bN: 0xVV, …)`** carries operand bits that no field covers but the game's handler reads: a few flags of unknown meaning, and the high bytes of owners some handlers read as words. Every handler has been traced, and `EXTRA_READS` in `crates/simantics-asm/src/prims.rs` lists these bits; any other bit outside the fields is never read, so the decompiler drops it.
- **Node versions** are not part of Sima. When a BHAV loads, the game converts older versions of the primitives with versioned layouts to the newest layout, and no handler reads the version ([primitives.md](research/primitives.md#node-version-dependent-primitives)). So the decompiler applies the same conversion before decoding, `unknown` bits are positions in the newest layout, and the compiler always emits the newest version. In BHAV formats 1 and 0x8000–0x8002 the game skips the conversions of 0x19 and 0x24, and the decompiler does too.
- **Output as an assignment.** A primitive that always exits true, raises no error, doesn't yield and writes exactly one place whenever it runs is written as an assignment to that place, with the field left out of the arguments: `temp[0] = random(below: 100)`, `local[2] = direction(degrees)`. A variable can be declared there, `let roll = random(below: 100);`; temps stay temps, since they are the thread's. A primitive that writes several places or can exit false keeps the call form, `set_to_next(search: …)`.
- **Method calls:** `stack.like_value(me)`, or `channel.like_value(me)` on a loop's object, is Run Tree by Name of the method's tree name in the caller's thread, searching the scopes it declares. The name is the entry of the first table of tree names (STR# 0x12F), by scope, that has it, and it has to be there once. The call exits false when no tree has the name or the tree returns false, so its results read as `Option`: `let Some(like) = channel.like_value(me) else { continue; };`. `me` is written where the method declares it, and the arguments after it: up to 3 values (`channel.tune(me, level, true)`), the caller's parameters (`..params`) or the temps (`..temps`), which a method with parameters takes when no values are written. The decompiler writes a node as a method call when that call is the same node. A loop's object without an annotated type takes the interface that has every method the loop calls on it.
- **Without a description:** `tutorial()` is primitive 0x0A, which exits true. `prim(0xNN, [0x01, …])` emits any opcode with raw operand bytes; the obsolete primitives raise error 5.

## Statements

| Statement | Meaning |
|---|---|
| `a = b;` and the other assignments | One Expression node |
| `let x = v;`, `let mut x = v;` | Declares a variable and assigns it: one Expression node |
| `let mut x;` | Declares a variable: no node |
| `x = prim(…);`, `let x = prim(…);` | A primitive whose output goes to `x` (and declares it) |
| `let (x, _) = f(…);` | Calls a function with results and declares a variable per result, `_` for one it doesn't keep; a false exit takes the Error exit |
| `let x = f(…)?;` | The same; a false exit returns false (`None`) from this function |
| `let Some(x) = f(…) else { … };` | The same; a false exit runs the block, which has to leave (`return`, `break`, `continue`, `goto`, `error()`) |
| `if let Some(x) = f(…) { … } else { … }` | Calls the function; on its true exit declares the variables for the first block, on its false exit runs the `else` block |
| `f(…);` | Call or primitive; a false exit takes the Error exit, as in half of Maxis' calls |
| `f(…)?;` | Call or primitive; a false exit returns false from this function |
| `_ = e;` | Evaluates a node expression and continues on either exit |
| `assert c;` | Continues if `c` holds, otherwise takes the Error exit |
| `if c { … } else if c { … } else { … }` | Branches |
| `match x { a \| b => { … } _ => { … } }` | Compares `x` with each pattern in turn and runs the first arm that matches, or `_` |
| `loop { … }`, `while c { … }` | Loops |
| `for o in objects(search: …) { … }` | Runs the block for each object the search finds, as the stack object, which `o` names inside it; `for o: T in …` gives the objects a type |
| `'name: { … }` | A block; `break 'name;` inside it leaves it |
| `break;`, `continue;` | Leave or restart the innermost loop; with a label, the labelled loop, or leave the labelled block |
| `'name: statement` | Labels a statement for `goto`, `break` and `continue` |
| `goto 'name;` | Jumps to a labelled statement anywhere in the function |
| `return c;` | Takes the true exit if `c` holds, the false exit otherwise |
| `return Some(v);`, `return v;`, `return None;` | In a function with results: assigns the results and takes the true exit, or takes the false exit |
| `error();` | Takes the Error exit: VM error 1100, the in-game error dialog |
| `fall_off_end();` | Branches past the last node: VM error 1104 |

A block's last item may be a condition without `;`, which returns it, as in `return c;`, or in a function with results what `return` takes. A function body has to end in a statement that leaves it (`return`, `goto`, `error()`, `fall_off_end()`, a `loop` without `break`) or in such a condition.

`goto` may enter loops and blocks. Labels share one namespace per function.

**`await`** prefixes every call or primitive that can yield: `await idle_for_input(ticks: param[0]);`. A primitive yields by its operands, and a call by its callee's inferred or declared effects ([sima-design.md](sima-design.md#effects)). A tree pushed by Run Tree by Name or Run Functional Tree yields as the tree found at run time does, which a method's declaration states; Run Tree by Name's run modes and Lua never yield. The compiler rejects a missing `await` and one on a node that can't yield; a node whose effects aren't known takes either.

**Anchors.** `@n17` before a call or primitive pins its node to index 17. A tree that can be on a thread's stack when the game saves keeps its stop-point indices across versions ([r3-save-stacks.md](research/r3-save-stacks.md)), so the decompiler anchors every stop point (yielding primitives, and calls of trees that can yield) in such trees. A switch tree anchors every node an argument can select. Each index appears at most once per function, and the compiler lays out the other nodes around the anchored ones.

## Grammar

EBNF. Terminals are quoted or upper case: `IDENT`, `LABEL` (`'name`), `ANCHOR` (`@n17`), `INT`, `DECIMAL`, `STRING`. Resolution checks what the grammar leaves open: which places exist and can be written, which intrinsic takes which arguments, label targets, literal ranges. `error()` and `fall_off_end()` parse as calls. In `a.b.has_flag(n)` the last `.name(` is the method.

```ebnf
file         = { item } ;
item         = { attribute } function ;
attribute    = "#[" IDENT [ "(" attr_arg { "," attr_arg } [ "," ] ")" ] "]" ;
attr_arg     = INT | STRING | IDENT "=" ( INT | STRING ) | place ;

function     = "fn" IDENT "(" [ param { "," param } [ "," ] ] ")" "->" returns block ;
param        = "me" [ ":" type ] | ( IDENT | "_" ) ":" type ;
type         = IDENT ;
returns      = "bool" | results | "Option" "<" results ">" ;
results      = type | "(" type "," type { "," type } ")" ;

block        = "{" { statement } [ exit ] "}" ;
exit         = condition | values | "Some" "(" values ")" | "None" ;
values       = value | "(" value "," value { "," value } ")" ;
statement    = { attribute } [ LABEL ":" ] stmt ;
stmt         = ";"
             | "let" [ "mut" ] IDENT [ ":" type ] [ "=" value ] ";"
             | "let" ( binds "=" node_call [ "?" ] | "Some" "(" binds ")" "=" node_call "else" block ) ";"
             | "if" "let" "Some" "(" binds ")" "=" node_call block [ "else" ( block | stmt ) ]
             | assignment ";"
             | place "=" node_call ";"
             | node_call [ "?" ] ";"
             | "_" "=" node_expr ";"
             | "assert" condition ";"
             | "if" condition block { "else" "if" condition block } [ "else" block ]
             | "match" value "{" { value { "|" value } "=>" block [ "," ] } [ "_" "=>" block [ "," ] ] "}"
             | "loop" block
             | "while" condition block
             | "for" IDENT "in" "objects" "(" [ arg { "," arg } [ "," ] ] ")" block
             | block
             | "break" [ LABEL ] ";"
             | "continue" [ LABEL ] ";"
             | "goto" LABEL ";"
             | "return" exit ";" ;

assignment   = place assign_op value
             | place "=" "abs" "(" value ")"
             | "wide" "(" place ")" "=" "wide" "(" place ")"
             | place "." ( "set_flag" | "clear_flag" ) "(" value ")"
             | "expression" "(" value "," INT "," value ")" ;
assign_op    = "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" ;

condition    = and_cond { "||" and_cond } ;
and_cond     = unary { "&&" unary } ;
unary        = "!" negatable | "!" place | negatable | comparison | place | "true" | "false" ;
negatable    = "(" condition ")" | chance | node_call | method_test | "!" negatable ;
chance       = "chance" "(" value "%" ")" ;
node_expr    = node_call | method_test | comparison ;
comparison   = value cmp_op value ;
cmp_op       = "==" | "!=" | "<" | "<=" | ">" | ">=" ;
method_test  = place "." ( "has_flag" | "inc_lt" | "dec_gt" ) "(" value ")" ;

node_call    = [ ANCHOR ] [ "await" ] ( callee "(" [ arg { "," arg } [ "," ] ] ")" | method_call ) ;
method_call  = ( "stack" | IDENT ) "." IDENT "(" [ "me" [ "," ] ] [ arg { "," arg } [ "," ] ] ")" ;
callee       = IDENT | "bhav" "(" INT ")" ;
arg          = value                                    (* positional: tree calls, prim *)
             | "[" [ INT { "," INT } ] "]"              (* raw operand bytes: prim *)
             | ".." IDENT                               (* ..temps, ..params *)
             | IDENT ":" arg_value                      (* named: intrinsics *)
             | "unknown" "(" IDENT ":" INT { "," IDENT ":" INT } ")"
             | IDENT ;                                  (* a flag: intrinsics *)
arg_value    = value | DECIMAL | "(" [ value { "," value } ] ")" ;

binds        = bind | "(" bind "," bind { "," bind } ")" ;
bind         = [ "mut" ] IDENT | "_" ;

value        = INT | "true" | "false" | IDENT "::" IDENT | place ;
place        = root { "." IDENT | "[" value "]" } ;
root         = "me" | IDENT
             | "owner" "(" INT "," value ")"
             | "bcon" "(" IDENT INT "," value ")" ;
```

## Lowering

Each construct lowers to the nodes below. Nothing in the core needs scratch storage: the compiler adds no temp or local writes, so the round trip's requirement that temps match at every exit, call, yield and primitive holds by construction.

**Node expressions and assignments** become one node each with the operands as written. A **statement** node's true edge goes to the next statement. Its false edge depends on the form:
- `f(…);` goes to Error;
- `f(…)?;` goes to the false exit;
- `_ = e;` goes to the next statement.

An assignment can't exit false, so its false edge goes to Error, as Maxis writes it.

**Conditions** lower with two continuation targets, *T* and *F*:

| Condition | Lowers to |
|---|---|
| node expression | its node, true edge → *T*, false edge → *F* |
| `!c` | `c` with *T* and *F* swapped |
| `a && b` | `a` with (*L*, *F*), where *L* is `b` with (*T*, *F*) |
| `a \|\| b` | `a` with (*T*, *L*), where *L* is `b` with (*T*, *F*) |
| `true`, `false` | no node: an edge to *T* or *F* |

**Statements:**
- `if c { A } else { B }` is `c` with (*A*, *B*), and both branches continue after the `if`.
- `match x { p | q => A, … _ => D }` is one `x == p` node per pattern, in order: the arm's patterns as `x == p || x == q` with (*A*, the next arm), and the last arm's false edge to *D*, or past the `match` without `_`. Every arm continues after the `match`.
- `while c { A }` is `c` with (*A*, after the loop), and *A* continues at `c`.
- `loop { A }` continues at *A*.
- `for o in objects(…) { A }` is `stack.id = 0`, then `set_to_next(…)` with its arguments, with (*A*, after the loop); *A* continues at the `set_to_next`. Inside *A*, `o` is `stack`, and nothing in *A* may move the stack object. The reset is left out where every write of the stack object that reaches the loop is `stack.id = 0`. The decompiler moves a reset down to its loop past assignments that commute with it, which the round trip allows; where anything else comes between, the reset stays where it runs and the `for` gets none of its own.
- `let (x, y) = f(…)` is the call, with its true edge to `x = temp[i]`, then `y = temp[j]` for the callee's result temps *i*, *j*, in order (no node for `_`), and on to the next statement. Its false edge goes to Error, to the false exit with `?`, or to the `else` block. The compiler takes the result temps from the callee's signature.
- `x = prim(…)` is the primitive with `x` in the field it writes, and `let x = prim(…)` the same for the new variable.
- `chance(p%)` with (*T*, *F*) is `temp[0] = random(below: 100)`, its true edge to `temp[0] < p` with (*T*, *F*), its false edge to Error.
- `assert c` is `c` with (next statement, Error).
- `return c` is `c` with (true exit, false exit).
- `return Some((a, b))` (or `(a, b)` without `Option`) is `temp[i] = a`, then `temp[j] = b` for the result temps *i*, *j*, in order, then the true exit. A value that is its own result temp writes no node. `return None` is the false exit.
- `{ A }` is *A*, which continues after the block.
- `break`, `continue` and `goto` are edges. `break 'name` out of a block goes to the statement after it.
- `error()` is an edge to the Error exit, `fall_off_end()` an edge to the index one past the last node.

**Calls** use the encodings in [Calls](#calls), **primitives** the field descriptions plus `unknown` bits at the version chosen in [Primitives](#primitives). The header comes from `#[bhav]` and the signature: one parameter per declared slot, and the local count below.

**Variables** take local slots.
- Two variables share a slot when neither is live where the other is written. Each takes the lowest slot free for its whole life, in order of declaration.
- Raw `local[i]` slots the function uses never go to a variable. The local count is the highest slot a variable takes plus one, or `locals` if that is larger.
- `let x = v` is the assignment `x = v`. A `let mut x = 0;` that runs before the function's first node emits none, since locals start at 0 ([r3-vm-runtime.md](research/r3-vm-runtime.md)).
- A save holds a frame's locals by index ([r3-save-stacks.md](research/r3-save-stacks.md)), so in a tree that can yield, a variable live at a stop point keeps its slot from one version to the next: the decompiler pins those with `#[slot(n)]`.

**Layout.** Anchored nodes sit at their indices and the entry is node 0. The compiler may order the rest freely, merge identical tails, thread jumps and fuse steps into `inc_lt` and `dec_gt` nodes as above. It may not change the order of node executions along any path, drop a node, or duplicate an anchored one.

The round trip compares locals up to renaming: wherever the two trees read a local as the same operand, the same writes, or the zero a local starts at, have to reach both. Either tree may leave out a store nothing reads again, `local[k] = v` with `v` a literal, an in-range temp, param or local, or `stack.id`, since locals belong to the frame; the decompiler leaves those out. A local that only copies `stack.id` or a parameter compares as that value wherever it is read before the value changes, so the decompiler reads the original there and leaves the copy out: `local[1] = stack.id; … local[3] = local[1];` is `local[3] = stack.id;`. An `inc_lt` or `dec_gt` node that can be split compares as its step and comparison. Runs of `:=` assignments compare up to swapping adjacent ones that commute: neither writes what the other reads or writes, and at most one can raise an error, in which case the other writes only locals or the stack object, which an error discards with the frame.

Node counts change, and the iteration limit (100,000 nodes between yields) counts nodes, so a loop that runs into the limit may stop at a different point. The round trip accepts that.

## Canonical form

The formatter prints the AST, so decompiled and hand-written code look alike.
- Four-space indentation, `{` on the line that opens it, one statement per line.
- A condition longer than 100 columns breaks before each `||` or `&&` at its level.
- Attributes go on their own lines; one blank line separates functions.
- Intrinsic arguments follow the description's order.
- `!(a > b)` prints as `a <= b`.
- Trailing `// …` notes say what a number refers to, as in `.sasm`: the tree a `run_tree_by_name` names, the object a GUID names, a constant's value.

## Examples

Level-1 output for two Maxis trees, with names from the generated bindings. Compare the `.sasm` in [sasm.md](formats/sasm.md#example) and [sima-example-tv-channels.md](sima-example-tv-channels.md#1-assembly-sasm-as-printed-today).

"Wait For Notify" can yield, so its two `idle_for_input` nodes are anchored. The leftover operand bytes the `.sasm` keeps are gone, because neither Expression nor Idle for Input reads them.

```sima
#[bhav(0x0119, name = "Wait For Notify", tree_version = 0x8)]
fn wait_for_notify(me, _: i16, _: i16) -> bool {
    if param[1] == 0 {
        if me.data.hurry_speed > 0
            || me.motive.hunger < -99
            || me.motive.bladder < -99
            || me.motive.energy < -99
        {
            return true;
        }
        @n2 await idle_for_input(ticks: param[0]);
    } else {
        @n5 await idle_for_input(ticks: param[0], start_queued: 1);
    }
    if me.data.flags.has_flag(notified_by_idle_for_input) {
        me.data.flags.clear_flag(notified_by_idle_for_input);
        return true;
    }
    if me.data.hurry_speed > 0 {
        return true;
    }
    if me.person.interactions_linked_deleted != 1 {
        return false;
    }
    me.person.interactions_linked_deleted = 0;
    true
}
```

"Channel - Find Max Fun Channel" never yields, so nothing is anchored. The two-node result tail is duplicated instead of jumped to. The callee "Channel - Can Pick Weather Channel?" keeps its padding arguments, which level 2 trims once it knows the callee's parameter count.

```sima
#[bhav(0x200A, name = "Channel - Find Max Fun Channel", locals = 4, tree_version = 0xFFFF8012, header_flag = 0x06)]
fn channel_find_max_fun_channel(_: i16) -> bool {
    stack.id = 0;
    local[2] = -5;
    param[0] = category[29];  // [29] = 29
    while set_to_next(search: category_in_param0) {
        if test_object_type(object: stack.id, guid: 0xF254EED7)  // Television - Channel - Weather
            && !channel_can_pick_weather_channel(stack.id, stack.id, stack.id, stack.id)
        {
            continue;
        }
        if stack.semi_attr[0] != 0 && !satellite_dish_exists(..temps) {
            continue;
        }
        if !run_tree_by_name(name: 4, strings: semiglobal, how: run, skip_global, skip_semiglobal) {  // "CT - Get Like Value"
            continue;
        }
        local[0] = temp[0];
        local[1] = stack.id;
        if local[0] <= local[2] {
            if local[0] != local[2] {
                continue;
            }
            temp[0] = random(below: 100);
            if temp[0] < 40 {
                continue;
            }
        }
        local[2] = local[0];
        local[3] = local[1];
        if local[2] != tv_channel_like_values[4] {  // [4] = 3
            continue;
        }
        temp[0] = random(below: 100);
        if temp[0] < 50 {
            continue;
        }
        temp[0] = local[2];
        temp[1] = local[3];
        return true;
    }
    if local[3] <= 0 {
        return false;
    }
    temp[0] = local[2];
    temp[1] = local[3];
    true
}
```

## Open questions

- **Flags with unknown meanings.** The bits `unknown(…)` carries: most often Push Interaction's byte 3 bit `0x04` (8,701 Maxis nodes) and Break Point's byte 3, the high byte of an owner word (30,958 nodes, which raise error 91 if they run). Naming them takes in-game tests.
- **Trees without nodes** raise error 1000 when called; the core has no form for them.
