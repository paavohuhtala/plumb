use simantics_ir::Tree;
use simantics_vm::{Def, Error, GLOBAL_GROUP, ObjectId, Program, Rule, Stubs, Tick, Vm, World};

const GROUP: u32 = 0x7F00_1234;
const SEMI: u32 = 0x7F00_5678;

/// A world with one object of a definition whose trees are `src`, each added to the group its
/// instance range selects; returns the VM and the object.
fn setup(src: &str, person: bool) -> (Vm<Stubs>, ObjectId) {
    let mut program = Program::new();
    let def = program.add_def(Def::new(0x1234_5678, GROUP, Some(SEMI)));
    for block in simantics_asm::assemble(src).unwrap_or_else(|e| panic!("{e}")) {
        let id = block.instance as u16;
        let group = match id {
            0x0100..=0x0FFF => GLOBAL_GROUP,
            0x2000.. => SEMI,
            _ => GROUP,
        };
        program.add_tree(group, id, Tree::from_bhav(&block.bhav));
    }
    let mut world = World::new();
    let me = if person {
        world.add_person(def, 4)
    } else {
        world.add_object(def, 4)
    };
    (Vm::new(program, world, Stubs::new()), me)
}

/// Runs tree 0x1000 on the object to completion and returns its exit.
fn run(vm: &mut Vm<Stubs>, me: ObjectId) -> Result<bool, simantics_vm::Fault> {
    vm.run(me, 0x1000, &[], 0, 100)
        .map(|r| r.expect("returns within 100 ticks"))
}

fn temps(vm: &Vm<Stubs>, me: ObjectId) -> [i16; 8] {
    vm.world.object(me).thread.temps
}

fn vm_error(r: Result<bool, simantics_vm::Fault>) -> u16 {
    match r {
        Err(f) => match f.error {
            Error::Vm(code) => code,
            e => panic!("expected a VM error, got {e}"),
        },
        Ok(b) => panic!("expected an error, returned {b}"),
    }
}

#[test]
fn arithmetic_wraps_to_16_bits() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    temp[0] = 32767
    temp[0] += 1
    temp[1] = -7
    temp[1] %= 3
    temp[2] = -7
    temp[2] /= 2
    temp[3] = -32768
    temp[3] = abs(temp[3])
    temp[4] = 300
    temp[4] *= 300               -> true
}
"#,
        false,
    );
    assert!(run(&mut vm, me).unwrap());
    let t = temps(&vm, me);
    assert_eq!(t[0], -32768);
    assert_eq!(t[1], 1, "mod= takes absolute values");
    assert_eq!(t[2], -3, "division truncates toward zero");
    assert_eq!(t[3], -32768, "|-32768| stays -32768");
    assert_eq!(t[4], (90000i32 as i16));
}

#[test]
fn comparisons_branch() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    temp[0] = 5
    temp[0] > 4                  else false
    temp[0] != 5                 -> false else n3
n3:
    ++temp[1] < 3                -> n3 else true
}
"#,
        false,
    );
    assert!(run(&mut vm, me).unwrap());
    assert_eq!(temps(&vm, me)[1], 3);
}

#[test]
fn flags_are_numbered_from_one() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    temp[0].set_flag(16)
    temp[0].set_flag(1)
    temp[0].clear_flag(1)
    temp[0].has_flag(16)
    temp[1] = -1
    temp[1].set_flag(0)
    temp[1].clear_flag(0)
    temp[1].has_flag(0)          -> true else false
}
bhav 0x1001 "bad" {
    temp[0].set_flag(17)         -> true
}
"#,
        false,
    );
    assert!(run(&mut vm, me).unwrap());
    assert_eq!(temps(&vm, me)[..2], [i16::MIN, -1]);
    assert_eq!(vm_error(vm.run(me, 0x1001, &[], 0, 1).map(|r| r.unwrap())), 13);
}

#[test]
fn errors_carry_their_codes_and_stack() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    call private 0x1001 ()       -> true
}
bhav 0x1001 "div" {
    temp[0] = 1
    temp[0] /= temp[1]           -> true
}
bhav 0x1002 "op" {
    temp[0] op(0x16) 1           -> true
}
bhav 0x1003 "temp" {
    temp[8] = 1                  -> true
}
bhav 0x1004 "literal" {
    5 = 1                        -> true
}
"#,
        false,
    );
    let f = run(&mut vm, me).unwrap_err();
    assert_eq!(f.error, Error::Vm(38));
    let sites: Vec<_> = f.trace.iter().map(|s| (s.tree, s.node)).collect();
    assert_eq!(sites, [(0x1000, 0), (0x1001, 1)]);
    assert!(vm.world.object(me).thread.is_idle(), "an error resets the thread");
    for (tree, code) in [(0x1002, 1), (0x1003, 2), (0x1004, 19)] {
        assert_eq!(vm_error(vm.run(me, tree, &[], 0, 1).map(|r| r.unwrap())), code);
    }
}

