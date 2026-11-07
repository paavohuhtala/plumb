//! The primitive semantics table: what one node does to the machine, for the decompiler's
//! data flow, the compiler's clobber sets, the interpreter's dispatch and effect inference
//! (`docs/sima-design.md`, "Shared infrastructure").
//!
//! [`effects`] describes a node: the slots it reads and writes, explicit and implicit (temps,
//! params, locals, the stack object), the world data it touches, what its false exit means,
//! whether it can yield, which subsystem it needs and whether it pushes a frame. Facts come
//! from `docs/research/primitives.md` and `r3-vm-runtime.md`; where the catalogue only
//! infers a fact, the code says so.

use simantics_asm::operands::{CallArgs, Expr, ExprOp};
use simantics_asm::owner::{CONST, CONST_TEMP, DataRef, LITERAL, LOCAL, PARAM, STACK_ID, TEMP};
use simantics_asm::prim::{Kind, Prim, Value};

use crate::generic;
use crate::ir::{Node, Op};

/// Storage a tree's data flow tracks: the thread's temps and the frame's params, locals and
/// stack object. Everything else a data owner names is world data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Slot {
    /// An index of 8 or more raises error 2 when the node runs.
    Temp(u16),
    Param(u16),
    Local(u16),
    StackObject,
    /// A temp, param or local the node picks at run time (`temp[temp[i]]`, Lua).
    AnyTemp,
    AnyParam,
    AnyLocal,
}

/// When a write happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Write {
    /// Whichever exit the node takes.
    Always,
    /// Only when the node takes its true exit, like a search's result.
    OnTrue,
    /// On some paths only, or not known to happen.
    May,
}

/// What taking the false exit means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FalseExit {
    /// The node never takes it: failures raise a VM error instead, so the false edge is dead.
    Never,
    /// Something didn't work: a route, a creation, a push.
    Failure,
    /// An answer: a comparison, "none found", a dialog button.
    Result,
    /// The node never takes its true exit.
    Always,
    /// The callee's false exit.
    Callee,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum World {
    /// Only the frame, the temps, literals and constants.
    Pure,
    /// Object, Sim and global state a mock world holds as plain data.
    Data,
    /// A subsystem the interpreter stubs.
    Engine(Engine),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Engine {
    Scheduler,
    Autonomy,
    Queue,
    Search,
    Rng,
    Geometry,
    Placement,
    Routing,
    Animation,
    Slots,
    Lifecycle,
    Audio,
    Render,
    Effects,
    Camera,
    Ui,
    Timers,
    Messages,
    Cheat,
    Lua,
    /// One of Generic Sims Call's numbered calls.
    Generic(u8),
}

/// The frame a node pushes, and with which tree table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Push {
    None,
    /// A call: the tree with this ID through the caller's tree table.
    Tree(u16),
    /// Run Functional Tree: the stack object's tree for an object function, with its table.
    Function,
    /// Run Tree by Name in a push mode: a tree found by name, with the table it was found in.
    Named,
    /// Run Tree by Name in a run mode: the found tree runs to completion at once, never
    /// yields, and the node branches on its result.
    NamedSync,
    /// Gosub Action 0: the tree the last Find Best Action chose.
    FoundAction,
    /// Idle for Input: the next queued interaction's action tree.
    Interaction,
    /// Routing: its failure trees, run as calls.
    RouteFailure,
    /// Lua: the script can run trees synchronously.
    Script,
}

impl Push {
    /// Whether a node that pushes this can suspend the thread, where that is known: `own`, the
    /// node's own effect, when it pushes nothing; for a call, whether the tree can, where `tree`
    /// knows. A run mode of Run Tree by Name and a Lua script finish at once. Other pushes
    /// find their tree at run time, so they yield if the node itself does and are unknown
    /// otherwise.
    pub fn yields(self, own: bool, tree: impl FnOnce(u16) -> Option<bool>) -> Option<bool> {
        match self {
            Self::None => Some(own),
            Self::Tree(id) => tree(id),
            Self::NamedSync | Self::Script => Some(false),
            _ => own.then_some(true),
        }
    }

