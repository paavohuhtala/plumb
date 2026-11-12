//! A readable listing of a chunk, in the spirit of `luac -l`: per function a header, its
//! constants and its code with 1-based instruction numbers.
//!
//! Operands print as the numbers stored. Comments decode them: constants by value, RK operands
//! as `R3` or `K2 "name"`, jump targets and skips as instruction numbers (which also get `L12:`
//! labels), call and return counts, `SETLIST` item ranges, and the `MOVE`/`GETUPVAL`
//! pseudo-instructions after a `CLOSURE` that capture its upvalues.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::chunk::{Chunk, Constant, Proto, STRIPPED_SOURCE};
use crate::op::{Instruction, LFIELDS_PER_FLUSH, OpCode, OpMode, Rk, rk};

/// The listing of every function in `chunk`, the main function first and each function's
/// nested functions after it. A function is named by its path of child indices: `main`,
/// `main.0`, `main.0.1`.
pub fn listing(chunk: &Chunk) -> String {
    let mut out = String::new();
    function(&mut out, &chunk.main, "main");
    out
}

fn function(out: &mut String, p: &Proto, path: &str) {
    let _ = write!(
        out,
        "function {path} (params {}, slots {}, upvalues {}",
        p.num_params, p.max_stack, p.num_upvalues
    );
    if p.is_vararg {
        out.push_str(", vararg");
    }
    if p.line_defined > 0 {
        let _ = write!(out, ", line {}", p.line_defined);
    }
    out.push_str(")\n");
    if let Some(source) = &p.source
        && source.as_bytes() != STRIPPED_SOURCE
    {
        let _ = writeln!(out, "source \"{source}\"");
    }

    if !p.constants.is_empty() {
        out.push_str("constants\n");
        for (i, k) in p.constants.iter().enumerate() {
            let _ = writeln!(out, "  K{i}  {}", constant(k));
        }
    }
    if !p.upvalue_names.is_empty() {
        out.push_str("upvalues\n");
        for (i, name) in p.upvalue_names.iter().enumerate() {
            match name {
                Some(name) => {
                    let _ = writeln!(out, "  U{i}  {name}");
                }
                None => {
                    let _ = writeln!(out, "  U{i}");
                }
            }
        }
    }
    if !p.loc_vars.is_empty() {
        out.push_str("locals\n");
        for v in &p.loc_vars {
            let name = v.name.as_ref().map(|n| n.to_string()).unwrap_or_default();
            let _ = writeln!(out, "  {name}  {}..{}", v.start_pc, v.end_pc);
        }
    }

    if !p.code.is_empty() {
        out.push_str("code\n");
        let targets = targets(p);
        let lines = p.line_info.len() == p.code.len();
        for pc in 0..p.code.len() {
            let label = if targets.contains(&(pc + 1)) {
                format!("L{}:", pc + 1)
            } else {
                String::new()
            };
            let line = if lines {
                format!("{:<7}", format!("[{}]", p.line_info[pc]))
            } else {
                String::new()
            };
            let _ = writeln!(out, "{label:<7}{:>4}  {line}{}", pc + 1, describe(p, pc, path));
        }
    }

    for (i, child) in p.protos.iter().enumerate() {
        out.push('\n');
        function(out, child, &format!("{path}.{i}"));
    }
}

/// One instruction of `p` as a line without its number: mnemonic, operands and comment.
pub fn instruction(p: &Proto, pc: usize) -> String {
    describe(p, pc, "")
}

/// The 1-based instruction numbers that jumps and skips in `p` land on, within the code.
pub fn targets(p: &Proto) -> BTreeSet<usize> {
    let mut set = BTreeSet::new();
    for pc in 0..p.code.len() {
        if let Some(t) = jump_target(p.code[pc], pc).or_else(|| skip_target(p.code[pc], pc))
            && (1..=p.code.len() as i64).contains(&t)
        {
            set.insert(t as usize);
        }
    }
    set
}

/// Where `JMP`, `FORLOOP` and `TFORPREP` at 0-based `pc` go, as a 1-based instruction number.
fn jump_target(i: Instruction, pc: usize) -> Option<i64> {
    match i.op() {
        Ok(OpCode::Jmp | OpCode::ForLoop | OpCode::TForPrep) => Some(pc as i64 + 2 + i.sbx() as i64),
        _ => None,
    }
}

