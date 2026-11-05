use simantics_ir::Tree;
use simantics_vm::{Def, EntryPoint, Error, Fault, GLOBAL_GROUP, ObjectId, Program, Stubs, Vm, World};

const GROUP: u32 = 0x7F00_1234;
const OTHER_GROUP: u32 = 0x7F00_4321;
const GUID: u32 = 0x1234_5678;
const OTHER_GUID: u32 = 0x0BAD_F00D;

/// Two definitions, each with trees from its source; one object of the first.
fn setup(src: &str, other_src: &str) -> (Vm<Stubs>, ObjectId) {
    let mut program = Program::new();
    let def = program.add_def(Def::new(GUID, GROUP, None));
    program.add_def(Def::new(OTHER_GUID, OTHER_GROUP, None));
    for (group, src) in [(GROUP, src), (OTHER_GROUP, other_src)] {
        for block in simantics_asm::assemble(src).unwrap_or_else(|e| panic!("{e}")) {
            let id = block.instance as u16;
            let group = if id < 0x1000 { GLOBAL_GROUP } else { group };
            program.add_tree(group, id, Tree::from_bhav(&block.bhav));
        }
    }
    let mut world = World::new();
    let me = world.add_object(def, 2);
    (Vm::new(program, world, Stubs::new()), me)
}

fn run(vm: &mut Vm<Stubs>, me: ObjectId, tree: u16, stack: ObjectId) -> Result<bool, Fault> {
    vm.run(me, tree, &[], stack, 1).map(|r| r.expect("returns"))
}

fn code(r: Result<bool, Fault>) -> u16 {
    match r.map_err(|f| f.error) {
        Err(Error::Vm(c)) => c,
        other => panic!("expected a VM error, got {other:?}"),
    }
}

#[test]
fn test_object_type_compares_guids() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "is other" {
    test_object_type(object: stack.id, guid: 0x0BADF00D) -> true else false
}
bhav 0x1001 "is me" {
    test_object_type(object: me.data[11], guid: 0x12345678) -> true else false
}
bhav 0x1002 "guid to temps" {
    test_object_type(object: 0, guid: 0x0BADF00D, guid_to_temps) -> true else false
}
bhav 0x1003 "unknown guid to temps" {
    test_object_type(object: 0, guid: 0x01010101, guid_to_temps) -> true else false
}
"#,
        "",
    );
    let other = vm.world.add_object(1, 0);
    assert_eq!(run(&mut vm, me, 0x1000, other), Ok(true));
    assert_eq!(run(&mut vm, me, 0x1000, me), Ok(false));
    assert_eq!(run(&mut vm, me, 0x1000, 0), Ok(false), "no object is no match");
    assert_eq!(run(&mut vm, me, 0x1001, 0), Ok(true));
    assert_eq!(run(&mut vm, me, 0x1002, 0), Ok(true));
    assert_eq!(vm.world.object(me).thread.temps[..2], [0xF00Du16 as i16, 0x0BAD]);
    assert_eq!(run(&mut vm, me, 0x1003, 0), Ok(false));
}

#[test]
fn array_operations() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    array_op(op: push, array: 1, of: me, value: 5)
    array_op(op: push, array: 1, of: me, value: 7)
    array_op(op: unshift, array: 1, of: me, value: 3)
    array_op(op: insert, array: 1, of: me, value: 4, index: 1)
    array_op(op: get_size, array: 1, of: me, value: temp[0])
    temp[1] = 1
    array_op(op: set_to_next, array: 1, of: me, value: 7, index: temp[1]) else false
    array_op(op: swap, array: 1, of: me, value: 0, index: 3)
    array_op(op: sort_descending, array: 1, of: me)
    array_op(op: shift, array: 1, of: me, value: 0)
    array_op(op: pop, array: 1, of: me, value: 0)
    array_op(op: set_to_next, array: 1, of: me, value: 9, index: 0) -> false else true
}
bhav 0x1001 "bad array" {
    array_op(op: clear, array: 2, of: me)   -> true
}
bhav 0x1002 "bad index" {
    array_op(op: remove, array: 0, of: me, value: 0, index: 0) -> true
}
bhav 0x1003 "stack object's" {
    array_op(op: push, array: 0, of: stack_object, value: 1) -> true
}
"#,
        "",
    );
    vm.world.object_mut(me).arrays = vec![Vec::new(), Vec::new()];
    assert_eq!(run(&mut vm, me, 0x1000, 0), Ok(true));
    let t = vm.world.object(me).thread.temps;
    assert_eq!(t[0], 4, "size after pushes");
    assert_eq!(t[1], 3, "index of 7 from 1 on");
    // [3,4,5,7] → swap 0,3 → [7,4,5,3] → sorted [7,5,4,3] → shift, pop → [5,4]
    assert_eq!(vm.world.object(me).arrays[1], [5, 4]);
    assert_eq!(code(run(&mut vm, me, 0x1001, 0)), 108);
    assert_eq!(code(run(&mut vm, me, 0x1002, 0)), 109);
    assert_eq!(code(run(&mut vm, me, 0x1003, 0)), 8, "no stack object");
}

