//! A precompiled chunk as `ldump.c` writes it for the game's 32-bit build, parsed into the
//! prototype tree of `lobject.h` with every stored byte kept.
//!
//! The reader accepts exactly the header the game's chunks carry; anything else is
//! [`ErrorKind::BadHeader`]. A string is stored as its length plus one and a NUL, and length 0
//! means absent, so an absent string and an empty one stay distinct. A nested function's source
//! is absent when it equals its parent's, which is how `ldump.c` writes it.

use std::fmt;

use crate::op::Instruction;

/// `ESC "Lua"`, version 5.0, little endian, `int` 4, `size_t` 4, `Instruction` 4, op/A/B/C
/// 6/8/9/9 bits, `lua_Number` 8, then the test number 31415926.535897933.
pub const HEADER: [u8; 22] = [
    0x1B, 0x4C, 0x75, 0x61, 0x50, 0x01, 0x04, 0x04, 0x04, 0x06, 0x08, 0x09, 0x09, 0x08, 0xB6, 0x09, 0x93, 0x68, 0xE7,
    0xF5, 0x7D, 0x41,
];

/// The source name `luac -s` gives a stripped function.
pub const STRIPPED_SOURCE: &[u8] = b"=(none)";

const MAX_DEPTH: usize = 200;

/// A Lua string: bytes with no encoding.
#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LuaStr(pub Vec<u8>);

impl LuaStr {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn to_string_lossy(&self) -> String {
        String::from_utf8_lossy(&self.0).into_owned()
    }
}

impl From<&str> for LuaStr {
    fn from(s: &str) -> Self {
        Self(s.as_bytes().to_vec())
    }
}

impl From<&[u8]> for LuaStr {
    fn from(s: &[u8]) -> Self {
        Self(s.to_vec())
    }
}

/// The text between the quotes of a Lua string literal: printable ASCII as it is, the usual
/// escapes for `"`, `\` and control characters, and a three-digit decimal escape for the rest.
impl fmt::Display for LuaStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use fmt::Write as _;
        for &b in &self.0 {
            match b {
                b'"' => f.write_str("\\\"")?,
                b'\\' => f.write_str("\\\\")?,
                0x07 => f.write_str("\\a")?,
                0x08 => f.write_str("\\b")?,
                0x0C => f.write_str("\\f")?,
                b'\n' => f.write_str("\\n")?,
                b'\r' => f.write_str("\\r")?,
                b'\t' => f.write_str("\\t")?,
                0x0B => f.write_str("\\v")?,
                0x20..=0x7E => f.write_char(b as char)?,
                _ => write!(f, "\\{b:03}")?,
            }
        }
        Ok(())
    }
}

impl fmt::Debug for LuaStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\"{self}\"")
    }
}

/// A constant. Lua 5.0 dumps only nil, numbers and strings.
#[derive(Clone, Debug)]
pub enum Constant {
    Nil,
    Number(f64),
    Str(LuaStr),
}

/// Numbers compare by bit pattern, so a chunk equals itself whatever NaN it holds.
impl PartialEq for Constant {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Constant::Nil, Constant::Nil) => true,
            (Constant::Number(a), Constant::Number(b)) => a.to_bits() == b.to_bits(),
            (Constant::Str(a), Constant::Str(b)) => a == b,
            _ => false,
        }
    }
}

/// Debug information about one local variable: its name and the instruction range it is live
/// in, as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocVar {
    pub name: Option<LuaStr>,
    pub start_pc: i32,
    pub end_pc: i32,
}

/// A function prototype, its fields in the order `ldump.c` writes them.
#[derive(Clone, Debug, PartialEq)]
pub struct Proto {
    /// Absent when the function shares its parent's source (always the case for a nested
    /// function of a chunk compiled in one piece) or the chunk has none.
    pub source: Option<LuaStr>,
    pub line_defined: i32,
    pub num_upvalues: u8,
    pub num_params: u8,
    pub is_vararg: bool,
    pub max_stack: u8,
    /// Source line per instruction; empty in a stripped chunk.
    pub line_info: Vec<i32>,
    pub loc_vars: Vec<LocVar>,
    pub upvalue_names: Vec<Option<LuaStr>>,
    pub constants: Vec<Constant>,
    pub protos: Vec<Proto>,
    pub code: Vec<Instruction>,
}