/// Where the skip of a conditional or `LOADBOOL` with C set lands (the instruction after the
/// one skipped), as a 1-based instruction number.
fn skip_target(i: Instruction, pc: usize) -> Option<i64> {
    match i.op() {
        Ok(OpCode::Eq | OpCode::Lt | OpCode::Le | OpCode::Test | OpCode::TForLoop) => Some(pc as i64 + 3),
        Ok(OpCode::LoadBool) if i.c() != 0 => Some(pc as i64 + 3),
        _ => None,
    }
}

fn describe(p: &Proto, pc: usize, path: &str) -> String {
    let i = p.code[pc];
    let op = match i.op() {
        Ok(op) => op,
        Err(n) => return format!("{:<9} 0x{:08X}  ; invalid opcode {n}", ".word", i.0),
    };
    let (a, b, c) = (i.a(), i.b(), i.c());
    let operands = match op {
        OpCode::Move
        | OpCode::LoadNil
        | OpCode::GetUpval
        | OpCode::SetUpval
        | OpCode::Unm
        | OpCode::Not
        | OpCode::Return => {
            format!("{a} {b}")
        }
        OpCode::Close => format!("{a}"),
        OpCode::TForLoop => format!("{a} {c}"),
        OpCode::Jmp => format!("{}", i.sbx()),
        _ => match op.mode() {
            OpMode::Abc => format!("{a} {b} {c}"),
            OpMode::Abx => format!("{a} {}", i.bx()),
            OpMode::AsBx => format!("{a} {}", i.sbx()),
        },
    };

    let target = |t: Option<i64>| t.map(|t| t.to_string()).unwrap_or_default();
    let comment = if let Some(k) = capture(p, pc) {
        match op {
            OpCode::Move => format!("captures R{b} as upvalue {k}"),
            _ => format!("captures upvalue {b} as upvalue {k}"),
        }
    } else {
        match op {
            OpCode::LoadK | OpCode::GetGlobal | OpCode::SetGlobal => konst(p, i.bx()),
            OpCode::GetUpval | OpCode::SetUpval => match p.upvalue_names.get(b as usize) {
                Some(Some(name)) => format!("U{b} {name}"),
                _ => String::new(),
            },
            OpCode::GetTable | OpCode::Self_ => format!("R{b}[{}]", rk_text(p, c)),
            OpCode::SetTable => format!("R{a}[{}] = {}", rk_text(p, b), rk_text(p, c)),
            OpCode::Add | OpCode::Sub | OpCode::Mul | OpCode::Div | OpCode::Pow => {
                let sym = match op {
                    OpCode::Add => "+",
                    OpCode::Sub => "-",
                    OpCode::Mul => "*",
                    OpCode::Div => "/",
                    _ => "^",
                };
                format!("{} {sym} {}", rk_text(p, b), rk_text(p, c))
            }
            OpCode::Concat => format!("R{b}..R{c}"),
            OpCode::Jmp | OpCode::ForLoop | OpCode::TForPrep => format!("to {}", target(jump_target(i, pc))),
            OpCode::Eq | OpCode::Lt | OpCode::Le => {
                let sym = match op {
                    OpCode::Eq => "==",
                    OpCode::Lt => "<",
                    _ => "<=",
                };
                let when = if a != 0 { "unless" } else { "if" };
                format!(
                    "skips to {} {when} {} {sym} {}",
                    target(skip_target(i, pc)),
                    rk_text(p, b),
                    rk_text(p, c)
                )
            }
            OpCode::Test => {
                let truth = if c != 0 { "true" } else { "false" };
                let keep = if a == b {
                    format!("keeps R{b}")
                } else {
                    format!("R{a} = R{b}")
                };
                format!(
                    "if R{b} is {truth}: {keep}, else skips to {}",
                    target(skip_target(i, pc))
                )
            }
            OpCode::TForLoop => {
                format!("skips to {} if R{} is not nil", target(skip_target(i, pc)), a + 2)
            }
            OpCode::LoadBool => {
                let value = if b != 0 { "true" } else { "false" };
                if c != 0 {
                    format!("{value}, skips to {}", target(skip_target(i, pc)))
                } else {
                    value.to_owned()
                }
            }
            OpCode::Call => format!("{}, {}", count(b, "arg", "to top"), count(c, "result", "multret")),
            OpCode::TailCall => count(b, "arg", "to top"),
            OpCode::Return => count(b, "value", "to top"),
            OpCode::SetList | OpCode::SetListO => {
                let bx = i.bx();
                let base = bx - bx % LFIELDS_PER_FLUSH;
                if op == OpCode::SetList {
                    format!("R{a}[{}..{}]", base + 1, base + bx % LFIELDS_PER_FLUSH + 1)
                } else {
                    format!("R{a}[{}..top]", base + 1)
                }
            }
            OpCode::Closure => {
                if path.is_empty() {
                    format!("function #{}", i.bx())
                } else {
                    format!("function {path}.{}", i.bx())
                }
            }
            _ => String::new(),
        }
    };

    let head = format!("{:<9} {operands}", op.name());
    if comment.is_empty() {
        head
    } else {
        format!("{head:<22}  ; {comment}")
    }
}

