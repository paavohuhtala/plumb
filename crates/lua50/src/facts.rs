//! What a chunk touches by name: the globals and table fields it reads and writes, the functions
//! it calls and the SimAntics slots those calls address. One linear pass per function follows
//! which register holds which global or field path, so `Shop2Tuning.Price(...)` is a read of
//! `Shop2Tuning`, a read of `Shop2Tuning.Price` and a call of `Shop2Tuning.Price`.
//!
//! The pass forgets what registers hold at every instruction a jump lands on and treats
//! everything it does not follow as unknown, so it reports less than a full flow analysis would,
//! never a name the code does not use.

use std::collections::BTreeSet;

use crate::chunk::{Chunk, Constant, Proto};
use crate::disasm::targets;
use crate::op::{OpCode, Rk, rk};

/// The functions whose first argument is a slot number: `GetTemp(1)` reads temp 1 of the
/// running tree.
pub const SLOT_FUNCTIONS: [&str; 5] = [
    "GetTemp",
    "SetTemp",
    "GetPrimitiveParameter",
    "GetTreeParameter",
    "SetTreeParameter",
];

/// A name a function touches. `func` numbers the functions of the chunk in order of appearance,
/// parents first: the main function is 0, its first nested function 1.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fact {
    pub func: u32,
    /// A global's name, a field path (`Table.field`, `Table:method` for a method lookup) or a
    /// callee's path.
    pub name: String,
}

/// A call of one of [`SLOT_FUNCTIONS`] with a constant slot number.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SlotUse {
    pub func: u32,
    pub callee: String,
    pub slot: u32,
}

/// Every fact of a chunk, each once per function, in order of function and name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    pub globals_read: Vec<Fact>,
    pub globals_written: Vec<Fact>,
    pub fields_read: Vec<Fact>,
    pub fields_written: Vec<Fact>,
    pub calls: Vec<Fact>,
    pub slots: Vec<SlotUse>,
}

/// What a register holds as far as the pass can tell.
#[derive(Clone, Debug, PartialEq)]
enum Sym {
    Unknown,
    /// A global or a field of one, spelled as source would.
    Path(String),
    Num(f64),
    Str(String),
}

#[derive(Default)]
struct Found {
    globals_read: BTreeSet<Fact>,
    globals_written: BTreeSet<Fact>,
    fields_read: BTreeSet<Fact>,
    fields_written: BTreeSet<Fact>,
    calls: BTreeSet<Fact>,
    slots: BTreeSet<SlotUse>,
}

/// The facts of every function in `chunk`.
pub fn facts(chunk: &Chunk) -> Facts {
    let mut found = Found::default();
    let mut func = 0;
    chunk.main.visit(&mut |p| {
        function(p, func, &mut found);
        func += 1;
    });
    Facts {
        globals_read: found.globals_read.into_iter().collect(),
        globals_written: found.globals_written.into_iter().collect(),
        fields_read: found.fields_read.into_iter().collect(),
        fields_written: found.fields_written.into_iter().collect(),
        calls: found.calls.into_iter().collect(),
        slots: found.slots.into_iter().collect(),
    }
}

fn constant(p: &Proto, k: usize) -> Sym {
    match p.constants.get(k) {
        Some(Constant::Number(n)) => Sym::Num(*n),
        Some(Constant::Str(s)) => Sym::Str(s.to_string_lossy()),
        _ => Sym::Unknown,
    }
}

