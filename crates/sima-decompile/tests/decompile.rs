//! Decompiler tests against `.sasm` fixtures: the printed Sima, and the structural check.

use sima::ast::{Block, Cond, StmtKind};
use sima_decompile::{Decompiled, Program, check, decompile};
use simantics_asm::{Context, assemble};

/// No program around the tree: calls don't resolve, so they may yield.
struct Alone;

impl Program for Alone {
    fn context(&self) -> Context<'_> {
        Context::empty()
    }
}

/// Calls that resolve to trees that never yield: 0x0123 with one parameter, the others
/// with none.
struct Calm;

impl Program for Calm {
    fn context(&self) -> Context<'_> {
        Context::empty()
    }

    fn callee_args(&self, tree: u16) -> Option<u8> {
        Some((tree == 0x0123) as u8)
    }

    fn callee_yields(&self, _tree: u16) -> Option<bool> {
        Some(false)
    }
}

/// Ifs nested `n` deep: node i tests and goes on to node i + 1 or to its join, and each join
/// goes on to the enclosing one.
fn nested_ifs(n: usize) -> String {
    let mut s = String::from("bhav 0x1001 \"Deep\" {\n format 0x8009\n args 0\n locals 0\n tree_version 0\n");
    for i in 0..n {
        s += &format!("n{i}:\n temp[0] == 1 -> n{} else n{}\n", i + 1, n + 1 + i);
    }
    s += &format!("n{n}:\n temp[1] = 1 -> n{}\n", 2 * n);
    for i in 0..n {
        let next = if i == 0 {
            "true".to_owned()
        } else {
            format!("n{}", n + i)
        };
        s += &format!("n{}:\n temp[2] = 1 -> {next}\n", n + 1 + i);
    }
    s + "}\n"
}

/// A tree nested deeper than Sima reads back isn't structured: the check says why, quickly and
/// on a thread as small as the language server's, however deep it is.
#[test]
fn trees_nested_too_deep_are_refused() {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(|| {
            for n in [300, 30_000] {
                let a = assemble(&nested_ifs(n)).unwrap();
                let d = decompile(0x1001, &a[0].bhav, &Alone);
                let why = d.check.unwrap_err();
                assert!(why.contains("nests more than 256 levels"), "{n}: {why}");
            }
        })
        .unwrap()
        .join()
        .unwrap();
    // `run` asserts the check passes.
    run(&nested_ifs(20), &Alone);
}

fn run(src: &str, env: &dyn Program) -> (String, Decompiled) {
    let a = assemble(src).unwrap_or_else(|e| panic!("{e}"));
    let d = decompile(a[0].instance as u16, &a[0].bhav, env);
    assert_eq!(d.check, Ok(()), "{}", sima::print::function(&d.function, env.context()));
    (sima::print::function(&d.function, env.context()), d)
}

const WAIT_FOR_NOTIFY: &str = r#"
bhav 0x0119 "Wait For Notify" {
    format 0x8009
    args 2
    locals 0
    tree_version 0x00000008

    param[1] == 0                                else n5
    me.data.hurry_speed > 0                      -> true else n9
n2:
    idle_for_input(ticks: param[0])
n3:
    me.data.flags.has_flag(notified_by_idle_for_input) else n6
    me.data.flags.clear_flag(notified_by_idle_for_input) -> true
n5:
    idle_for_input(ticks: param[0], start_queued: 1) -> n3
n6:
    me.data.hurry_speed > 0                      -> true else n7
n7:
    me.person.interactions_linked_deleted == 1   else false
    me.person.interactions_linked_deleted = 0    -> true
n9:
    me.motive.hunger < -99                       -> true else n10
n10:
    me.motive.bladder < -99                      -> true else n11
n11:
    me.motive.energy < -99                       -> true else n2
}
"#;

#[test]
fn wait_for_notify_reads_as_in_the_reference() {
    let (text, d) = run(WAIT_FOR_NOTIFY, &Alone);
    assert_eq!(
        text,
        r#"#[bhav(0x0119, name = "Wait For Notify", tree_version = 0x8)]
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
"#
    );
    assert_eq!((d.stats.gotos, d.stats.anchors), (0, 2));
}