/// A counted operand: `n - 1` of something, or `zero` after "what" when the operand is 0.
fn count(n: u32, what: &str, zero: &str) -> String {
    match n {
        0 => format!("{what}s {zero}"),
        2 => format!("1 {what}"),
        _ => format!("{} {what}s", n - 1),
    }
}

/// When the instruction at `pc` is one of the `MOVE`/`GETUPVAL` pseudo-instructions that
/// follow a `CLOSURE`, the index of the upvalue it captures.
fn capture(p: &Proto, pc: usize) -> Option<usize> {
    if !matches!(p.code[pc].op(), Ok(OpCode::Move | OpCode::GetUpval)) {
        return None;
    }
    for k in 1..=pc {
        let prev = p.code[pc - k];
        match prev.op() {
            Ok(OpCode::Move | OpCode::GetUpval) => {}
            Ok(OpCode::Closure) => {
                let n = p.protos.get(prev.bx() as usize)?.num_upvalues as usize;
                return (k <= n).then_some(k - 1);
            }
            _ => return None,
        }
    }
    None
}

fn konst(p: &Proto, index: u32) -> String {
    match p.constants.get(index as usize) {
        Some(k) => format!("K{index} {}", constant(k)),
        None => format!("K{index} <missing>"),
    }
}

fn rk_text(p: &Proto, x: u32) -> String {
    match rk(x) {
        Rk::Reg(r) => format!("R{r}"),
        Rk::Const(k) => konst(p, k as u32),
    }
}

/// A constant as source text: `nil`, a number as `%.14g` prints it, or a quoted string.
pub fn constant(k: &Constant) -> String {
    match k {
        Constant::Nil => "nil".to_owned(),
        Constant::Number(n) => format_number(*n),
        Constant::Str(s) => format!("\"{s}\""),
    }
}

/// `%.14g`, the format `luac -l` prints numbers with.
pub fn format_number(x: f64) -> String {
    if x.is_nan() {
        return "nan".to_owned();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-inf" } else { "inf" }.to_owned();
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let e = format!("{x:.13e}");
    let (mantissa, exp) = e.split_once('e').expect("exponent form");
    let exp: i32 = exp.parse().expect("exponent");
    if (-4..14).contains(&exp) {
        trim_fraction(&format!("{x:.*}", (13 - exp) as usize))
    } else {
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", trim_fraction(mantissa), exp.abs())
    }
}

fn trim_fraction(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_like_printf_g() {
        for (x, want) in [
            (0.0, "0"),
            (-0.0, "-0"),
            (1.0, "1"),
            (-2.5, "-2.5"),
            (0.1, "0.1"),
            (100.0, "100"),
            (123456789012345.0, "1.2345678901234e+14"),
            (12345678901234.0, "12345678901234"),
            (1e20, "1e+20"),
            (1.5e-7, "1.5e-07"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (31415926.535897933, "31415926.535898"),
            (1.0 / 3.0, "0.33333333333333"),
            (9.999999999999999e5, "1000000"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
            (f64::NAN, "nan"),
        ] {
            assert_eq!(format_number(x), want, "{x:?}");
        }
    }

    #[test]
    fn strings_escape_like_lua() {
        assert_eq!(
            constant(&Constant::Str(b"a\"b\\c\n\0\xFF".as_slice().into())),
            "\"a\\\"b\\\\c\\n\\000\\255\""
        );
    }
}
