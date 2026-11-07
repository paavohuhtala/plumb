//! Typed operand forms for primitives, described as data. A field names some bits of the
//! 16-byte operand block and says how to show them; one description drives decoding,
//! encoding, printing and parsing. The descriptions themselves are in [`crate::prims`].
//!
//! Printed form: `mnemonic(name: value, flag, …)`. Flags appear by name when set; optional
//! fields are left out at their zero value.

use std::fmt::Write as _;

use crate::asm::AsmError;
use crate::cursor::Cursor;
use crate::operands::{Mask, Operands};
use crate::owner::{DataRef, LITERAL, LOCAL, PARAM};
use crate::symbols::Context;

/// Where a field's value is stored.
#[derive(Debug, Clone, Copy)]
pub enum Loc {
    Byte(u8),
    /// Little-endian u16.
    Word(u8),
    /// Little-endian u32.
    Dword(u8),
    /// The bits of `mask` in one byte, shifted down.
    Bits(u8, u8),
    /// Several bit groups, least significant first; each mask must be contiguous.
    Split(&'static [(u8, u8)]),
}

impl Loc {
    fn pieces(self) -> Vec<(usize, u8)> {
        match self {
            Self::Byte(o) => vec![(o as usize, 0xFF)],
            Self::Word(o) => (0..2).map(|i| (o as usize + i, 0xFF)).collect(),
            Self::Dword(o) => (0..4).map(|i| (o as usize + i, 0xFF)).collect(),
            Self::Bits(o, m) => vec![(o as usize, m)],
            Self::Split(p) => p.iter().map(|&(o, m)| (o as usize, m)).collect(),
        }
    }

    /// The number of bits.
    pub fn width(self) -> u32 {
        self.pieces().iter().map(|(_, m)| m.count_ones()).sum()
    }

    fn read(self, ops: &Operands) -> u32 {
        let (mut value, mut shift) = (0, 0);
        for (o, m) in self.pieces() {
            value |= (((ops[o] & m) >> m.trailing_zeros()) as u32) << shift;
            shift += m.count_ones();
        }
        value
    }

    fn write(self, ops: &mut Operands, mut value: u32) {
        for (o, m) in self.pieces() {
            ops[o] |= ((value as u8) << m.trailing_zeros()) & m;
            value >>= m.count_ones();
        }
    }

    fn cover(self, mask: &mut Mask) {
        for (o, m) in self.pieces() {
            mask[o] |= m;
        }
    }
}

pub type Names = &'static [(u32, &'static str)];