/// The first `if` in a block, and the blocks inside it.
fn first_if(b: &mut Block) -> Option<(&mut Cond, &mut Block, &mut Option<Block>)> {
    b.stmts.iter_mut().find_map(|s| match &mut s.kind {
        StmtKind::If(c, then, otherwise) => Some((c, then, otherwise)),
        _ => None,
    })
}

#[test]
fn the_check_catches_wrong_control_flow() {
    let a = assemble(WAIT_FOR_NOTIFY).unwrap();
    let bhav = &a[0].bhav;
    let d = decompile(0x119, bhav, &Alone);
    // Swapped branches.
    let mut f = d.function.clone();
    let (_, then, otherwise) = first_if(&mut f.body).unwrap();
    std::mem::swap(then, otherwise.as_mut().unwrap());
    assert!(check(&f, 0x119, bhav, &Alone).is_err());
    // A negated condition.
    let mut f = d.function.clone();
    let (c, ..) = first_if(&mut f.body).unwrap();
    *c = c.clone().negate();
    assert!(check(&f, 0x119, bhav, &Alone).is_err());
    // A dropped statement.
    let mut f = d.function.clone();
    f.body.stmts.pop();
    assert!(check(&f, 0x119, bhav, &Alone).is_err());
    // The tail returning the opposite.
    let mut f = d.function.clone();
    f.body.tail = Some(Cond::False);
    assert!(check(&f, 0x119, bhav, &Alone).is_err());
}

#[test]
fn object_searches_become_for_with_guards_and_an_exit_tail() {
    // A search loop: next object, skip some, stop at a match.
    let (text, d) = run(
        r#"
bhav 0x1001 "Find" {
    format 0x8009
    args 0
    locals 1
    tree_version 0x00000000

    stack.id = 0
n1:
    set_to_next(search: object_of_type, guid: 0x00001234) else n5
    stack.attr[0] == 0                           -> n1 else n3
n3:
    call global 0x0123 (stack.id)                -> n4 else n1
n4:
    local[0] = stack.id                          -> true
n5:
    local[0] = 0                                 -> false
}
"#,
        &Calm,
    );
    assert_eq!(
        text,
        r#"#[bhav(0x1001, name = "Find", locals = 1)]
fn find() -> bool {
    for o in objects(search: object_of_type, guid: 0x00001234) {
        if o.attr[0] == 0 || !bhav(0x0123)(o.id) {
            continue;
        }
        return true;
    }
    false
}
"#
    );
    assert_eq!((d.stats.gotos, d.stats.anchors), (0, 0));
}

#[test]
fn statements_take_their_false_exits() {
    // Error, return false and either way on; an Expression assertion.
    let (text, _) = run(
        r#"
bhav 0x1002 "Steps" {
    format 0x8009
    args 1
    locals 0
    tree_version 0x00000000

    call global 0x0123 ()
    call global 0x0124 ()                        else false
    call global 0x0125 ()                        else n3
n3:
    param[0] > 2
    param[0] -= 1                                -> true
}
"#,
        &Calm,
    );
    assert_eq!(
        text,
        r#"#[bhav(0x1002, name = "Steps")]
fn steps(me, _: i16) -> bool {
    bhav(0x0123)(me.attr[0]);
    bhav(0x0124)()?;
    _ = bhav(0x0125)();
    assert param[0] > 2;
    param[0] -= 1;
    true
}
"#
    );
}

#[test]
fn crossing_joins_break_out_of_a_block() {
    // 0 → 1 | 2; 1 → 3 | 4; 2 → 4; 3 → 5; 4 → 5; 5 → true, with anchored (yielding) joins
    // that can't be copied.
    let (text, d) = run(
        r#"
bhav 0x1003 "Cross" {
    format 0x8009
    args 1
    locals 0
    tree_version 0x00000000

    param[0] == 0                                -> n1 else n2
n1:
    param[0] == 1                                -> n3 else n4
n2:
    param[0] = 2                                 -> n4
n3:
    sleep(ticks: param[0])                       -> n5
n4:
    sleep(ticks: param[0])                       -> n5
n5:
    sleep(ticks: param[0])                       -> true
}
"#,
        &Calm,
    );
    assert_eq!((d.stats.gotos, d.stats.block_breaks), (0, 1), "{text}");
    assert!(
        text.contains("'n5: {") && text.contains("break 'n5;") && text.contains("    }\n    @n5 await sleep"),
        "{text}"
    );
    let parsed = sima::parse::parse(&text, Default::default()).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(parsed.functions, vec![d.function.clone()]);
}