/// Alter Budget with raw operands: amount owner selector b0, value w2, flags b4, type b6,
/// multiplier w7.
fn budget(amount: i16, flags: u8, multiplier: i16, ty: u8) -> String {
    let [a0, a1] = amount.to_le_bytes();
    let [m0, m1] = multiplier.to_le_bytes();
    format!(
        "alter_budget [00 00 {a0:02X} {a1:02X} {flags:02X} 00 {ty:02X} {m0:02X} {m1:02X} 00 00 00 00 00 00 00] -> true else false"
    )
}

#[test]
fn alter_budget_spends_and_earns() {
    let src = format!(
        "bhav 0x1000 \"spend\" {{ {} }}\nbhav 0x1001 \"earn\" {{ {} }}\nbhav 0x1002 \"test\" {{ {} }}\nbhav 0x1003 \"bad type\" {{ {} }}",
        budget(100, 0, 3, 0),
        budget(50, 0x02, 0, 0),
        budget(1000, 0x01, 0, 0),
        budget(1, 0, 0, 11),
    );
    let (mut vm, me) = setup(&src, "");
    vm.world.funds = 250;
    assert_eq!(run(&mut vm, me, 0x1000, 0), Ok(false), "300 isn't covered");
    assert_eq!(vm.world.funds, 250);
    assert_eq!(run(&mut vm, me, 0x1001, 0), Ok(true));
    assert_eq!(vm.world.funds, 300);
    assert_eq!(run(&mut vm, me, 0x1000, 0), Ok(true));
    assert_eq!(vm.world.funds, 0);
    assert_eq!(run(&mut vm, me, 0x1002, 0), Ok(false), "test only, not covered");
    vm.world.funds = 1000;
    assert_eq!(run(&mut vm, me, 0x1002, 0), Ok(true));
    assert_eq!(vm.world.funds, 1000, "test only changes nothing");
    assert_eq!(code(run(&mut vm, me, 0x1003, 0)), 56);
}

#[test]
fn run_functional_tree_runs_the_stack_objects_tree() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "t" {
    args 1
    temp[0] = 0
    run_functional_tree(function: prepare_food, pass_params) else false
    temp[2] = stack.id
    run_functional_tree(function: cook_food) -> false else true
}
"#,
        r#"
bhav 0x1000 "prepare food" {
    args 1
    temp[0] = param[0]
    temp[1] = me.data[11]
    stack.attr[0] = 1            -> true
}
"#,
    );
    // prepare_food is OBJf entry 0x12.
    let functions = &mut vm.program.def_mut(1).functions;
    functions.resize(0x13, EntryPoint::default());
    functions[0x12].action = 0x1000;
    let food = vm.world.add_object(1, 1);
    assert_eq!(vm.run(me, 0x1000, &[42], food, 1), Ok(Some(true)));
    let t = vm.world.object(me).thread.temps;
    assert_eq!(t[0], 42, "passed the caller's params");
    assert_eq!(t[1], me, "Me is still the running object");
    assert_eq!(t[2], food, "the caller's stack object is unchanged");
    assert_eq!(
        vm.world.object(food).attrs[0],
        1,
        "the callee's stack object is the target"
    );
    assert_eq!(code(run(&mut vm, me, 0x1000, 0)), 21, "no stack object");
}

