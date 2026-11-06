# Worked example: TV channel choice

One family of Maxis trees taken through three forms: the `.sasm` the disassembler prints today, what the decompiler should print, and the same code written by hand in proposed Sima. The notes say what each step can infer, what it needs from the database or the annotation layer, and what it can't know.

The family lives in the TV semi-global (`TVGlobals`, group `0x7F92832C`, UC `objects.package`):

- `0x200A` "Channel - Find Max Fun Channel": loops over every channel object, asks each how much the watching Sim likes it, and returns the best one. Ties and favourites are broken at random.
- `0x2016` "Channel - Get Fun": fun cap and fun gain for watching one channel.
- `0x1002` "CT - Get Like Value": one per channel object (private), reached through Run Tree by Name.

Callers are other TVGlobals trees ("TV - Change Channel If Needed", "TV - Change Channel - Do I Change it?") running in a Sim's interaction thread. So Me is the Sim, the stack object starts as the TV, and the tree table is the TV's.

## Context the code depends on

From the resources, not the trees:

| Thing | Value |
|---|---|
| `category[29]` | global BCON "Category", entry 29 = 29 |
| `tv_channel_like_values` | TVGlobals BCON `0x2002` "TV - Channel - Like Values" = `[0, 1, 2, 2, 3]` |
| `like_levels` | TelevisionChannelGlobals BCON `0x2001` "Like Levels" = `[0, 1, 2, 2, 3]` (a second copy, in the channels' semi-global) |
| `tv_channel_tuning_defaults` | TVGlobals BCON `0x2001` = `[50, 75, 15, 95, 100, 40, 60, 5, 80, 100, 95, 0, 0, 0, 0, 600]` |
| channel semi-global | `TelevisionChannelGlobals` (`0x7FE69D2A`); its attribute labels: 0 Requires Satellite Dish?, 1 Skill To Gain, 2 Skill Gain Modifier, 3 Fun Inc Mod, 4 Fun Max Mod |
| STR# `0x12F` of TVGlobals | entry 4 "CT - Get Like Value" |

Like values 2 and 3 are tuned to the same number. Entry 2 was probably "neutral" once.

## 1. Assembly (`.sasm`, as printed today)

```
bhav 0x200A "Channel - Find Max Fun Channel" {
    format 0x8009
    args 1
    locals 4
    tree_version 0xFFFF8012
    header_flag 0x06

    stack.id = 0                                 -> n15
n1:
    set_to_next.v1(search: category_in_param0)   -> n21 else n3
n2:
    param[0] = category[29]                      -> n1
n3:
    local[3] > 0                                 else false
n4:
    temp[0] = local[2]
    temp[1] = local[3]                           -> true
n6:
    run_tree_by_name(name: 4, strings: semiglobal, how: run, skip_global, skip_semiglobal) else n1  // "CT - Get Like Value"
    local[0] = temp[0]                           -> n11
n8:
    local[2] = local[0]                          -> n10
n9:
    local[0] <= local[2]                         -> n18 else n8
n10:
    local[3] = local[1]                          -> n12
n11:
    local[1] = stack.id                          -> n9
n12:
    local[2] != tv_channel_like_values[4]        -> n1 else n13
n13:
    random(into: temp[0], below: 100)             unused(b8: 0x01)
    temp[0] < 50                                 -> n1 else n4
n15:
    local[2] = -5                                -> n2
n16:
    stack.semi_attr[0] == 0                      -> n6 else n17
n17:
    call.v1 semiglobal "Satellite Dish Exists?" temps -> n6 else n1
n18:
    local[0] != local[2]                         -> n1 else n19
n19:
    random(into: temp[0], below: 100)             unused(b8: 0x01)
    temp[0] < 40                                 -> n1 else n8
n21:
    test_object_type(object: stack.id, guid: 0xF254EED7) else n16  // Television - Channel - Weather
    call.v1 semiglobal "Channel - Can Pick Weather Channel?" (stack.id, stack.id, stack.id, stack.id) -> n16 else n1
}

bhav 0x2016 "Channel - Get Fun" {
    format 0x8009
    args 1
    locals 1
    tree_version 0xFFFF8012
    header_flag 0x06

    local[0] = stack.id
    call.v1 global "Verify - Object ID" (param[0], stack.id, stack.id, stack.id) else n16
    stack.id = param[0]
    run_tree_by_name(name: 4, strings: semiglobal, how: run, skip_global, skip_semiglobal) else n16  // "CT - Get Like Value"
    temp[0] == tv_channel_like_values[0]         -> n8 else n5
n5:
    temp[0] == tv_channel_like_values[1]         -> n10 else n6
n6:
    temp[0] == tv_channel_like_values[3]         -> n12 else n7
n7:
    temp[0] == tv_channel_like_values[4]         -> n14 else n16
n8:
    temp[1] = tv_channel_tuning_defaults[0]
    temp[2] = tv_channel_tuning_defaults[5]      -> n18
n10:
    temp[1] = tv_channel_tuning_defaults[1]
    temp[2] = tv_channel_tuning_defaults[6]      -> n18
n12:
    temp[1] = tv_channel_tuning_defaults[3]
    temp[2] = tv_channel_tuning_defaults[8]      -> n18
n14:
    temp[1] = tv_channel_tuning_defaults[4]
    temp[2] = tv_channel_tuning_defaults[9]      -> n18
n16:
    temp[1] = tv_channel_tuning_defaults[3]
    temp[2] = tv_channel_tuning_defaults[8]      -> true
n18:
    temp[1] += stack.semi_attr[4]
    temp[2] += stack.semi_attr[3]                -> true
}

// Television - Channel - Childrens (group 0x7FF30F89), private
bhav 0x1002 "CT - Get Like Value" {
    format 0x8007
    args 0
    locals 0
    tree_version 0xFFFF8008

    call global "Age - Am I an Elder?" temps -> n3 else n1
n1:
    call global "Age - Am I an Adult?" temps -> n4 else n2
n2:
    call global "Age - Am I a Teen?" temps   -> n5 else n6
n3:
    temp[0] = like_levels[1]                 -> true
n4:
    temp[0] = like_levels[1]                 -> true
n5:
    temp[0] = like_levels[0]                 -> true
n6:
    temp[0] = like_levels[4]                 -> true
}

bhav 0x200B "Satellite Dish Exists?" {      // TVGlobals
    stack.id = 0 -> false
}

bhav 0x2071 "Channel - Can Pick Weather Channel?" {      // TVGlobals, args 1
    call.v1 global "Verify - Person ID" (me.data.object_id, stack.id, stack.id, stack.id) else false
    call.v1 global "Autonomous - Am I?" temps    -> false else true
}
```

## 2. Decompiler output

What the structuring decompiler should print given the database (call graph, callee summaries, resolved names) but **no human annotations**. Names it makes up are `local_N`, `param_N`, `obj`; everything else comes from the resources.

```sima
// TVGlobals (0x7F92832C) 0x200A "Channel - Find Max Fun Channel" · UC
// runs for: objects linking TVGlobals · callers: 2, all TVGlobals, all `temps` mode
// effects: writes temp 0–1 · world reads · dynamic call (Run Tree by Name) · no yield
#[bhav(0x200A)]
fn channel_find_max_fun_channel(me, _param_0) -> Option<(i16, Object)> {     // Some: true exit, temps 0 and 1
    let mut local_2 = -5;
    let mut local_3 = 0;                                       // an Object; locals start at 0
    for obj in objects(category: category[29]) {               // category passed in param 0
        if obj is objects::TelevisionChannelWeather && !channel_can_pick_weather_channel(obj) {
            continue;
        }
        if obj.semi_attr[0] != 0 && !satellite_dish_exists() {
            continue;
        }
        let Some(local_0) = obj.run_tree_by_name("CT - Get Like Value", private) else {    // result in temp 0
            continue;
        };
        if local_0 > local_2 || local_0 == local_2 && !chance(40%) {
            local_2 = local_0;
            local_3 = obj;
            if local_2 == tv_channel_like_values[4] && !chance(50%) {     // [4] = 3
                return Some((local_2, local_3));
            }
        }
    }
    if local_3 <= 0 {
        return None;
    }
    Some((local_2, local_3))
}

// TVGlobals 0x2016 "Channel - Get Fun" · UC
// effects: writes temp 0–2 · world reads · dynamic call · no yield
#[bhav(0x2016)]
#[results(temp[1], temp[2])]                                   // temp 0 is left holding the like value
fn channel_get_fun(me, param_0: Object) -> (i16, i16) {
    if verify_object_id(param_0) {
        let obj = param_0;
        if let Some(like) = obj.run_tree_by_name("CT - Get Like Value", private) {
            let (a, b) = match like {
                tv_channel_like_values[0] => (tv_channel_tuning_defaults[0], tv_channel_tuning_defaults[5]),
                tv_channel_like_values[1] => (tv_channel_tuning_defaults[1], tv_channel_tuning_defaults[6]),
                tv_channel_like_values[3] => (tv_channel_tuning_defaults[3], tv_channel_tuning_defaults[8]),
                tv_channel_like_values[4] => (tv_channel_tuning_defaults[4], tv_channel_tuning_defaults[9]),
                _ => return (tv_channel_tuning_defaults[3], tv_channel_tuning_defaults[8]),
            };
            return (a + obj.semi_attr[4], b + obj.semi_attr[3]);
        }
    }
    (tv_channel_tuning_defaults[3], tv_channel_tuning_defaults[8])
}
```

### What it infers mechanically

- **Structure.** The `stack.id = 0` / `set_to_next` head / back edges shape is a `for` over objects, with the loop variable in the stack object. `n16`/`n17` and `n21` are `&&`/`||` over a shared target, and `n9`/`n18`/`n19` → `n8` is a compound condition. The early exit `n13 → n4` is a `return` inside the loop. Writing it as one requires duplicating the two-node tail `n4`, which the structurer does for small tails instead of emitting `goto`. No gotos are needed here.
- **The loop's input.** `set_to_next(search: category_in_param0)` reads the category from param 0. `param[0]` is written once before the loop and nowhere else, so the write folds into `objects(category: …)`. That also shows the parameter is dead on entry: the tree declares one argument only to have a slot for the search. The signature marks it `_param_0`.
- **The stack object is not an input.** `0x200A` overwrites it before reading it, so it isn't an implicit parameter. In `0x2016`, `local[0] = stack.id` saves the caller's stack object and never reads it back. Because the stack object is per frame (the caller gets its own back on return), the save was never needed, and the decompiler drops it as a dead store.
- **Copy propagation.** `local[1]` only copies `stack.id` between `n11` and `n10`, with no write to the stack object in between, so `local_3 = obj`.
- **Results in temps.** Every path to the true exit writes temps 0 and 1. Callers read temp 1 after the call. The false exit is reached only when nothing was found, so the result reads as `Option`: false is `None`, not an error. In `0x2016`, temps 1 and 2 are written on every true path while temp 0 still holds the callback's result. That gives the explicit `#[results(temp[1], temp[2])]`: the ABI is kept as found, not renumbered.
- **Types from use.** The temp 1 result came from the stack object, so it is an `Object`. The temp 0 result is compared against `tv_channel_like_values`, so it is "a like value", but that's only an `i16` until a name for the table's type exists.
- **`!chance(40%)`.** This comes from `temp[0] = random(below: 100); temp[0] < 40 → skip`, which are exactly the two nodes `chance(40%)` lowers to. The condition hides that it uses temp 0, but the effect summary keeps "writes temp 0". On the false exit, temp 0 holds whatever the last iteration put there, and recompiling reproduces exactly that. The decompiler writes `chance` only where nothing in the tree reads the roll afterwards, so it needs the database here: the next iteration's Run Tree by Name could otherwise read temp 0, and only the 17 "CT - Get Like Value" trees show it doesn't.
- **Run Tree by Name.** The name comes from STR# `0x12F` entry 4, and the operand says it searches only the stack object's private trees, synchronously, in Me's thread. The result convention (temp 0, true exit) comes from a database query, not from this tree. All 17 BHAVs named "CT - Get Like Value" in UC's `objects.package` write temp 0 and never exit false, which is enough to propose an interface signature (below).
- **Constant values.** BCON values are known per edition and can go in comments (`[4] = 3`). They are not inlined, because a tuning mod may override the table.

### What it can't infer, or must not do

- **Names and intent.** Nothing says `local_2` is "best like", that −5 is a sentinel below every like value, or that `None` means "no channel at all".
- **`obj.semi_attr[0]` labels.** They need the stack object's semi-global, and the loop variable's type is only "an object of category 29". There are two ways to resolve it:
  - The database can propose TelevisionChannelGlobals: every object it finds in that category links it. That requires evaluating which category each object's init sets, so it's a heuristic.
  - A type annotation on the loop variable or on `channel_get_fun`'s parameter (`Channel`), after which `obj.semi_attr[0]` prints as `requires_satellite_dish`.

  The `is objects::TelevisionChannelWeather` test isn't evidence about the other objects in the loop.
- **Constant folding through calls.** "Satellite Dish Exists?" is a stub that always returns false in UC. The decompiler must not fold `&& !satellite_dish_exists()` away. It is a semi-global tree a mod can override, and that's exactly the kind of tree mods override. An informational lint can say "always false in UC".
- **Dropping arguments.** "Can Pick Weather Channel?" ignores its argument. The decompiler still passes `obj`, because the binding declares one parameter and an override may read it. Padding arguments past the callee's count (`stack.id, stack.id, stack.id`) are dropped. The byte-exact `.sasm` keeps them.
- **`match` on constants is not a jump table.** The arms compare against BCON entries read at run time, in order, and two entries can hold the same value (entries 2 and 3 here). So `match` over constant patterns means "first equal arm wins", and the decompiler keeps the original order. The unused entry 2 matching nothing is a fact about UC's values, not about the code.

### Round trip

Compiling the decompiled source gives a different BHAV that behaves the same:

- Node order and count differ, `local_1` is gone, and the dead `local[0]` save in `0x2016` is gone.
- That's safe for these trees: they never yield, so they are never on a saved stack, and their IDs, node indices and local counts can change ([r3-save-stacks.md](research/r3-save-stacks.md)).
- What must survive is the ABI: one argument, results in temps 0–1 (or 1–2), the same false exit, and the same temp writes, including scratch temps like `random`'s temp 0. Temps are visible to every frame of the thread.
- For decompiled code the compiler keeps the temp write set the decompiler recorded. For hand-written code it may choose any temps the function's declared effects allow.

## 3. Idiomatic Sima

The same behaviour written by a person, with the declarations a curated standard library and the annotation layer would provide.

```sima
// --- library: TVGlobals and its channels (curated bindings + annotations) ---

/// How much a Sim likes a TV channel. Each variant is an entry of the TV semi-global's
/// "TV - Channel - Like Values" table and is read at run time, so tuning mods apply.
#[bcon(TVGlobals, "TV - Channel - Like Values")]
enum Like {
    Hate,                 // entry 0 = 0
    Dislike,              // entry 1 = 1
    Neutral,              // entry 2 = 2, same value as Enjoy in UC
    Enjoy,                // entry 3 = 2
    Love,                 // entry 4 = 3
}

/// "TV - Channel - Tuning Defaults": two columns indexed by like level. Entries 10–15
/// are used by other trees and stay reachable as ChannelTuning[10] … until named.
#[bcon(TVGlobals, "TV - Channel - Tuning Defaults")]
table ChannelTuning {
    fun_max: [i16; Like],     // entries 0–4
    fun_inc: [i16; Like],     // entries 5–9
}

semiglobal TelevisionChannelGlobals {
    requires_satellite_dish: bool,
    skill_to_gain: i16,
    skill_gain_modifier: i16,
    fun_inc_mod: i16,
    fun_max_mod: i16,
}

/// Trees every channel object provides under fixed names, found with Run Tree by Name
/// in the channel's private trees. They run synchronously in the caller's thread.
interface Channel: TelevisionChannelGlobals {
    #[tree_name("CT - Get Like Value")]
    fn like_value(me: Person) -> Like;
}

// The generated Category enum, annotated: objects in this category are channels.
enum Category {
    …
    #[objects(Channel)]
    TvChannel,      // entry 29
    …
}

// --- the trees ---

impl TVGlobals {
    /// The channel `me` likes most. An equally liked channel replaces the current pick
    /// 60% of the time, and a loved one ends the search half the time.
    #[bhav(0x200A)]
    fn find_max_fun_channel(me: Person) -> Option<(Like, Channel)> {
        let mut best: Option<(Like, Channel)> = None;
        for channel in objects(category: Category::TvChannel) {
            if channel is TelevisionChannelWeather && !can_pick_weather_channel(channel) {
                continue;
            }
            if channel.requires_satellite_dish && !satellite_dish_exists() {
                continue;
            }
            let Some(like) = channel.like_value(me) else {
                continue;
            };
            let take = match best {
                None => true,
                Some((best_like, _)) => like > best_like || like == best_like && chance(60%),
            };
            if take {
                best = Some((like, channel));
                if like == Like::Love && chance(50%) {
                    break;
                }
            }
        }
        best
    }

    /// Fun cap and fun gain for watching `channel`, adjusted by the channel's modifiers.
    #[bhav(0x2016)]
    #[results(temp[1], temp[2])]
    fn channel_fun(me: Person, channel: Channel) -> (i16, i16) {
        let fallback = (ChannelTuning.fun_max[Like::Enjoy], ChannelTuning.fun_inc[Like::Enjoy]);
        if !verify_object_id(channel) {
            return fallback;
        }
        let Some(like) = channel.like_value(me) else {
            return fallback;
        };
        match like {
            level @ (Like::Hate | Like::Dislike | Like::Enjoy | Like::Love) => (
                ChannelTuning.fun_max[level] + channel.fun_max_mod,
                ChannelTuning.fun_inc[level] + channel.fun_inc_mod,
            ),
            _ => fallback,
        }
    }
}

// --- a channel object implementing the interface ---

impl ChildrensChannel: Channel {
    fn like_value(me: Person) -> Like {
        if me.is_elder() || me.is_adult() {
            Like::Dislike
        } else if me.is_teen() {
            Like::Hate
        } else {
            Like::Love
        }
    }
}
```

### How it lowers

- **Neither tree takes `self`.** They run in the Sim's thread with the TV's tree table, so `me` is the Sim. `find_max_fun_channel` overwrites the stack object at once, and `channel_fun` gets its channel as a parameter, so neither reads an inherited stack object. The `impl` block decides which tree table the functions belong to and who may call them statically (code whose tree table links TVGlobals). A helper like "TV - Is TV on?", which reads the TV from the stack object it inherits, would be `fn is_tv_on(self) -> bool` in `impl TVGlobals`, where `self` has the type of any object linking TVGlobals.
- **`channel.like_value(me)` is a dynamic call.** A static call can't switch to another object's tree table. Calling a method of an object other than the code owner goes through Run Tree by Name or Run Functional Tree, which run the target's tree. Interfaces are how Sima spells those name-based protocols. An implementation returns `Like`; the dynamic call returns `Option<Like>`, because the tree may be missing or exit false, and `let Some(like) = … else { … };` handles that.
- **`for channel in objects(category: Category::TvChannel)`** lowers to `stack.id = 0`, the category into a parameter slot the compiler reserves, and a `set_to_next` head. The loop variable's type comes from the `#[objects(Channel)]` annotation on the category. That is a claim the compiler can't check, since any mod can put an object in category 29. The dynamic call's `else` is where a wrong claim shows up.
- **`Option<(Like, Channel)>` takes two locals.** No tag word is needed, because object ID 0 is never a valid object: `None` is a channel of 0, like Maxis' `local[3] > 0`. Returning it gives the true exit with temps 0 and 1, or the false exit, which is the original ABI.
- **`chance(60%)`** lowers to `temp[0] = random(below: 100)` and `temp[0] < 60`.
- **`Like::Love` is a constant reference, not a literal.** It reads `bcon(semiglobal 0x2002, 4)`, so enum comparisons are as tunable as the Maxis code. The aliasing (Neutral and Enjoy share a value in UC) is why `match` tests arms in order.
- **`ChannelTuning.fun_max[level]`, where `level` is bound by an or-pattern of variants,** expands the arm once per variant with a static entry index. That's what Maxis wrote by hand in `0x2016`, and the general answer to operands that only take constant entry numbers.

### Where this is not identical to Maxis

- `best` starts as `None` instead of −5. They agree as long as every like value is above −5. A tuning mod that set one to −5 or below would see a difference, and the example states this rather than hiding it.
- Hand-written code chooses its own scratch temps unless declared otherwise. To replace `0x200A` in place for other mods' sake, `#[bhav(0x200A)]` plus the inferred effect summary from the original pins the ABI. The compiler then reports any temp the new body writes that the old one didn't.

### What the example says about the language

- An enum that **reads its variants from a BCON** has to allow variants with equal values, and `match` has to test arms in order. Generated enums can't assume distinct values.
- **Tables** (`table ChannelTuning`) give names to BCON layouts: fields in order, `@ n` for an explicit entry, and columns indexed by an enum. `[i16; Like]` has one entry per variant and is indexed by variant, not by number. Entries a declaration leaves out stay reachable by index.
- **`interface` plus `#[tree_name]`** covers Run Tree by Name protocols. The database can propose an interface by summarising all trees with the same name across objects.
- **`#[results(temp[N], …)]`** declares results that don't start at temp 0.
- **Static versus dynamic calls** is decided by whose tree table the callee belongs to, not by the receiver: `channel.like_value(me)` is dynamic because it runs the channel's own tree, while `tv.is_tv_on()` is a static semi-global call with the TV as `self`.
- The TV and channel semi-globals each carry a copy of the like table (`0x2002` and `0x2001`). Mixing them is a latent tuning bug, which a lint can flag: "compared against a different table than it was assigned from".