/// Every fixture's printed Sima parses back to the decompiled function.
#[test]
fn printed_sima_parses_back() {
    let (text, d) = run(WAIT_FOR_NOTIFY, &Alone);
    let parsed = sima::parse::parse(&text, Default::default()).unwrap_or_else(|e| {
        panic!(
            "{e}
{text}"
        )
    });
    assert_eq!(parsed.functions, vec![d.function.clone()]);
    // A changed literal parses to a different function.
    let changed = text.replace("< -99", "< -98");
    let parsed = sima::parse::parse(&changed, Default::default()).unwrap();
    assert_ne!(parsed.functions[0], d.function);
}

/// The printer's node spans cover every node, and the parser finds node expressions at the
/// same places; tokens name what they refer to.
#[test]
fn source_maps_and_tokens() {
    use sima::print::{Ref, SlotKind, TokenKind};
    let (_, d) = run(WAIT_FOR_NOTIFY, &Alone);
    let p = sima::print::printed(&d.function, Context::empty());
    let text = |s: u32, e: u32| &p.text[s as usize..e as usize];
    let at = |node: u16| -> Vec<&str> {
        p.spans
            .iter()
            .filter(|s| s.node == node)
            .map(|s| text(s.start, s.end))
            .collect()
    };
    assert_eq!(at(0), ["param[1] == 0"]);
    assert_eq!(at(2), ["@n2 await idle_for_input(ticks: param[0])"]);
    assert_eq!(at(4), ["me.data.flags.clear_flag(notified_by_idle_for_input)"]);
    for n in 0..12 {
        assert!(!at(n).is_empty(), "node {n} has no span");
    }
    let parsed = sima::parse::parse(&p.text, Default::default()).unwrap();
    let mut spans: Vec<(u32, u32)> = parsed.functions[0].origins().iter().filter_map(|o| o.span).collect();
    spans.sort();
    let printed: Vec<(u32, u32)> = p.spans.iter().map(|s| (s.start, s.end)).collect();
    assert_eq!(spans, printed);

    let token = |s: &str| p.tokens.iter().find(|t| text(t.start, t.end) == s).unwrap();
    assert_eq!(token("fn").kind, TokenKind::Keyword);
    assert_eq!(token("@n2").refers, Some(Ref::Node(2)));
    assert_eq!(token("idle_for_input").refers, Some(Ref::Primitive { opcode: 0x11 }));
    assert_eq!(
        token("param[1]").refers,
        Some(Ref::Slot {
            kind: SlotKind::Param,
            index: 1,
            def: None
        })
    );
    assert_eq!(
        token("me.data.hurry_speed").refers,
        Some(Ref::Field { owner: 0x03, value: 85 })
    );
    assert_eq!(token("||").kind, TokenKind::Operator);
    assert!(p.tokens.windows(2).all(|w| w[0].end <= w[1].start));
}

