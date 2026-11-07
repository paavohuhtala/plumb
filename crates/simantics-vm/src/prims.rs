//! Primitives the interpreter runs over its data-only world, from their handlers in the UC
//! executable. Operands are read through their decoded fields ([`simantics_asm::prims`]), which
//! describe the bytes the handlers read.

use simantics_asm::owner::{CONST, CONST_TEMP, DataRef, LITERAL, PARAM, STACK_ID, TEMP};
use simantics_asm::prim::{Prim, Value};
use simantics_ir::{Node, Op};

use crate::data::Cx;
use crate::engine::Outcome;
use crate::error::Error;
use crate::world::{Object, ObjectId};

/// Runs `node` if the interpreter implements its primitive: `Some(Ok(None))` when it pushed a
/// frame, `None` when the primitive goes to the engine.
pub(crate) fn run(cx: &mut Cx, node: &Node) -> Option<Result<Option<Outcome>, Error>> {
    let Op::Prim(p) = &node.op else { return None };
    let f = Fields(p);
    Some(match node.opcode {
        0x00 => sleep(cx, f).map(Some),
        0x0F => break_point(cx, f, &node.operands).map(|_| Some(Outcome::True)),
        0x14 => run_functional_tree(cx, f),
        0x19 => alter_budget(cx, f).map(|b| Some(b.into())),
        0x1F => set_to_next(cx, f).map(|b| Some(b.into())),
        0x20 => test_object_type(cx, f).map(|b| Some(b.into())),
        0x31 => notify_out_of_idle(cx).map(|_| Some(Outcome::True)),
        0x76 => array_operation(cx, f).map(|b| Some(b.into())),
        _ => return None,
    })
}

/// A node's decoded operand fields, by name.
#[derive(Clone, Copy)]
struct Fields<'a>(&'a Prim);

impl Fields<'_> {
    fn num(self, name: &str) -> Option<u32> {
        match self.0.value(name) {
            Some(Value::Num(n)) => Some(*n),
            _ => None,
        }
    }

    fn flag(self, name: &str) -> bool {
        matches!(self.0.value(name), Some(Value::Flag(true)))
    }

    fn data(self, name: &str) -> Option<DataRef> {
        self.0.data_ref(name)
    }

    /// A field every node of the primitive has.
    fn data_ref(self, name: &str) -> DataRef {
        self.data(name).unwrap_or_else(|| panic!("`{name}` is always decoded"))
    }
}

/// Sleep (`prim_00_Sleep`, [r3-vm-runtime.md](../../../docs/research/r3-vm-runtime.md#sleep)):
/// counts its tick parameter down in place, one per tick, and exits true once it is 0. A
/// sleep counter of 0, which Notify Stack Object out of Idle sets, zeroes the parameter first.
/// While paused, it yields without counting. The game also skips the countdown for objects a
/// virtual check, not identified, picks; the interpreter counts for every object.
fn sleep(cx: &mut Cx, f: Fields) -> Result<Outcome, Error> {
    let param = f.data_ref("ticks");
    let ticks = cx.read(param)?;
    if cx.world.paused {
        return Ok(if ticks == 0 { Outcome::True } else { Outcome::Yield });
    }
    let me = cx.me;
    let object = cx.world.object_mut(me);
    let mut ticks = ticks.max(0);
    if object.sleep_counter == 0 {
        object.sleep_counter = -1;
        ticks = 0;
    }
    if ticks == 0 {
        cx.write(param, 0)?;
        return Ok(Outcome::True);
    }
    cx.write(param, ticks - 1)?;
    Ok(Outcome::Yield)
}

