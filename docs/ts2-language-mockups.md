# TS2 toolchain — language and format mockups

Syntax sketches to react to. Every name, opcode, operand layout and resource ID below is illustrative; research (see `ts2-toolchain-plan.md`) decides the real ones. The working language name here is **Sima** and source files use `.sima`.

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
│       ├── constants.sima       # becomes BCON (+ TRCN names)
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

`ts2 build` produces `juggling-balls.package`. `ts2 unpack some.package` produces the same layout from an existing package, using assembly (`.sasm`) for code until the decompiler can structure it.

## 2. Assembly format (`.sasm`) — lossless

One BHAV per block. Labels replace node indices; `@true`, `@false` and `@error` are the special return targets. Header fields are kept verbatim so reassembly is byte-identical.

```
bhav "Juggle - Can Juggle" private 0x1003 {
    format   0x8009
    tree     type=0 version=0
    args     1
    locals   1
    flags    0x00

  check_age:
    expression   param[0].age >= const("Ages"::child)     ; 0x0002
        true  -> check_energy
        false -> @false

  check_energy:
    call         global "Get Motive" (param[0], const("Motives"::energy)) -> local[0]
        true  -> compare
        false -> @error

  compare:
    expression   local[0] > 20
        true  -> @true
        false -> @false

  run_lua:                                                 ; unreachable — linter flags it
    lua          system str#(0x0130, 3) args(param[0], my.id, 0)   ; 0x007E
        true  -> @true
        false -> @false
}
```

Primitives whose operands aren't decoded yet stay lossless:

```
  mystery:
    prim 0x0071 raw[ 04 00 1a 00 00 00 00 00 00 00 00 00 00 00 00 00 ]
        true  -> next
        false -> @false
```

## 3. High-level language (`.sima`)

### Objects, constants and attributes

```sima
object JugglingBalls {
    semiglobal "ToyGlobals"

    // Named, typed object attributes; indices are allocated and kept in the .meta
    attr times_juggled: u16
    attr last_juggler:  ObjectId
}

const JUGGLE_MIN_ENERGY = 20        // compiled into this object's BCON
const JUGGLE_FUN_GAIN   = 12
```

### Functions

Functions branch on true/false like SimAntics trees. A `-> T` return is sugar for writing a result into a caller-provided slot. `?` propagates the error exit.

```sima
fn can_juggle(sim: Person) -> bool {
    if sim.age < Age::Child {
        return false
    }
    sim.motive(Motive::Energy)? > JUGGLE_MIN_ENERGY
}

fn fun_gain(sim: Person) -> i16 {
    let mut gain = JUGGLE_FUN_GAIN
    if sim.personality(Trait::Playful) > 700 {
        gain = gain * 3 / 2               // lowered into several Expression nodes + temps
    }
    gain
}
```

### Interactions

One declaration generates the TTAB entry, its strings, and the guard and action trees.

```sima
interaction Juggle on JugglingBalls {
    name     "Juggle"
    ages     [Child, Teen, YoungAdult, Adult, Elder]
    autonomy 50
    advertise Fun = 40, Energy = -5

    guard(sim) {
        can_juggle(sim) && !my.in_use
    }

    action(sim) {
        await sim.route_to(slot 0)?               // `await` marks primitives that yield
        my.in_use = true

        loop {
            await sim.animate("a-juggle-loop")?
            sim.add_motive(Motive::Fun, fun_gain(sim))
            my.times_juggled += 1
            if sim.motive(Motive::Fun)? > 90 || sim.wants_to_stop() {
                break
            }
        }

        my.in_use = false
        my.last_juggler = sim.id
    }
}
```

The compiler knows which primitives yield, so it can warn when state read before an `await` is used after it without re-reading:

```
warning[S0412]: `energy` was read before a yield point and used after it
  --> objects/juggling-balls/juggle.sima:31:16
   |
24 |     let energy = sim.motive(Motive::Energy)?
   |                  -------------------------- read here
27 |     await sim.animate("a-juggle-loop")?
   |     ----------------------------------- the Sim's thread yields here
31 |     if energy < 10 {
   |        ^^^^^^ value may be stale
```

