//! Compiler tests: decompiled fixtures compile to trees that do the same, and the equivalence
//! check notices trees that don't.

use plumb_resources::bhav::Bhav;
use sima_compile::{compile, equiv::equivalent};
use sima_decompile::{Env, decompile};
use simantics_asm::{Context, assemble};

struct Alone;

impl Env for Alone {
    fn context(&self) -> Context<'_> {
        Context::empty()
    }
}

const SEARCH: &str = r#"
bhav 0x1001 "Find" {
    format 0x8009
    args 1
    locals 1
    tree_version 0x00000000

    stack.id = 0
n1:
    set_to_next(search: object_of_type, guid: 0x00001234) else n5
    stack.attr[0] == 0                           -> n1 else n3
n3:
    call global 0x0123 (stack.id, param[0])      -> n4 else n1
n4:
    local[0] = stack.id                          -> n6
n5:
    local[0] = 0                                 -> false
n6:
    random(into: temp[0], below: 100)            -> true
}
"#;

/// Decompiles, prints, parses and compiles `src`'s tree.
fn round_trip(src: &str) -> (Bhav, Bhav) {
    let a = assemble(src).unwrap_or_else(|e| panic!("{e}"));
    let original = a[0].bhav.clone();
    let d = decompile(a[0].instance as u16, &original, &Alone);
    let text = sima::print::function(&d.function, Context::empty());
    let parsed = sima::parse::parse(&text, Default::default()).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(c.id, a[0].instance as u16);
    // Every compiled node maps back to the text of a node expression.
    let exprs: Vec<(u32, u32)> = parsed.functions[0].origins().iter().filter_map(|o| o.span).collect();
    for n in 0..c.bhav.nodes.len() as u16 {
        let s = c.spans.iter().find(|s| s.node == n);
        assert!(s.is_some_and(|s| exprs.contains(&(s.start, s.end))), "node {n}");
    }
    (original, c.bhav)
}

#[test]
fn a_search_loop_round_trips() {
    let (original, compiled) = round_trip(SEARCH);
    assert_eq!(equivalent(&original, &compiled, &|_| None), Ok(()));
    // The stores into the local, which nothing reads, are dead and left out.
    assert_eq!(compiled.nodes.len(), original.nodes.len() - 2);
    assert_eq!((compiled.arg_count, compiled.local_count), (1, 1));
}

#[test]
fn equivalence_notices_changes() {
    let (original, compiled) = round_trip(SEARCH);
    // Another operand.
    let mut changed = compiled.clone();
    let at = changed.nodes.iter().position(|n| n.opcode == 0x02).unwrap();
    changed.nodes[at].operands[0] ^= 1;
    assert!(equivalent(&original, &changed, &|_| None).is_err());
    // Swapped edges.
    let mut changed = compiled.clone();
    let n = &mut changed.nodes[1];
    std::mem::swap(&mut n.true_target, &mut n.false_target);
    assert!(equivalent(&original, &changed, &|_| None).is_err());
    // Another exit.
    let mut changed = compiled.clone();
    for n in &mut changed.nodes {
        if n.true_target == 0xFFFD {
            n.true_target = 0xFFFE;
        }
    }
    assert!(equivalent(&original, &changed, &|_| None).is_err());
}

#[test]
fn anchored_nodes_keep_their_indices() {
    // Sleep nodes yield, so they are stop points the layout must keep.
    let (original, compiled) = round_trip(
        r#"
bhav 0x1002 "Naps" {
    format 0x8009
    args 1
    locals 0
    tree_version 0x00000000

    param[0] == 0                                -> n3 else n1
n1:
    param[0] -= 1                                -> n2
n2:
    param[0] > 5                                 -> true else n4
n3:
    sleep(ticks: param[0])                       -> true
n4:
    sleep(ticks: param[0])                       -> n2
}
"#,
    );
    assert_eq!(equivalent(&original, &compiled, &|_| None), Ok(()));
    for i in [3, 4] {
        assert_eq!(compiled.nodes[i].opcode, 0x00, "node {i} is a sleep");
    }
}

#[test]
fn compile_errors_name_the_problem() {
    let f = |src: &str| {
        let p = sima::parse::parse(src, Default::default()).unwrap_or_else(|e| panic!("{e}"));
        compile(&p.functions[0], &|_: &str| None).unwrap_err().message
    };
    assert!(f("#[bhav(0x1000)] fn f() -> bool { temp[0] = 1; }").contains("past its end"));
    assert!(f("#[bhav(0x1000)] fn f() -> bool { nowhere(); true }").contains("no tree is named"));
    assert!(f("#[bhav(0x1000)] fn f() -> bool { goto 'x; }").contains("names no statement"));
    assert!(f("fn f() -> bool { true }").contains("no tree ID"));
}

/// A node that can yield is written with `await`, and one that can't takes none.
#[test]
fn await_marks_the_nodes_that_yield() {
    let f = |src: &str| {
        let p = sima::parse::parse(src, Default::default()).unwrap_or_else(|e| panic!("{e}"));
        compile(&p.functions[0], &|_: &str| None)
            .map(|_| ())
            .map_err(|e| e.message)
    };
    let missing = f("#[bhav(0x1000)] fn f(ticks: i16) -> bool { idle_for_input(ticks: param[0]); true }");
    assert!(
        missing.as_ref().is_err_and(|e| e.contains("written with `await`")),
        "{missing:?}"
    );
    assert_eq!(
        f("#[bhav(0x1000)] fn f(ticks: i16) -> bool { await idle_for_input(ticks: param[0]); true }"),
        Ok(())
    );
    let extra = f("#[bhav(0x1000)] fn f() -> bool { await random(into: temp[0], below: 6); true }");
    assert!(
        extra.as_ref().is_err_and(|e| e.contains("takes no `await`")),
        "{extra:?}"
    );
}

