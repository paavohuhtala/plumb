# Annotated decompile — proposal

Level 3 of the decompiler ([sima-design.md](sima-design.md#decompiler)) prints a tree with what people and agents have added: names, types, enums, interfaces and comments. Variable names and node comments already apply from the annotation sidecar ([tree-source-design.md](tree-source-design.md#annotations)). This proposal covers the rest: where each fact lives, what the printer does with it, how it survives regeneration, and the order of work. The target is section 3 of the TV example ([sima-example-tv-channels.md](sima-example-tv-channels.md#3-idiomatic-sima)).

## Where each fact lives

One home per fact: what is inside one tree goes in its sidecar, and everything a caller or another tree also sees goes in the library's declarations.

| Fact | Home | Keyed by |
|---|---|---|
| Variable name and type | sidecar `[variables]` | `local[0]@n4`, `temp[0]@n6`, `stack@n4` |
| Node comment | sidecar `[comments]` | `n15` |
| Tree name; `me`, `self` and parameter names and types; result types | the tree's `extern fn` declaration | scope, group, instance |
| Enums and tables over a BCON | `enum` and `table` declarations | group, BCON instance |
| Object and semi-global fields (attribute names and types) | `object` and `semiglobal` declarations | group |
| Literal enums | `enum` declarations | name |
| Interfaces | `interface` declarations | tree name |
| A category's object type | `#[objects(…)]` on the generated `Category` variant | entry |

**The sidecar gains no sections.** `type` already exists on variables; it gets a grammar and validation (below). Parameters stay out of it: a parameter's type is part of the tree's signature, which every caller sees.

**Library files** are `.sima` files of declarations, which have no bodies, and [wrappers](sima-reference.md#wrappers) under `library/`, in the same three roots as `annotations/` (the active project, the per-user folder, the shared folder that ships with Plumb). Every `.sima` file under a `library/` folder is read; the keys inside are authoritative and the file name is for people. Unlike sidecars, they merge per declaration, the first root winning, so a user can refine one signature of the shared set without copying its file. A declaration states only what it refines; everything else stays generated.

```sima
// library/semiglobals/televisionglobals.sima

/// How much a Sim likes a TV channel.
#[bcon(TelevisionGlobals, 0x2002)]
enum Like { Hate, Dislike, Neutral, Enjoy, Love }

#[bcon(TelevisionGlobals, 0x2001)]
table ChannelTuning {
    fun_max: [i16; Like],
    fun_inc: [i16; Like],
}

semiglobal TelevisionChannelGlobals {
    requires_satellite_dish: bool,
    skill_to_gain: i16,
    skill_gain_modifier: i16,
    fun_inc_mod: i16,
    fun_max_mod: i16,
}

impl TelevisionGlobals {
    /// The channel `me` likes most.
    #[bhav(0x200A)]
    extern fn find_max_fun_channel(me: Person, _: i16) -> Option<(Like, Channel)>;

    #[bhav(0x2016)]
    #[results(temp[1], temp[2])]
    extern fn channel_fun(me: Person, channel: Channel) -> (i16, i16);
}
```

Group types (`TelevisionGlobals`) and BCONs are named by the generated layer, and an `impl` block can name its group by number instead: `#[group(0x7F92832C)] impl TelevisionGlobals { … }`. `#[bcon(…)]` takes the BCON's instance rather than its name, since a mod can rename a BCON without changing what reads it.

## Types

A type is `i16`, `bool`, `Object`, `Person`, `NeighborId`, an object, semi-global or interface name, an enum name, or `Option<T>` of an object type. A sidecar variable holds one word, so it has no tuple types. `Option<Channel>` is one word, with object ID 0 as `None`. `annotate` rejects a type the symbol table doesn't know. A type that stops resolving later (a library file changed) gives `ignored_annotation` at read time.

Each variable's type comes from the first of these that gives one:

1. its annotation;
2. the declarations around it: the tree's own parameter types, a callee's result types, an interface method's result, a `for` loop over a category with `#[objects(…)]`;
3. level 2's own inference (a value copied from `stack.id` is an `Object`).

A type spreads along copies inside the tree (`local_3 = obj`), and a copy of a temp takes the temp's annotated type. Two derived types that disagree leave the variable untyped, with a `type_conflict` info diagnostic. An annotation always wins. A derived object type becomes `Option` of it when the tree also assigns the variable 0, and the 0 prints as `None`.

### What the printer does with a type

- **Declarations.** `let best: Like = …` and `channel: Channel` in the signature, for every type other than `i16`, whether annotated or derived.
- **Fields.** An object-typed value used as the stack object prints its attributes by that type's fields, where the text says the type: a loop object (`for channel: Channel in …`) and `me`. Elsewhere the stack object's type isn't in the text, so its attributes keep the core form. With the loop object typed `Channel` (an interface over TelevisionChannelGlobals), `stack.semi_attr[0]` prints as `channel.requires_satellite_dish`. An object type gives `attr` and `semi_attr` names, a semi-global type `semi_attr` only. `me.attr` follows `me`'s declared type. Without one, it uses the code owner's labels. That is right in the object's own threads and wrong in an interaction, where Me is the Sim, so `me: Person` in the declaration fixes those trees.
- **`bool`.** A `bool` place prints `x != 0` as `x`, `x == 0` as `!x`, and writes of 1 and 0 as `true` and `false`. The compiler lowers them back to the same nodes.
- **Literal enums** print a literal as a variant where the other side has the enum's type: a comparison or assignment with a typed place, an argument for a typed parameter, a result, or a `match` arm over a typed value. A value that no variant has stays a number. Where two variants share a value, the first one prints.

Types never change the nodes a tree compiles to. They only change how the same operand is spelled.

## BCON-backed enums and tables

A BCON-backed enum claims its BCON: every reference to an entry a variant covers prints as the variant, in any tree, typed or not. `local[2] != tv_channel_like_values[4]` becomes `best != Like::Love`. The token keeps its BCON target and value, so the hover still shows the number.

- An entry no variant covers keeps its generated table form, and so does a reference whose entry is a temp (`tv_channel_like_values[temp[0]]`).
- A `table` over a BCON prints entry references by field: entry 3 of `ChannelTuning` is `ChannelTuning.fun_max[Like::Enjoy]`, indexed by the variant whose entry is 3, not by its value.
- The same BCON can be an enum and a table over different entries. An entry claimed by both is a declaration error, so the library can't print one reference two ways.
- Values are never inlined, so a tuning mod changes only the hover.

## Interfaces

The target, from the TV example's `0x200A`:

```sima
let Some(like) = channel.like_value(me) else {
    continue;
};
```

from `run_tree_by_name(name: 4, strings: semiglobal, how: run, skip_global, skip_semiglobal) else n1` followed by `local[0] = temp[0]`. It needs:

1. **A declaration** with the search the call makes: `interface Channel: TelevisionChannelGlobals { #[tree_name("CT - Get Like Value", private)] fn like_value(me: Person) -> Like; }`.
2. **Matching by name.** A Run Tree by Name node whose string is a declared `tree_name`, with the same search flags, prints as a method call on the stack object. The receiver's type is derived from the call when it has none, and a receiver with another type gives `type_conflict`. The string is the protocol, so a call matches even when the receiver's type isn't known.
3. **`Option` results.** The call exits false when the tree is missing or returns false, so it reads as `Option<T>`, with the interface's result temps. This needs `let Some(x) = … else { … };` and `if let` over a call, which level 2 doesn't print yet.
4. **Compiling back.** A method call lowers to Run Tree by Name with the string's entry in the code owner's table of that scope. The printer keeps the intrinsic when the string isn't unique in that table.
5. **Arguments**, as Run Tree by Name passes them ([r3-vm-runtime.md](research/r3-vm-runtime.md#run-tree-by-name)). A method declares up to 4 parameters after `me`. A call passes up to 3 values (`channel.tune(me, level, true)`, the node's `args`), the caller's parameters (`..params`, its `pass_params`) or the temps (`..temps`, neither flag); the values print typed by the method's parameters.

**Interfaces come last.** They build on dynamic calls as `Option` and on the declarations the steps before them build. Names, types and enums make most of the TV example readable without them. With them comes the database's proposal: an interface generated from same-named trees that agree on result temps and exits, which the library refines.

## Surviving regeneration

**Sidecars** keep their hash gate: written against another copy of the tree, they are shown for review and not applied. Within the same copy, a variable address resolves to **the web that defines the slot at that node**, not only to the web whose lowest definition is there. `@entry` resolves to the web live from entry. So when the analysis changes and webs merge or split, annotations follow the definition they were written on. When two annotations resolve to one web, the lower address wins and the other gives `ignored_annotation`. `annotate` always writes the web's lowest definition, which is the canonical address. `orphaned_annotation` is left for definitions the tree no longer has.

**Declarations** have no hash. They describe a tree's protocol, which an override keeps, so a signature applies to whichever copy wins. Each decompile checks them against the effective tree:

- a parameter count that differs, or result temps not written on every true path, gives `stale_declaration`, and the generated binding applies instead;
- a BCON with fewer entries than an enum's variants gives `stale_declaration` for the missing ones;
- a name that collides gives `ignored_annotation`, as variable names do now.
- a library file that doesn't parse, or an `impl` type that names no semi-global library, leaves out that item and gives `library_problem` on every decompiled source until it is fixed. An `impl` type matches a GLOB's semi-global name as written or with only its letters and digits (`TelevisionGlobals`).

The daemon reads the library folders again within two seconds of a change, and a source's version includes them, so open views refetch.

**Gate.** `plumb survey decompile --annotations synthetic` decompiles the corpus with an annotation set made for the test:

- every variable named;
- every web typed as derivation types it;
- an enum over every BCON with labels;
- an `extern fn` with parameter names for every called tree.

The round trip must stay at 0, and every synthetic annotation must apply. A fixture test prints the TV trees with the library above and compares them with the TV example.

## API

Every change is additive.

- `annotate(address, field, value)` is unchanged for variables and nodes. `type` is now validated.
- **Declaration targets**:
  - addresses: `plumb:tree/G/I#fn` (field `name`), `#param[1]` (`name`, `type`) and `#result[0]` (`type`);
  - each edit writes the tree's `extern fn` in the first root: in place where that root declares it, and otherwise after the group's last declaration in `global.sima`, `semiglobals/<Name>.sima` or `groups/<GROUP>.sima`, starting from the declaration in force or the generated binding;
  - the edit replaces only that item's text, using the parser's spans, so doc comments and the other declarations stay as they are.
- Enums, tables, fields and interfaces are edited as files, by people, agents and the LSP. No `annotate` field covers them.
- `Source` gains `declarations`: the library files applied, with their paths, as `annotations` lists the sidecar. Tokens of declared names target their tree, BCON entry or field as now.

Crate ownership:

- `sima` gains the declaration parser and the type grammar;
- `sima-decompile` applies declarations and types through the program facts (`sima::program::Program`, given by `sima-program`'s `OwnerEnv`), and exposes web resolution for addresses;
- the daemon loads and watches the `library/` folders beside the annotation store, and owns the new `annotate` targets.

## Order of work

1. **Library declarations for trees:** the parser, loading and merging over the generated layer, tree and parameter names, and `stale_declaration`. Calls everywhere print the declared names.
2. **Types:** on variables and parameters, with derivation, field names, `bool` and literal enums. Address resolution by defining node lands with this step.
3. **BCON-backed enums and tables.**
4. **Interfaces**, with `Option` over dynamic calls.

Each step is gated by the synthetic survey.