/// Notify Stack Object out of Idle (`prim_31`): wakes the stack object's Sleep by setting its
/// sleep counter to 0. Waking an Idle for Input goes through the input queue, which the
/// interpreter doesn't model.
fn notify_out_of_idle(cx: &mut Cx) -> Result<(), Error> {
    let stack = cx.stack_object();
    let thread = if stack == cx.me {
        &*cx.thread
    } else {
        match cx.world.objects.get(&stack) {
            Some(o) => &o.thread,
            None => return Err(Error::Vm(21)),
        }
    };
    let Some(frame) = thread.frames.last() else {
        return Err(Error::unmodelled(
            "Notify Stack Object out of Idle on an object without a tree",
        ));
    };
    match frame.tree.nodes.get(frame.node as usize).map(|n| n.opcode) {
        Some(0x00) => cx.world.object_mut(stack).sleep_counter = 0,
        Some(0x11) => {
            return Err(Error::unmodelled(
                "Notify Stack Object out of Idle waking Idle for Input",
            ));
        }
        _ => {}
    }
    Ok(())
}

/// 0x0F: reads `value` and raises 62 when it is non-zero, unless `disabled`. The handler reads
/// the value's owner as a whole word (`w2`), of which the field is the low byte: owner word
/// `0xFFFF` raises 91 even when disabled.
fn break_point(cx: &mut Cx, f: Fields, ops: &[u8; 16]) -> Result<(), Error> {
    let owner = u16::from_le_bytes([ops[2], ops[3]]);
    if owner == 0xFFFF {
        return Err(Error::Vm(91));
    }
    if owner > 0xFF {
        return Err(Error::unmodelled("Break Point with an owner word above 0xFF"));
    }
    let value = cx.read(f.data_ref("value"))?;
    if value != 0 && !f.flag("disabled") {
        return Err(Error::Vm(62));
    }
    Ok(())
}

/// Object data fields Set to Next filters on.
const DISABLED_FIELD: usize = 0x38;
const CATEGORY_FIELD: usize = 0x3B;
const FIELD_6B: usize = 0x6B;
/// Person data field holding the species: 0 for a Sim, then the pets.
const SPECIES_FIELD: usize = 0xBA;