/// Variables share a slot when their lives don't overlap; a leading `let mut x = 0;` costs no
/// node.
#[test]
fn variables_get_the_lowest_free_slot() {
    let src = "#[bhav(0x1005)]
fn f() -> bool {
    let mut best = 0;
    let a = temp[0];
    if a > best {
        best = a;
    }
    let b = temp[1];
    temp[2] = best;
    temp[3] = b;
    true
}";
    let p = sima::parse::parse(src, Default::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(p.functions[0].vars.len(), 3);
    let c = compile(&p.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}"));
    let asm = simantics_asm::disassemble(0x1005, &c.bhav, Context::empty());
    // best → local[0], a → local[1], and b reuses a's slot.
    for line in [
        "local[1] = temp[0]",
        "local[1] > local[0]",
        "local[0] = local[1]",
        "temp[2] = local[0]",
        "temp[3] = local[1]",
    ] {
        assert!(asm.contains(line), "{line}\n{asm}");
    }
    assert_eq!(c.bhav.local_count, 2);
    assert_eq!(c.bhav.nodes.len(), 6, "{asm}");
}

#[test]
fn variable_errors_name_the_problem() {
    let f = |src: &str| {
        let p = sima::parse::parse(src, Default::default()).unwrap_or_else(|e| panic!("{e}"));
        compile(&p.functions[0], &|_: &str| None).unwrap_err().message
    };
    let body = |b: &str| format!("#[bhav(0x1000)] fn f() -> bool {{ {b} true }}");
    assert!(f(&body("let mut x; temp[0] = x;")).contains("read before"));
    assert!(f(&body("let x = 1; x = 2; temp[0] = x;")).contains("let mut"));
    assert!(f(&body("let x; x = 1;")).contains("needs `mut`"));
    assert!(f(&body("local[0] = 1; #[slot(0)] let x = 2; temp[0] = x;")).contains("pinned"));
}

/// Locals compare up to renaming, one web for one web.
#[test]
fn equivalence_renames_locals() {
    let tree = |body: &str| {
        let src = format!("bhav 0x1006 \"Rename\" {{\n    format 0x8009\n    args 0\n    locals 2\n\n{body}\n}}\n");
        assemble(&src).unwrap_or_else(|e| panic!("{e}"))[0].bhav.clone()
    };
    let a =
        tree("    local[0] = temp[0]\n    local[1] = temp[1]\n    temp[2] = local[0]\n    temp[3] = local[1] -> true");
    let renamed =
        tree("    local[1] = temp[0]\n    local[0] = temp[1]\n    temp[2] = local[1]\n    temp[3] = local[0] -> true");
    let swapped =
        tree("    local[0] = temp[0]\n    local[1] = temp[1]\n    temp[2] = local[1]\n    temp[3] = local[0] -> true");
    assert_eq!(equivalent(&a, &renamed, &|_| None), Ok(()));
    assert!(equivalent(&a, &swapped, &|_| None).is_err());
}

/// A chain of `==` tests of one value reads as a `match` and compiles to the same chain.
#[test]
fn a_chain_of_tests_is_a_match() {
    const PICK: &str = r#"
bhav 0x1007 "Pick" {
    format 0x8009
    args 1
    locals 0

    param[0] == 1                                -> n3 else n1
n1:
    param[0] == 2                                -> n4 else n2
n2:
    param[0] == 3                                -> n4 else false
n3:
    temp[0] = 10                                 -> true
n4:
    temp[0] = 20                                 -> true
}
"#;
    let a = assemble(PICK).unwrap_or_else(|e| panic!("{e}"));
    let d = decompile(0x1007, &a[0].bhav, &Alone);
    let text = sima::print::function(&d.function, Context::empty());
    assert!(
        text.contains("match param[0] {") && text.contains("2 | 3 => {"),
        "{text}"
    );
    let (original, compiled) = round_trip(PICK);
    assert_eq!(equivalent(&original, &compiled, &|_| None), Ok(()));
}

/// A reset a few statements before a search loop moves down to it, past assignments that
/// commute with it, and the round trip accepts the swap.
#[test]
fn a_reset_moves_down_to_its_for() {
    const EARLY: &str = r#"
bhav 0x1008 "Early" {
    format 0x8009
    args 1
    locals 0

    stack.id = 0
    param[0] = 29
n2:
    set_to_next(search: category_in_param0)      -> n3 else n4
n3:
    stack.attr[0] == 1                           -> true else n2
n4:
    temp[1] = 0                                  -> false
}
"#;
    let a = assemble(EARLY).unwrap_or_else(|e| panic!("{e}"));
    let d = decompile(0x1008, &a[0].bhav, &Alone);
    let text = sima::print::function(&d.function, Context::empty());
    assert!(
        text.contains(
            "{
    param[0] = 29;
    for o in objects(search: category_in_param0)"
        ),
        "{text}"
    );
    let (original, compiled) = round_trip(EARLY);
    assert_eq!(compiled.nodes.len(), original.nodes.len());
    assert_eq!(equivalent(&original, &compiled, &|_| None), Ok(()));
}

/// A search loop the stack object enters at 0 from a reset that can't move down to it is a
/// `for` without a reset of its own, and compiles back to the same nodes.
#[test]
fn a_reset_earlier_still_makes_a_for() {
    const EARLY: &str = r#"
bhav 0x1009 "Early" {
    format 0x8009
    args 1
    locals 0

    stack.id = 0
    param[0] += 29
n2:
    set_to_next(search: category_in_param0)      -> n3 else n4
n3:
    stack.attr[0] == 1                           -> true else n2
n4:
    temp[1] = 0                                  -> false
}
"#;
    let a = assemble(EARLY).unwrap_or_else(|e| panic!("{e}"));
    let d = decompile(0x1009, &a[0].bhav, &Alone);
    let text = sima::print::function(&d.function, Context::empty());
    assert!(
        text.contains(
            "stack.id = 0;
    param[0] += 29;
    for o in objects(search: category_in_param0)"
        ),
        "{text}"
    );
    let (original, compiled) = round_trip(EARLY);
    assert_eq!(compiled.nodes.len(), original.nodes.len());
    assert_eq!(equivalent(&original, &compiled, &|_| None), Ok(()));
}

/// Results its callers read: the writes before each `true` exit become its values, a result
/// not written there is the temp itself, and the round trip gives back the same nodes.
#[test]
fn results_in_temps_round_trip() {
    struct Results;
    impl Env for Results {
        fn context(&self) -> Context<'_> {
            Context::empty()
        }
        fn result_temps(&self, _tree: u16) -> Option<u8> {
            Some(0b110)
        }
    }
    const PAIR: &str = r#"
bhav 0x100A "Pair" {
    format 0x8009
    args 1
    locals 0

    param[0] == 0                                -> n1 else n3
n1:
    temp[1] = 5
    temp[2] = param[0]                           -> true
n3:
    param[0] == 1                                -> n4 else false
n4:
    temp[2] = 7
    temp[1] += 1                                 -> true
}
"#;
    let a = assemble(PAIR).unwrap_or_else(|e| panic!("{e}"));
    let d = decompile(0x100A, &a[0].bhav, &Results);
    let text = sima::print::function(&d.function, Context::empty());
    assert!(
        text.contains("#[results(temp[1], temp[2])]\nfn pair(_: i16) -> Option<(i16, i16)> {"),
        "{text}"
    );
    assert!(text.contains("return Some((5, param[0]));"), "{text}");
    assert!(
        text.contains("Some((temp[1], temp[2]))") || text.contains("return Some((temp[1], temp[2]));"),
        "{text}"
    );
    assert!(text.contains("None"), "{text}");
    // The results the last exit returns as they are name the writes that reach it.
    let extras = sima::print::Extras {
        webs: d.webs.clone(),
        ..Default::default()
    };
    let p = sima::print::printed_with(&d.function, Context::empty(), &extras);
    let at = p.text.rfind("(temp[1], temp[2])").expect("the last exit");
    let defs: Vec<_> = p
        .tokens
        .iter()
        .filter(|t| t.start as usize > at && (t.end as usize) < at + 18)
        .map(|t| t.refers.clone())
        .collect();
    assert!(
        defs.len() == 2
            && defs
                .iter()
                .all(|r| matches!(r, Some(sima::print::Ref::Slot { def: Some(_), .. }))),
        "{defs:?}"
    );
    let parsed = sima::parse::parse(&text, Default::default()).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(c.bhav.nodes.len(), a[0].bhav.nodes.len());
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));
}