#[derive(Debug, Clone, Copy)]
pub enum Kind {
    /// Unsigned decimal.
    Num(Loc),
    /// Signed decimal, two's complement over the location's width.
    Signed(Loc),
    /// A signed fixed-point number: the stored value over the denominator, e.g. a speed in
    /// 1/32 steps printed as `0.5` or `-1`.
    Scaled(Loc, u32),
    /// Hexadecimal: GUIDs, tree instances.
    Hex(Loc),
    /// A name from the list, or the number if it has none.
    Enum(Loc, Names),
    /// Set or clear; printed by name when set.
    Flag(u8, u8),
    /// A data-owner reference: owner byte and value.
    Owner(u8, Loc),
    /// A data-owner value whose owner is fixed, e.g. always a local.
    Fixed(u8, Loc),
    /// A 1-based string-table index: 0 prints `none`, otherwise the 0-based entry.
    Index1(Loc),
    /// A value whose owner a flag bit chooses: `(byte, mask, owner if clear, owner if set,
    /// value)`. A literal owner prints as a plain number, e.g. `anim: 12` or `anim: param[1]`.
    Choice(u8, u8, u8, u8, Loc),
    /// A value whose owner a mode byte chooses: `(mode byte, owner byte, value)`. Mode 0 is a
    /// literal, 1 a parameter, 2 a local; any other mode takes the owner from the owner byte.
    /// Maxis writes mode 3 and the owner, so that is the decoded form; nodes using the short
    /// modes print raw.
    Mode(u8, u8, Loc),
    /// Up to this many data-owner values as owner-first triples at these offsets; trailing
    /// zero triples are left out.
    Args(&'static [u8]),
}

/// When a field is present.
#[derive(Debug, Clone, Copy)]
pub enum When {
    Always,
    /// Iff this bit is set. The bit belongs to the field: writing the field sets it.
    Bit(u8, u8),
    /// Iff this bit is clear; another field owns the bit.
    Unset(u8, u8),
    /// If the named earlier field has one of these values.
    In(&'static str, &'static [u32]),
    /// If the named earlier field is present and has none of these values.
    NotIn(&'static str, &'static [u32]),
    /// If the named earlier field is at least this value, e.g. `0x8000` for a negative word.
    AtLeast(&'static str, u32),
    /// If any of these hold. Presence bits inside don't belong to the field.
    Any(&'static [When]),
    /// If all of these hold. Presence bits inside don't belong to the field.
    All(&'static [When]),
}

impl When {
    fn holds(&self, ops: &Operands, fields: &[Field], values: &[Option<Value>]) -> bool {
        match *self {
            Self::Always => true,
            Self::Bit(o, m) => ops[o as usize] & m != 0,
            Self::Unset(o, m) => ops[o as usize] & m == 0,
            Self::In(name, set) => earlier(fields, values, name).is_some_and(|n| set.contains(&n)),
            Self::NotIn(name, set) => earlier(fields, values, name).is_some_and(|n| !set.contains(&n)),
            Self::AtLeast(name, min) => earlier(fields, values, name).is_some_and(|n| n >= min),
            Self::Any(conditions) => conditions.iter().any(|c| c.holds(ops, fields, values)),
            Self::All(conditions) => conditions.iter().all(|c| c.holds(ops, fields, values)),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Field {
    pub name: &'static str,
    pub kind: Kind,
    pub when: When,
    /// Left out of the printed form at its zero value.
    pub optional: bool,
    /// For a field with its own presence bit: the value it is left out at. The field is then
    /// written when absent, as `name: none`.
    pub implied: Option<DataRef>,
    /// For a number: the value it is left out at, and takes when not given.
    pub default: Option<u32>,
    /// The game never reads it. It stays in the description so `.sasm` keeps every byte.
    pub ignored: bool,
}

pub const fn field(name: &'static str, kind: Kind) -> Field {
    Field {
        name,
        kind,
        when: When::Always,
        optional: false,
        implied: None,
        default: None,
        ignored: false,
    }
}

pub const fn flag(name: &'static str, byte: u8, mask: u8) -> Field {
    field(name, Kind::Flag(byte, mask))
}

impl Field {
    pub const fn opt(mut self) -> Self {
        self.optional = true;
        self
    }

    pub const fn implied(mut self, value: DataRef) -> Self {
        self.implied = Some(value);
        self
    }

    pub const fn default(mut self, value: u32) -> Self {
        self.default = Some(value);
        self
    }

    pub const fn when(mut self, when: When) -> Self {
        self.when = when;
        self
    }

    pub const fn ignored(mut self) -> Self {
        self.ignored = true;
        self
    }
}

/// Operand bits a primitive's handler may read that no field covers, and when.
#[derive(Debug, Clone, Copy)]
pub struct Extra {
    pub byte: u8,
    pub mask: u8,
    pub when: When,
}

pub const fn extra(byte: u8, mask: u8) -> Extra {
    Extra {
        byte,
        mask,
        when: When::Always,
    }
}

impl Extra {
    pub const fn when(mut self, when: When) -> Self {
        self.when = when;
        self
    }
}

/// A primitive's operand description: field lists by minimum node version.
#[derive(Debug)]
pub struct PrimSpec {
    pub opcode: u8,
    pub variants: &'static [(u8, &'static [Field])],
}

impl PrimSpec {
    pub fn fields(&self, node_version: u8) -> &'static [Field] {
        self.variants
            .iter()
            .rev()
            .find(|(min, _)| *min <= node_version)
            .map_or(&[], |(_, f)| f)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Num(u32),
    Flag(bool),
    Ref(DataRef),
    Refs(Vec<DataRef>),
}

impl Value {
    fn is_zero(&self) -> bool {
        match self {
            Self::Num(v) => *v == 0,
            Self::Flag(f) => !f,
            Self::Ref(r) => *r == DataRef::default(),
            Self::Refs(r) => r.is_empty(),
        }
    }
}

/// A decoded primitive: its description and a value per field (`None` when absent).
#[derive(Debug, Clone)]
pub struct Prim {
    pub opcode: u8,
    pub fields: &'static [Field],
    pub values: Vec<Option<Value>>,
}

impl PartialEq for Prim {
    fn eq(&self, other: &Self) -> bool {
        self.opcode == other.opcode
            && self
                .fields
                .iter()
                .map(|f| f.name)
                .eq(other.fields.iter().map(|f| f.name))
            && self.values == other.values
    }
}

impl Eq for Prim {}

/// The numeric value of an earlier, present field.
fn earlier(fields: &[Field], values: &[Option<Value>], name: &str) -> Option<u32> {
    fields
        .iter()
        .zip(values)
        .find(|(g, _)| g.name == name)
        .and_then(|(_, v)| match v {
            Some(Value::Num(n)) => Some(*n),
            _ => None,
        })
}

fn owner_value(ops: &Operands, owner: u8, loc: Loc) -> DataRef {
    DataRef::new(ops[owner as usize], loc.read(ops) as u16)
}

impl Prim {
    pub fn decode(spec: &'static PrimSpec, node_version: u8, ops: &Operands) -> Self {
        let fields = spec.fields(node_version);
        let mut values: Vec<Option<Value>> = Vec::with_capacity(fields.len());
        for f in fields {
            let present = f.when.holds(ops, fields, &values);
            values.push(present.then(|| match f.kind {
                Kind::Num(l)
                | Kind::Signed(l)
                | Kind::Scaled(l, _)
                | Kind::Hex(l)
                | Kind::Enum(l, _)
                | Kind::Index1(l) => Value::Num(l.read(ops)),
                Kind::Fixed(_, l) => Value::Num(l.read(ops)),
                Kind::Flag(o, m) => Value::Flag(ops[o as usize] & m != 0),
                Kind::Owner(o, l) => Value::Ref(owner_value(ops, o, l)),
                Kind::Choice(o, m, clear, set, l) => {
                    let owner = if ops[o as usize] & m != 0 { set } else { clear };
                    Value::Ref(DataRef::new(owner, l.read(ops) as u16))
                }
                Kind::Mode(mode, owner, l) => {
                    let owner = match ops[mode as usize] {
                        0 => LITERAL,
                        1 => PARAM,
                        2 => LOCAL,
                        _ => ops[owner as usize],
                    };
                    Value::Ref(DataRef::new(owner, l.read(ops) as u16))
                }
                Kind::Args(slots) => {
                    let mut refs: Vec<_> = slots.iter().map(|&s| owner_value(ops, s, Loc::Word(s + 1))).collect();
                    while refs.last() == Some(&DataRef::default()) {
                        refs.pop();
                    }
                    Value::Refs(refs)
                }
            }));
        }
        Self {
            opcode: spec.opcode,
            fields,
            values,
        }
    }

    pub fn encode(&self) -> Operands {
        let mut ops = [0; 16];
        for (f, v) in self.fields.iter().zip(&self.values) {
            let Some(v) = v else { continue };
            if let When::Bit(o, m) = f.when {
                ops[o as usize] |= m;
            }
            match (f.kind, v) {
                (Kind::Flag(o, m), Value::Flag(true)) => ops[o as usize] |= m,
                (Kind::Owner(o, l), Value::Ref(r)) => {
                    ops[o as usize] = r.owner;
                    l.write(&mut ops, r.value as u32);
                }
                (Kind::Mode(mode, owner, l), Value::Ref(r)) => {
                    ops[mode as usize] = 3;
                    ops[owner as usize] = r.owner;
                    l.write(&mut ops, r.value as u32);
                }
                (Kind::Choice(o, m, _, set, l), Value::Ref(r)) => {
                    if r.owner == set {
                        ops[o as usize] |= m;
                    }
                    l.write(&mut ops, r.value as u32);
                }
                (Kind::Args(slots), Value::Refs(refs)) => {
                    for (&s, r) in slots.iter().zip(refs) {
                        ops[s as usize] = r.owner;
                        Loc::Word(s + 1).write(&mut ops, r.value as u32);
                    }
                }
                (
                    Kind::Num(l)
                    | Kind::Signed(l)
                    | Kind::Scaled(l, _)
                    | Kind::Hex(l)
                    | Kind::Enum(l, _)
                    | Kind::Index1(l)
                    | Kind::Fixed(_, l),
                    Value::Num(n),
                ) => l.write(&mut ops, *n),
                _ => {}
            }
        }
        ops
    }

    /// Bits outside every present field. A presence bit belongs to its field even when the
    /// field is absent.
    pub fn unused_mask(&self) -> Mask {
        let mut covered = [0u8; 16];
        for (f, v) in self.fields.iter().zip(&self.values) {
            if let When::Bit(o, m) = f.when {
                covered[o as usize] |= m;
            }
            if v.is_none() {
                continue;
            }
            match f.kind {
                Kind::Num(l)
                | Kind::Signed(l)
                | Kind::Scaled(l, _)
                | Kind::Hex(l)
                | Kind::Enum(l, _)
                | Kind::Index1(l)
                | Kind::Fixed(_, l) => l.cover(&mut covered),
                Kind::Flag(o, m) => covered[o as usize] |= m,
                Kind::Owner(o, l) => {
                    covered[o as usize] = 0xFF;
                    l.cover(&mut covered);
                }
                Kind::Mode(mode, owner, l) => {
                    covered[mode as usize] = 0xFF;
                    covered[owner as usize] = 0xFF;
                    l.cover(&mut covered);
                }
                Kind::Choice(o, m, _, _, l) => {
                    covered[o as usize] |= m;
                    l.cover(&mut covered);
                }
                Kind::Args(slots) => {
                    for &s in slots {
                        covered[s as usize..s as usize + 3].fill(0xFF);
                    }
                }
            }
        }
        covered.map(|c| !c)
    }

    /// Bits outside every present field that the game may read: every such bit for a
    /// primitive whose handler hasn't been checked, otherwise only its listed extra reads
    /// ([`crate::prims::extra_reads`]).
    pub fn unknown_mask(&self, node_version: u8, ops: &Operands) -> Mask {
        let unused = self.unused_mask();
        let Some(extras) = crate::prims::extra_reads(self.opcode, node_version) else {
            return unused;
        };
        let mut read = [0u8; 16];
        for e in extras {
            if e.when.holds(ops, self.fields, &self.values) {
                read[e.byte as usize] |= e.mask;
            }
        }
        std::array::from_fn(|i| unused[i] & read[i])
    }

    /// A present field's value.
    pub fn value(&self, name: &str) -> Option<&Value> {
        self.fields
            .iter()
            .zip(&self.values)
            .find(|(f, _)| f.name == name)?
            .1
            .as_ref()
    }

    /// The data a present field names: an owner field's reference, or a fixed-owner field's
    /// value in its owner.
    pub fn data_ref(&self, name: &str) -> Option<DataRef> {
        let (f, v) = self.fields.iter().zip(&self.values).find(|(f, _)| f.name == name)?;
        match (f.kind, v.as_ref()?) {
            (_, Value::Ref(r)) => Some(*r),
            (Kind::Fixed(owner, _), Value::Num(n)) => Some(DataRef::new(owner, *n as u16)),
            _ => None,
        }
    }

    /// Every present field with its value as `.sasm` shows it, flags as `true` or `false`, the
    /// fields the game stores but doesn't read left out.
    pub fn shown_fields(&self, cx: Context) -> Vec<(&'static str, String)> {
        self.fields
            .iter()
            .zip(&self.values)
            .filter(|(f, _)| !f.ignored)
            .filter_map(|(f, v)| {
                let text = match v.as_ref()? {
                    Value::Flag(b) => b.to_string(),
                    v => show(f.kind, v, cx),
                };
                Some((f.name, text))
            })
            .collect()
    }

    /// `(name: value, flag, …)`, with the names `cx` gives.
    pub fn args(&self, cx: Context) -> String {
        self.shown_args(cx, false)
    }

    /// [`Self::args`] without the fields the game stores but doesn't read.
    pub fn args_read(&self, cx: Context) -> String {
        self.shown_args(cx, true)
    }

    fn shown_args(&self, cx: Context, skip_ignored: bool) -> String {
        let mut parts = Vec::new();
        for (f, v) in self.fields.iter().zip(&self.values) {
            if skip_ignored && f.ignored {
                continue;
            }
            let Some(v) = v else {
                if f.implied.is_some() {
                    parts.push(format!("{}: none", f.name));
                }
                continue;
            };
            match v {
                Value::Flag(false) => {}
                Value::Ref(r) if f.implied == Some(*r) => {}
                Value::Num(n) if f.default == Some(*n) => {}
                Value::Flag(true) => parts.push(f.name.to_owned()),
                v if f.optional && v.is_zero() => {}
                v => parts.push(format!("{}: {}", f.name, show(f.kind, v, cx))),
            }
        }
        format!("({})", parts.join(", "))
    }

    /// Parses `(name: value, flag, …)` for a primitive and checks that every argument given
    /// survives encoding, i.e. applies to these operands.
    pub fn parse(c: &mut Cursor, spec: &'static PrimSpec, node_version: u8) -> Result<Self, AsmError> {
        let fields = spec.fields(node_version);
        let mut values: Vec<Option<Value>> = vec![None; fields.len()];
        let mut given = Vec::new();
        let mut absent = vec![false; fields.len()];
        c.expect("(")?;
        while !c.eat(")") {
            if !given.is_empty() {
                c.expect(",")?;
            }
            c.skip_ws();
            let at = c.pos();
            let name = c.ident().ok_or_else(|| c.error("expected an argument name"))?;
            let index = fields.iter().position(|f| f.name == name).ok_or_else(|| {
                let names: Vec<_> = fields.iter().map(|f| f.name).collect();
                c.error_at(
                    at,
                    format!("unknown argument `{name}`; expected one of {}", names.join(", ")),
                )
            })?;
            if values[index].is_some() || absent[index] {
                return Err(c.error_at(at, format!("`{name}` given twice")));
            }
            let f = &fields[index];
            let has_value = c.eat(":");
            if has_value && f.implied.is_some() && c.eat_keyword("none") {
                absent[index] = true;
                given.push((index, at));
                continue;
            }
            let value = if has_value {
                parse_value(c, f)?
            } else if matches!(f.kind, Kind::Flag(..)) {
                Value::Flag(true)
            } else {
                return Err(c.error(format!("expected `:` and a value for `{name}`")));
            };
            values[index] = Some(value);
            given.push((index, at));
        }
        for (i, f) in fields.iter().enumerate() {
            if values[i].is_some() || absent[i] {
                continue;
            }
            if let Some(r) = f.implied {
                values[i] = Some(Value::Ref(r));
            } else if let Some(n) = f.default {
                values[i] = Some(Value::Num(n));
            }
        }
        let prim = Self {
            opcode: spec.opcode,
            fields,
            values,
        };
        let decoded = Self::decode(spec, node_version, &prim.encode());
        for (index, at) in given {
            let wanted = prim.values[index].as_ref();
            let got = decoded.values[index].as_ref();
            if got != wanted && !(got.is_none() && wanted == Some(&Value::Flag(false))) {
                return Err(c.error_at(
                    at,
                    format!("`{}` doesn't apply with the other arguments given", fields[index].name),
                ));
            }
        }
        Ok(decoded)
    }
}

fn show(kind: Kind, v: &Value, cx: Context) -> String {
    match (kind, v) {
        (Kind::Choice(..), Value::Ref(r)) if r.owner == LITERAL => r.value.to_string(),
        (_, Value::Ref(r)) => r.show(cx),
        (_, Value::Refs(refs)) => {
            let items: Vec<_> = refs.iter().map(|r| r.show(cx)).collect();
            format!("({})", items.join(", "))
        }
        (Kind::Signed(l), Value::Num(n)) => signed(l, *n).to_string(),
        (Kind::Scaled(l, den), Value::Num(n)) => {
            let v = signed(l, *n);
            let whole = v.unsigned_abs() / den as u64;
            let mut s = format!("{}{whole}", if v < 0 { "-" } else { "" });
            let mut frac = v.unsigned_abs() % den as u64;
            if frac != 0 {
                s.push('.');
                while frac != 0 {
                    frac *= 10;
                    s.push(char::from(b'0' + (frac / den as u64) as u8));
                    frac %= den as u64;
                }
            }
            s
        }
        (Kind::Hex(l), Value::Num(n)) => {
            let mut s = String::new();
            write!(s, "0x{n:0width$X}", width = (l.width() as usize).div_ceil(4)).unwrap();
            s
        }
        (Kind::Enum(_, names), Value::Num(n)) => names
            .iter()
            .find(|(v, _)| v == n)
            .map_or_else(|| n.to_string(), |(_, name)| (*name).to_owned()),
        (Kind::Fixed(owner, _), Value::Num(n)) => DataRef::new(owner, *n as u16).to_string(),
        (Kind::Index1(_), Value::Num(0)) => "none".to_owned(),
        (Kind::Index1(_), Value::Num(n)) => (n - 1).to_string(),
        (_, Value::Num(n)) => n.to_string(),
        (_, Value::Flag(f)) => f.to_string(),
    }
}

/// The value sign-extended from the location's width.
fn signed(l: Loc, n: u32) -> i64 {
    let shift = 64 - l.width();
    ((n as i64) << shift) >> shift
}

fn parse_value(c: &mut Cursor, f: &Field) -> Result<Value, AsmError> {
    c.skip_ws();
    let at = c.pos();
    let fits = |c: &Cursor, loc: Loc, v: i64| -> Result<u32, AsmError> {
        let max = (1i64 << loc.width()) - 1;
        if (0..=max).contains(&v) {
            Ok(v as u32)
        } else {
            Err(c.error_at(at, format!("{v} doesn't fit `{}` (0..={max})", f.name)))
        }
    };
    Ok(match f.kind {
        Kind::Num(l) | Kind::Hex(l) => {
            let v = c.int()?;
            Value::Num(fits(c, l, v)?)
        }
        Kind::Signed(l) => {
            let v = c.int_in(-(1 << (l.width() - 1)), (1 << l.width()) - 1)?;
            Value::Num(v as u32 & ((1 << l.width()) - 1))
        }
        Kind::Scaled(l, den) => {
            let v = c.scaled(den as i64)?;
            let half = 1i64 << (l.width() - 1);
            if !(-half..half).contains(&v) {
                return Err(c.error_at(at, format!("`{}` is out of range", f.name)));
            }
            Value::Num(v as u32 & ((1 << l.width()) - 1))
        }
        Kind::Enum(l, names) => match c.peek_ident() {
            Some(name) => {
                let (v, _) = names
                    .iter()
                    .find(|(_, n)| *n == name)
                    .ok_or_else(|| c.error_at(at, format!("unknown value `{name}` for `{}`", f.name)))?;
                c.ident();
                Value::Num(fits(c, l, *v as i64)?)
            }
            None => {
                let v = c.int()?;
                Value::Num(fits(c, l, v)?)
            }
        },
        Kind::Flag(..) => {
            return Err(c.error_at(at, format!("`{}` is a flag; write it without a value", f.name)));
        }
        Kind::Owner(_, l) => {
            let r = DataRef::parse(c)?;
            fits(c, l, r.value as i64)?;
            Value::Ref(r)
        }
        Kind::Fixed(owner, l) => {
            let r = DataRef::parse(c)?;
            if r.owner != owner {
                return Err(c.error_at(at, format!("`{}` takes {}", f.name, DataRef::new(owner, 0))));
            }
            Value::Num(fits(c, l, r.value as i64)?)
        }
        Kind::Index1(l) => {
            if c.eat_keyword("none") {
                Value::Num(0)
            } else {
                let v = c.int()?;
                Value::Num(fits(c, l, v + 1)?)
            }
        }
        Kind::Mode(_, _, l) => {
            let r = DataRef::parse(c)?;
            fits(c, l, r.value as i64)?;
            Value::Ref(r)
        }
        Kind::Choice(_, _, clear, set, l) => {
            let r = if matches!(c.peek(), Some(ch) if ch.is_ascii_digit()) {
                let v = c.int()?;
                DataRef::new(LITERAL, fits(c, l, v)? as u16)
            } else {
                DataRef::parse(c)?
            };
            if r.owner != clear && r.owner != set {
                return Err(c.error_at(
                    at,
                    format!(
                        "`{}` takes {} or {}",
                        f.name,
                        DataRef::new(clear, 0),
                        DataRef::new(set, 0)
                    ),
                ));
            }
            fits(c, l, r.value as i64)?;
            Value::Ref(r)
        }
        Kind::Args(slots) => {
            c.expect("(")?;
            let mut refs = Vec::new();
            while !c.eat(")") {
                if !refs.is_empty() {
                    c.expect(",")?;
                }
                if refs.len() == slots.len() {
                    return Err(c.error(format!("at most {} values", slots.len())));
                }
                refs.push(DataRef::parse(c)?);
            }
            while refs.last() == Some(&DataRef::default()) {
                refs.pop();
            }
            Value::Refs(refs)
        }
    })
}