#[test]
fn the_parser_reads_hand_written_forms() {
    let src = r#"
/* A block comment /* nested */ before the function. */
#[bhav(0x1004, locals = 1)]
fn hand(me, count: i16) -> bool {
    'top: loop {
        local[0] += 1;
        if !(local[0] > param[0]) && !bhav(0x0123)(..temps) {
            continue 'top;
        }
        _ = random(into: temp[0], below: 100);
        goto 'done;
    }
    'done: assert me.attr[1] != 0;
    me.data.flags.set_flag(notified_by_idle_for_input);
    error();
}
"#;
    let f = sima::parse::parse(src, Default::default()).unwrap_or_else(|e| panic!("{e}"));
    let f = &f.functions[0];
    assert_eq!((f.header.id, f.header.locals, f.me), (Some(0x1004), 1, true));
    assert_eq!(f.params, vec![Some("count".to_owned())]);
    let printed = sima::print::function(f, Context::empty());
    // Canonical form flips the negated comparison, and names the parameter.
    assert!(
        printed.contains("if local[0] <= count && !bhav(0x0123)(..temps) {"),
        "{printed}"
    );
    let again = sima::parse::parse(&printed, Default::default()).unwrap();
    assert_eq!(sima::print::function(&again.functions[0], Context::empty()), printed);
    for bad in [
        "fn f() -> bool { temp[0] == 1; }",
        "fn f() -> bool { !temp[0] > 1 }",
        "fn f() -> bool { random(into: temp[0], nope: 1); true }",
        "fn f(x: (i16, i16)) -> bool { true }",
    ] {
        assert!(sima::parse::parse(bad, Default::default()).is_err(), "{bad}");
    }
}

/// A tree with a constant, a named tree and an object, under symbols that know them.
const REFS: &str = r#"
bhav 0x1001 "Refs" {
    format 0x8009
    args 0
    locals 0

    temp[0] == bcon(private 0x1000, 2)          else false
    test_object_type(object: stack.id, guid: 0xF254EED7) else false
    run_tree_by_name(name: 1, strings: private, how: run) -> true else false
}
"#;

struct Named {
    symbols: simantics_asm::symbols::Symbols,
    frame: simantics_asm::symbols::Frame,
}

impl Program for Named {
    fn context(&self) -> Context<'_> {
        Context {
            symbols: &self.symbols,
            frame: &self.frame,
        }
    }
}

fn named() -> Named {
    use simantics_asm::symbols::{Frame, Layer, Symbols};
    use std::sync::Arc;
    let mut layer = Layer::default();
    layer.add_constants(0x1000, "Tuning", &["", "", ""]);
    layer.set_constant_values(0x1000, vec![10, 20, 30]);
    layer.add_strings(0x12F, vec!["CT - First".to_owned(), "CT - Second".to_owned()]);
    let mut symbols = Symbols::new();
    symbols.layers[0] = Some(Arc::new(layer));
    symbols.objects = Some(Arc::new([(0xF254EED7, "Weather Channel".to_owned())].into()));
    Named {
        symbols,
        frame: Frame::new(),
    }
}

/// Strings and objects intrinsics name are token references, constants get their values as
/// notes, and comments go above the statements that run their nodes.
#[test]
fn references_notes_and_comments() {
    use sima::print::{Ref, TokenKind};
    use simantics_asm::symbols::Scope;
    let env = named();
    let (text, d) = run(REFS, &env);
    assert!(text.contains("if temp[0] != tuning[2] {  // [2] = 30"), "{text}");
    assert!(text.contains("// \"CT - Second\""), "{text}");
    let extras = sima::print::Extras {
        comments: [(0, "Is it tuned?".to_owned()), (2, "Two\nlines".to_owned())].into(),
        ..Default::default()
    };
    let p = sima::print::printed_with(&d.function, env.context(), &extras);
    let at = |s: &str| {
        p.tokens
            .iter()
            .find(|t| &p.text[t.start as usize..t.end as usize] == s)
            .unwrap()
    };
    assert_eq!(at("0xF254EED7").refers, Some(Ref::Guid(0xF254EED7)));
    assert_eq!(
        at("1").refers,
        Some(Ref::String {
            scope: Scope::Private,
            table: 0x12F,
            index: 1
        })
    );
    assert_eq!(at("// Is it tuned?").refers, Some(Ref::Node(0)));
    assert_eq!(at("// lines").kind, TokenKind::Comment);
    assert!(p.text.contains("    // Two\n    // lines\n"), "{}", p.text);
    // Comments don't move the nodes: the text still parses to the same function.
    let parsed = sima::parse::parse(&p.text, env.symbols.clone()).unwrap();
    assert_eq!(parsed.functions, vec![d.function.clone()]);
    // Spans end before trailing notes.
    let spans: Vec<(u32, u32)> = parsed.functions[0].origins().iter().filter_map(|o| o.span).collect();
    let printed: Vec<(u32, u32)> = p.spans.iter().map(|s| (s.start, s.end)).collect();
    assert_eq!(spans, printed);
}