/// A call whose true exit copies its results into new variables binds them with `let`, and the
/// compiler copies them back from the callee's result temps.
#[test]
fn a_call_binds_its_results() {
    struct Pair;
    impl Env for Pair {
        fn context(&self) -> Context<'_> {
            Context::empty()
        }
        fn result_temps(&self, tree: u16) -> Option<u8> {
            Some(if tree == 0x1001 { 0b110 } else { 0 })
        }
    }
    struct Callees;
    impl sima_compile::Callees for Callees {
        fn tree(&self, _: &str) -> Option<u16> {
            None
        }
        fn results(&self, tree: u16) -> Option<Vec<u16>> {
            (tree == 0x1001).then(|| vec![1, 2])
        }
    }
    const CALLER: &str = r#"
bhav 0x100B "Caller" {
    format 0x8009
    args 0
    locals 2

    call private 0x1001 ()                       -> n1 else n4
n1:
    local[1] = temp[2]                           -> n2
n2:
    local[1] > 3                                 -> n3 else false
n3:
    local[0] = local[1]
    me.attr[0] = local[0]                        -> true
n4:
    temp[0] = 1                                  -> false
}
"#;
    let a = assemble(CALLER).unwrap_or_else(|e| panic!("{e}"));
    let d = decompile(0x100B, &a[0].bhav, &Pair);
    let text = sima::print::function(&d.function, Context::empty());
    assert!(
        text.contains("let Some((_, local1)) = @n0 await bhav(0x1001)(")
            && text.contains(
                ") else {
        temp[0] = 1;"
            ),
        "{text}"
    );
    let parsed = sima::parse::parse(&text, Default::default()).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &Callees).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));
}

/// A primitive whose only effect is one write prints as an assignment to it, a variable can be
/// declared there, and a roll tested right away is `chance`; the round trip gives back the same
/// nodes.
#[test]
fn primitive_outputs_and_chance_round_trip() {
    const ROLL: &str = r#"
bhav 0x100B "Roll" {
    format 0x8009
    args 0
    locals 1

    random(into: local[0], below: 6)
    temp[1] = local[0]
    random(into: temp[0], below: 100)
    temp[0] < 30                                 -> true else false
}
"#;
    let a = assemble(ROLL).unwrap_or_else(|e| panic!("{e}"));
    let d = decompile(0x100B, &a[0].bhav, &Alone);
    let text = sima::print::function(&d.function, Context::empty());
    assert!(text.contains("let local0 = random(below: 6);"), "{text}");
    assert!(text.contains("temp[1] = local0;"), "{text}");
    assert!(text.contains("chance(30%)"), "{text}");
    let parsed = sima::parse::parse(&text, Default::default()).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(c.bhav.nodes.len(), a[0].bhav.nodes.len());
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));
    // A primitive that writes more than its output keeps the call form.
    let bad = text.replace(
        "temp[1] = local0;",
        "temp[1] = set_to_next(search: object_of_type, guid: 1);",
    );
    let parsed = sima::parse::parse(&bad, Default::default()).unwrap_or_else(|e| panic!("{e}\n{bad}"));
    assert!(compile(&parsed.functions[0], &|_: &str| None).is_err());
}

/// A fused step prints as the step and a comparison, and compiles to the one node again.
#[test]
fn steps_split_and_fuse_again() {
    const COUNT: &str = r#"
bhav 0x100C "Count" {
    format 0x8009
    args 0
    locals 1

n0:
    temp[1] += 2
    ++local[0] < 5                               -> n0 else true
}
"#;
    let a = assemble(COUNT).unwrap_or_else(|e| panic!("{e}"));
    let d = decompile(0x100C, &a[0].bhav, &Alone);
    let text = sima::print::function(&d.function, Context::empty());
    assert!(
        text.contains(
            "local0 += 1;
        if local0 >= 5 {"
        ),
        "{text}"
    );
    let parsed = sima::parse::parse(&text, Default::default()).unwrap_or_else(|e| {
        panic!(
            "{e}
{text}"
        )
    });
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| {
        panic!(
            "{e}
{text}"
        )
    });
    assert_eq!(c.bhav.nodes.len(), 2, "{text}");
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));
}

/// A library declaration names the tree, its parameters and the trees it calls; a parameter
/// named like the loop object renames the object, and the round trip gives back the same nodes.
#[test]
fn declarations_name_trees_and_parameters() {
    use std::sync::Arc;

    use sima::library::{Declarations, Library, LibraryFile, TreeDecl};
    const LIBRARY: &str = "
#[group(0x7F000001)]
impl Thing {
    /// Finds one.
    #[bhav(0x1001)]
    extern fn find_thing(me, o: i16) -> bool;
}
#[bhav(0x0123)]
extern fn helper(target: Object, kind: i16) -> bool;
";
    struct Declared(Declarations);
    impl Declared {
        fn group(tree: u16) -> u32 {
            if tree < 0x1000 { 0x7FD4_6CD0 } else { 0x7F00_0001 }
        }
    }
    impl Env for Declared {
        fn context(&self) -> Context<'_> {
            Context::empty()
        }
        fn callee_args(&self, tree: u16) -> Option<u8> {
            (tree == 0x0123).then_some(2)
        }
        fn callee_name(&self, tree: u16) -> Option<String> {
            Some(self.declaration(tree)?.ok()?.name.clone())
        }
        fn declaration(&self, tree: u16) -> Option<Result<Arc<TreeDecl>, String>> {
            self.0.tree(Self::group(tree), tree).cloned().map(Ok)
        }
    }
    let file = LibraryFile::parse(std::path::Path::new("thing.sima"), 0, LIBRARY);
    assert!(file.problems.is_empty(), "{:?}", file.problems);
    let env = Declared(Library { files: vec![file] }.resolve(&|_| None));
    let a = assemble(SEARCH).unwrap_or_else(|e| panic!("{e}"));
    let d = decompile(0x1001, &a[0].bhav, &env);
    let text = sima::print::function(&d.function, Context::empty());
    assert!(
        text.contains("fn find_thing(me, o: i16) -> bool")
            && text.contains("for o_2 in objects(")
            && text.contains("helper(o_2.id, o)"),
        "{text}"
    );
    assert!(d.declarations.iter().all(|(_, r)| r.is_ok()) && d.declarations.len() == 2);
    let parsed = sima::parse::parse(&text, Default::default()).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let callees = |name: &str| (name == "helper").then_some(0x0123);
    let c = compile(&parsed.functions[0], &callees).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|t| (t == 0x0123).then_some(2)), Ok(()));
}