fn function(p: &Proto, func: u32, out: &mut Found) {
    let jump_targets = targets(p);
    let mut regs = vec![Sym::Unknown; p.max_stack as usize + 2];
    let get = |regs: &Vec<Sym>, r: usize| regs.get(r).cloned().unwrap_or(Sym::Unknown);
    let set = |regs: &mut Vec<Sym>, r: usize, s: Sym| {
        if r >= regs.len() {
            regs.resize(r + 1, Sym::Unknown);
        }
        regs[r] = s;
    };
    // Registers from `from` up hold nothing known.
    let forget = |regs: &mut Vec<Sym>, from: usize| {
        for r in regs.iter_mut().skip(from) {
            *r = Sym::Unknown;
        }
    };
    let rk_sym = |regs: &Vec<Sym>, x: u32| match rk(x) {
        Rk::Reg(r) => get(regs, r as usize),
        Rk::Const(k) => constant(p, k as usize),
    };
    let name_of = |k: u32| match constant(p, k as usize) {
        Sym::Str(s) => Some(s),
        _ => None,
    };

    let mut pc = 0;
    while pc < p.code.len() {
        if jump_targets.contains(&(pc + 1)) {
            forget(&mut regs, 0);
        }
        let i = p.code[pc];
        let (a, b, c) = (i.a() as usize, i.b(), i.c());
        match i.op() {
            Ok(OpCode::Move) => {
                let s = get(&regs, b as usize);
                set(&mut regs, a, s);
            }
            Ok(OpCode::LoadK) => {
                let s = constant(p, i.bx() as usize);
                set(&mut regs, a, s);
            }
            Ok(OpCode::LoadNil) => {
                for r in a..=b as usize {
                    set(&mut regs, r, Sym::Unknown);
                }
            }
            Ok(OpCode::GetGlobal) => match name_of(i.bx()) {
                Some(name) => {
                    out.globals_read.insert(Fact {
                        func,
                        name: name.clone(),
                    });
                    set(&mut regs, a, Sym::Path(name));
                }
                None => set(&mut regs, a, Sym::Unknown),
            },
            Ok(OpCode::SetGlobal) => {
                if let Some(name) = name_of(i.bx()) {
                    out.globals_written.insert(Fact { func, name });
                }
            }
            Ok(OpCode::GetTable) => {
                let (base, key) = (get(&regs, b as usize), rk_sym(&regs, c));
                match (base, key) {
                    (Sym::Path(path), Sym::Str(key)) => {
                        let name = format!("{path}.{key}");
                        out.fields_read.insert(Fact {
                            func,
                            name: name.clone(),
                        });
                        set(&mut regs, a, Sym::Path(name));
                    }
                    _ => set(&mut regs, a, Sym::Unknown),
                }
            }
            Ok(OpCode::SetTable) => {
                if let (Sym::Path(path), Sym::Str(key)) = (get(&regs, a), rk_sym(&regs, b)) {
                    out.fields_written.insert(Fact {
                        func,
                        name: format!("{path}.{key}"),
                    });
                }
            }
            Ok(OpCode::Self_) => {
                let (base, key) = (get(&regs, b as usize), rk_sym(&regs, c));
                match (base, key) {
                    (Sym::Path(path), Sym::Str(key)) => {
                        let name = format!("{path}:{key}");
                        out.fields_read.insert(Fact {
                            func,
                            name: name.clone(),
                        });
                        set(&mut regs, a + 1, Sym::Path(path));
                        set(&mut regs, a, Sym::Path(name));
                    }
                    (base, _) => {
                        set(&mut regs, a + 1, base);
                        set(&mut regs, a, Sym::Unknown);
                    }
                }
            }
            Ok(OpCode::Call | OpCode::TailCall) => {
                if let Sym::Path(callee) = get(&regs, a) {
                    out.calls.insert(Fact {
                        func,
                        name: callee.clone(),
                    });
                    // B = 1 is no arguments.
                    if b != 1
                        && SLOT_FUNCTIONS.contains(&callee.as_str())
                        && let Sym::Num(n) = get(&regs, a + 1)
                        && n >= 0.0
                        && n.fract() == 0.0
                        && n <= f64::from(u32::MAX)
                    {
                        out.slots.insert(SlotUse {
                            func,
                            callee,
                            slot: n as u32,
                        });
                    }
                }
                forget(&mut regs, a);
            }
            Ok(OpCode::Closure) => {
                set(&mut regs, a, Sym::Unknown);
                // The capture pseudo-instructions that follow are not executed on their own.
                if let Some(child) = p.protos.get(i.bx() as usize) {
                    pc += child.num_upvalues as usize;
                }
            }
            Ok(OpCode::ForLoop | OpCode::TForLoop | OpCode::TForPrep) => forget(&mut regs, a),
            Ok(
                OpCode::LoadBool
                | OpCode::GetUpval
                | OpCode::NewTable
                | OpCode::Add
                | OpCode::Sub
                | OpCode::Mul
                | OpCode::Div
                | OpCode::Pow
                | OpCode::Unm
                | OpCode::Not
                | OpCode::Concat
                | OpCode::Test,
            ) => set(&mut regs, a, Sym::Unknown),
            Ok(
                OpCode::SetUpval
                | OpCode::Jmp
                | OpCode::Eq
                | OpCode::Lt
                | OpCode::Le
                | OpCode::Return
                | OpCode::SetList
                | OpCode::SetListO
                | OpCode::Close,
            )
            | Err(_) => {}
        }
        pc += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::op::Instruction;

    fn names(list: &[Fact]) -> Vec<(u32, &str)> {
        list.iter().map(|f| (f.func, f.name.as_str())).collect()
    }

    #[test]
    fn follows_globals_fields_and_calls() {
        let chunk = Chunk::read(include_bytes!("../tests/fixtures/globals.luac")).unwrap();
        let f = facts(&chunk);
        assert_eq!(
            names(&f.globals_written),
            [(0, "Describe"), (0, "count"), (0, "name"), (0, "obj")]
        );
        assert_eq!(names(&f.globals_read), [(0, "Describe"), (0, "obj"), (1, "print")]);
        assert_eq!(names(&f.fields_read), [(0, "obj.name")]);
        assert_eq!(names(&f.fields_written), [(0, "obj.name")]);
        assert_eq!(names(&f.calls), [(0, "Describe"), (1, "print")]);
        assert!(f.slots.is_empty());
    }

    #[test]
    fn every_fixture_has_consistent_facts() {
        for name in ["branches", "closures", "loops", "operators", "vararg", "constructors"] {
            let path = format!("{}/tests/fixtures/{name}.luac", env!("CARGO_MANIFEST_DIR"));
            let chunk = Chunk::read(&std::fs::read(path).unwrap()).unwrap();
            let mut functions = 0;
            chunk.main.visit(&mut |_| functions += 1);
            let f = facts(&chunk);
            for fact in f.globals_read.iter().chain(&f.calls) {
                assert!(fact.func < functions, "{name}");
            }
        }
    }

    fn proto(constants: Vec<Constant>, code: Vec<Instruction>) -> Chunk {
        Chunk {
            main: Proto {
                source: Some("=(none)".into()),
                line_defined: 0,
                num_upvalues: 0,
                num_params: 0,
                is_vararg: false,
                max_stack: 6,
                line_info: vec![],
                loc_vars: vec![],
                upvalue_names: vec![],
                constants,
                protos: vec![],
                code,
            },
        }
    }

    fn k(s: &str) -> Constant {
        Constant::Str(s.into())
    }

    #[test]
    fn reads_slots_and_methods() {
        use OpCode::*;
        // GetTemp(2); Tuning:Price(1); x = Tuning.rate
        let chunk = proto(
            vec![
                k("GetTemp"),
                Constant::Number(2.0),
                k("Tuning"),
                k("Price"),
                k("rate"),
                k("x"),
            ],
            vec![
                Instruction::abx(GetGlobal, 0, 0),
                Instruction::abx(LoadK, 1, 1),
                Instruction::abc(Call, 0, 2, 1),
                Instruction::abx(GetGlobal, 0, 2),
                Instruction::abc(Self_, 0, 0, 250 + 3),
                Instruction::abx(LoadK, 2, 1),
                Instruction::abc(Call, 0, 3, 1),
                Instruction::abx(GetGlobal, 0, 2),
                Instruction::abc(GetTable, 0, 0, 250 + 4),
                Instruction::abx(SetGlobal, 0, 5),
                Instruction::abc(Return, 0, 1, 0),
            ],
        );
        let f = facts(&chunk);
        assert_eq!(
            f.slots,
            [SlotUse {
                func: 0,
                callee: "GetTemp".into(),
                slot: 2
            }]
        );
        assert_eq!(
            names(&f.calls),
            [(0, "GetTemp"), (0, "Tuning:Price")],
            "a method call names its table and method"
        );
        assert_eq!(names(&f.fields_read), [(0, "Tuning.rate"), (0, "Tuning:Price")]);
        assert_eq!(names(&f.globals_read), [(0, "GetTemp"), (0, "Tuning")]);
        assert_eq!(names(&f.globals_written), [(0, "x")]);
    }

    #[test]
    fn a_jump_target_forgets_registers() {
        use OpCode::*;
        // r0 = Tuning; (target) r0.rate: the register may hold something else on the other path.
        let chunk = proto(
            vec![k("Tuning"), k("rate")],
            vec![
                Instruction::abx(GetGlobal, 0, 0),
                Instruction::asbx(Jmp, 0, 0),
                Instruction::abc(GetTable, 1, 0, 250 + 1),
                Instruction::abc(Return, 0, 1, 0),
            ],
        );
        let f = facts(&chunk);
        assert_eq!(names(&f.globals_read), [(0, "Tuning")]);
        assert!(f.fields_read.is_empty());
    }

    #[test]
    fn a_closure_skips_its_capture_instructions() {
        use OpCode::*;
        let mut chunk = proto(
            vec![k("Tuning"), k("rate")],
            vec![
                Instruction::abx(GetGlobal, 1, 0),
                Instruction::abx(Closure, 2, 0),
                // Captures register 1 as the child's upvalue; it does not copy it to register 0.
                Instruction::abc(Move, 0, 1, 0),
                Instruction::abc(GetTable, 3, 0, 250 + 1),
                Instruction::abc(Return, 0, 1, 0),
            ],
        );
        let child = Proto {
            num_upvalues: 1,
            max_stack: 2,
            code: vec![Instruction::abc(Return, 0, 1, 0)],
            ..chunk.main.clone()
        };
        chunk.main.protos.push(child);
        let f = facts(&chunk);
        assert_eq!(names(&f.globals_read), [(0, "Tuning")]);
        assert!(f.fields_read.is_empty());
    }
}