#[test]
fn motives_are_clamped_floats_on_sims() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    me.motive[7] = 50
    me.motive[7] /= 3
    temp[0] = me.motive[7]
    me.motive[7] *= 3
    temp[1] = me.motive[7]
    me.motive[7] *= 10
    temp[2] = me.motive[7]       -> true
}
"#,
        true,
    );
    assert!(run(&mut vm, me).unwrap());
    let t = temps(&vm, me);
    assert_eq!(t[0], 17, "16.67 reads rounded");
    assert_eq!(t[1], 50, "the fraction persists");
    assert_eq!(t[2], 100, "clamped to 100");

    let (mut vm, obj) = setup("bhav 0x1000 \"t\" { me.motive[0] = 1 -> true }", false);
    assert_eq!(vm_error(run(&mut vm, obj)), 28, "only Sims have motives");
}

#[test]
fn constants_read_bcons_through_the_tree_table() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    temp[0] = bcon(private 0x1000, 2)
    temp[1] = 1
    temp[2] = bcon(semiglobal 0x2001, temp[1]) -> true
}
bhav 0x1001 "missing" {
    temp[0] = bcon(private 0x1000, 3) -> true
}
bhav 0x1002 "write" {
    bcon(private 0x1000, 0) = 1 -> true
}
"#,
        false,
    );
    vm.program.add_bcon(GROUP, 0x1000, vec![10, 20, 30]);
    vm.program.add_bcon(SEMI, 0x2001, vec![-1, -2]);
    assert!(run(&mut vm, me).unwrap());
    assert_eq!(temps(&vm, me)[..3], [30, 1, -2]);
    for (tree, code) in [(0x1001, 46), (0x1002, 19)] {
        assert_eq!(vm_error(vm.run(me, tree, &[], 0, 1).map(|r| r.unwrap())), code);
    }
}

#[test]
fn argument_modes() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    args 2
    me.attr[1] = 7
    temp[0] = 100
    call private 0x1001 (me.attr[1], param[0], 3) // values
    call private 0x1002 literals(-1, 2)
    call private 0x1003 temps
    call semiglobal 0x2000 params
    call global 0x0100 ()        -> true
}
bhav 0x1001 "values" {
    args 4
    temp[1] = param[0]
    temp[2] = param[1]
    temp[3] = param[2]
    temp[3] += param[3]          -> true
}
bhav 0x1002 "literals" {
    args 2
    temp[4] = param[0]
    temp[4] += param[1]          -> true
}
bhav 0x1003 "temps" {
    args 1
    temp[5] = param[0]           -> true
}
bhav 0x2000 "params" {
    args 3
    temp[6] = param[1]
    temp[6] += param[2]          -> true
}
bhav 0x0100 "global" {
    temp[7] = 1                  -> true
}
"#,
        false,
    );
    assert_eq!(vm.run(me, 0x1000, &[11, 12], 0, 1).unwrap(), Some(true));
    assert_eq!(temps(&vm, me), [100, 7, 11, 3, 1, 100, 12, 1]);
}

#[test]
fn a_callee_keeps_its_stack_object_to_itself() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    call private 0x1001 ()
    temp[0] = stack.id
    stack.attr[0] = 9            -> true
}
bhav 0x1001 "moves" {
    stack.id = 0
    temp[1] = 1                  -> false
}
"#,
        false,
    );
    let other = vm.world.add_object(0, 1);
    // The callee exits false, so the caller's call node takes its false edge: to Error.
    assert_eq!(vm_error(vm.run(me, 0x1000, &[], other, 1).map(|r| r.unwrap())), 1100);
    assert_eq!(temps(&vm, me)[1], 1);

    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    call private 0x1001 ()       else n1
n1:
    temp[0] = stack.id
    stack.attr[0] = 9            -> true
}
bhav 0x1001 "moves" {
    stack.id = 0                 -> false
}
"#,
        false,
    );
    let other = vm.world.add_object(0, 1);
    assert_eq!(vm.run(me, 0x1000, &[], other, 1).unwrap(), Some(true));
    assert_eq!(temps(&vm, me)[0], other);
    assert_eq!(vm.world.object(other).attrs[0], 9);
}