/// A copy of a typed parameter has its type, a copy of the stack object is an `Object`, and an
/// annotation by any node of a variable's web wins; the types print, parse back and compile to
/// the same nodes.
#[test]
fn variables_take_types_from_parameters_copies_and_annotations() {
    use std::sync::Arc;

    use sima::ast::{DefSite, Type};
    use sima::library::{Declarations, Library, LibraryFile, TreeDecl};
    use sima::print::SlotKind;
    struct Declared(Declarations);
    impl Env for Declared {
        fn context(&self) -> Context<'_> {
            Context::empty()
        }
        fn declaration(&self, tree: u16) -> Option<Result<Arc<TreeDecl>, String>> {
            self.0.tree(0x7F00_0001, tree).cloned().map(Ok)
        }
    }
    const TYPED: &str = r#"
bhav 0x1002 "Typed" {
    format 0x8009
    args 1
    locals 2

    local[0] = param[0]
    local[1] = stack.id
    param[0] = 5
    stack.id = 0
    me.attr[0] = local[0]
    me.attr[1] = local[1]                        -> true
}
"#;
    let library =
        "#[group(0x7F000001)] impl Thing { #[bhav(0x1002)] extern fn typed(me: Person, channel: Channel) -> bool; }";
    let file = LibraryFile::parse(std::path::Path::new("thing.sima"), 0, library);
    let env = Declared(Library { files: vec![file] }.resolve(&|_| None));
    let a = assemble(TYPED).unwrap_or_else(|e| panic!("{e}"));
    let mut annotations = sima_decompile::Annotations::default();
    annotations.types.insert(
        (SlotKind::Local, 1, DefSite::Node(5)),
        Type::Name("Television".to_owned()),
    );
    let d = sima_decompile::decompile_annotated(0x1002, &a[0].bhav, &env, 2, &annotations);
    let text = sima::print::function(&d.function, Context::empty());
    assert!(
        text.contains("fn typed(me: Person, channel: Channel) -> bool")
            && text.contains("let local0: Channel = channel;")
            && text.contains("let local1: Television = stack.id;"),
        "{text}"
    );
    let plain = sima_decompile::decompile(0x1002, &a[0].bhav, &env);
    let plain_text = sima::print::function(&plain.function, Context::empty());
    assert!(plain_text.contains("let local1: Object = stack.id;"), "{plain_text}");
    let parsed = sima::parse::parse(&text, Default::default()).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));
}

/// A `bool` place reads as a condition and takes `true` and `false`, and a literal where an
/// enum's value goes reads as a variant; both parse back to the same nodes.
#[test]
fn bool_places_and_enum_variants() {
    use std::sync::Arc;

    use sima::library::{Declarations, Library, LibraryFile, TreeDecl};
    use sima::types::Types;
    struct Declared(Declarations);
    impl Env for Declared {
        fn context(&self) -> Context<'_> {
            Context::empty()
        }
        fn declaration(&self, tree: u16) -> Option<Result<Arc<TreeDecl>, String>> {
            self.0.tree(0x7F00_0001, tree).cloned().map(Ok)
        }
    }
    const FLAGS: &str = r#"
bhav 0x1003 "Flags" {
    format 0x8009
    args 2
    locals 0

    param[0] != 0                                -> n1 else n2
n1:
    param[1] = 2
n2:
    param[0] == 0                                -> n3 else n4
n3:
    param[0] = 1
n4:
    param[1] == 3                                -> n5 else n6
n5:
    call private 0x1001 (1, 7)                   -> true else false
n6:
    param[1] > 0                                 -> true else false
}
"#;
    let library = "
/// How a Sim feels.
enum Mood { Sad = 3, Glum = 3, Happy = 2, Elated }
#[group(0x7F000001)]
impl Thing {
    #[bhav(0x1003)] extern fn flags(on: bool, mood: Mood) -> bool;
    #[bhav(0x1001)] extern fn g(x: bool, m: Mood) -> bool;
}";
    let file = LibraryFile::parse(std::path::Path::new("thing.sima"), 0, library);
    assert!(file.problems.is_empty(), "{:?}", file.problems);
    let decls = Library { files: vec![file] }.resolve(&|_| None);
    let types = Arc::new(Types::build(&decls, &[], &|_| Vec::new()));
    assert!(types.knows(&sima::ast::Type::Name("Mood".to_owned())));
    let env = Declared(decls);
    let a = assemble(FLAGS).unwrap_or_else(|e| panic!("{e}"));
    let d = sima_decompile::decompile(0x1003, &a[0].bhav, &env);
    let extras = sima::print::Extras {
        types: Some(types.clone()),
        ..Default::default()
    };
    let printed = sima::print::printed_with(&d.function, Context::empty(), &extras);
    let happy = printed
        .tokens
        .iter()
        .find(|t| &printed.text[t.start as usize..t.end as usize] == "Mood::Happy")
        .expect("a token");
    assert_eq!(
        happy.refers,
        Some(sima::print::Ref::Variant {
            enum_name: "Mood".to_owned(),
            value: 2
        })
    );
    let text = printed.text;
    for want in [
        "if on {",
        "mood = Mood::Happy;",
        "!on",
        "on = true;",
        "mood == Mood::Sad",
        "bhav(0x1001)(true, 7,",
        "mood > 0",
    ] {
        assert!(text.contains(want), "{want}\n{text}");
    }
    let parsed =
        sima::parse::parse_with(&text, Default::default(), Some(types)).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));
    let bad = sima::parse::parse_with(
        "#[bhav(0x1000)] fn f() -> bool { temp[0] = Mood::Cross; true }",
        Default::default(),
        Some(Arc::new(Types::build(&env.0, &[], &|_| Vec::new()))),
    );
    assert!(bad.unwrap_err().to_string().contains("`Mood` has no variant `Cross`"));
    let ignored = sima::parse::parse(
        "#[bhav(0x1000)] fn f(on: bool) -> bool { _ = !on; _ = on; true }",
        Default::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let c = compile(&ignored.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.bhav.nodes.len(), 2);
}