impl Proto {
    /// Whether the function carries line, local-variable or upvalue-name information.
    pub fn has_debug_info(&self) -> bool {
        !self.line_info.is_empty() || !self.loc_vars.is_empty() || !self.upvalue_names.is_empty()
    }

    /// Drops debug information the way `luac -s` does: this function's source becomes
    /// `=(none)`, its nested functions share it, and the line, local and upvalue-name arrays
    /// are emptied throughout.
    pub fn strip(&mut self) {
        self.strip_inner();
        self.source = Some(LuaStr(STRIPPED_SOURCE.to_vec()));
    }

    fn strip_inner(&mut self) {
        self.source = None;
        self.line_info.clear();
        self.loc_vars.clear();
        self.upvalue_names.clear();
        for p in &mut self.protos {
            p.strip_inner();
        }
    }

    /// This function and every nested one, parents first.
    pub fn visit<'a>(&'a self, f: &mut impl FnMut(&'a Proto)) {
        f(self);
        for p in &self.protos {
            p.visit(f);
        }
    }
}

/// A precompiled chunk: the header is fixed, so it is just the main function.
#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    pub main: Proto,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorKind {
    #[error("not a Lua 5.0 chunk with the game's header")]
    BadHeader,
    #[error("chunk ends early")]
    Truncated,
    #[error("negative count")]
    NegativeCount,
    #[error("constant of type {0}, which Lua 5.0 does not dump")]
    BadConstantTag(u8),
    #[error("string constant with no length")]
    NullStringConstant,
    #[error("string without its closing NUL")]
    StringWithoutNul,
    #[error("vararg flag {0}, not 0 or 1")]
    BadVararg(u8),
    #[error("functions nested deeper than {MAX_DEPTH}")]
    TooDeep,
    #[error("bytes after the main function")]
    TrailingBytes,
}