    /// The callee isn't known from the node and the program context alone.
    pub fn is_dynamic(self) -> bool {
        !matches!(self, Self::None | Self::Tree(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effects {
    pub reads: Vec<Slot>,
    pub writes: Vec<(Slot, Write)>,
    /// Data-owner references to world data, read or written.
    pub world_reads: Vec<DataRef>,
    pub world_writes: Vec<(DataRef, Write)>,
    pub false_exit: FalseExit,
    /// Whether the node itself can suspend the thread. A pushed frame yields iff its tree does.
    pub yields: bool,
    pub push: Push,
    pub world: World,
    /// A VM error the node raises whenever it runs.
    pub error: Option<u16>,
}

impl Effects {
    fn new() -> Self {
        Self {
            reads: Vec::new(),
            writes: Vec::new(),
            world_reads: Vec::new(),
            world_writes: Vec::new(),
            false_exit: FalseExit::Never,
            yields: false,
            push: Push::None,
            world: World::Pure,
            error: None,
        }
    }

    pub fn reads(&self, slot: Slot) -> bool {
        self.reads.contains(&slot)
    }

    pub fn write_of(&self, slot: Slot) -> Option<Write> {
        self.writes.iter().find(|(s, _)| *s == slot).map(|&(_, w)| w)
    }

    fn read_slot(&mut self, slot: Slot) {
        if !self.reads.contains(&slot) {
            self.reads.push(slot);
        }
    }

    fn read_temps(&mut self, temps: &[u16]) {
        for &t in temps {
            self.read_slot(Slot::Temp(t));
        }
    }

    fn write_slot(&mut self, slot: Slot, write: Write) {
        match self.writes.iter_mut().find(|(s, _)| *s == slot) {
            Some((_, w)) => *w = stronger(*w, write),
            None => self.writes.push((slot, write)),
        }
    }

    /// The slots an owner reads to find its value.
    fn address(&mut self, r: DataRef) {
        match r.owner {
            0x0B | 0x11 | 0x1E | 0x1F | 0x30 | 0x31 => self.read_slot(Slot::Temp(r.value)),
            CONST_TEMP => self.read_slot(Slot::Temp(r.value & 7)),
            0x17 | 0x2D | 0x2E => self.read_slot(Slot::Temp(0)),
            0x21 => self.read_temps(&[0, 1]),
            0x16 | 0x32 => self.read_slot(Slot::Param(r.value)),
            _ => {}
        }
        if STACK_OWNERS.contains(&r.owner) {
            self.read_slot(Slot::StackObject);
        }
    }

    fn read(&mut self, r: DataRef) {
        self.address(r);
        match r.owner {
            LITERAL | CONST | CONST_TEMP => {}
            TEMP => self.read_slot(Slot::Temp(r.value)),
            PARAM => self.read_slot(Slot::Param(r.value)),
            LOCAL => self.read_slot(Slot::Local(r.value)),
            STACK_ID => self.read_slot(Slot::StackObject),
            0x0B => self.read_slot(Slot::AnyTemp),
            _ => {
                // PJSE shows Stack Object's object data 0x0B as the stack object ID.
                if r.owner == 0x04 && r.value == 0x0B {
                    self.read_slot(Slot::StackObject);
                }
                self.world_reads.push(r);
            }
        }
    }

    fn write(&mut self, r: DataRef, write: Write) {
        self.address(r);
        match r.owner {
            LITERAL | CONST | CONST_TEMP => {}
            TEMP => self.write_slot(Slot::Temp(r.value), write),
            PARAM => self.write_slot(Slot::Param(r.value), write),
            LOCAL => self.write_slot(Slot::Local(r.value), write),
            STACK_ID => self.write_slot(Slot::StackObject, write),
            0x0B => self.write_slot(Slot::AnyTemp, Write::May),
            // Writing object data 0x0B, the ID, stores the field and doesn't move the stack
            // object.
            _ => self.world_writes.push((r, write)),
        }
    }

    fn access(&mut self, r: DataRef, access: Access) {
        match access {
            Access::Read => self.read(r),
            Access::Write(w) => self.write(r, w),
            Access::Update(w) => {
                self.read(r);
                self.write(r, w);
            }
        }
    }

    /// Reads and possibly writes every temp, param and local, as Lua and unknown calls can.
    fn opaque(&mut self) {
        for slot in [Slot::AnyTemp, Slot::AnyParam, Slot::AnyLocal] {
            self.read_slot(slot);
            self.write_slot(slot, Write::May);
        }
    }
}

fn stronger(a: Write, b: Write) -> Write {
    match (a, b) {
        (Write::Always, _) | (_, Write::Always) => Write::Always,
        (Write::OnTrue, _) | (_, Write::OnTrue) => Write::OnTrue,
        _ => Write::May,
    }
}

/// Owners whose value belongs to the stack object (or, for neighbour owners, to the neighbour
/// it names), so reading them reads the stack object.
const STACK_OWNERS: &[u8] = &[
    0x01, 0x04, 0x05, 0x0D, 0x0F, 0x10, 0x11, 0x13, 0x15, 0x16, 0x18, 0x1F, 0x20, 0x23, 0x25, 0x26, 0x28, 0x2A, 0x2C,
    0x2E, 0x31, 0x32, 0x33,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Write(Write),
    /// Read, then written.
    Update(Write),
}

/// What a node does. `callee_args` is the called tree's argument count, for calls whose
/// arguments are the caller's temps or params; without it every temp or param counts as read.
pub fn effects(node: &Node, callee_args: Option<u8>) -> Effects {
    let mut e = Effects::new();
    match &node.op {
        Op::Expr(x) => expression(&mut e, *x),
        Op::Call { tree, args } => call(&mut e, *tree, args, callee_args),
        Op::Prim(p) => primitive(&mut e, p, &node.operands),
        // Tutorial is accepted and does nothing; every other opcode without a handler raises
        // 5 "Primitive not supported for this type of object."
        Op::Other(0x0A) => {}
        Op::Other(_) => e.error = Some(5),
    }
    if e.world == World::Pure && !(e.world_reads.is_empty() && e.world_writes.is_empty()) {
        e.world = World::Data;
    }
    e
}

/// The next word after a reference, for Assign 32bit Value.
fn next_word(r: DataRef) -> DataRef {
    DataRef::new(r.owner, r.value.wrapping_add(1))
}

fn expression(e: &mut Effects, x: Expr) {
    let always = Write::Always;
    match x.op {
        // Comparisons, Flag Set?
        op if op.compares() => {
            e.read(x.lhs);
            e.read(x.rhs);
            e.false_exit = FalseExit::Result;
        }
        // ++ and <, -- and >
        ExprOp::IncLt | ExprOp::DecGt => {
            e.read(x.rhs);
            e.access(x.lhs, Access::Update(always));
            e.false_exit = FalseExit::Result;
        }
        // :=, abs
        ExprOp::Assign | ExprOp::Abs => {
            e.read(x.rhs);
            e.write(x.lhs, always);
        }
        ExprOp::Wide => {
            e.read(x.rhs);
            e.read(next_word(x.rhs));
            e.write(x.lhs, always);
            e.write(next_word(x.lhs), always);
        }
        ExprOp::Add
        | ExprOp::Sub
        | ExprOp::Mul
        | ExprOp::Div
        | ExprOp::SetFlag
        | ExprOp::ClearFlag
        | ExprOp::Mod
        | ExprOp::And
        | ExprOp::Or
        | ExprOp::Xor => {
            e.read(x.rhs);
            e.access(x.lhs, Access::Update(always));
        }
        // 1 "Bad operator."
        _ => e.error = Some(1),
    }
    let assigns = !x.op.compares();
    if assigns && matches!(x.lhs.owner, LITERAL | CONST | CONST_TEMP) && e.error.is_none() {
        // 19: the left side isn't writable.
        e.error = Some(19);
    }
}

fn call(e: &mut Effects, tree: u16, args: &CallArgs, callee_args: Option<u8>) {
    e.false_exit = FalseExit::Callee;
    e.push = Push::Tree(tree);
    if tree > 0x2710 {
        // 17 "Bad gosub tree number."
        e.error = Some(17);
    }
    let passed = callee_args.map(|n| n.min(8) as u16);
    match args {
        CallArgs::Temps => match passed {
            Some(n) => (0..n).for_each(|t| e.read_slot(Slot::Temp(t))),
            None => e.read_slot(Slot::AnyTemp),
        },
        // Only params the caller has are copied; reading past them reads nothing.
        CallArgs::Params => match passed {
            Some(n) => (0..n).for_each(|p| e.read_slot(Slot::Param(p))),
            None => e.read_slot(Slot::AnyParam),
        },
        CallArgs::Values(refs) => refs.iter().for_each(|r| e.read(*r)),
        CallArgs::Literals(_) => {}
    }
}

/// A Manage Inventory operation: counted tokens and singular tokens number theirs separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InventoryOp {
    Counted(u32),
    Singular(u32),
    Unknown,
}

fn inventory_op(p: &Prim) -> InventoryOp {
    match (p.value("counted_op"), p.value("op")) {
        (Some(Value::Num(n)), _) => InventoryOp::Counted(*n),
        (_, Some(Value::Num(n))) => InventoryOp::Singular(*n),
        _ => InventoryOp::Unknown,
    }
}

/// How Set to Next writes its destination, by search type: the person searches write 0 when
/// they find nothing, and the GUID searches too unless no definition has the GUID; "verify
/// stack object", "verify Sim", "verify neighbour" and career (`0x0A`) write nothing.
fn set_to_next_write(search: Option<u32>) -> Option<Write> {
    match search {
        Some(0x0A | 0x1A | 0x1D | 0x1E) => None,
        Some(0x01 | 0x28..=0x2D) => Some(Write::Always),
        Some(0x04 | 0x12) => Some(Write::May),
        _ => Some(Write::OnTrue),
    }
}

/// How a primitive's data-owner field is accessed; most are read.
fn field_access(p: &Prim, name: &str) -> Access {
    use InventoryOp::{Counted, Singular};
    use Write::{Always, OnTrue};
    let num = |n: &str| match p.value(n) {
        Some(Value::Num(v)) => Some(*v),
        _ => None,
    };
    let flag = |n: &str| matches!(p.value(n), Some(Value::Flag(true)));
    match (p.opcode, name) {
        // The tick count counts down in place, one per tick, and is 0 when the node ends:
        // confirmed in game for Sleep, RE for Idle for Input.
        (0x00 | 0x11, "ticks") => Access::Update(Always),
        (0x08 | 0x0B | 0x0C, "into") => Access::Write(Always),
        (0x0D, "id_into") => Access::Write(OnTrue),
        // The search starts from the destination's value.
        (0x1F, "into") => match set_to_next_write(num("search")) {
            Some(w) => Access::Update(w),
            None => Access::Read,
        },
        // `write` sets the relationship from the value; otherwise the value is the result.
        (0x1A, "value") if !flag("write") => Access::Write(OnTrue),
        (0x76, "value") if num("op") == Some(0x01) => Access::Write(Always),
        (0x76, "index") if num("op") == Some(0x0A) => Access::Update(OnTrue),
        (0x33, "index") => match inventory_op(p) {
            Counted(0x06) => Access::Write(OnTrue),
            Counted(0x09) | Singular(0x03 | 0x0C) => Access::Update(OnTrue),
            _ => Access::Read,
        },
        (0x33, "guid_into") => Access::Write(OnTrue),
        (0x33, "count") => match inventory_op(p) {
            Counted(0x06 | 0x0A) | Singular(0x0A | 0x0D) => Access::Write(OnTrue),
            _ => Access::Read,
        },
        (0x33, "value") => match inventory_op(p) {
            Singular(0x05 | 0x07 | 0x0F) => Access::Write(OnTrue),
            _ => Access::Read,
        },
        _ => Access::Read,
    }
}

fn primitive(e: &mut Effects, p: &Prim, ops: &[u8; 16]) {
    for (field, value) in p.fields.iter().zip(&p.values) {
        let Some(value) = value else { continue };
        if field.ignored {
            continue;
        }
        match (field.kind, value) {
            (Kind::Owner(..) | Kind::Choice(..) | Kind::Mode(..), Value::Ref(r)) => {
                e.access(*r, field_access(p, field.name));
            }
            (Kind::Fixed(owner, _), Value::Num(n)) => {
                e.access(DataRef::new(owner, *n as u16), field_access(p, field.name));
            }
            (Kind::Args(_), Value::Refs(refs)) => refs.iter().for_each(|r| e.read(*r)),
            _ => {}
        }
    }
    implicit(e, p, ops);
    classify(e, p, ops);
}

/// Temps, params, locals and the stack object a primitive uses without a data-owner field.
fn implicit(e: &mut Effects, p: &Prim, ops: &[u8; 16]) {
    use Write::{Always, May, OnTrue};
    let num = |n: &str| match p.value(n) {
        Some(Value::Num(v)) => Some(*v),
        _ => None,
    };
    let flag = |n: &str| matches!(p.value(n), Some(Value::Flag(true)));
    let stack = Slot::StackObject;
    let mut temps: Vec<(&str, &[u16])> = Vec::new();
    match p.opcode {
        0x01 => generic_call(e, num("call").unwrap_or(0) as u8),
        0x03 => temps.extend([("room_in_temp0", &[0][..]), ("location_from_temp1", &[1])]),
        0x0B | 0x0C | 0x0D | 0x1B | 0x25 | 0x2D | 0x2E | 0x31 => e.read_slot(stack),
        0x0E => {
            temps.extend([("room_in_temp0", &[0][..]), ("exclude_array_in_temps", &[0, 1])]);
            e.write_slot(stack, OnTrue);
        }
        0x10 if p.value("start_at").is_some() => e.read_slot(stack),
        0x12 if num("object") != Some(0) => e.read_slot(stack),
        0x13 => {
            temps.extend([("guid_in_temps", &[0, 1][..]), ("thumbnail_in_temps", &[2, 3])]);
            if p.value("parent1").is_some() {
                // The child count.
                e.read_slot(Slot::Temp(0));
            }
        }
        0x14 => {
            e.read_slot(stack);
            // Without `pass_params`, or from a caller without params, the callee's arguments are
            // the temps.
            if flag("pass_params") {
                e.read_slot(Slot::AnyParam);
            }
            e.read_slot(Slot::AnyTemp);
        }
        0x17 | 0x79 if flag("from_stack_object") => e.read_slot(stack),
        0x19 => temps.extend([("amount_in_temps", &[2, 3][..]), ("multiplier_in_temp2", &[2])]),
        // Version 0 picks the pair from Me and the stack object.
        0x1A if p.value("pair").is_some() => e.read_slot(stack),
        0x1C => {
            // Modes 0–2 need a stack object (error 21 without one); mode 3 finds the
            // definition by the GUID in temps 0 and 1.
            match num("how") {
                Some(0..=2) => e.read_slot(stack),
                Some(3) => e.read_temps(&[0, 1]),
                _ => {}
            }
            if flag("pass_params") {
                e.read_slot(Slot::AnyParam);
            } else if p.value("args").is_none() {
                // Presumably the temps, as for calls and Run Functional Tree.
                e.read_slot(Slot::AnyTemp);
            }
        }
        0x1E => e.read_slot(stack),
        0x1F => {
            // The search continues from the current stack object.
            e.read_slot(stack);
            if p.value("into").is_none()
                && let Some(w) = set_to_next_write(num("search"))
            {
                e.write_slot(stack, w);
            }
            match num("search") {
                Some(0x06) => e.read_slot(Slot::Param(0)),
                Some(0x0C | 0x11 | 0x16 | 0x17 | 0x19 | 0x1C | 0x1F | 0x25 | 0x27) => e.read_slot(Slot::Temp(0)),
                Some(0x12 | 0x23 | 0x24) => e.read_temps(&[0, 1]),
                // Object definitions by category and sub-category in temps 0 and 1 (negative
                // for any); the found definition's GUID goes to temps 2 and 3.
                Some(0x26) => {
                    e.read_temps(&[0, 1]);
                    e.write_slot(Slot::Temp(2), OnTrue);
                    e.write_slot(Slot::Temp(3), OnTrue);
                }
                _ => {}
            }
        }
        // True, with the GUID in temps 0 and 1, if some definition has it; nothing is tested.
        0x20 if flag("guid_to_temps") => {
            e.write_slot(Slot::Temp(0), OnTrue);
            e.write_slot(Slot::Temp(1), OnTrue);
        }
        0x21 => {
            if num("whose") == Some(1) {
                e.read_slot(stack);
            }
            (0..5).for_each(|t| e.write_slot(Slot::Temp(t), Always));
        }
        0x23 => {
            temps.push(("timeout_in_temp0", &[0]));
            if flag("stack_object_visible") {
                e.read_slot(stack);
            }
        }
        0x24 => {
            // String indices taken from temps name the temp in the index's place (inferred).
            // Maxis sets `message_from_temp` with message 255 too, so only 0–7 count.
            for (from, index) in [
                ("message_from_temp", "message"),
                ("button1_from_temp", "button1"),
                ("button2_from_temp", "button2"),
                ("title_from_temp", "title"),
                ("button3_from_temp", "button3"),
            ] {
                if let (true, Some(t @ 0..8)) = (flag(from), num(index)) {
                    e.read_slot(Slot::Temp(t as u16));
                }
            }
            if let Some(t) = num("result_temp") {
                e.write_slot(Slot::Temp(t as u16), May);
            }
        }
        0x2A => {
            temps.extend([
                ("guid_in_temps", &[0, 1][..]),
                ("pass_temp0", &[0]),
                ("copy_materials_from_temp5", &[5]),
            ]);
            if flag("neighbor_in_stack_object") || matches!(num("place"), Some(3 | 4)) || num("how") == Some(2) {
                e.read_slot(stack);
            }
            if num("place") == Some(7) {
                e.read_slot(Slot::Param(0));
            }
            // The new object.
            e.write_slot(stack, OnTrue);
        }
        0x30 if num("object") != Some(0) => e.read_slot(stack),
        0x32 => temps.extend([
            ("string_in_temp0", &[0][..]),
            ("icon_in_temp1", &[1]),
            ("guid_in_temps", &[2, 3]),
            ("name_param_in_temp4", &[4]),
            ("name_param_in_temp5", &[5]),
        ]),
        0x33 => {
            if matches!(p.value("guid"), Some(Value::Num(0))) {
                // GUID 0 is the stack object's.
                e.read_slot(stack);
            }
            if inventory_op(p) == InventoryOp::Singular(0x11) {
                // Creating an object from a token may move the stack object to it.
                e.write_slot(stack, May);
            }
        }
        0x69 | 0x6B => temps.extend([
            ("speed_in_temp2", &[2][..]),
            ("start_tag_in_temp0", &[0]),
            ("loop_count_in_temp1", &[1]),
            ("flip_in_temp3", &[3]),
            ("rotation_in_temp4", &[4]),
            ("age_sim_in_temp5", &[5]),
            ("ik_object_in_temp6", &[6]),
        ]),
        0x6A => temps.extend([
            ("speed_in_temp2", &[2][..]),
            ("start_tag_in_temp0", &[0]),
            ("flip_in_temp3", &[3]),
            ("rotation_in_temp4", &[4]),
        ]),
        0x6C => temps.extend([("flip_in_temp3", &[3][..]), ("age_sim_in_temp5", &[5])]),
        0x6D => {
            temps.extend([
                ("material_in_temp0", &[0][..]),
                ("mesh_in_temp1", &[1]),
                ("portrait_from_temps", &[0, 1, 2]),
                ("painting_from_temps", &[4, 5]),
                ("composite_from_temps", &[0, 1, 2, 3]),
            ]);
            if flag("screenshot_result_in_temp2") {
                e.write_slot(Slot::Temp(2), Always);
            }
            // Screenshot, portrait and composite modes leave the new picture's ID in temps 4
            // and 5; the screenshot modes yield first.
            if ops[13] & (0x02 | 0x04 | 0x10 | 0x20) != 0 {
                e.write_slot(Slot::Temp(4), May);
                e.write_slot(Slot::Temp(5), May);
            }
        }
        0x6E => temps.extend([
            ("speed_in_temp1", &[1][..]),
            ("duration_in_temp0", &[0]),
            ("away_speed_in_temp1", &[1]),
            ("away_speed_in_temp2", &[2]),
        ]),
        0x6F => temps.extend([("fade_in_temp1", &[1][..]), ("intensity_in_temp0", &[0])]),
        0x70 => temps.extend([
            ("effect_id_in_temp1", &[1][..]),
            ("effect_in_temp0", &[0]),
            ("want_icon", &[4, 5]),
            ("icon_guid_in_temps", &[4, 5]),
            ("model_in_temp6", &[6]),
            ("icon_in_temp6", &[6]),
        ]),
        0x71 => temps.push(("slot_in_temp0", &[0])),
        0x74 => temps.extend([("slot_in_temp0", &[0][..]), ("handedness_in_temp3", &[3])]),
        0x76 if num("of") != Some(0) => e.read_slot(stack),
        0x78 => e.write_slot(Slot::Temp(0), Always),
        0x7A => {
            temps.push(("ticks_in_temp1", &[1]));
            // Starting a timer leaves its ID in temp 0.
            if num("op") == Some(0) {
                e.write_slot(Slot::Temp(0), Always);
            }
            if flag("pass_params") {
                e.read_slot(Slot::AnyParam);
            }
        }
        0x7B => temps.push(("flip_in_temp0", &[0])),
        0x7E => {
            // Scripts reach every temp, param and local, and read the stack object.
            e.opaque();
            e.read_slot(stack);
        }
        _ => {}
    }
    match p.opcode {
        0x0D => {
            temps.extend([("icon_object_in_temp4", &[4, 5][..]), ("icon_index_in_temp6", &[6])]);
            if flag("pass_params") {
                (0..4).for_each(|i| e.read_slot(Slot::Param(i)));
            }
        }
        // Maxis sets the flag with slot 0xFFFF too, which can't be a temp, so the catalogue's
        // reading of the flag is doubtful there; only small values count.
        0x2D if flag("slot_in_temp") => {
            if let Some(t @ 0..8) = num("slot") {
                e.read_slot(Slot::Temp(t as u16));
            }
        }
        0x2E => {
            temps.push(("slot_in_temp0", &[0]));
            if num("slot_from_temp1") == Some(1) {
                e.read_slot(Slot::Temp(1));
            }
        }
        0x79 => temps.push(("guid_in_temps", &[0, 1])),
        _ => {}
    }
    for (name, ts) in temps {
        if flag(name) {
            e.read_temps(ts);
        }
    }
}

fn generic_call(e: &mut Effects, id: u8) {
    e.world = World::Engine(Engine::Generic(id));
    if !generic::implemented(id) {
        // 42 "Unknown generic call."
        e.error = Some(42);
        return;
    }
    let Some(c) = generic::call(id) else {
        e.opaque();
        e.false_exit = FalseExit::Failure;
        return;
    };
    for t in 0..8 {
        if c.reads & 1 << t != 0 {
            e.read_slot(Slot::Temp(t));
        }
        if c.always & 1 << t != 0 {
            e.write_slot(Slot::Temp(t), Write::Always);
        } else if c.writes & 1 << t != 0 {
            e.write_slot(Slot::Temp(t), Write::May);
        }
    }
    if c.stack_object {
        e.read_slot(Slot::StackObject);
    }
    if id == generic::RUNS_TREE {
        e.push = Push::NamedSync;
    }
    e.yields = c.yields;
    e.false_exit = match () {
        // Reloading the lot always returns false.
        _ if id == 0x51 => FalseExit::Always,
        _ if c.result => FalseExit::Result,
        _ if c.can_fail => FalseExit::Failure,
        _ => FalseExit::Never,
    };
}

/// False exit, yields, world class and pushes, from the catalogue's columns.
fn classify(e: &mut Effects, p: &Prim, ops: &[u8; 16]) {
    use Engine::*;
    let num = |n: &str| match p.value(n) {
        Some(Value::Num(v)) => Some(*v),
        _ => None,
    };
    let flag = |n: &str| matches!(p.value(n), Some(Value::Flag(true)));
    let op = p.opcode;
    if op == 0x01 {
        // Set by `generic_call`.
        return;
    }
    e.false_exit = match op {
        0x00 | 0x07 | 0x08 | 0x0B | 0x0C | 0x0F | 0x11 | 0x17 | 0x1D | 0x21 | 0x22 | 0x23 | 0x30 | 0x31 | 0x32
        | 0x69 | 0x6B | 0x6C | 0x6D | 0x6F | 0x70 | 0x72 | 0x73 | 0x75 | 0x79 | 0x7A => FalseExit::Never,
        0x03 | 0x0E | 0x19 | 0x1A | 0x1F | 0x20 | 0x24 | 0x25 | 0x33 | 0x77 | 0x78 | 0x7C | 0x7E => FalseExit::Result,
        // The tree run or pushed answers, or false when there is none.
        0x14 | 0x1C => FalseExit::Callee,
        0x2E | 0x71 if flag("test_only") => FalseExit::Result,
        // Only "set to next" can take the false exit; empty and out-of-range arrays raise 109.
        0x76 if num("op") == Some(0x0A) => FalseExit::Result,
        // 1 "Bad operator."
        0x76 if num("op").is_some_and(|o| o > 0x0D) => {
            e.error = Some(1);
            FalseExit::Never
        }
        0x76 => FalseExit::Never,
        // A stub in UC.
        0x7D => FalseExit::Always,
        _ => FalseExit::Failure,
    };
    e.yields = match op {
        0x00 | 0x11 | 0x16 | 0x1B | 0x23 | 0x2D | 0x6A | 0x74 => true,
        0x12 => num("object") == Some(0) && !flag("return_immediately"),
        0x13 => p.value("parent1").is_some(),
        0x24 => !flag("no_wait"),
        // Screenshot modes wait for the capture.
        0x6D => ops[13] & 0x22 != 0,
        // Actions 1–3 return an invalid status, which leaves the thread on this node for good.
        0x1E => num("action") != Some(0),
        _ => false,
    };
    e.push = match op {
        0x11 => Push::Interaction,
        0x14 => Push::Function,
        0x16 => Push::RouteFailure,
        0x1B | 0x2D if !flag("no_failure_trees") => Push::RouteFailure,
        0x1C if matches!(num("how"), Some(2 | 3)) => Push::Named,
        0x1C => Push::NamedSync,
        0x1E if num("action") == Some(0) => Push::FoundAction,
        0x7E => Push::Script,
        _ => Push::None,
    };
    e.world = match op {
        0x02 | 0x0F | 0x14 | 0x1C | 0x1E => World::Pure,
        0x73 if num("type") == Some(6) => World::Engine(Cheat),
        0x73 => World::Pure,
        0x19 | 0x1A | 0x1D | 0x1F | 0x20 | 0x21 | 0x25 | 0x33 | 0x76 | 0x7C => World::Data,
        0x00 | 0x11 | 0x31 => World::Engine(Scheduler),
        0x03 => World::Engine(Autonomy),
        0x0D | 0x32 => World::Engine(Queue),
        0x0E => World::Engine(Search),
        0x08 => World::Engine(Rng),
        0x0B | 0x0C | 0x78 => World::Engine(Geometry),
        0x10 | 0x2E => World::Engine(Placement),
        0x16 | 0x1B | 0x2D | 0x7D => World::Engine(Routing),
        0x69..=0x6C | 0x6E | 0x72 | 0x74 => World::Engine(Animation),
        0x71 => World::Engine(Slots),
        0x12 | 0x13 | 0x2A | 0x75 => World::Engine(Lifecycle),
        0x17 | 0x30 => World::Engine(Audio),
        0x07 | 0x6D | 0x6F | 0x79 => World::Engine(Render),
        0x70 => World::Engine(Effects),
        0x23 | 0x7B => World::Engine(Camera),
        0x22 | 0x24 => World::Engine(Ui),
        0x7A => World::Engine(Timers),
        0x77 => World::Engine(Messages),
        0x7E => World::Engine(Lua),
        _ => World::Pure,
    };
}

/// The field of a primitive that is all it changes: the node always takes the true exit, raises
/// no error, doesn't yield or push, and writes exactly one place, the field's, whenever it runs.
/// Sima prints such a node as an assignment, `place = prim(…)`.
pub fn output_field(p: &Prim, ops: &[u8; 16]) -> Option<&'static str> {
    let mut e = Effects::new();
    primitive(&mut e, p, ops);
    let quiet = e.false_exit == FalseExit::Never && e.error.is_none() && !e.yields && e.push == Push::None;
    let writes: Vec<Write> = e
        .writes
        .iter()
        .map(|w| w.1)
        .chain(e.world_writes.iter().map(|w| w.1))
        .collect();
    if !quiet || writes != [Write::Always] {
        return None;
    }
    let mut out = p.fields.iter().zip(&p.values).filter(|(f, v)| {
        !f.ignored
            && matches!(
                (f.kind, v),
                (Kind::Owner(..) | Kind::Choice(..) | Kind::Mode(..), Some(Value::Ref(_)))
                    | (Kind::Fixed(..), Some(Value::Num(_)))
            )
            && field_access(p, f.name) == Access::Write(Write::Always)
    });
    match (out.next(), out.next()) {
        (Some((f, _)), None) => Some(f.name),
        _ => None,
    }
}

/// `++x < y` (`0x0B`) as `x += 1` and then `x < y`, and `--x > y` (`0x11`) as `x -= 1` and then
/// `x > y`: the same wherever `x` is a temp, param or local and `y` doesn't read it. The fused
/// node reads `y` before the step, and on a motive compares the truncated value where a plain
/// read rounds.
pub fn split_step(e: Expr) -> Option<(Expr, Expr)> {
    let (step, cmp) = match e.op {
        ExprOp::IncLt => (ExprOp::Add, ExprOp::Lt),
        ExprOp::DecGt => (ExprOp::Sub, ExprOp::Gt),
        _ => return None,
    };
    let x = match e.lhs.owner {
        TEMP => Slot::Temp(e.lhs.value),
        PARAM => Slot::Param(e.lhs.value),
        LOCAL => Slot::Local(e.lhs.value),
        _ => return None,
    };
    let reads = ref_reads(e.rhs);
    let aliases = reads
        .iter()
        .any(|s| *s == x || matches!(s, Slot::AnyTemp | Slot::AnyParam | Slot::AnyLocal));
    (!aliases && e.rhs != e.lhs).then_some((
        Expr {
            lhs: e.lhs,
            op: step,
            rhs: DataRef::new(LITERAL, 1),
        },
        Expr {
            lhs: e.lhs,
            op: cmp,
            rhs: e.rhs,
        },
    ))
}

/// The one node that does what `step` and then `cmp` do, where [`split_step`] would split it
/// into them.
pub fn fuse_step(step: Expr, cmp: Expr) -> Option<Expr> {
    let op = match (step.op, cmp.op) {
        (ExprOp::Add, ExprOp::Lt) => ExprOp::IncLt,
        (ExprOp::Sub, ExprOp::Gt) => ExprOp::DecGt,
        _ => return None,
    };
    let fused = Expr {
        lhs: step.lhs,
        op,
        rhs: cmp.rhs,
    };
    (split_step(fused) == Some((step, cmp))).then_some(fused)
}

/// The slots reading `r` reads, its address included.
pub fn ref_reads(r: DataRef) -> Vec<Slot> {
    let mut e = Effects::new();
    e.read(r);
    e.reads
}

/// Whether two nodes that run one right after the other can swap places unobservably: both are
/// plain `:=` assignments, neither writes what the other reads or writes, and at most one can
/// raise an error. When one can, the other writes only locals or the stack object, which belong
/// to the frame and so are gone after an error.
pub fn commute(tree: &crate::ir::Tree, a: &Node, b: &Node) -> bool {
    let (&Op::Expr(x), &Op::Expr(y)) = (&a.op, &b.op) else {
        return false;
    };
    if x.op != ExprOp::Assign || y.op != ExprOp::Assign {
        return false;
    }
    let (ea, eb) = (effects(a, None), effects(b, None));
    let plain = |e: &Effects| {
        e.error.is_none()
            && e.world_writes.is_empty()
            && e.push == Push::None
            && !e.yields
            && e.reads
                .iter()
                .chain(e.writes.iter().map(|(s, _)| s))
                .all(|s| !matches!(s, Slot::AnyTemp | Slot::AnyParam | Slot::AnyLocal))
    };
    if !plain(&ea) || !plain(&eb) {
        return false;
    }
    let hits = |w: &Effects, o: &Effects| {
        w.writes
            .iter()
            .any(|(s, _)| o.reads.contains(s) || o.writes.iter().any(|(t, _)| t == s))
    };
    if hits(&ea, &eb) || hits(&eb, &ea) {
        return false;
    }
    let safe = |r: DataRef| match r.owner {
        LITERAL => true,
        TEMP => r.value < 8,
        PARAM => r.value < u16::from(tree.args),
        LOCAL => r.value < u16::from(tree.locals),
        STACK_ID => true,
        _ => false,
    };
    let can_fail = |x: Expr| !(safe(x.lhs) && safe(x.rhs));
    let frame = |e: &Effects| {
        e.writes
            .iter()
            .all(|(s, _)| matches!(s, Slot::Local(_) | Slot::StackObject))
    };
    match (can_fail(x), can_fail(y)) {
        (false, false) => true,
        (true, false) => frame(&eb),
        (false, true) => frame(&ea),
        (true, true) => false,
    }
}

#[cfg(test)]
mod tests {
    use plumb_resources::bhav::Target;
    use simantics_asm::operands::Operands;
    use simantics_asm::prims;

    use super::*;

    fn node(opcode: u16, version: u8, operands: Operands) -> Node {
        Node {
            opcode,
            version,
            op: Op::decode(opcode, version, &operands, 0x8009),
            on_true: Target::True,
            on_false: Target::False,
            operands,
        }
    }

    fn expr(lhs: DataRef, op: u8, rhs: DataRef) -> Node {
        node(
            0x02,
            0,
            Expr {
                lhs,
                op: ExprOp::from_code(op),
                rhs,
            }
            .encode(),
        )
    }

    #[test]
    fn expression_assignment_writes_its_left_side() {
        let e = effects(&expr(DataRef::new(TEMP, 2), 0x03, DataRef::new(LOCAL, 1)), None);
        assert_eq!(e.reads, [Slot::Local(1), Slot::Temp(2)]);
        assert_eq!(e.writes, [(Slot::Temp(2), Write::Always)]);
        assert_eq!(e.false_exit, FalseExit::Never);
        assert_eq!(e.world, World::Pure);
    }

    #[test]
    fn indirect_owners_read_their_index() {
        // me.attr[0] = temp[temp[3]]
        let e = effects(&expr(DataRef::new(0x00, 0), 0x05, DataRef::new(0x0B, 3)), None);
        assert_eq!(e.reads, [Slot::Temp(3), Slot::AnyTemp]);
        assert_eq!(e.world_writes, [(DataRef::new(0x00, 0), Write::Always)]);
        assert_eq!(e.world, World::Data);
        // Const [temp] reads the temp in its low bits; stack object attributes the stack object.
        let e = effects(
            &expr(DataRef::new(0x01, 4), 0x02, DataRef::new(CONST_TEMP, 0x2005)),
            None,
        );
        assert_eq!(e.reads, [Slot::StackObject, Slot::Temp(5)]);
        assert_eq!(e.false_exit, FalseExit::Result);
    }

    #[test]
    fn wide_assignment_copies_word_pairs() {
        let e = effects(&expr(DataRef::new(LOCAL, 2), 0x15, DataRef::new(TEMP, 0)), None);
        assert_eq!(e.reads, [Slot::Temp(0), Slot::Temp(1)]);
        assert_eq!(
            e.writes,
            [(Slot::Local(2), Write::Always), (Slot::Local(3), Write::Always)]
        );
    }

    #[test]
    fn bad_expressions_raise() {
        assert_eq!(
            effects(&expr(DataRef::new(TEMP, 0), 0x16, DataRef::new(LITERAL, 1)), None).error,
            Some(1)
        );
        assert_eq!(
            effects(&expr(DataRef::new(LITERAL, 0), 0x05, DataRef::new(TEMP, 1)), None).error,
            Some(19)
        );
    }

    #[test]
    fn calls_read_their_argument_sources() {
        let temps = node(0x2001, 0, [0xFF; 16]);
        assert_eq!(effects(&temps, Some(2)).reads, [Slot::Temp(0), Slot::Temp(1)]);
        assert_eq!(effects(&temps, None).reads, [Slot::AnyTemp]);
        let e = effects(&temps, Some(0));
        assert_eq!(e.push, Push::Tree(0x2001));
        assert_eq!(e.false_exit, FalseExit::Callee);
        let mut params = [0; 16];
        params[12] = 2;
        assert_eq!(effects(&node(0x1000, 1, params), Some(1)).reads, [Slot::Param(0)]);
        assert_eq!(effects(&node(0x7FFF, 0, [0; 16]), None).error, Some(17));
    }

    #[test]
    fn set_to_next_moves_the_stack_object_on_true() {
        let spec = prims::spec(0x1F).unwrap();
        let mut ops = [0; 16];
        ops[4] = 0x0C; // category_in_temp0
        let e = effects(&node(0x1F, 1, ops), None);
        assert!(e.reads(Slot::StackObject) && e.reads(Slot::Temp(0)));
        assert_eq!(e.write_of(Slot::StackObject), Some(Write::OnTrue));
        assert_eq!(e.false_exit, FalseExit::Result);
        assert_eq!(e.world, World::Data);
        // Into a local instead.
        ops[4] |= 0x80;
        ops[5] = LOCAL;
        ops[7] = 3;
        assert_eq!(
            Prim::decode(spec, 1, &ops).value("into"),
            Some(&Value::Ref(DataRef::new(LOCAL, 3)))
        );
        let e = effects(&node(0x1F, 1, ops), None);
        assert_eq!(e.write_of(Slot::StackObject), None);
        assert_eq!(e.write_of(Slot::Local(3)), Some(Write::OnTrue));
    }

    #[test]
    fn random_writes_its_target() {
        let mut ops = [0; 16];
        ops[2] = TEMP;
        ops[0] = 1;
        ops[6] = LITERAL;
        ops[4] = 10;
        let e = effects(&node(0x08, 0, ops), None);
        assert_eq!(e.writes, [(Slot::Temp(1), Write::Always)]);
        assert_eq!(e.world, World::Engine(Engine::Rng));
        assert_eq!(e.false_exit, FalseExit::Never);
    }

    #[test]
    fn find_worst_motives_writes_five_temps() {
        let e = effects(&node(0x21, 0, [0; 16]), None);
        assert_eq!(e.writes.len(), 5);
        assert!(
            e.writes
                .iter()
                .all(|(s, w)| matches!(s, Slot::Temp(0..5)) && *w == Write::Always)
        );
    }

    #[test]
    fn generic_calls_follow_the_table() {
        let mut ops = [0; 16];
        ops[0] = 0x3E; // manipulate family funds
        let e = effects(&node(0x01, 0, ops), None);
        assert_eq!(e.reads, (0..5).map(Slot::Temp).collect::<Vec<_>>());
        assert_eq!(e.write_of(Slot::Temp(2)), Some(Write::May));
        assert_eq!(e.world, World::Engine(Engine::Generic(0x3E)));
        ops[0] = 0x12; // set game speed
        assert!(effects(&node(0x01, 0, ops), None).yields);
        ops[0] = 0x11; // can't fail, writes temp 2
        let e = effects(&node(0x01, 0, ops), None);
        assert_eq!(
            (e.false_exit, e.write_of(Slot::Temp(2))),
            (FalseExit::Never, Some(Write::Always))
        );
        ops[0] = 0x5B; // a console call UC doesn't implement
        let e = effects(&node(0x01, 0, ops), None);
        assert_eq!((e.error, e.reads.len()), (Some(42), 0));
    }

    #[test]
    fn lua_touches_every_slot() {
        let e = effects(&node(0x7E, 0, [0; 16]), None);
        assert!(e.reads(Slot::AnyTemp) && e.reads(Slot::AnyLocal) && e.reads(Slot::StackObject));
        assert_eq!(e.write_of(Slot::AnyParam), Some(Write::May));
        assert_eq!(e.write_of(Slot::StackObject), None);
        assert_eq!(e.push, Push::Script);
        assert_eq!(e.push.yields(e.yields, |_| None), Some(false));
    }

    #[test]
    fn a_dynamic_push_yields_as_its_tree_does() {
        assert_eq!(Push::Named.yields(false, |_| Some(false)), None);
        assert_eq!(Push::Interaction.yields(true, |_| None), Some(true));
        assert_eq!(Push::NamedSync.yields(false, |_| Some(true)), Some(false));
        assert_eq!(Push::Tree(0x100).yields(false, |_| Some(true)), Some(true));
    }

    #[test]
    fn yields_depend_on_operands() {
        let mut ops = [0; 16];
        assert!(effects(&node(0x24, 1, ops), None).yields);
        ops[7] = 0x01; // no_wait
        assert!(!effects(&node(0x24, 1, ops), None).yields);
        assert!(effects(&node(0x12, 0, [0; 16]), None).yields);
        let mut stack = [0; 16];
        stack[0] = 1;
        assert!(!effects(&node(0x12, 0, stack), None).yields);
    }

    #[test]
    fn unsupported_opcodes_raise_5() {
        assert_eq!(effects(&node(0x29, 0, [0; 16]), None).error, Some(5));
        assert_eq!(effects(&node(0x0A, 0, [0; 16]), None).error, None);
    }

    /// Every flag that names a temp reads or writes one, so a new flag in `prims.rs` can't
    /// slip past the table.
    #[test]
    fn every_temp_flag_is_described() {
        for spec in prims::SPECS {
            for &(version, fields) in spec.variants {
                for f in fields {
                    let Kind::Flag(byte, mask) = f.kind else { continue };
                    // A temporary token is inventory data, not a temp; the game never reads an
                    // ignored field.
                    if !f.name.contains("temp") || f.name.contains("temp_token") || f.ignored {
                        continue;
                    }
                    let mut ops = [0; 16];
                    ops[byte as usize] |= mask;
                    let Some(Value::Flag(true)) = Prim::decode(spec, version, &ops).value(f.name).cloned() else {
                        // The flag's field is absent with the other bytes zero.
                        continue;
                    };
                    let with = effects(&node(spec.opcode as u16, version, ops), None);
                    let without = effects(&node(spec.opcode as u16, version, [0; 16]), None);
                    assert!(
                        with.reads.len() > without.reads.len() || with.writes.len() > without.writes.len(),
                        "0x{:02X} v{version} `{}`",
                        spec.opcode,
                        f.name
                    );
                }
            }
        }
    }
}