/// References to BCON entries an enum or table declares print as its variants and fields,
/// and parse back to the same references.
#[test]
fn bcon_entries_print_as_variants_and_fields() {
    use std::sync::Arc;

    use sima::library::{Library, LibraryFile};
    use sima::types::Types;
    use simantics_asm::symbols::{Frame, Layer, Symbols};
    struct Owned(Symbols, Frame);
    impl Env for Owned {
        fn context(&self) -> Context<'_> {
            Context {
                symbols: &self.0,
                frame: &self.1,
            }
        }
    }
    const LIKES: &str = r#"
bhav 0x1004 "Likes" {
    format 0x8009
    args 1
    locals 0

    param[0] == bcon(semiglobal 0x2002, 4)       -> n1 else n2
n1:
    param[0] = bcon(semiglobal 0x2001, 3)        -> true
n2:
    param[0] = bcon(semiglobal 0x2001, 12)
    param[0] += bcon(semiglobal 0x2001, 8)
    param[0] -= bcon(semiglobal 0x2002, 7)
    param[0] == bcon(semiglobal 0x2001, temp[0]) -> true else false
}
"#;
    let library = "
#[bcon(Shared, 0x2002)]
enum Like { Hate, Dislike, Neutral, Enjoy, Love }
#[bcon(Shared, 0x2001)]
table Tuning { fun_max: [i16; Like], fun_inc: [i16; Like], extra: i16 @ 12 }
";
    let file = LibraryFile::parse(std::path::Path::new("shared.sima"), 0, library);
    assert!(file.problems.is_empty(), "{:?}", file.problems);
    let decls = Library { files: vec![file] }.resolve(&|n| (n == "Shared").then_some(0x7F00_0002));
    assert!(decls.problems.is_empty(), "{:?}", decls.problems);
    let types = Arc::new(Types::build(&decls, &[], &|_| Vec::new()));
    let mut layer = Layer::default();
    layer.group = Some(0x7F00_0002);
    let symbols = Symbols {
        layers: [None, Some(Arc::new(layer)), None],
        objects: None,
    };
    let env = Owned(symbols.clone(), Frame::new());
    let a = assemble(LIKES).unwrap_or_else(|e| panic!("{e}"));
    let d = sima_decompile::decompile(0x1004, &a[0].bhav, &env);
    let extras = sima::print::Extras {
        types: Some(types.clone()),
        ..Default::default()
    };
    let printed = sima::print::printed_with(&d.function, env.context(), &extras);
    let text = &printed.text;
    for want in [
        "param[0] == Like::Love",
        "param[0] = Tuning.fun_max[Like::Enjoy];",
        "param[0] = Tuning.extra;",
        "param[0] += Tuning.fun_inc[Like::Enjoy];",
        "param[0] -= bcon(semiglobal 0x2002, 7);",
        "bcon(semiglobal 0x2001, temp[0])",
    ] {
        assert!(text.contains(want), "{want}\n{text}");
    }
    let love = printed
        .tokens
        .iter()
        .find(|t| &text[t.start as usize..t.end as usize] == "Like::Love")
        .expect("a token");
    assert_eq!(
        love.refers,
        Some(sima::print::Ref::Bcon {
            scope: Some(simantics_asm::symbols::Scope::Semiglobal),
            instance: 0x2002,
            entry: Some(4)
        })
    );
    let parsed = sima::parse::parse_with(text, symbols, Some(types)).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));
}

/// A Run Tree by Name node whose tree name and search an interface's method declares is a
/// call of that method on the stack object, and its results bind with `let`. A method declared
/// `#[effects(yield)]` pushes its tree, and its calls are `await`ed.
#[test]
fn run_tree_by_name_calls_interface_methods() {
    use std::sync::Arc;

    use sima::library::{Library, LibraryFile};
    use sima::types::Types;
    use simantics_asm::symbols::{Frame, Layer, Symbols};
    struct Typed(Symbols, Frame, Arc<Types>);
    impl Env for Typed {
        fn context(&self) -> Context<'_> {
            Context {
                symbols: &self.0,
                frame: &self.1,
            }
        }
        fn types(&self) -> Option<&Types> {
            Some(&self.2)
        }
    }
    const FIND: &str = r#"
bhav 0x1006 "Find" {
    format 0x8009
    args 0
    locals 1

    run_tree_by_name(name: 1, strings: semiglobal, how: run, skip_global, skip_semiglobal) -> n1 else n3
n1:
    local[0] = temp[0]
    me.attr[0] = local[0]                        -> true
n3:
    run_tree_by_name(name: 2, strings: semiglobal, how: run) -> n4 else false
n4:
    run_tree_by_name(name: 0, strings: semiglobal, how: run) -> true else false
}
"#;
    let library = r#"
enum Mood { Sad, Happy }
interface Channel {
    #[tree_name("CT - Get Like Value", private)]
    fn like_value(me: Person) -> Mood;
    #[tree_name("CT - Ping")]
    fn ping() -> bool;
    #[tree_name("Dup")]
    fn dup() -> bool;
    #[effects(yield)]
    #[tree_name("CT - Wait")]
    fn wait() -> bool;
}
"#;
    let file = LibraryFile::parse(std::path::Path::new("channel.sima"), 0, library);
    assert!(file.problems.is_empty(), "{:?}", file.problems);
    let decls = Library { files: vec![file] }.resolve(&|_| None);
    let types = Arc::new(Types::build(&decls, &[], &|_| Vec::new()));
    let mut layer = Layer::default();
    layer.group = Some(0x7F00_0002);
    layer.add_strings(
        0x12F,
        ["CT - Ping", "CT - Get Like Value", "Dup", "Dup", "CT - Wait"]
            .map(str::to_owned)
            .to_vec(),
    );
    let symbols = Symbols {
        layers: [None, Some(Arc::new(layer)), None],
        objects: None,
    };
    let env = Typed(symbols.clone(), Frame::new(), types.clone());
    let a = assemble(FIND).unwrap_or_else(|e| panic!("{e}"));
    let d = sima_decompile::decompile(0x1006, &a[0].bhav, &env);
    let extras = sima::print::Extras {
        types: Some(types.clone()),
        ..Default::default()
    };
    let text = sima::print::printed_with(&d.function, env.context(), &extras).text;
    for want in [
        "let Some(local0) = stack.like_value(me) else {",
        "run_tree_by_name(name: 2, strings: semiglobal, how: run)",
        "stack.ping()",
    ] {
        assert!(text.contains(want), "{want}\n{text}");
    }
    let parsed =
        sima::parse::parse_with(&text, symbols.clone(), Some(types.clone())).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));

    const WAIT: &str = r#"
