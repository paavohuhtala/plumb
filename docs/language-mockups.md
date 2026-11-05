# Plumb — language and format mockups

Syntax sketches to react to. Names, string tables, BCON/BHAV instances and operand spellings below are illustrative; the encodings behind them follow `docs/formats/bhav.md` and `docs/research/primitives.md`. The working language name is **Sima** and source files use `.sima`.

## 1. Source tree of a mod

```
juggling-balls/
├── mod.toml                     # mod metadata, target editions, required packs
├── objects/
│   └── juggling-balls/
│       ├── object.toml          # OBJD fields, catalog strings, GLOB link
│       ├── object.toml.meta
│       ├── juggle.sima          # interactions + functions
│       ├── juggle.sima.meta
│       ├── constants.sima       # tunables that become BCON (+ TRCN names)
│       └── constants.sima.meta
├── patches/
│   ├── dance-check.sima         # wraps a Maxis semi-global tree
│   └── dance-check.sima.meta
├── scripts/
│   └── attraction_bonus.lua     # Lua sources for extern lua fns
├── tests/
│   └── juggle.test.sima
└── strings/
    └── en.toml                  # STR#/CTSS text per language
```

`plumb build` produces `juggling-balls.package`. Until the decompiler can structure code, `plumb unpack some.package` writes the lower-level layout of [formats/source-tree.md](formats/source-tree.md): a folder per group with `.sasm` for code.

## 2. Assembly format (`.sasm`) — lossless

Specified in [formats/sasm.md](formats/sasm.md) and implemented; every BHAV in the corpus round-trips through it byte for byte. One BHAV per block, one node per line. Execution falls through to the next line unless `->` names the true target; `else` names the false target, which is `error` when left out. Labels mark only the nodes something jumps to; `true`, `false` and `error` are the exits. Value spellings and operators follow Sima. Expression, calls and nearly every primitive are decoded, primitives with named arguments (`test_object_type(object: stack.id, guid: 0x6DC38A6C)`). Engine fields, flag bits, attributes, parameters, constants and called trees are written by name where a name is known.

```
bhav 0x1003 "Juggle - Can Juggle" {
    format 0x8009
    args juggler
    locals energy
    tree_version 0xFFFF8009

    stack.id = param.juggler
    stack.person.person_age >= ages.teen          else false
    call global "Get Motive" (param.juggler, 5)
    local.energy = temp[0]                        // result in temp 0
    local.energy > 20                             -> true else false
}
```

Still to come: the operand fields only the game's handlers reveal.

## 3. High-level language (`.sima`)

### Values