### Wrapping Maxis code

`wrap` copies the original tree to a newly allocated ID and replaces the original with the wrapper. `original(...)` calls the copy. Several mods wrapping the same tree chain in load order.

```sima
wrap semiglobal "PersonGlobals"::0x2xyz "Social - Dance - Test" (actor: Person, target: Person) {
    if target.has_flag(MyMod::NoDancing) {
        return false
    }
    original(actor, target)
}
```

### Lua

Lua functions are extern declarations. The source lives in a plain `.lua` file, named by the attribute or found by convention (`scripts/<fn name>.lua`). At build time the source goes into a STR# description field and calls compile to primitive 0x7E.

```sima
#[lua("scripts/attraction_bonus.lua")]
extern lua fn attraction_bonus(a: Person, b: Person) -> i16;

extern lua fn poker_hand_rank(cards: i16) -> i16;   // by convention: scripts/poker_hand_rank.lua
```

```lua
-- scripts/attraction_bonus.lua — edited with LuaLS, using generated stubs for the engine API
local a, b = GetPrimitiveParameter(0), GetPrimitiveParameter(1)
return 0
```

### Pinned IDs

IDs the author decides go in code; everything else is allocated into the sidecar.

```sima
#[bhav(0x1003)]   // pinned: released in v1.0, other mods call it
fn can_juggle(sim: Person) -> bool { … }

#[guid(0x5A1B2C3D)]
object JugglingBalls { … }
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
"interaction Juggle/action"     = { bhav = 0x1006, split = [0x1007] }
"attr times_juggled"            = { attr = 3 }
"attr last_juggler"             = { attr = 4 }
```

## 5. Annotation sidecar for decompiled Maxis code

Keyed by edition, group and instance; node-level notes keyed by node index so they survive regeneration of the decompiled view.

```toml
# annotations/legacy/PersonGlobals/0x2xyz.toml
name    = "Social - Dance - Test"
summary = "Autonomy and menu test for the Dance social."

[params]
0 = "actor"
1 = "target"

[locals]
0 = { name = "relationship_daily", type = "i16" }   # renamed and retyped in the IDE

[nodes.7]
note = "Teen ↔ adult check — compare with the Teen guard in 'Social - Flirt - Test'."
tags = ["suspected-bug"]
```

## 6. Tests

```sima
// tests/juggle.test.sima — runs on the partial interpreter
test "elders with low energy can't juggle" {
    let sim = mock Person { age: Elder, motives: { Energy: 15 } }
    assert !can_juggle(sim)
}

test "juggling increments the counter and stops when fun is high" {
    let sim   = mock Person { age: Adult, motives: { Fun: 85, Energy: 80 } }
    let balls = spawn JugglingBalls

    stub sim.route_to(_)  => true
    stub sim.animate(_)   => true

    run interaction Juggle on balls by sim

    assert balls.times_juggled == 1
    assert_called sim.animate("a-juggle-loop") times 1
    snapshot sim.motives
}
```

## 7. CLI sketches

```
$ ts2 xrefs "PersonGlobals::Social - Dance - Test"
Called from (effective load order, Legacy):
  PersonGlobals 0x20ab  "Social - Dance - Menu"         node 3
  PersonGlobals 0x2131  "Autonomy - Pick Social"        node 12
Overridden by:
  Downloads/SomeHack.package         (replaces)
  Downloads/juggling-balls.package   (wraps → chains to SomeHack)

$ ts2 conflicts ~/Documents/EA\ Games/The\ Sims\ 2\ Legacy/Downloads
3 resources replaced by more than one package:
  BHAV PersonGlobals 0x2042  ModA.package, ModB.package     both replace — ModB wins
  ...

$ ts2 decompile "Global::Get Motive" --format sima
```