bhav 0x1008 "Wait" {
    format 0x8009
    args 0
    locals 0

    run_tree_by_name(name: 4, strings: semiglobal, how: push) -> true else false
}
"#;
    let a = assemble(WAIT).unwrap_or_else(|e| panic!("{e}"));
    let d = sima_decompile::decompile(0x1008, &a[0].bhav, &env);
    let text = sima::print::printed_with(&d.function, env.context(), &extras).text;
    assert!(text.contains("await stack.wait()"), "{text}");
    let parsed =
        sima::parse::parse_with(&text, symbols.clone(), Some(types.clone())).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));

    const MAYBE: &str = r#"
bhav 0x1007 "Maybe" {
    format 0x8009
    args 0
    locals 1

    run_tree_by_name(name: 1, strings: semiglobal, how: run, skip_global, skip_semiglobal) -> n1 else n4
n1:
    local[0] = temp[0]
    me.attr[0] = local[0]
    me.attr[2] = local[0]                        -> n5
n4:
    me.attr[3] = 2
n5:
    me.attr[1] = 1
    me.attr[4] = 1
    me.attr[5] = 1
    me.attr[6] = 1
    me.attr[7] = 1
    me.attr[8] = 1                               -> true
}
"#;
    let a = assemble(MAYBE).unwrap_or_else(|e| panic!("{e}"));
    let d = sima_decompile::decompile(0x1007, &a[0].bhav, &env);
    let text = sima::print::printed_with(&d.function, env.context(), &extras).text;
    assert!(
        text.contains("if let Some(local0) = stack.like_value(me) {") && text.contains("} else {"),
        "{text}"
    );
    let parsed = sima::parse::parse_with(&text, symbols, Some(types)).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));
}

/// A method's arguments are Run Tree by Name's three values, the caller's parameters or its
/// temps, and they print typed by the method's parameters.
#[test]
fn methods_take_arguments() {
    use std::sync::Arc;

    use sima::library::{Library, LibraryFile};
    use sima::types::Types;
    use simantics_asm::symbols::{Frame, Layer, Symbols};
    struct Typed(Symbols, Frame, Arc<Types>);
    impl Env for Typed {
        fn context(&self) -> Context<'_> {
            Context {
                symbols: &self.0,
                frame: &self.1,
            }
        }
        fn types(&self) -> Option<&Types> {
            Some(&self.2)
        }
    }
    const ARGS: &str = r#"
bhav 0x100A "Args" {
    format 0x8009
    args 2
    locals 0

    run_tree_by_name(name: 0, strings: semiglobal, how: run, args: (me.attr[3], 1, 1)) -> n1 else false
n1:
    run_tree_by_name(name: 0, strings: semiglobal, how: run, pass_params) -> n2 else false
n2:
    temp[0] = 5
    run_tree_by_name(name: 0, strings: semiglobal, how: run) -> n4 else false
n4:
    run_tree_by_name(name: 1, strings: semiglobal, how: run, args: (me.attr[2])) -> n5 else false
n5:
    run_tree_by_name(name: 1, strings: semiglobal, how: run, args: (2, 3)) -> true else false
}
"#;
    let library = r#"
enum Mood { Sad, Happy }
interface Channel {
    #[tree_name("CT - Tune")]
    fn tune(me: Person, level: i16, on: bool, mood: Mood) -> bool;
    #[tree_name("CT - Ping")]
    fn ping(level: i16) -> bool;
}
"#;
    let file = LibraryFile::parse(std::path::Path::new("channel.sima"), 0, library);
    assert!(file.problems.is_empty(), "{:?}", file.problems);
    let decls = Library { files: vec![file] }.resolve(&|_| None);
    let types = Arc::new(Types::build(&decls, &[], &|_| Vec::new()));
    let mut layer = Layer::default();
    layer.group = Some(0x7F00_0002);
    layer.add_strings(0x12F, ["CT - Tune", "CT - Ping"].map(str::to_owned).to_vec());
    let symbols = Symbols {
        layers: [None, Some(Arc::new(layer)), None],
        objects: None,
    };
    let env = Typed(symbols.clone(), Frame::new(), types.clone());
    let a = assemble(ARGS).unwrap_or_else(|e| panic!("{e}"));
    let d = sima_decompile::decompile(0x100A, &a[0].bhav, &env);
    let extras = sima::print::Extras {
        types: Some(types.clone()),
        ..Default::default()
    };
    let text = sima::print::printed_with(&d.function, env.context(), &extras).text;
    for want in [
        "stack.tune(me, me.attr[3], true, Mood::Happy)",
        "stack.tune(me, ..params)",
        "stack.tune(me, ..temps)",
        "stack.ping(me.attr[2])",
        "run_tree_by_name(name: 1, strings: semiglobal, how: run, args: (2, 3))",
    ] {
        assert!(text.contains(want), "{want}\n{text}");
    }
    let parsed =
        sima::parse::parse_with(&text, symbols.clone(), Some(types.clone())).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));

    for (source, error) in [
        ("stack.tune(me)", "pass them or `..temps`"),
        ("stack.tune(1)", "takes `me` first"),
        ("stack.tune(me, 1, 2, 3, 4)", "3 values at most"),
    ] {
        let program = format!("#[bhav(0x1000)] fn f(me) -> bool {{ {source}; true }}");
        let e = sima::parse::parse_with(&program, symbols.clone(), Some(types.clone())).unwrap_err();
        assert!(e.to_string().contains(error), "{source}: {e}");
    }
}

/// A loop's object takes the interface of the methods called on it, and its fields with it;
/// methods of two interfaces leave it untyped, as a conflict.
#[test]
fn loop_objects_take_the_type_of_their_methods() {
    use std::sync::Arc;

    use sima::library::{Library, LibraryFile};
    use sima::types::Types;
    use simantics_asm::symbols::{Frame, Layer, Symbols};
    struct Typed(Symbols, Frame, Arc<Types>);
    impl Env for Typed {
        fn context(&self) -> Context<'_> {
            Context {
                symbols: &self.0,
                frame: &self.1,
            }
        }
        fn types(&self) -> Option<&Types> {
            Some(&self.2)
        }
    }
    const LOOPS: &str = r#"