#[test]
fn missing_objects_and_trees() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    temp[0] = stack.attr[0]      -> true
}
bhav 0x1001 "motive" {
    temp[0] = stack.motive[0]    -> true
}
bhav 0x1002 "call" {
    call private 0x1FFF ()       -> true
}
bhav 0x1003 "unreachable id" {
    call 0x7FFF temps            -> true
}
bhav 0x1004 "empty" {
    call private 0x1005 ()       -> true
}
bhav 0x1005 "no nodes" {
}
"#,
        false,
    );
    for (tree, code) in [(0x1000, 10), (0x1001, 21), (0x1002, 17), (0x1003, 17), (0x1004, 1000)] {
        assert_eq!(
            vm_error(vm.run(me, tree, &[], 0, 1).map(|r| r.unwrap())),
            code,
            "tree {tree:#X}"
        );
    }
}

#[test]
fn switch_trees_start_at_their_first_argument() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    call private 0x1001 literals(1)
    temp[1] = temp[0]
    call private 0x1001 literals(9)
    temp[2] = temp[0]
    call private 0x1001 literals(-1) -> true
}
bhav 0x1001 "switch" {
    args 1
    tree_type 4
    temp[0] = 10                 -> true
    temp[0] = 11                 -> true
    temp[0] = 12                 -> true
}
"#,
        false,
    );
    assert!(run(&mut vm, me).unwrap());
    assert_eq!(temps(&vm, me)[..3], [12, 11, 12]);
}

#[test]
fn limits() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "spin" {
n0:
    temp[0] += 1                 -> n0
}
bhav 0x1001 "recurse" {
    call private 0x1001 ()       -> true
}
"#,
        false,
    );
    assert_eq!(vm_error(run(&mut vm, me)), 1101);
    // The node that reaches the limit raises before running; the counter wraps at 16 bits.
    assert_eq!(temps(&vm, me)[0], (simantics_vm::ITERATION_LIMIT - 1) as u16 as i16);
    assert_eq!(vm_error(vm.run(me, 0x1001, &[], 0, 1).map(|r| r.unwrap())), 1106);
}

#[test]
fn stubs_yield_and_record() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    temp[0] = 4
    idle_for_input [00 00]
    temp[1] = 1                  -> true
}
bhav 0x1001 "random" {
    random [01]                  -> true else false
}
"#,
        false,
    );
    vm.engine = Stubs::new()
        .stub(0x11, Rule::Wait { ticks: 2, then: true })
        .stub(0x08, Rule::Exit(false));
    vm.push(me, 0x1000, &[], 0).unwrap();
    assert_eq!(vm.run_tick(me).unwrap(), Tick::Yielded);
    assert_eq!(vm.run_tick(me).unwrap(), Tick::Yielded);
    assert_eq!(vm.run_tick(me).unwrap(), Tick::Returned(true));
    assert_eq!(vm.engine.calls.len(), 1, "recorded once, on the first run");
    assert_eq!(vm.engine.calls[0].temps[0], 4);
    // Random's result is discarded: it always takes the true branch.
    assert_eq!(vm.run(me, 0x1001, &[], 0, 1).unwrap(), Some(true));
    // Without a stub, a primitive is unmodelled.
    vm.engine.rules.clear();
    let f = vm.run(me, 0x1000, &[], 0, 1).unwrap_err();
    assert!(matches!(f.error, Error::Unmodelled(_)));
}

#[test]
fn steps_stay_within_their_effects() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "random" {
    random [01]                  -> true
}
"#,
        false,
    );
    // The table says Random Number never yields; a stub that does is outside its effects.
    vm.engine = Stubs::new().stub(0x08, Rule::Wait { ticks: 1, then: true });
    let f = run(&mut vm, me).unwrap_err();
    assert!(
        matches!(&f.error, Error::Unmodelled(m) if m.contains("yielded, outside its effects")),
        "{f}"
    );
    vm.check_effects = false;
    assert_eq!(run(&mut vm, me), Ok(true));
}

#[test]
fn synchronous_runs_must_not_yield() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "check" {
    temp[0] = stack.id           -> true
}
bhav 0x1001 "yields" {
    idle_for_input [00 00]       -> true
}
"#,
        false,
    );
    vm.engine = Stubs::new().stub(0x11, Rule::Wait { ticks: 1, then: true });
    let target = vm.world.add_object(0, 0);
    assert_eq!(vm.run_sync(me, 0, 0x1000, &[], target), Ok(true));
    assert_eq!(temps(&vm, me)[0], target, "temps are shared with the thread");
    let f = vm.run_sync(me, 0, 0x1001, &[], target).unwrap_err();
    assert_eq!(f.error, Error::Vm(1105));
}

