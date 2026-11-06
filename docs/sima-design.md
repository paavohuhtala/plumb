# Sima — language, compiler, decompiler and interpreter

Design of the high-level layer over SimAntics: the Sima language, its compiler to BHAVs, the structuring decompiler from BHAVs, and the partial interpreter. The core language, everything that maps one to one onto nodes, is specified in [sima-reference.md](sima-reference.md). Syntax sketches of the rest are in [language-mockups.md](language-mockups.md); a worked example through all three forms (assembly, decompiler output, idiomatic Sima) is [sima-example-tv-channels.md](sima-example-tv-channels.md). The facts this design rests on are in [r3-vm-runtime.md](research/r3-vm-runtime.md) (VM semantics) and [r2-bhav-corpus.md](research/r2-bhav-corpus.md#control-and-data-flow) (corpus measurements).

## What each tool promises

| Tool | Promise |
|---|---|
| `.sasm` assembler/disassembler (exists) | Byte-exact round trip of every BHAV |
| Decompiler | Every BHAV in the corpus renders as Sima. Compiling that output gives a tree that **behaves the same** in the game; bytes, node order, local layout differ |
| Compiler | Sima → BHAVs and supporting resources, with an ABI that other code (Maxis, other mods, saved games) can rely on where it has to |
| Interpreter | Runs trees against a mocked world with the game's confirmed semantics: unit tests, differential testing of compiler and decompiler, and stepping through mod code |

Byte equality after decompile → compile is not a goal: it would force the language to carry Edith's node layout, padding arguments and leftover operand bytes. Behavioural equality is, and it is checked mechanically (see [Round trip](#round-trip)).

## The machine, in brief

What every part of the design has to respect, all **confirmed** in R3:

- **A thread per object**, holding the frame stack and **8 temps** (signed 16-bit), shared by every frame. Check trees (guards) run synchronously on the caller's thread and share its temps.
- **A frame per call**, holding its tree ID, node index, params, locals and its own **stack object**. A call copies the caller's stack object into the callee; a return restores nothing, so the caller keeps its own. Calls therefore never clobber the caller's stack object. Locals start at 0. Params and locals beyond the header's counts raise error 8.
- **Me** is the object whose thread runs, whoever's tree it is. In an interaction's action tree that is the Sim, the stack object is the target object, and the **tree table** (which private and semi-global trees calls and constants resolve to) is the target object's.
- **Three exits:** true, false, and Error, which is a runtime error (dialog, no return).
- **Calls** pass at most 8 arguments: up to 4 computed from data owners, or up to 8 literals, or the caller's temps or params. Beyond 8, callees read zeros or garbage.
- **Values** are 16-bit words; motives are floats on Sims; money lives outside the variable space. A missing constant raises error 46, never reads as 0.
- **Yields** happen in a handful of primitives (sleep, idle, animate, route, a few others) and through calls. A thread runs at most 100,000 nodes between yields and nests 1,000 calls.
- **Persistence:** lot saves store each frame's tree ID, node index, params and locals, and look nothing up on load. A tree that can be on a stack when the game saves keeps its ID, its stop-point node indices and its local count across mod versions ([r3-save-stacks.md](research/r3-save-stacks.md)).

What the corpus says (48,926 unique Maxis trees):

- Median tree 5 nodes, p99 63. 23.5% have loops, 0.3% are irreducible.
- A structurer with short-circuit collapsing, small tail duplication and labelled blocks needs `goto` only into irreducible regions: **0.3% of trees**, almost all with one or two.
- False → Error on a call almost exactly means "the callee never returns false" (99.8%); on primitives that never take the false branch it is 99.6%.
- 27.8% of calls are followed by a read of a result temp; temps-mode calls are mostly "no arguments" (96% go to callees with no parameters).
- 29.6% of trees may yield; 8.2% reach a dynamic or unresolved call, so whether they yield is unknown statically.

## Shared infrastructure

The compiler, decompiler, interpreter and analyses share one model of SimAntics code. The `.sasm` text is not part of it; only the decoded instruction model below it is.

```
BHAV bytes ⇄ decoded nodes (simantics-asm: Form, Expr, CallArgs, Prim)
                   │
             node IR + primitive semantics  ──► interpreter
                   │
          CFG, dataflow, effect summaries  ◄── program context (tree tables, GLOBs, BCONs, strings)
                   │
        decompiler ──► Sima AST ◄── parser          formatter prints the AST
                   ▲        │
                   └─ compiler: AST → node IR → BHAV
```

- **Decoded nodes** already exist: every operand form round-trips through `Form`/`Prim`.
- **Primitive semantics table.** One description per primitive and node version, extending the field descriptors in `prims.rs`:
  - each field's direction (read, write, both) and its implicit inputs and outputs (temps, params, locals, the stack object) — `random` writes its target, Find 5 Worst Motives writes temps 0–4, `set_to_next` with `category_in_param0` reads param 0;
  - false-exit meaning: never / failure / a real result;
  - yields: never / always / depending on operands;
  - world class: pure / data / engine subsystem;
  - whether it pushes a frame and with which tree table.

  This table is the main shared asset: the decompiler reads it to know data flow, the compiler to know what a lowering clobbers, the interpreter to know which handler or stub to call, the effect analysis to propagate. The catalogue in [primitives.md](research/primitives.md#catalogue) is its source.
- **Program context.** For a tree and a code owner (an object definition): which tree each call reaches, which BCON each constant reference reads, which strings an index names, which semi-global attribute labels apply. The `Symbols`/`Context` layers in `simantics-asm` grow into this, backed by the analysis database once it exists.
- **Analyses** over the node IR: CFG with live edges (dead false edges of never-false nodes dropped), dominators, loops, reducibility; dataflow over slots (params, locals, temps, the stack object); effect summaries per (tree, code owner). The flow survey's CFG code is the starting point.
- **Sima AST**, shared by the parser and the decompiler; the formatter prints it. One printer means decompiled code and hand-written code look alike.

Crates: `simantics-ir` (node IR, primitive semantics, CFG and dataflow, effects), `sima` (syntax, AST, formatter, name resolution, types), `sima-compile`, `sima-decompile`, `simantics-vm`.

## Language

Rust is the syntax inspiration, not a template: Sima keeps constructs that mean something on a 16-bit, three-exit, per-thread-temps machine and drops the rest. Every construct has a predictable lowering, and the platform's facts (exits, temps, yields, the stack object) stay visible where they matter.

Rust wins over a C#-like syntax, which more modders know from Sims 3, for two reasons. `Option`, `let … else` and `?` express SimAntics' exits and "not found" results directly. And code that looks like C# invites reading Sima as "Sims 2 mods in C#", so every missing C# feature (strings, exceptions, `new`, 32-bit `int`) would be a surprise.

### Syntax basics

- Statements end with `;`; a block's last expression without `;` is its value.
- `if`, `else` and loop bodies always take braces.
- Rust's naming conventions: `snake_case` functions and values, `CamelCase` types and variants, `SCREAMING_CASE` constants; `Some`/`None`.

### Values and types

- `i16` and `bool`. Arithmetic wraps at 16 bits, as the VM does.
- **Enums**, either literal (`enum Mode { A = 0, B = 1 }`) or **backed by a BCON**: each variant is an entry, read at run time so tuning mods apply. BCON-backed variants may share a value (the TV's like table is `[0, 1, 2, 2, 3]`), so comparisons and `match` are by value, in order.
- **Object types**: an object definition (`Television`), a semi-global (`TVGlobals`), an interface (`Channel`), `Person`, and `Object` for any. A value of an object type is an object ID; `Option<T>` uses ID 0 as `None`, as Maxis does. `NeighborId` is a separate type: `stack.id` holds neighbour IDs too, and mixing the two is a classic bug.
- **Tuples and `Option`** are values with a fixed layout of one or more words. They live in locals, can be assigned, matched, passed (one argument slot per word) and returned (one temp per word). `Option<T>` needs no tag word when `T` has an unused value (object ID 0); otherwise it carries one. At a return, `Option` maps onto the true and false exits.
- **Tables**: named layouts over a BCON. Fields are laid out in order, `@ n` places one at an explicit entry, and entries a declaration leaves out stay reachable by index (`ChannelTuning[12]`). `[i16; Like]` is one entry per variant, indexed by the variant: the index must be a known variant at compile time, because a BCON-backed variant's value can't be turned back into its entry number. A literal enum can index at run time.
- **A BCON is just words; a declaration chooses the view.** The same BCON can be an enum, a table, or both over different entries. An undeclared BCON is reachable as `table[i]` with its TRCN labels.
- **Object arrays** declared per object, typed by element.
- **Opaque built-ins**: `Money` (the engine's 32-bit value; operations such as `can_afford`, `spend`, `funds()` as a ten-thousands/units pair) and motives (floats changed in place; reading one is an explicit rounding).
- **References to resources**: string entries, animations, dialogs, trees by name, typed by the table they index. A dialog string can't be passed where an animation is expected.

Not in the model: references, closures, function values, heap data, generics beyond the built-in `Option`, tuples and tables, 32-bit arithmetic, strings as values, recursion limits beyond the VM's (1,000 frames; recursion itself is fine).

### Names for data

Magic numbers are the main obstacle to reading SimAntics, so every index into a table has a name:

- **A mod's own tables are declared by name and the compiler assigns indices.** Strings live in per-language TOML keyed by identifier, and code refers to the key (`strings.menu.friends_plus_20`). A literal used in place (`dialog("…")`, `animate("a-juggle-loop")`) is interned into the right table. Indices are recorded in `.meta`, so they stay stable between builds.
- **The game's and other mods' tables get generated names**: `Anims::AJuggleLoop`, `objects::BabyBottle` (GUIDs by OBJD name), `Category::…`, BCON entries by their TRCN labels, attributes by their STR# `0x100` labels, engine fields by the behaviour tables. The identifier rules are the ones `.sasm` names already use. Generated per edition from the game data, never checked into a mod, and overridable from the annotation layer.
- **Constants**: `const` is inlined as a literal and known at compile time. `static` is an entry in the object's BCON (with a TRCN label), read at run time: tuning mods can change it, a missing entry raises error 46 and writing it raises error 19, so it is never a compile-time value. The game's BCONs are generated `static` tables and enums, and `bcon(scope instance, entry)` is the raw reference, spelled as in `.sasm`.
- **Object and semi-global declarations** list attributes as plain fields (`in_use: bool,`), with the indices allocated into `.meta`; other members keep a keyword (`array`, `const`, `interaction`).
- **Categories carry object types.** The library annotates a category with the interface or object type its members have (`#[objects(Channel)] TvChannel`), so `for channel in objects(category: Category::TvChannel)` infers `channel: Channel`. That is a claim, not a check: any mod can put an object in any category, and a dynamic call's failure branch is where a wrong claim shows.

### Code ownership: where functions live

- `impl Television { … }` holds private trees, `impl TVGlobals { … }` a semi-global's trees, top-level functions are global trees. The block decides the tree's group and ID range.
- **`me` and `self` are two different objects.**
  - `me` is Me, the object whose thread runs: in an interaction, the Sim. The name follows SimAntics' own "Me"/"My" data owners. A function that uses it declares `me: Person` (or an object type), and it takes no argument slot.
  - `self` is the stack object the frame starts with, the object the code is about. `fn is_tv_on(self, me: Person) -> bool` reads `self.attr[0]` straight from the stack object and takes no argument slot either. This is Maxis' convention for helpers on the current object: "In Use?" and "TV - Is TV on?" take no arguments and read the stack object they inherit, and 58.8% of trees may read the stack object before setting it.
  - Neither is the code owner. The tree table a call resolves against is not a value, so an `impl` block decides only where a function lives and who can call it statically.
  - At a call, `x.f()` costs nothing when the caller's stack object already is `x`, and one `stack.id = x` otherwise.
  - Functions without `self` are free to overwrite the stack object at once, like "Find Max Fun Channel".
- **Static calls resolve against the running code owner.** `find_max_fun_channel(me)` from a TVGlobals tree works only in code whose tree table links TVGlobals, which the type checker knows from the object's declared semi-global. A semi-global tree that calls a private ID (243 times in Maxis) becomes a function the object must provide, like a trait method.
- **Calling another object's code is dynamic.** `channel.like_value(me)` compiles to Run Tree by Name on the stack object, `obj.function(Function::Init)` to Run Functional Tree. `interface Channel { #[tree_name("CT - Get Like Value", private)] fn like_value(me: Person) -> Like; }` declares such a protocol; the database proposes interfaces by summarising same-named trees across objects (all 17 "CT - Get Like Value" trees in UC write temp 0 and exit true). A dynamic call returns `Option<T>`, since the tree may be missing or exit false, so it is used with Rust's `let Some(x) = obj.f() else { … };` or `if let`. Its arguments follow Run Tree by Name's ([r3-vm-runtime.md](research/r3-vm-runtime.md#run-tree-by-name)): up to 4 words from the caller's params or from data owners, or the temps; results come back in the temps, which the callee shares in every mode but `run_in_stack_object`. Methods that may yield push the tree; ones that don't can run it at once.

### Functions and the ABI

- **Exits.** `-> bool` is the true/false exit. `-> T` exits true with the value in temps. `-> Option<T>` exits false for `None` and true with the value. `-> never` for main loops and parked threads. `error()` takes the Error exit.
- **A bare call means "false is an error"**, as in half of all Maxis calls. `f()?` returns false from the caller; `if f() { … }` branches; `_ = f()` discards the result (Maxis' `-> X else X`, about 20k nodes).
- **Results in temps.** Results go to temps 0, 1, … in order; `#[results(temp[1], temp[2])]` keeps an existing tree's layout. At most 8 results; temps are thread-wide, so a caller copies a result before its next call (the compiler does this).
- **Arguments.** At most 8. The compiler picks the encoding per call: data-owner values (up to 4 computed), literals (up to 8), or temps (up to 8, written just before the call). Padding past the callee's parameter count is never generated.
- **Pinned ABIs.** Externs (bindings to Maxis and other mods' trees), overrides (`#[bhav(0x200A)]` replacing an existing tree) and `pub` functions other mods may call have a fixed ABI: parameter count, argument encoding, result temps and the full set of temps written. The compiler reports a body that writes a temp the declared ABI doesn't allow. Internal functions get whatever the compiler chooses.

### Control flow

- `if`/`else` and blocks as expressions, `&&`/`||` with short-circuit lowering onto shared targets.
- `match` over values with constant, enum, `|` and range patterns. Arms are tested in order (constant patterns are run-time values). An arm binding a variant from an or-pattern (`level @ (Like::Hate | Like::Love) => table[level]`) expands once per variant, the general answer to operands that only accept literals (Maxis writes such switches by hand: "Budget - Make Transaction" holds 16 copies of one `alter_budget`).
- `loop`, `while`, `for i in 0..n`, `for o in objects(…)` (lowers to `set_to_next` with the loop variable in the stack object; filters, `find`, `count`, `min_by` and `random_pick` cover the shapes Maxis writes by hand), labelled `break`/`continue`.
- `defer` for brackets that must close on every exit: In Use? → Standard Entry … Standard Exit.
- `goto` and labels exist for decompiled code and faithful rewrites of it; hand-written code rarely needs them.
- `chance(60%)`, `random(n)`, `min`, `max`, `abs` as built-ins that lower to single primitives.

### Effects

A fixed set of built-in effects, inferred for every function by propagation over the call graph, per (tree, code owner) because calls resolve per object:

| Effect | Used for |
|---|---|
| `yield` | `await` at call sites, guards (error 1105), stale-value lints, which trees are persistent in saves |
| `temps(…)` | which temps a call clobbers; results; pinned-ABI checks |
| `stack_object` | whether a primitive in this frame changes the stack object (calls never do) |
| `world` reads / writes | stale values across yields; guards that write state |
| `engine(routing, anim, ui, …)` | which stubs a test needs |
| `dynamic` | Run Tree by Name, functional trees, Lua: inference stops, the declaration supplies a bound |
| `advert`, `action_string` | the two per-tree flags the engine itself computes |

- Declared only at boundaries (externs, interfaces, Lua, dynamic calls): `#[effects(!yield, temps(0))]`. Elsewhere an annotation is an assertion the compiler checks. No user-defined effects and no handlers; the test harness's `stub` is the only thing that supplies a result for an effect.
- `await` marks every call that can yield. A function whose effects depend on the code owner (a semi-global calling private trees) is checked per object that links it.
- Functions are not marked `async`. Nothing about a yielding function's type differs, since the whole thread suspends; the effect would spread to every caller (29.6% of trees); and whether a tree yields depends on the object running it and on mods overriding its callees. Inference computes it; boundaries declare it with `#[effects(yield)]` or `#[effects(!yield)]`; the IDE shows it as a hint.

### Interactions

`interaction Juggle on JugglingBalls { … }` generates the TTAB entry, its strings and the guard and action trees, with the conventions the corpus shows:

- `guard(sim, obj, autonomous)` — Maxis guards read param 0 as "autonomous" (1,722 of 4,540). Guards must not yield; the compiler checks the effect.
- `ads { Fun = 40 }` for check-tree advertisement writes, `menu.item(text, value)` for dynamic pie menus (the action receives the value as a parameter), `hidden`.
- `action(sim, obj)` binds Me to the Sim and the stack object to the object; private and semi-global names resolve against the object.

### Primitives and the standard library

The rule: **facts about the game are data, anything with a body is Sima source, and both become the same declarations** in one symbol table that the compiler, the decompiler and the LSP all read.

| Layer | Form | Written by | Contents |
|---|---|---|---|
| Intrinsics | Rust, from the primitive semantics table | the toolchain | every primitive with the named arguments of `prims.rs` (`prim::animate_sim(anim: …, ik_object: obj)`), every data owner (`owner(0x0D, 3)`), engine fields from the behaviour tables |
| Generated bindings | in-memory declarations, built from the analysis database per edition and load order | the toolchain | an `extern` for every global and semi-global tree (name from the tree name, parameter count, results, `can_fail`, effects), BCONs, string tables, GUIDs, attribute labels |
| Library declarations | `.sima` files without bodies | people | names, parameter names and types, enums and tables over BCONs, interfaces, categories' object types, doc comments; each keyed to what it describes (`#[bhav(global 0x0123)] extern fn get_motive(sim: Person, motive: Motive) -> i16;`) |
| Library wrappers | `.sima` functions, mostly `#[inline]` | people | `sim.motive(Motive::Energy)`, `sim.route_to(obj, slot: 0)`, `idle(ticks)`, `chance(p)` |
| Annotations | TOML sidecars keyed by (group, instance, node) | the IDE, agents and people | what lives inside one tree: local names and types, node notes, tags |

- **Merging.** A library declaration overrides the generated binding with the same key, so the library is a set of refinements, not a copy of the game. A declaration is checked against the tree it names in the effective load order: a parameter count that doesn't match, or declared effects the inferred ones contradict (a mod's override may yield where Maxis' tree didn't), is a diagnostic. The generated layer is never shipped. Every user regenerates it from their own install, which also keeps game data out of the library.
- **One home per fact.** A tree's name and signature live in its binding, not in the annotations, so renaming a Maxis tree or one of its parameters in the IDE edits the library's `.sima` (through the LSP, which needs comment-preserving edits anyway). Annotations hold only what is inside a tree, which is all the decompiler needs beyond signatures.
- **Annotations** live in this repository under `annotations/`, one set for every edition (the Ultimate Collection is a superset of the Legacy Collection). Each file records a hash of the tree it was written against; when the effective tree differs (another pack's copy, an override), its annotations are shown as stale for review instead of being applied to nodes that may have moved. Release builds ship the folder next to the executable, and in a checkout it is the repository's folder. The active project's annotations and the user's own come before it, and the IDE and the MCP `annotate` tool write to one of those ([tree-source-design.md](tree-source-design.md#annotations)). The shared set grows through ordinary pull requests.
- **Viewing.** `plumb stdlib dump` prints the generated layer as `.sima` for reading and searching, and the LSP shows it as virtual documents for go-to-definition. These are views, regenerated, never edited or checked in.
- **The decompiler reads the same symbol table.** Bindings give calls their names and typed arguments, enum and table views give constants their names, interfaces turn Run Tree by Name into method calls.
- **Wrappers are recognised by compiling them.** Each `#[inline]` wrapper's node is compiled once and decompiled, with its parameters as holes, so it compares in the form the decompiler gives every node, whatever encoding the original used. The decompiler replaces a matching node with the wrapper call, and the most specific pattern wins. So the wrapper's source is the single definition of both directions. A wrapper whose node writes a temp or local of its own isn't recognised, since a caller may read it afterwards, and neither is a body of several nodes, whose call would stand for several nodes in the source map; both are still usable in the compiler. The shipped `library/` holds wrappers for primitives the corpus calls the same way thousands of times ([sima-reference.md](sima-reference.md#wrappers)).
- **Extensible.** Library files are ordinary modules: anyone adds `impl Person { … }`, `extern` blocks for Maxis trees or another mod's (by group and instance), interfaces and wrappers. The community library ships like the annotation sidecars, versioned, with its declarations checked against each edition's data.

### Lua

`#[lua("scripts/x.lua")] extern lua fn x(a: Person) -> i16;` compiles to primitive `0x7E` with the source in a LuaScript STR# entry. Lua runs synchronously and its effects are declared, not inferred.

## Compiler

Pipeline:

1. **Parse, resolve, type check** against the program context: the mod's own declarations, generated bindings for the game and installed mods, the annotation layer.
2. **Effect inference** over the call graph; check guard and ABI constraints.
3. **Lower to node IR.**
   - Expressions onto locals (Expression is two-operand and in place); nested calls into sequences with result copies.
   - `let` bindings onto local slots by liveness and interference. Slots a function uses raw (`local[i]`) are reserved. In persistent trees, variables live at a stop point keep their slot (`#[slot(n)] let …`, which the decompiler emits) and the local count stays pinned; elsewhere the layout is free.
   - The stack object as a per-frame register: loaded when an object's fields are accessed, an object-taking primitive needs it, or a `self` receiver is passed. Never reloaded after calls, since they can't change it.
   - Temps allocated per call site, honouring results, implicit primitive inputs and pinned ABIs.
   - Constants as references (BCON) or literals (`const`); strings interned.
   - Switch expansion for literal-only operands.
   - The false edge of a node that can't take it goes to Error, as Maxis does.
4. **Clean up**: jump threading, merging identical tails, removing unreachable nodes. Nothing that would change the order of world effects.
   - Fusing `x += 1` followed by `x < y` into one `++x < y` node (and `-= 1`, `>` into `--x > y`). The fused operator reads `y` before incrementing and compares a motive's truncated value where a plain read rounds, so it applies only when `x` isn't a motive and `y` can't alias `x`. The fused forms `x.inc_lt(y)` and `x.dec_gt(y)` stay in the core for the nodes that can't be split.
5. **Lay out nodes.** Persistent trees (those that can yield) keep the indices of their stop points from `.meta`; other nodes fill around them. Non-persistent trees are laid out freely. Format `0x8009` always; at most 32,767 nodes.
6. **Encode** through the existing node encoders, and write **source maps** (node → span) to `.meta`, so error dialogs and the interpreter's traces point at source lines.

`wrap` copies the original tree to a new ID and generates the wrapper with the original's pinned ABI ([language-mockups.md](language-mockups.md#wrapping-maxis-code)).

## Decompiler

Output comes in levels; each is complete for the whole corpus.

1. **Structured.** CFG → Sima control flow: `if`/`loop`/`break`/`continue`/early `return`, short-circuit conditions, small exit tails duplicated rather than jumped to, and a jump forward past code as a `break` out of a labelled block. `goto` only enters irreducible regions (0.3% of trees, usually one or two jumps). Operands as intrinsics and raw slots (`temp[0]`, `param[1]`). Its output is exactly the core language of [sima-reference.md](sima-reference.md).
2. **Analysed.** Using the primitive semantics table and callee summaries:
   - locals split into variables by def–use webs: each web is a `let` with a generated name, a slot reused for unrelated values becomes several variables, and a web that reads a slot before any write starts as `let mut x = 0;` (locals start at 0, and the compiler drops that write while the slot is untouched); in persistent trees, webs live at a stop point keep their slot with `#[slot(n)]`;
   - `x += 1; if x < y` rather than `x.inc_lt(y)` wherever the fused node can be split;
   - copy propagation and dead-store removal over slots (saving the stack object in a local that is never read back is dead, since it is per frame);
   - signatures: dead-on-entry parameters, results in temps (the temps a tree writes on every path that returns true and a caller reads after it does, found over the call graph to a fixpoint since a caller that returns at once passes them on), `Option` when the tree can also return false, `self` where the tree reads the inherited stack object as an object and never as a plain number;
   - implicit `else error` dropped where the callee never returns false;
   - padding arguments trimmed to the callee's parameter count;
   - `for o in objects(…)` from `set_to_next` loops, `match` from `==` chains (5,696 of length ≥2), `chance` from `random` + compare;
   - generated names for constants, strings, GUIDs and trees; constant values as comments, never inlined;
   - wrapper recognition: `#[inline]` library wrappers, by their compiled patterns ([standard library](#primitives-and-the-standard-library)).
3. **Annotated.** Names, types, enums, interfaces and comments from the annotation sidecar, keyed by (group, instance, node) so they survive regeneration. A variable is keyed by its slot and its web's lowest defining node (`local[0]@n4`, or `@entry` for a web live from entry), not by slot alone, since one slot can hold several variables. Where each fact lives and how the printer applies it: [annotated-decompile.md](annotated-decompile.md).

What the decompiler must not do: fold through calls (a mod may override "Satellite Dish Exists?", which always returns false in UC), drop arguments a callee ignores today, or assume constant values. What it can't know: names, intent, and the types of values that come from dynamic dispatch or the world, beyond what the annotation layer or a database heuristic supplies.

### Round trip

- **Exact:** `.sasm` keeps every byte.
- **Behavioural:** compile(decompile(t)) must be **observationally equivalent** to t. Starting from the same state, both trees take the same exit and perform the same world operations in the same order: the same primitives with the same operand values, the same calls with the same arguments. The full temp state matches at every exit, call, yield and primitive that reads temps. Locals, node order and node count may differ.
- **Persistent trees** additionally keep their ID, local count and stop-point node indices. The decompiler marks stop points (`@n17` anchors on yielding statements), and the compiler places them at those indices.
- **Checked two ways:**
  - Statically: translation validation over the two node graphs. A simulation relation over decoded nodes, modulo renaming of locals and rewriting of pure Expression sequences. Decidable for loop-free regions, and with loop correspondences from the structurer for the rest.
  - Dynamically: differential runs in the interpreter with randomised mock worlds.
- `plumb survey decompile` runs decompile → compile → validate over the corpus. Like the `.sasm` round trip, it is a gate. It also formats each printout as `plumb fmt` would, which must keep its comments and format to itself, and places a comment on every node as `plumb convert` would.

## Interpreter

`simantics-vm` implements the confirmed R3 semantics: threads and frames as above, argument modes, exits and VM error codes, iteration and depth limits, synchronous runs, tree tables and call resolution, Run Tree by Name search order, constant lookup and its errors, Expression semantics (wrapping, `mod`, division by zero, float motives).

- **World model**, data only:
  - objects instantiated from real OBJDs, with attributes, semi-attributes, object data, person data, motives, arrays, tokens and relationships;
  - simulator globals and family funds;
  - an object registry for `set_to_next` and `test_object_type`.
- **Engine primitives** (routing, animation, UI, autonomy, …) go through a stub interface. A stub returns a configured result, can yield for some ticks, and records the call. 25% of Maxis trees reach only pure and data primitives, 28.5% need no engine stub at all, and another 47.9% need one or two kinds, so a dozen stub kinds cover most code.
- **Scheduler**: ticks over threads, so interactions, idles and notifications run as in the game.
- **Uses:**
  - Sima `test` blocks (`mock`, `stub`, `run interaction`, `assert_called`, `snapshot`);
  - differential testing of the compiler and decompiler;
  - mod debugging through the daemon: breakpoints, step in/over/out, forced returns, a live view of the stack object, params, locals, temps and object data (Volcanic's feature set), with source maps back to Sima or `.sasm`.
- **Seeding from the game** (later): load an `ObjectError` log's stack and values, or a lot save's objects and stacks, into the mock world to reproduce a failure.

## Order of work

1. **Shared IR**: node IR, the primitive semantics table, CFG and dataflow (merging the flow survey's code).
2. **Interpreter core** over pure and data primitives, with tests written in Rust against `.sasm` fixtures. It exists before the compiler so every later step has an oracle.
3. **Operand coverage.** For every primitive in use, which operand bytes its handler reads, recorded in its description, so decompiled code carries `unknown(…)` only where a handler reads bits no field describes.
4. **Decompiler level 1, parser and formatter for the core language ([sima-reference.md](sima-reference.md)), and a compiler for it.** The corpus's decompiled trees are the compiler's first test suite; `plumb survey decompile` becomes a gate.
5. **Decompiler levels 2–3 and effect inference**, growing the language with each recognised idiom: variables, signatures, `Option`, loops over objects, `match`, names.
6. **Idiomatic authoring**: interactions, interfaces, enums and tables over BCONs, string tables, `wrap`, the standard library, `test` blocks.
7. **Debugging** through the daemon.

## Open questions

- Guards: whether the TTAB guard path binds Me to the Sim and the stack object to the target (confirmed for actions), and whether it preserves the caller's temps.
- Type inference for loop variables from object categories needs the database to know which category each object's init sets.
- Whether `goto` stays legal in hand-written code.