bhav 0x1008 "Typed" {
    format 0x8009
    args 0
    locals 0

    stack.id = 0
n1:
    set_to_next(search: object_of_type, guid: 0x00001234) else n4
    run_tree_by_name(name: 1, strings: semiglobal, how: run, skip_global, skip_semiglobal) -> n3 else n1
n3:
    stack.semi_attr[0] == 0                      -> n1 else true
n4:
    me.attr[0] = 0                               -> false
}

bhav 0x1009 "Clash" {
    format 0x8009
    args 0
    locals 0

    stack.id = 0
n1:
    set_to_next(search: object_of_type, guid: 0x00001234) else n4
    run_tree_by_name(name: 1, strings: semiglobal, how: run, skip_global, skip_semiglobal) -> n3 else n1
n3:
    run_tree_by_name(name: 0, strings: semiglobal, how: run) -> true else n1
n4:
    me.attr[0] = 0                               -> false
}
"#;
    let library = r#"
semiglobal Shared { on: bool }
interface Channel: Shared {
    #[tree_name("CT - Get Like Value", private)]
    fn like_value(me: Person) -> i16;
}
interface Other {
    #[tree_name("CT - Ping")]
    fn ping() -> bool;
}
"#;
    let file = LibraryFile::parse(std::path::Path::new("channel.sima"), 0, library);
    assert!(file.problems.is_empty(), "{:?}", file.problems);
    let decls = Library { files: vec![file] }.resolve(&|n| (n == "Shared").then_some(0x7F00_0002));
    assert!(decls.problems.is_empty(), "{:?}", decls.problems);
    let types = Arc::new(Types::build(&decls, &[], &|_| Vec::new()));
    let mut layer = Layer::default();
    layer.group = Some(0x7F00_0002);
    layer.add_strings(0x12F, ["CT - Ping", "CT - Get Like Value"].map(str::to_owned).to_vec());
    let symbols = Symbols {
        layers: [None, Some(Arc::new(layer)), None],
        objects: None,
    };
    let env = Typed(symbols.clone(), Frame::new(), types.clone());
    let a = assemble(LOOPS).unwrap_or_else(|e| panic!("{e}"));
    let extras = sima::print::Extras {
        types: Some(types.clone()),
        ..Default::default()
    };
    let d = sima_decompile::decompile(0x1008, &a[0].bhav, &env);
    let text = sima::print::printed_with(&d.function, env.context(), &extras).text;
    assert!(
        text.contains("for o: Channel in objects(") && text.contains("o.like_value(me)") && text.contains("o.on"),
        "{text}"
    );
    assert!(d.type_conflicts.is_empty(), "{:?}", d.type_conflicts);
    let parsed =
        sima::parse::parse_with(&text, symbols.clone(), Some(types.clone())).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));

    let d = sima_decompile::decompile(0x1009, &a[1].bhav, &env);
    let text = sima::print::printed_with(&d.function, env.context(), &extras).text;
    assert!(
        text.contains("for o in objects(") && text.contains("o.ping()"),
        "{text}"
    );
    let types_of: Vec<String> = d.type_conflicts[0].types.iter().map(ToString::to_string).collect();
    assert_eq!(types_of, ["Channel", "Other"]);
    assert_eq!(d.type_conflicts[0].kind, sima::print::SlotKind::Stack);
}

/// A loop object with an object type prints its attributes by the type's fields, and the
/// parser reads them back to the same attributes.
#[test]
fn typed_loop_objects_name_their_attributes() {
    use std::sync::Arc;

    use sima::ast::{StmtKind, Type};
    use sima::library::{Library, LibraryFile};
    use sima::print::SlotKind;
    use sima::types::Types;
    let library = "
semiglobal Shared { colour: i16 @ 2 }
#[group(0x7F000001)]
object Thing: Shared { in_use: bool, power: i16 }
";
    let file = LibraryFile::parse(std::path::Path::new("thing.sima"), 0, library);
    assert!(file.problems.is_empty(), "{:?}", file.problems);
    let decls = Library { files: vec![file] }.resolve(&|n| (n == "Shared").then_some(0x7F00_0002));
    assert!(decls.problems.is_empty(), "{:?}", decls.problems);
    let types = Arc::new(Types::build(&decls, &[], &|_| Vec::new()));
    assert!(types.knows(&Type::Name("Thing".to_owned())) && !types.knows(&Type::Name("Nope".to_owned())));
    let a = assemble(SEARCH).unwrap_or_else(|e| panic!("{e}"));
    let plain = decompile(0x1001, &a[0].bhav, &Alone);
    let StmtKind::For(l) = &plain.function.body.stmts[0].kind else {
        panic!("a loop first")
    };
    let mut annotations = sima_decompile::Annotations::default();
    annotations
        .types
        .insert((SlotKind::Stack, 0, l.web.0.unwrap()), Type::Name("Thing".to_owned()));
    let d = sima_decompile::decompile_annotated(0x1001, &a[0].bhav, &Alone, 2, &annotations);
    let extras = sima::print::Extras {
        types: Some(types.clone()),
        ..Default::default()
    };
    let text = sima::print::printed_with(&d.function, Context::empty(), &extras).text;
    assert!(
        text.contains("for o: Thing in objects(") && text.contains("!o.in_use"),
        "{text}"
    );
    let parsed =
        sima::parse::parse_with(&text, Default::default(), Some(types)).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &|_: &str| None).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));
}

/// A library's `#[inline]` wrappers: a node that is a wrapper's body reads as a call of it, with
/// places and numbers for its parameters, and the call compiles back to the node.
#[test]
fn wrappers_round_trip() {
    use std::sync::Arc;

    use sima::library::{Declarations, Library, LibraryFile};
    use sima::wrapper::Wrapper;
    struct Wrapped(Arc<Declarations>);
    impl Env for Wrapped {
        fn context(&self) -> Context<'_> {
            Context::empty()
        }
        fn wrappers(&self) -> Vec<Arc<Wrapper>> {
            self.0.wrappers().cloned().collect()
        }
    }
    impl sima_compile::Callees for Wrapped {
        fn tree(&self, _: &str) -> Option<u16> {
            None
        }
        fn wrapper(&self, name: &str) -> Option<Arc<Wrapper>> {
            self.0.wrapper(name).cloned()
        }
    }
    const LIBRARY: &str = r#"
/// Plays an animation on the stack object.
#[inline]
fn animate(anim: i16) {
    animate_object(anim: anim, object: stack.id, use_tree_owner_anims);
}

#[inline]
fn remember(x: i16) {
    me.attr[3] = x;
}

#[inline]
fn is_on(x: i16) -> bool {
    x == 1
}