/// 0x1F: moves `into` (the stack object when absent) to the next object of `search` after the
/// one it holds, keeping to objects that pass the filters: `include_disabled`, object data
/// field `data_field` equal to `data_value`, and `include_tree_table_overrides`, which skips
/// the field `0x6B` test. The handler reads the filter byte whatever the node version; the
/// game clears the filters version 0 doesn't have when it loads the node.
///
/// The object searches walk the lot's object list from the current object, starting over
/// when it isn't in the list, and leave the destination alone when nothing is found. The
/// person and GUID searches walk the Sims or the definition's instances, give up when the
/// current object isn't among them, and write 0 when nothing is found. The person search visits
/// Sims in ID order, as the game does. The object search follows the game's object list, whose
/// order isn't IDs' (presumably the order objects joined it); here it is the ID order. Objects
/// the game flags with two state bits of unknown meaning are skipped there; nothing in this
/// world has them.
fn set_to_next(cx: &mut Cx, f: Fields) -> Result<bool, Error> {
    let search = f.num("search").unwrap_or_default();
    let dest = f.data("into").unwrap_or(DataRef::new(STACK_ID, 0));
    if matches!(dest.owner, LITERAL | CONST | CONST_TEMP) {
        return Err(Error::Vm(19));
    }
    match search {
        // Career: not implemented by the handler.
        0x0A => return Ok(false),
        // Whether the stack object exists (0x1A), or is a Sim (0x1E); no destination write.
        0x1A => return Ok(cx.world.objects.contains_key(&cx.stack_object())),
        0x1E => {
            let sim = cx
                .world
                .objects
                .get(&cx.stack_object())
                .is_some_and(|o| o.person.is_some());
            return Ok(sim);
        }
        0x34.. => return Err(Error::Vm(30)),
        _ => {}
    }
    let current = cx.read(dest)?;
    let include_disabled = f.flag("include_disabled");
    let include_overrides = f.flag("include_tree_table_overrides");
    let filter_field = f.num("data_field").filter(|&w| (w as i16) >= 0).map(|w| w as usize);
    let filter_value = f.num("data_value").unwrap_or_default() as i16;
    if filter_field.is_some_and(|f| f >= cx.world.object(cx.me).data.len()) {
        return Err(Error::unmodelled(
            "Set to Next filtering on an object data field past the modelled ones",
        ));
    }
    let accept = |o: &Object| {
        (include_disabled || o.data[DISABLED_FIELD] & 5 == 0)
            && (include_overrides || o.data[FIELD_6B] == 0)
            && filter_field.is_none_or(|f| o.data[f] == filter_value)
    };
    let species = |o: &Object| o.person.as_ref().map(|p| p.data[SPECIES_FIELD]);
    match search {
        0x00 | 0x02 | 0x06 | 0x0C => {
            let category = match search {
                0x06 => Some(cx.read(DataRef::new(PARAM, 0))?),
                0x0C => Some(cx.read(DataRef::new(TEMP, 0))?),
                _ => None,
            };
            let ids: Vec<ObjectId> = cx.world.objects.keys().copied().collect();
            let start = ids.iter().position(|&id| id == current).map_or(0, |i| i + 1);
            let found = ids[start..].iter().copied().find(|id| {
                let o = cx.world.object(*id);
                accept(o)
                    && (search != 0x02 || o.person.is_none())
                    && category.is_none_or(|c| o.data[CATEGORY_FIELD] == c)
            });
            match found {
                Some(id) => cx.write(dest, id).map(|_| true),
                None => Ok(false),
            }
        }
        0x01 | 0x28..=0x2D | 0x04 | 0x12 => {
            let candidates: Vec<ObjectId> = match search {
                0x04 | 0x12 => {
                    let guid = if search == 0x04 {
                        f.num("guid").unwrap_or_default()
                    } else {
                        (cx.thread.temps[1] as u16 as u32) << 16 | cx.thread.temps[0] as u16 as u32
                    };
                    let Some(def) = cx.program.def_by_guid(guid) else {
                        return Ok(false);
                    };
                    cx.world
                        .objects
                        .iter()
                        .filter(|(_, o)| o.def == def)
                        .map(|(&id, _)| id)
                        .collect()
                }
                _ => cx
                    .world
                    .objects
                    .iter()
                    .filter(|(_, o)| o.person.is_some())
                    .map(|(&id, _)| id)
                    .collect(),
            };
            let start = if current == 0 {
                0
            } else {
                candidates
                    .iter()
                    .position(|&id| id == current)
                    .map_or(candidates.len(), |i| i + 1)
            };
            let found = candidates[start..].iter().copied().find(|id| {
                let o = cx.world.object(*id);
                accept(o)
                    && match search {
                        0x01 => species(o) == Some(0),
                        0x29 => species(o) != Some(0),
                        0x2A => matches!(species(o), Some(1 | 2)),
                        0x2B => species(o) == Some(1),
                        0x2C => species(o) == Some(2),
                        0x2D => species(o) == Some(3),
                        _ => true,
                    }
            });
            let id = found.unwrap_or(0);
            cx.write(dest, id)?;
            Ok(id != 0)
        }
        s => Err(Error::unmodelled(format!("Set to Next search {s:#04X}"))),
    }
}

