//! Lua 5.0 instructions: 32 bits with the opcode in the low 6 bits, then C (9 bits), B (9 bits)
//! and A (8 bits); Bx is B and C together (18 bits) and sBx is Bx in excess `MAXARG_SBX`.
//! Opcode order and operand semantics follow `lopcodes.h` of Lua 5.0.3.

use std::fmt;

/// Registers below this are `R(x)`; an RK operand at or above it is the constant `K[x - MAXSTACK]`.
pub const MAXSTACK: u32 = 250;
pub const MAXARG_BX: u32 = (1 << 18) - 1;
pub const MAXARG_SBX: i32 = (MAXARG_BX >> 1) as i32;
/// List items `SETLIST` stores per instruction.
pub const LFIELDS_PER_FLUSH: u32 = 32;

const POS_C: u32 = 6;
const POS_B: u32 = 15;
const POS_A: u32 = 24;

/// How an instruction lays out its operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpMode {
    Abc,
    Abx,
    AsBx,
}

macro_rules! opcodes {
    ($($variant:ident = $name:literal, $mode:ident;)*) => {
        /// An opcode, in `lopcodes.h` order.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u8)]
        pub enum OpCode { $($variant),* }

        impl OpCode {
            /// Every opcode, in numeric order.
            pub const ALL: &'static [OpCode] = &[$(OpCode::$variant),*];

            /// The mnemonic `luac -l` prints.
            pub const fn name(self) -> &'static str {
                match self { $(OpCode::$variant => $name),* }
            }

            pub const fn mode(self) -> OpMode {
                match self { $(OpCode::$variant => OpMode::$mode),* }
            }
        }
    };
}

opcodes! {
    Move = "MOVE", Abc;
    LoadK = "LOADK", Abx;
    LoadBool = "LOADBOOL", Abc;
    LoadNil = "LOADNIL", Abc;
    GetUpval = "GETUPVAL", Abc;
    GetGlobal = "GETGLOBAL", Abx;
    GetTable = "GETTABLE", Abc;
    SetGlobal = "SETGLOBAL", Abx;
    SetUpval = "SETUPVAL", Abc;
    SetTable = "SETTABLE", Abc;
    NewTable = "NEWTABLE", Abc;
    Self_ = "SELF", Abc;
    Add = "ADD", Abc;
    Sub = "SUB", Abc;
    Mul = "MUL", Abc;
    Div = "DIV", Abc;
    Pow = "POW", Abc;
    Unm = "UNM", Abc;
    Not = "NOT", Abc;
    Concat = "CONCAT", Abc;
    Jmp = "JMP", AsBx;
    Eq = "EQ", Abc;
    Lt = "LT", Abc;
    Le = "LE", Abc;
    Test = "TEST", Abc;
    Call = "CALL", Abc;
    TailCall = "TAILCALL", Abc;
    Return = "RETURN", Abc;
    ForLoop = "FORLOOP", AsBx;
    TForLoop = "TFORLOOP", Abc;
    TForPrep = "TFORPREP", AsBx;
    SetList = "SETLIST", Abx;
    SetListO = "SETLISTO", Abx;
    Close = "CLOSE", Abc;
    Closure = "CLOSURE", Abx;
}

impl TryFrom<u8> for OpCode {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, u8> {
        OpCode::ALL.get(value as usize).copied().ok_or(value)
    }
}

impl fmt::Display for OpCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// An RK operand: a register or a constant-table index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rk {
    Reg(u8),
    Const(u16),
}

/// Decodes an RK operand (`x < MAXSTACK` is a register).
pub fn rk(x: u32) -> Rk {
    if x < MAXSTACK {
        Rk::Reg(x as u8)
    } else {
        Rk::Const((x - MAXSTACK) as u16)
    }
}

/// One instruction word. Words whose opcode is not one of the 35 are kept as they are, so a
/// chunk reads and writes byte-exact whatever it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Instruction(pub u32);

impl Instruction {
    /// The opcode, or the invalid opcode number.
    pub fn op(self) -> Result<OpCode, u8> {
        OpCode::try_from((self.0 & 0x3F) as u8)
    }

    pub fn a(self) -> u32 {
        self.0 >> POS_A
    }

    pub fn b(self) -> u32 {
        (self.0 >> POS_B) & 0x1FF
    }

    pub fn c(self) -> u32 {
        (self.0 >> POS_C) & 0x1FF
    }