#[inline]
fn mark_unsellable() {
    _ = remove_object(object: stack_object, no_multitile_cleanup);
}
"#;
    let file = LibraryFile::parse(std::path::Path::new("w.sima"), 0, LIBRARY);
    assert!(file.problems.is_empty(), "{:?}", file.problems);
    assert_eq!(file.wrappers.len(), 4);
    assert_eq!(
        file.wrappers[0].doc.as_deref(),
        Some("Plays an animation on the stack object.")
    );
    let env = Wrapped(Arc::new(Library { files: vec![file] }.resolve(&|_| None)));
    const TREE: &str = r#"
bhav 0x1000 "Wave" {
    format 0x8009
    args 1
    locals 0

    animate_object(anim: 12, object: stack.id, use_tree_owner_anims)
    me.attr[3] = param[0]
    param[0] == 1                                else false
    remove_object(object: stack_object, no_multitile_cleanup) -> n4 else n4
n4:
    animate_object(anim: 12, object: me.data.object_id, use_tree_owner_anims) -> true
}
"#;
    let a = assemble(TREE).unwrap_or_else(|e| panic!("{e}"));
    let d = decompile(0x1000, &a[0].bhav, &env);
    let text = sima::print::function(&d.function, Context::empty());
    assert_eq!(d.stats.wrappers, 4, "{text}");
    for want in [
        "animate(12);",
        "remember(param[0]);",
        "if !is_on(param[0])",
        "mark_unsellable();",
    ] {
        assert!(text.contains(want), "{want}\n{text}");
    }
    // Another object: not the wrapper's node.
    assert!(
        text.contains("animate_object(anim: 12, object: me.data.object_id"),
        "{text}"
    );
    let parsed = sima::parse::parse(&text, Default::default()).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions[0], d.function);
    let c = compile(&parsed.functions[0], &env).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(equivalent(&a[0].bhav, &c.bhav, &|_| None), Ok(()));
}

/// What a wrapper or a call of one gets wrong.
#[test]
fn wrapper_errors_name_the_problem() {
    use sima::library::{Library, LibraryFile};
    let problems = |src: &str| {
        let f = LibraryFile::parse(std::path::Path::new("w.sima"), 0, src);
        f.problems
            .iter()
            .map(|p| p.message.clone())
            .collect::<Vec<_>>()
            .join("; ")
    };
    assert!(problems("#[inline] fn f() -> i16 { temp[0] = 1; }").contains("returns nothing or `bool`"));
    assert!(problems("#[inline] fn f(x: i16) { stack.attr[param[0]] = 1; }").contains("can't index"));
    assert!(problems("#[inline] fn f() { idle_for_input(ticks: param[0])?; }").contains("doesn't return"));
    assert!(problems("impl X { #[inline] fn f() { me.attr[0] = 1; } }").contains("outside `impl`"));
    let file = LibraryFile::parse(
        std::path::Path::new("w.sima"),
        0,
        "#[inline] fn animate(anim: i16) { animate_object(anim: anim, object: stack.id); }
#[inline] fn play_sound(sound: i16) { sound_event(sound: sound, from_stack_object); }",
    );
    let d = Library { files: vec![file] }.resolve(&|_| None);
    let callees = |name: &str| d.wrapper(name).cloned();
    struct C<'a>(&'a dyn Fn(&str) -> Option<std::sync::Arc<sima::wrapper::Wrapper>>);
    impl sima_compile::Callees for C<'_> {
        fn tree(&self, _: &str) -> Option<u16> {
            None
        }
        fn wrapper(&self, name: &str) -> Option<std::sync::Arc<sima::wrapper::Wrapper>> {
            (self.0)(name)
        }
    }
    let f = |src: &str| {
        let p = sima::parse::parse(src, Default::default()).unwrap_or_else(|e| panic!("{e}"));
        compile(&p.functions[0], &C(&callees))
            .map(|_| ())
            .map_err(|e| e.message)
    };
    assert_eq!(f("#[bhav(0x1000)] fn f() -> bool { animate(3); true }"), Ok(()));
    assert!(
        f("#[bhav(0x1000)] fn f() -> bool { animate(3, 4); true }")
            .unwrap_err()
            .contains("takes 1 arguments")
    );
    assert!(
        f("#[bhav(0x1000)] fn f() -> bool { play_sound(me.attr[0]); true }")
            .unwrap_err()
            .contains("takes a number")
    );
    assert!(
        f("#[bhav(0x1000)] fn f() -> bool { animate(..temps); true }")
            .unwrap_err()
            .contains("listed")
    );
    assert!(
        f("#[bhav(0x1000)] fn f() -> bool { if animate(3) { return true; } false }")
            .unwrap_err()
            .contains("no condition")
    );
}

/// A variable of an object type that is also assigned 0 is an `Option` of it, and its 0 reads
/// as `None`.
#[test]
fn objects_assigned_0_are_options() {
    const SRC: &str = r#"
bhav 0x1009 "Nullable" {
    format 0x8009
    locals 1

    local[0] = stack.id
    stack.attr[0] == 1                           -> n2 else n3
n2:
    local[0] = 0
n3:
    local[0] == 0                                -> true else n4
n4:
    me.attr[0] = local[0]                        -> true
}
"#;
    let a = assemble(SRC).unwrap_or_else(|e| panic!("{e}"));
    let d = decompile(0x1009, &a[0].bhav, &Alone);
    let text = sima::print::function(&d.function, Context::empty());
    assert!(
        text.contains(": Option<Object> = stack.id;") && text.contains("= None;") && text.contains("== None"),
        "{text}"
    );
    let (original, compiled) = round_trip(SRC);
    assert_eq!(equivalent(&original, &compiled, &|_| None), Ok(()));
}

/// Anchors stop below the exit codes, and the parser refuses the rest before the layout tries to
/// allocate them.
#[test]
fn anchors_stay_below_the_exit_codes() {
    let src = |n: &str| format!("#[bhav(0x1000)] fn f() -> bool {{ temp[0] = 1; @{n} bhav(0x1001)(); true }}");
    for n in ["n65530", "n65533", "n70000", "n4000000000"] {
        let e = sima::parse::parse(&src(n), Default::default()).unwrap_err();
        assert!(e.to_string().contains("anchors go up to @n65529"), "{n}: {e}");
    }
    let p = sima::parse::parse(&src("n65529"), Default::default()).unwrap();
    let c = compile(&p.functions[0], &|_: &str| None).unwrap();
    assert_eq!(c.bhav.nodes.len(), 65530);
    assert_eq!(c.bhav.nodes[65529].opcode, 0x1001);
    assert!(c.bhav.try_to_bytes().is_ok());
}