#[test]
fn set_to_next_walks_the_objects() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "count non-persons" {
    temp[0] = 0
    stack.id = 0
n2:
    set_to_next(search: non_person) else done
    temp[0] += 1                 -> n2
done:
    temp[1] = stack.id           -> true
}
bhav 0x1001 "category in temp 0" {
    temp[0] = 3
    set_to_next(search: category_in_temp0) -> true else false
}
bhav 0x1002 "filter" {
    set_to_next.v1(search: object, data_field: 5, data_value: 9) -> true else false
}
bhav 0x1003 "into a local" {
    locals 1
    set_to_next(search: object, into: local[0])
    temp[0] = local[0]           -> true
}
bhav 0x1004 "career" {
    set_to_next(search: career)  -> true else false
}
"#,
        "",
    );
    let a = vm.world.add_object(1, 0);
    let disabled = vm.world.add_object(1, 0);
    vm.world.object_mut(disabled).data[0x38] = 1;
    let sim = vm.world.add_person(1, 0);
    let b = vm.world.add_object(1, 0);
    vm.world.object_mut(b).data[0x3B] = 3;
    vm.world.object_mut(b).data[5] = 9;
    // me, a and b; the disabled object and the Sim are skipped. The stack object is left
    // alone when nothing is found.
    assert_eq!(run(&mut vm, me, 0x1000, 0), Ok(true));
    assert_eq!(vm.world.object(me).thread.temps[..2], [3, b]);
    assert_eq!(run(&mut vm, me, 0x1001, 0), Ok(true));
    assert_eq!(run(&mut vm, me, 0x1001, b), Ok(false), "nothing after b");
    // An ID that isn't on the lot starts the walk over.
    assert_eq!(run(&mut vm, me, 0x1001, 77), Ok(true));
    assert_eq!(run(&mut vm, me, 0x1002, 0), Ok(true));
    assert_eq!(run(&mut vm, me, 0x1003, a), Ok(true));
    assert_eq!(
        vm.world.object(me).thread.temps[0],
        me,
        "local 0 starts at 0: the first object"
    );
    assert_eq!(run(&mut vm, me, 0x1004, 0), Ok(false));
    let _ = sim;
}

#[test]
fn set_to_next_persons_and_types_write_zero_when_done() {
    let (mut vm, me) = setup(
        r#"
bhav 0x1000 "next sim" {
    set_to_next(search: person, into: temp[0]) -> true else false
}
bhav 0x1001 "next cat" {
    set_to_next(search: cat, into: temp[0]) -> true else false
}
bhav 0x1002 "next of type" {
    set_to_next(search: object_of_type, guid: 0x0BADF00D, into: temp[0]) -> true else false
}
bhav 0x1003 "unknown type" {
    set_to_next(search: object_of_type, guid: 0x01010101, into: temp[0]) -> true else false
}
bhav 0x1004 "verify" {
    set_to_next(search: verify_stack_object) -> true else false
}
bhav 0x1005 "verify sim" {
    set_to_next(search: verify_sim) -> true else false
}
"#,
        "",
    );
    let sim = vm.world.add_person(1, 0);
    let cat = vm.world.add_person(1, 0);
    vm.world.object_mut(cat).person.as_mut().unwrap().data[0xBA] = 3;
    let temp0 = |vm: &Vm<Stubs>| vm.world.object(me).thread.temps[0];
    assert_eq!(run(&mut vm, me, 0x1000, 0), Ok(true));
    assert_eq!(temp0(&vm), sim);
    assert_eq!(run(&mut vm, me, 0x1000, 0), Ok(false), "no Sim after the first");
    assert_eq!(temp0(&vm), 0);
    assert_eq!(run(&mut vm, me, 0x1001, 0), Ok(true));
    assert_eq!(temp0(&vm), cat);
    // Objects of the GUID: sim and cat (definition 1), not me. The search starts after the
    // object in temp 0.
    vm.world.object_mut(me).thread.temps[0] = 0;
    assert_eq!(run(&mut vm, me, 0x1002, 0), Ok(true));
    assert_eq!(temp0(&vm), sim);
    assert_eq!(run(&mut vm, me, 0x1002, 0), Ok(true));
    assert_eq!(temp0(&vm), cat);
    assert_eq!(run(&mut vm, me, 0x1002, 0), Ok(false));
    assert_eq!(temp0(&vm), 0);
    vm.world.object_mut(me).thread.temps[0] = 5;
    assert_eq!(run(&mut vm, me, 0x1003, 0), Ok(false));
    assert_eq!(temp0(&vm), 5, "an unknown GUID leaves the destination alone");
    assert_eq!(run(&mut vm, me, 0x1004, sim), Ok(true));
    assert_eq!(run(&mut vm, me, 0x1004, 99), Ok(false));
    assert_eq!(run(&mut vm, me, 0x1005, sim), Ok(true));
    assert_eq!(run(&mut vm, me, 0x1005, me), Ok(false), "not a Sim");
}