/// 0x20: whether `object` has GUID `guid`.
fn test_object_type(cx: &mut Cx, f: Fields) -> Result<bool, Error> {
    let guid = f.num("guid").unwrap_or_default();
    let id = cx.read(f.data_ref("object"))?;
    // The game replaces this GUID by a value from Me that isn't Me's GUID.
    if guid == 0x4C7C_AB2B {
        return Err(Error::unmodelled("Test Object Type's special GUID 0x4C7CAB2B"));
    }
    // Return GUID in temps: whether any definition has the GUID, which goes to temps 0
    // (low word) and 1 (high word).
    if f.flag("guid_to_temps") {
        if cx.program.def_by_guid(guid).is_none() {
            return Ok(false);
        }
        cx.thread.temps[1] = (guid >> 16) as i16;
        cx.thread.temps[0] = guid as i16;
        return Ok(true);
    }
    if f.flag("neighbor_id") {
        return Err(Error::unmodelled("Test Object Type on a neighbour ID"));
    }
    let Some(obj) = cx.world.objects.get(&id) else {
        return Ok(false);
    };
    // `original_guid` compares the GUID of another definition first, presumably the one the
    // original GUID names (**inferred**); the second definition decides when it differs or is
    // missing.
    let def = cx.program.def(obj.def);
    let first = if f.flag("original_guid") {
        cx.program
            .def_by_guid(def.original_guid)
            .map(|d| cx.program.def(d).guid)
    } else {
        Some(def.guid)
    };
    if first == Some(guid) {
        return Ok(true);
    }
    let master = def.master.map_or(def, |m| cx.program.def(m));
    Ok(master.guid == guid)
}

/// 0x76: an operation `op` on `array` of Me or the stack object, with `value` and `index`.
fn array_operation(cx: &mut Cx, f: Fields) -> Result<bool, Error> {
    let obj = if f.num("of") != Some(0) {
        let id = cx.stack_object();
        if !cx.world.objects.contains_key(&id) {
            return Err(Error::Vm(8));
        }
        id
    } else {
        cx.me
    };
    let array = f.num("array").unwrap_or_default() as i16;
    let count = cx.world.object(obj).arrays.len();
    if array < 0 || array as usize >= count {
        return Err(Error::Vm(108));
    }
    let value_ref = f.data_ref("value");
    // The value is read whatever the operation; the index only by the operations that have one.
    let value = cx.read(value_ref)?;
    let op = f.num("op").unwrap_or_default();
    let index_ref = f.data("index");
    let index = index_ref.map(|r| cx.read(r)).transpose()?;
    let a = &mut cx.world.object_mut(obj).arrays[array as usize];
    let len = a.len();
    let at = |i: i16| (i >= 0 && (i as usize) < len).then_some(i as usize);
    let bad = Error::Vm(109);
    match op {
        0 => a.clear(),
        1 => {
            let n = len as i16;
            cx.write(value_ref, n)?;
        }
        2 => {
            if value < 0 {
                return Err(Error::unmodelled(
                    "Array Operation setting a negative size, which ends the game at -1",
                ));
            }
            a.resize(value as usize, 0);
        }
        3 => a.fill(value),
        4 => a.insert(0, value),
        5 => a.push(value),
        6 => {
            let i = at(index.expect("read")).ok_or(bad)?;
            a.insert(i, value);
        }
        7 if len == 0 => return Err(bad),
        7 => {
            a.remove(0);
        }
        8 if len == 0 => return Err(bad),
        8 => {
            a.pop();
        }
        9 => {
            let i = at(index.expect("read")).ok_or(bad)?;
            a.remove(i);
        }
        // Find the value from the index on, and move the index to it.
        10 => {
            let Some(from) = at(index.expect("read")) else {
                return Ok(false);
            };
            let Some(found) = a[from..].iter().position(|&x| x == value) else {
                return Ok(false);
            };
            cx.write(index_ref.expect("read"), (from + found) as i16)?;
        }
        11 => {
            let i = at(value).ok_or(bad.clone())?;
            let j = at(index.expect("read")).ok_or(bad)?;
            a.swap(i, j);
        }
        12 => a.sort_unstable_by(|x, y| y.cmp(x)),
        13 => a.sort_unstable(),
        _ => return Err(Error::Vm(1)),
    }
    Ok(true)
}