- `i16` is the integer type: every slot is a signed 16-bit word.
- `bool`, enums (`Age`, `Motive`, per-mod enums), object types (`Person`, `JugglingBalls`, `Object`) and their IDs, string references and constant references.
- `Money` and motive levels are opaque built-in types, because the VM stores neither as a plain word ([r3-vm-runtime.md](research/r3-vm-runtime.md#values)). Money is a 32-bit engine value that trees exchange as a ten-thousands/units pair; it offers operations (`can_afford`, `spend`, `earn`, read into a pair), not arithmetic on the balance. A motive is a float clamped to −100…100: it is changed in place, never through a copy, and reading it into an `i16` is an explicit rounding conversion.
- Values live in params, locals and temps. Tuples and `Option` are values with a fixed layout of one or more words: they can be stored in locals, matched, passed (one argument slot per word, at most 8, at most 4 computed unless passed through temps) and returned (one temp per word). `Option<T>` needs no extra word when `T` has an unused value, as object IDs have 0.
- Closures, function values, references and heap data are outside the model. Call targets are static, apart from tree-by-name.

### Objects and constants

```sima
#[semiglobal(ToyGlobals)]
object JugglingBalls {
    // Named, typed object attributes; indices are allocated and kept in the .meta
    times_juggled: i16,
    last_juggler: Option<Person>,
    in_use: bool,
}

const JUGGLE_MIN_ENERGY: i16 = 20;          // inlined as a literal

static JUGGLE_FUN_GAIN: i16 = 12;           // an entry in this object's BCON, read at run time, so tuning mods apply
```

### Objects are named values

There is no implicit receiver. Every object a function touches is a named value: a parameter, `me`, an attribute or a local.

SimAntics can only read and write fields of two objects directly, "Me" (the object running the thread) and the thread's single "stack object" register. A field access on any other value therefore compiles to "load it into the stack object, then access the stack object's field". The register belongs to the call frame: a callee starts with the caller's stack object and the caller gets its own back on return, so calls never clobber it. Only primitives in the same function that set it do, and the compiler reloads it after those.

A function that needs Me declares it as a `me` parameter, which binds to the thread's Me instead of taking an argument slot:

```sima
impl JugglingBalls {
    fn wear_out(me: JugglingBalls) {
        me.times_juggled += 1;              // My attribute, no stack-object traffic
    }
}
```

### Functions and results

A SimAntics function exits with true, false or error. In Sima:

- `-> bool` maps directly to the true/false exit.
- `-> Option<T>` exits false for `None` and true with the value.
- `-> T` for any other type returns the value in temps by convention (temp 0, then temp 1, …) and exits true. Temps are shared by the whole thread, so the caller copies a result into a local before the next call. Calls to Maxis functions use the same convention, with the temps each function writes declared in its signature.
- Plain parameters are copied into the callee; there are no out-parameters.

Failure handling follows the platform's use of the false exit to mean "didn't happen":

- `?` after a call returns false from the enclosing function when the call exits false.
- An unhandled false from a call that only fails on error is routed to the error exit, the same as Maxis code.
- `error()` takes the error exit explicitly. The VM treats the error exit as a runtime error ("Undefined Transition", code 1100): it shows the in-game error dialog and never returns to the caller, so it is for bugs, not control flow.

```sima
fn can_juggle(sim: Person) -> bool {
    if sim.age < Age::Child {
        return false;
    }
    sim.motive(Motive::Energy) > JUGGLE_MIN_ENERGY
}

fn fun_gain(sim: Person) -> i16 {
    let mut gain = JUGGLE_FUN_GAIN;
    if sim.personality(Trait::Playful) > 700 {
        gain = gain * 3 / 2;            // three in-place Expression nodes on a local
    }
    gain                                // returned in temp 0
}
```

Expressions lower onto SimAntics' two-operand, in-place Expression primitive, with intermediate values in locals. Trees are emitted in format 0x8009, which has 16-bit branch targets.

### Yields

A Sim's thread suspends at primitives such as routing, animation and dialogs. The compiler knows which primitives yield and follows calls through the call graph, and `await` marks every call that can yield, so a reader sees where the world can change. Whether a Maxis semi-global call yields can depend on the object it runs for, and on mods that override it; such functions declare it with `#[effects(yield)]`.

Because the world can change at a yield, the compiler warns when a value read before an `await` is used after it without being read again:

```
warning[S0412]: `energy` was read before a yield point and used after it
  --> objects/juggling-balls/juggle.sima:31:16
   |
24 |     let energy = sim.motive(Motive::Energy)
   |                  -------------------------- read here
27 |     await sim.animate("a-juggle-loop")?
   |     ----------------------------------- the Sim's thread yields here
31 |     if energy < 10 {
   |        ^^^^^^ value may be stale
```

The same analysis flags object IDs held across a yield, since the object may have been deleted. It also flags loops with an iteration path that doesn't yield. The VM limits the nodes a thread runs between two yields (100,000, counting nodes in callees), and a loop that yields on every iteration never reaches the limit.

### Interactions

One declaration generates the TTAB entry, its strings, and the guard and action trees. The guard and action name both participants; the compiler binds each to Me or the stack object according to the interaction's thread context.

```sima
interaction Juggle on JugglingBalls {
    name = "Juggle";
    ages = [Child, Teen, YoungAdult, Adult, Elder];
    autonomy = 50;
    advertise = { Fun: 40, Energy: -5 };

    guard(sim, balls, autonomous) {
        can_juggle(sim) && !balls.in_use
    }

    action(sim, balls) {
        await sim.route_to(balls, slot: 0)?;    // routing failure ends the interaction
        balls.in_use = true;

        loop {
            await sim.animate("a-juggle-loop")?;
            sim.add_motive(Motive::Fun, fun_gain(sim));
            balls.times_juggled += 1;
            if sim.motive(Motive::Fun) > 90 || sim.wants_to_stop() {
                break;
            }
        }

        balls.in_use = false;
        balls.last_juggler = Some(sim);
    }
}
```

Animation names, dialog text and other strings compile into the object's string tables.

### Wrapping Maxis code

`wrap` copies the original tree to a newly allocated ID and replaces the original with the wrapper; `original(...)` calls the copy.

```sima
wrap semiglobal "PersonGlobals"::0x2xyz "Social - Dance - Test" (actor: Person, target: Person) -> bool {
    if target.has_flag(MyMod::NoDancing) {
        return false;
    }
    original(actor, target)
}
```

A wrapped mod is an ordinary package and works on its own. Packages are static and a resource override replaces the whole resource, so when two installed mods wrap the same tree, the last one loaded wins, exactly as with hand-made overrides today. The toolchain keeps that surface small and visible:

- The compiler overrides only the trees a mod actually wraps.
- `plumb mods conflicts` and the linter report other known mods that override the same trees.
- Wrap metadata travels in the mod's package, so tools can reason about installed mods without their sources.

Merging is an optional extra for players who want it. `plumb mods merge` reads a Downloads folder, finds every tree wrapped by more than one mod, and generates a package, loaded last, that chains the wrappers in load order and calls the original once. Where mods replace a tree outright rather than wrapping it, the merge needs a choice of which version to keep; the IDE offers that choice per conflict, merge-tool style, so a player with many tweak mods can build one merged mod with exactly the tweaks they want.

### Lua

Lua functions are extern declarations. The source lives in a plain `.lua` file, named by the attribute or found by convention (`scripts/<fn name>.lua`). At build time the source goes into a LuaScript STR# entry and calls compile to primitive 0x7E. Lua arrived with Nightlife, which every supported edition includes.

```sima
#[lua("scripts/attraction_bonus.lua")]
extern lua fn attraction_bonus(a: Person, b: Person) -> i16;

extern lua fn poker_hand_rank(cards: i16) -> i16;   // by convention: scripts/poker_hand_rank.lua
```

The `.lua` files are edited with LuaLS, using generated stubs for the engine API.

### Pinned IDs

IDs the author decides go in code; everything else is allocated into the sidecar.

```sima
#[bhav(0x1003)]   // pinned: released in v1.0, other mods call it
fn can_juggle(sim: Person) -> bool { … }

#[guid(0x5A1B2C3D)]
object JugglingBalls { … }
```

### Decompiled code

The decompiler renders Maxis trees in the same syntax. Control flow that doesn't reduce to `if`/`loop`/`match` is shown with labels and `goto`, which hand-written code rarely needs:

```sima
fn social_dance_test(actor: Person, target: Person) -> bool {
    if target.age < Age::Teen {
        goto 'reject;
    }
    …
'reject:
    return false;
}
```

## 4. `.meta` sidecar

Allocated identity lives next to the source and survives renames and moves. Pinned IDs (section 3) stay in the code and are only mirrored here for the allocator.

```toml
# juggle.sima.meta — generated, committed, never hand-edited
uid = "01J9Z3K8V4Q2W7"

[symbols]
"fn can_juggle"                 = { bhav = 0x1003, pinned = true }
"fn fun_gain"                   = { bhav = 0x1004 }
"interaction Juggle"            = { ttab_index = 0, strings = 0x0080 }
"interaction Juggle/guard"      = { bhav = 0x1005 }
"interaction Juggle/action"     = { bhav = 0x1006 }
"attr times_juggled"            = { attr = 3 }
"attr last_juggler"             = { attr = 4 }
"attr in_use"                   = { attr = 5 }
```

## 5. Annotation sidecar for decompiled Maxis code

What lives inside one tree, keyed by edition, group and instance; node-level notes keyed by node index so they survive regeneration of the decompiled view. The tree's name, parameters and results are its signature and live in the library's binding declaration instead ([sima-design.md](sima-design.md#primitives-and-the-standard-library)):

```sima
/// Autonomy and menu test for the Dance social.
#[bhav(semiglobal PersonGlobals 0x2xyz)]
extern fn social_dance_test(actor: Person, target: Person) -> bool;
```

```toml
# annotations/PersonGlobals/0x2xyz.toml
[variables]
"local[0]@n4" = { name = "relationship_daily", type = "i16" }   # local 0 as first assigned at node 4, renamed and retyped in the IDE

[nodes.7]
note = "Teen ↔ adult check — compare with the Teen guard in 'Social - Flirt - Test'."
tags = ["suspected-bug"]
```

## 6. Tests

```sima
// tests/juggle.test.sima — runs on the partial interpreter
test "elders with low energy can't juggle" {
    let sim = mock Person { age: Elder, motives: { Energy: 15 } };
    assert !can_juggle(sim);
}

test "juggling increments the counter and stops when fun is high" {
    let sim = mock Person { age: Adult, motives: { Fun: 85, Energy: 80 } };
    let balls = spawn JugglingBalls;

    stub sim.route_to(_, _) => true;
    stub sim.animate(_) => true;

    run interaction Juggle on balls by sim;

    assert balls.times_juggled == 1;
    assert !balls.in_use;
    assert_called sim.animate("a-juggle-loop") times 1;
    snapshot sim.motives;
}
```

## 7. CLI sketches

```
$ plumb xrefs "PersonGlobals::Social - Dance - Test"
Called from (effective load order, UC):
  PersonGlobals 0x20ab  "Social - Dance - Menu"         node 3
  PersonGlobals 0x2131  "Autonomy - Pick Social"        node 12
Overridden by:
  Downloads/SomeHack.package         (replaces)
  Downloads/juggling-balls.package   (wraps)

$ plumb mods merge ~/Documents/EA\ Games/The\ Sims\ 2\ Ultimate\ Collection/Downloads
1 tree wrapped by more than one mod:
  PersonGlobals 0x2xyz "Social - Dance - Test"
    juggling-balls.package → no-dancing.package → original
1 tree replaced outright by more than one mod (choose with --pick or in the IDE):
  PersonGlobals 0x2042  ModA.package, ModB.package          default: ModB (loads last)
wrote Downloads/zzz-plumb-merged.package

$ plumb mods conflicts ~/Documents/EA\ Games/The\ Sims\ 2\ Ultimate\ Collection/Downloads
3 resources replaced by more than one package:
  BHAV PersonGlobals 0x2042  ModA.package, ModB.package     both replace — ModB wins
  ...

$ plumb resource decompile "Global::Get Motive" --format sima
```