/// A local reused for two values is two variables; a read before any write is the entry
/// value's.
const REUSE: &str = r#"
bhav 0x1002 "Reuse" {
    format 0x8009
    args 0
    locals 2

    local[0] = 1
    temp[0] = local[0]
    local[0] = 2
    local[1] += local[0]
    temp[1] = local[1]                           -> true
}
"#;

#[test]
fn slots_are_split_into_webs() {
    use sima::print::{DefSite, SlotKind};
    let (_, d) = run(REUSE, &Alone);
    let web = |n: u16, k: SlotKind, i: u16| d.webs.get(&(n, k, i)).copied();
    let (local, temp) = (SlotKind::Local, SlotKind::Temp);
    assert_eq!(web(0, local, 0), Some(DefSite::Node(0)));
    assert_eq!(web(1, local, 0), Some(DefSite::Node(0)));
    assert_eq!(web(1, temp, 0), Some(DefSite::Node(1)));
    assert_eq!(web(2, local, 0), Some(DefSite::Node(2)));
    assert_eq!(web(3, local, 0), Some(DefSite::Node(2)));
    // `local[1] += …` reads the zero it starts at and writes the same variable.
    assert_eq!(web(3, local, 1), Some(DefSite::Entry));
    assert_eq!(web(4, local, 1), Some(DefSite::Entry));
    // The printer puts the web on the slot's token.
    let extras = sima::print::Extras {
        webs: d.webs.clone(),
        ..Default::default()
    };
    let p = sima::print::printed_with(&d.function, Context::empty(), &extras);
    let defs: Vec<(String, Option<DefSite>)> = p
        .tokens
        .iter()
        .filter_map(|t| match t.refers {
            Some(sima::print::Ref::Slot {
                kind: SlotKind::Local,
                def,
                ..
            }) => Some((p.text[t.start as usize..t.end as usize].to_owned(), def)),
            _ => None,
        })
        .collect();
    let n = |i| Some(DefSite::Node(i));
    let entry = Some(DefSite::Entry);
    let want = [
        ("local1", entry),
        ("local0", n(0)),
        ("local0", n(0)),
        ("local0_2", n(2)),
        ("local1", entry),
        ("local0_2", n(2)),
        ("local1", entry),
    ];
    assert_eq!(defs, want.map(|(s, d)| (s.to_owned(), d)), "{}", p.text);
}

/// A callee that writes temp 0 and reads nothing.
struct Writes;

impl Program for Writes {
    fn context(&self) -> Context<'_> {
        Context::empty()
    }

    fn callee_args(&self, _tree: u16) -> Option<u8> {
        Some(0)
    }

    fn callee_summary(&self, _tree: u16) -> Option<simantics_ir::dataflow::CallSummary> {
        use simantics_ir::dataflow::{CallSummary, SlotSet};
        Some(CallSummary {
            reads: SlotSet::EMPTY,
            writes: SlotSet::temps(1),
            writes_on_true: SlotSet::EMPTY,
            may_write: SlotSet::EMPTY,
        })
    }
}

/// A call's summary decides whether the temps around it are one variable.
#[test]
fn callee_summaries_split_temps() {
    use sima::print::{DefSite, SlotKind};
    const SRC: &str = r#"
bhav 0x1003 "Calls" {
    format 0x8009
    args 0
    locals 0

    temp[0] = 1
    call global 0x0123 ()
    temp[1] = temp[0]                            -> true
}
"#;
    let web = |env: &dyn Program| run(SRC, env).1.webs.get(&(2, SlotKind::Temp, 0)).copied();
    // Unknown, the callee may read temp 0 and leave it be: one variable.
    assert_eq!(web(&Alone), Some(DefSite::Node(0)));
    // It overwrites temp 0: the read after it is the call's result.
    assert_eq!(web(&Writes), Some(DefSite::Node(1)));
}