/// 0x19: spends or earns an amount of the household's funds. `amount` times `multiplier` (or
/// temp 2 with `multiplier_in_temp2`, 0 counting as 1), or temp 2 × 10,000 + temp 3
/// (`amount_in_temps`, node version 1); `earn` negates it; `test_only` only tests. Expense
/// `type` above 10 raises 56. A positive amount the funds don't cover takes the false branch;
/// that the engine then subtracts the amount (so positive is spending) is **inferred** from
/// that check.
fn alter_budget(cx: &mut Cx, f: Fields) -> Result<bool, Error> {
    if f.num("type").unwrap_or_default() > 10 {
        return Err(Error::Vm(56));
    }
    let mut amount = if f.flag("amount_in_temps") {
        cx.thread.temps[3] as i32 + cx.thread.temps[2] as i32 * 10_000
    } else {
        let value = cx.read(f.data_ref("amount"))?;
        let mut multiplier = if f.flag("multiplier_in_temp2") {
            cx.thread.temps[2]
        } else {
            f.num("multiplier").unwrap_or_default() as i16
        };
        if multiplier == 0 {
            multiplier = 1;
        }
        multiplier as i32 * value as i32
    };
    if f.flag("earn") {
        amount = -amount;
    }
    if amount >= 0 && cx.world.funds < amount {
        return Ok(false);
    }
    if !f.flag("test_only") {
        cx.world.funds -= amount;
    }
    Ok(true)
}

/// The OBJf entry of each object function, by function number (STR# `0xC9`). Function 24
/// has none, so it takes the false branch.
const FUNCTION_ENTRIES: [Option<u16>; 28] = [
    Some(0x12),
    Some(0x13),
    Some(0x14),
    Some(0x15),
    Some(0x16),
    Some(0x17),
    Some(0x18),
    Some(0x19),
    Some(0x1A),
    Some(0x1B),
    Some(0x0E),
    Some(0x1C),
    Some(0x10),
    Some(0x11),
    Some(0x1D),
    Some(0x1F),
    Some(0x20),
    Some(0x24),
    Some(0x25),
    Some(0x26),
    Some(0x27),
    Some(0x28),
    Some(0x29),
    Some(0x2A),
    None,
    Some(0x2C),
    Some(0x2E),
    Some(0x35),
];

/// 0x14: pushes the stack object's OBJf tree for `function` (its check tree with
/// `check_tree_only`), with the stack object's tree table and the stack object as the callee's,
/// passing the caller's params with `pass_params`, or the temps without it or when the caller
/// has no params.
/// No function or no tree, or one that doesn't exist, takes the false branch; the caller takes
/// the callee's exit when it returns.
fn run_functional_tree(cx: &mut Cx, f: Fields) -> Result<Option<Outcome>, Error> {
    let target = cx.stack_object();
    let Some(obj) = cx.world.objects.get(&target) else {
        return Err(Error::Vm(21));
    };
    let table = obj.def;
    let Some(Some(entry)) = FUNCTION_ENTRIES.get(f.num("function").unwrap_or_default() as usize) else {
        return Ok(Some(Outcome::False));
    };
    // An entry past the OBJf's end has no trees.
    let ep = cx
        .program
        .def(table)
        .functions
        .get(*entry as usize)
        .copied()
        .unwrap_or_default();
    let tree = if f.flag("check_tree_only") { ep.check } else { ep.action };
    if tree == 0 {
        return Ok(Some(Outcome::False));
    }
    let Ok(callee) = cx.program.resolve(table, tree) else {
        return Ok(Some(Outcome::False));
    };
    let argc = callee.args as usize;
    let params = &cx.frame().params;
    // Without params to pass, the callee's params are the thread's temps, as for a call in
    // temps mode.
    let source: &[i16] = if f.flag("pass_params") && !params.is_empty() {
        if argc > params.len() {
            return Err(Error::unmodelled(
                "Run Functional Tree passing more params than the caller has",
            ));
        }
        params
    } else {
        &cx.thread.temps
    };
    if argc > source.len() {
        return Err(Error::unmodelled(
            "Run Functional Tree of a tree with more than 8 parameters",
        ));
    }
    let args = source[..argc].to_vec();
    crate::vm::push_frame(cx, table, tree, args, target)?;
    Ok(None)
}