/// A malformed chunk, with the byte offset where reading stopped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{kind} at byte {offset}")]
pub struct Error {
    pub offset: usize,
    pub kind: ErrorKind,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Chunk {
    /// Parses a chunk that spans all of `data`.
    pub fn read(data: &[u8]) -> Result<Chunk> {
        let mut r = Reader { data, pos: 0 };
        r.header()?;
        let main = r.function(0)?;
        if r.pos != data.len() {
            return Err(r.err(ErrorKind::TrailingBytes));
        }
        Ok(Chunk { main })
    }

    /// The chunk as `luaU_dump` writes it.
    pub fn write(&self) -> Vec<u8> {
        let mut out = HEADER.to_vec();
        write_function(&mut out, &self.main);
        out
    }

    /// Strips debug information like `luac -s`.
    pub fn strip(&mut self) {
        self.main.strip();
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn err(&self, kind: ErrorKind) -> Error {
        Error { offset: self.pos, kind }
    }

    fn header(&mut self) -> Result<()> {
        let n = self.data.len().min(HEADER.len());
        if let Some(first) = self.data[..n].iter().zip(&HEADER).position(|(a, b)| a != b) {
            return Err(Error {
                offset: first,
                kind: ErrorKind::BadHeader,
            });
        }
        self.pos = n;
        if n < HEADER.len() {
            return Err(self.err(ErrorKind::Truncated));
        }
        Ok(())
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.data.len() - self.pos < n {
            return Err(self.err(ErrorKind::Truncated));
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }

    fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    /// A non-negative count of entries that take at least `min_size` bytes each, so a count
    /// the remaining bytes cannot hold fails before anything is allocated for it.
    fn count(&mut self, min_size: usize) -> Result<usize> {
        let at = self.pos;
        let n = self.i32()?;
        if n < 0 {
            return Err(Error {
                offset: at,
                kind: ErrorKind::NegativeCount,
            });
        }
        let n = n as usize;
        if n.saturating_mul(min_size) > self.data.len() - self.pos {
            return Err(self.err(ErrorKind::Truncated));
        }
        Ok(n)
    }

    fn string(&mut self) -> Result<Option<LuaStr>> {
        let size = self.u32()? as usize;
        if size == 0 {
            return Ok(None);
        }
        let bytes = self.take(size)?;
        match bytes.split_last() {
            Some((0, text)) => Ok(Some(LuaStr(text.to_vec()))),
            _ => Err(self.err(ErrorKind::StringWithoutNul)),
        }
    }

    fn function(&mut self, depth: usize) -> Result<Proto> {
        if depth > MAX_DEPTH {
            return Err(self.err(ErrorKind::TooDeep));
        }
        let source = self.string()?;
        let line_defined = self.i32()?;
        let num_upvalues = self.u8()?;
        let num_params = self.u8()?;
        let vararg = self.u8()?;
        if vararg > 1 {
            self.pos -= 1;
            return Err(self.err(ErrorKind::BadVararg(vararg)));
        }
        let max_stack = self.u8()?;

        let n = self.count(4)?;
        let line_info = (0..n).map(|_| self.i32()).collect::<Result<Vec<_>>>()?;

        let n = self.count(12)?;
        let loc_vars = (0..n)
            .map(|_| {
                Ok(LocVar {
                    name: self.string()?,
                    start_pc: self.i32()?,
                    end_pc: self.i32()?,
                })
            })
            .collect::<Result<Vec<_>>>()?;

        let n = self.count(4)?;
        let upvalue_names = (0..n).map(|_| self.string()).collect::<Result<Vec<_>>>()?;

        let n = self.count(1)?;
        let mut constants = Vec::with_capacity(n);
        for _ in 0..n {
            constants.push(match self.u8()? {
                0 => Constant::Nil,
                3 => Constant::Number(self.f64()?),
                4 => Constant::Str(self.string()?.ok_or_else(|| self.err(ErrorKind::NullStringConstant))?),
                tag => {
                    self.pos -= 1;
                    return Err(self.err(ErrorKind::BadConstantTag(tag)));
                }
            });
        }

        let n = self.count(1)?;
        let mut protos = Vec::with_capacity(n);
        for _ in 0..n {
            protos.push(self.function(depth + 1)?);
        }

        let n = self.count(4)?;
        let code = (0..n)
            .map(|_| self.u32().map(Instruction))
            .collect::<Result<Vec<_>>>()?;

        Ok(Proto {
            source,
            line_defined,
            num_upvalues,
            num_params,
            is_vararg: vararg == 1,
            max_stack,
            line_info,
            loc_vars,
            upvalue_names,
            constants,
            protos,
            code,
        })
    }
}

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_string(out: &mut Vec<u8>, s: Option<&LuaStr>) {
    match s {
        None => put_u32(out, 0),
        Some(s) => {
            put_u32(out, s.0.len() as u32 + 1);
            out.extend_from_slice(&s.0);
            out.push(0);
        }
    }
}

fn write_function(out: &mut Vec<u8>, p: &Proto) {
    put_string(out, p.source.as_ref());
    put_u32(out, p.line_defined as u32);
    out.extend_from_slice(&[p.num_upvalues, p.num_params, p.is_vararg as u8, p.max_stack]);

    put_u32(out, p.line_info.len() as u32);
    for &l in &p.line_info {
        put_u32(out, l as u32);
    }

    put_u32(out, p.loc_vars.len() as u32);
    for v in &p.loc_vars {
        put_string(out, v.name.as_ref());
        put_u32(out, v.start_pc as u32);
        put_u32(out, v.end_pc as u32);
    }

    put_u32(out, p.upvalue_names.len() as u32);
    for n in &p.upvalue_names {
        put_string(out, n.as_ref());
    }

    put_u32(out, p.constants.len() as u32);
    for k in &p.constants {
        match k {
            Constant::Nil => out.push(0),
            Constant::Number(n) => {
                out.push(3);
                out.extend_from_slice(&n.to_le_bytes());
            }
            Constant::Str(s) => {
                out.push(4);
                put_string(out, Some(s));
            }
        }
    }

    put_u32(out, p.protos.len() as u32);
    for n in &p.protos {
        write_function(out, n);
    }

    put_u32(out, p.code.len() as u32);
    for i in &p.code {
        put_u32(out, i.0);
    }
}