#[test]
fn unconfirmed_owners_are_unmodelled() {
    let (mut vm, me) = setup("bhav 0x1000 \"t\" { temp[0] = me.token[0] -> true }", false);
    assert!(matches!(run(&mut vm, me).unwrap_err().error, Error::Unmodelled(_)));
}

#[test]
fn sleep_counts_its_parameter_down() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    args 1
    sleep [00 00]
    temp[0] = param[0]           -> true
}
bhav 0x1001 "no parameter" {
    sleep [00 00]                -> true
}
"#,
        false,
    );
    vm.push(me, 0x1000, &[2], 0).unwrap();
    let param = |vm: &Vm<Stubs>| vm.world.object(me).thread.frames[0].params[0];
    assert_eq!(vm.run_tick(me).unwrap(), Tick::Yielded);
    assert_eq!(param(&vm), 1);
    vm.world.paused = true;
    assert_eq!(vm.run_tick(me).unwrap(), Tick::Yielded);
    assert_eq!(param(&vm), 1, "paused, it doesn't count");
    vm.world.paused = false;
    assert_eq!(vm.run_tick(me).unwrap(), Tick::Yielded);
    assert_eq!(vm.run_tick(me).unwrap(), Tick::Returned(true));
    assert_eq!(temps(&vm, me)[0], 0, "the parameter is left at 0");
    assert_eq!(vm_error(vm.run(me, 0x1001, &[], 0, 1).map(|r| r.unwrap())), 8);
}

#[test]
fn a_notify_wakes_a_sleeper() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "sleeps" {
    args 1
    sleep [00 00]                -> true
}
bhav 0x1001 "wakes" {
    notify_out_of_idle [00]      -> true
}
"#,
        false,
    );
    let sleeper = vm.world.add_object(0, 0);
    vm.push(sleeper, 0x1000, &[100], 0).unwrap();
    assert_eq!(vm.run_tick(sleeper).unwrap(), Tick::Yielded);
    assert_eq!(vm.run(me, 0x1001, &[], sleeper, 1).unwrap(), Some(true));
    assert_eq!(vm.world.object(sleeper).sleep_counter, 0);
    assert_eq!(vm.run_tick(sleeper).unwrap(), Tick::Returned(true));
    assert_eq!(
        vm.world.object(sleeper).sleep_counter,
        -1,
        "the Sleep that reads it clears it"
    );
    assert_eq!(vm_error(vm.run(me, 0x1001, &[], 999, 1).map(|r| r.unwrap())), 21);
}

#[test]
fn objects_have_at_least_8_attributes() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    me.attr[7] = 5
    temp[0] = me.attr[7]
    temp[1] = me.attr[6]         -> true
}
bhav 0x1001 "past" {
    temp[0] = me.attr[8]         -> true
}
"#,
        false,
    );
    assert!(run(&mut vm, me).unwrap());
    assert_eq!(temps(&vm, me)[..2], [5, 0]);
    assert_eq!(vm_error(vm.run(me, 0x1001, &[], 0, 1).map(|r| r.unwrap())), 6);
}

#[test]
fn array_iterators_name_elements() {
    let mut program = Program::new();
    let mut def = Def::new(1, GROUP, None);
    def.arrays = 1;
    let def = program.add_def(def);
    program
        .add_sasm(
            GROUP,
            r#"
bhav 0x1000 "t" {
    temp[0] = me.array[0].index
    me.array[0].index = 1
    me.array[0].data = 7
    temp[0] = 0
    temp[1] = me.array[0][temp[0]]
    temp[2] = me.array[0].data   -> true
}
bhav 0x1001 "unset" {
    me.array[0].index = -1
    temp[0] = me.array[0].data   -> true
}
"#,
        )
        .unwrap();
    let mut world = World::new();
    let me = world.instantiate(&program, def);
    world.object_mut(me).arrays[0] = vec![3, 4];
    let mut vm = Vm::new(program, world, Stubs::new());
    assert!(run(&mut vm, me).unwrap());
    assert_eq!(temps(&vm, me)[..3], [0, 3, 7]);
    assert_eq!(vm.world.object(me).arrays[0], [3, 7]);
    assert_eq!(vm_error(vm.run(me, 0x1001, &[], 0, 1).map(|r| r.unwrap())), 109);
}