    pub fn bx(self) -> u32 {
        (self.0 >> POS_C) & MAXARG_BX
    }

    pub fn sbx(self) -> i32 {
        self.bx() as i32 - MAXARG_SBX
    }

    pub fn abc(op: OpCode, a: u32, b: u32, c: u32) -> Self {
        debug_assert!(a <= 0xFF && b <= 0x1FF && c <= 0x1FF);
        Self(op as u32 | (a << POS_A) | (b << POS_B) | (c << POS_C))
    }

    pub fn abx(op: OpCode, a: u32, bx: u32) -> Self {
        debug_assert!(a <= 0xFF && bx <= MAXARG_BX);
        Self(op as u32 | (a << POS_A) | (bx << POS_C))
    }

    pub fn asbx(op: OpCode, a: u32, sbx: i32) -> Self {
        Self::abx(op, a, (sbx + MAXARG_SBX) as u32)
    }

    pub fn set_a(&mut self, a: u32) {
        self.0 = (self.0 & !(0xFF << POS_A)) | ((a & 0xFF) << POS_A);
    }

    pub fn set_b(&mut self, b: u32) {
        self.0 = (self.0 & !(0x1FF << POS_B)) | ((b & 0x1FF) << POS_B);
    }

    pub fn set_c(&mut self, c: u32) {
        self.0 = (self.0 & !(0x1FF << POS_C)) | ((c & 0x1FF) << POS_C);
    }

    pub fn set_bx(&mut self, bx: u32) {
        self.0 = (self.0 & !(MAXARG_BX << POS_C)) | ((bx & MAXARG_BX) << POS_C);
    }

    pub fn set_sbx(&mut self, sbx: i32) {
        self.set_bx((sbx + MAXARG_SBX) as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opcode_table() {
        assert_eq!(OpCode::ALL.len(), 35);
        for (i, &op) in OpCode::ALL.iter().enumerate() {
            assert_eq!(op as usize, i);
            assert_eq!(OpCode::try_from(i as u8), Ok(op));
        }
        assert_eq!(OpCode::try_from(35), Err(35));
        assert_eq!(OpCode::Closure.name(), "CLOSURE");
        assert_eq!(OpCode::SetListO.mode(), OpMode::Abx);
        assert_eq!(OpCode::ForLoop.mode(), OpMode::AsBx);
    }

    #[test]
    fn field_round_trips() {
        let i = Instruction::abc(OpCode::Call, 7, 3, 2);
        assert_eq!((i.op(), i.a(), i.b(), i.c()), (Ok(OpCode::Call), 7, 3, 2));
        let i = Instruction::abc(OpCode::SetTable, 255, 511, 511);
        assert_eq!((i.a(), i.b(), i.c()), (255, 511, 511));
        let i = Instruction::abx(OpCode::LoadK, 9, MAXARG_BX);
        assert_eq!((i.a(), i.bx()), (9, MAXARG_BX));
        for sbx in [-MAXARG_SBX, -1, 0, 1, MAXARG_SBX] {
            let i = Instruction::asbx(OpCode::Jmp, 0, sbx);
            assert_eq!(i.sbx(), sbx);
        }
        let mut i = Instruction::abc(OpCode::Eq, 1, 2, 3);
        i.set_a(200);
        i.set_b(300);
        i.set_c(400);
        assert_eq!((i.op(), i.a(), i.b(), i.c()), (Ok(OpCode::Eq), 200, 300, 400));
        let mut j = Instruction::asbx(OpCode::Jmp, 0, 5);
        j.set_sbx(-77);
        assert_eq!((j.op(), j.sbx()), (Ok(OpCode::Jmp), -77));
    }

    #[test]
    fn instruction_words() {
        // GETGLOBAL with A = 1 and Bx = 2.
        let i = Instruction(5 | (1 << 24) | (2 << 6));
        assert_eq!((i.op(), i.a(), i.bx()), (Ok(OpCode::GetGlobal), 1, 2));
        assert_eq!(Instruction(0xFFFF_FFFF).op(), Err(63));
    }

    #[test]
    fn rk_operands() {
        assert_eq!(rk(0), Rk::Reg(0));
        assert_eq!(rk(249), Rk::Reg(249));
        assert_eq!(rk(250), Rk::Const(0));
        assert_eq!(rk(511), Rk::Const(261));
    }
}
