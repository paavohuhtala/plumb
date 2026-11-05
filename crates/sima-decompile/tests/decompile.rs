//! Decompiler tests against `.sasm` fixtures: the printed Sima, and the structural check.

use sima::ast::{Block, Cond, StmtKind};
use sima_decompile::{Decompiled, Env, check, decompile};
use simantics_asm::{Context, assemble};

/// No program around the tree: calls don't resolve, so they may yield.
struct Alone;

impl Env for Alone {
    fn context(&self) -> Context<'_> {
        Context::empty()
    }
}

/// Calls that resolve to trees that never yield: 0x0123 with one parameter, the others
/// with none.
struct Calm;

impl Env for Calm {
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

fn run(src: &str, env: &dyn Env) -> (String, Decompiled) {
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
    idle_for_input(ticks: param[0], block_push: 1) -> n3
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
        @n5 await idle_for_input(ticks: param[0], block_push: 1);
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
fn loops_become_while_with_guards_and_an_exit_tail() {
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
    stack.id = 0;
    while set_to_next(search: object_of_type, guid: 0x00001234) {
        if stack.attr[0] == 0 || !bhav(0x0123)(stack.id) {
            continue;
        }
        local[0] = stack.id;
        return true;
    }
    local[0] = 0;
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
fn crossing_joins_need_a_goto() {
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
    assert_eq!(d.stats.gotos, 1, "{text}");
    assert!(
        text.contains("goto 'n5;") && text.contains("'n5: @n5 await sleep(ticks: param[0]);"),
        "{text}"
    );
}
