//! Data-owner references: an owner byte plus a 16-bit value, the operand form most
//! primitives use to name a value. Owner meanings are in `docs/research/primitives.md`; the
//! spellings are specified in `docs/formats/sasm.md`.

use std::fmt::{self, Write as _};

use crate::asm::AsmError;
use crate::cursor::Cursor;
use crate::fields::{self, FieldTable};
use crate::names::{ENTRY_POINTS, MOTIVES};
use crate::prim::Names;
use crate::symbols::{Context, Scope};

pub const LITERAL: u8 = 0x07;
pub const TEMP: u8 = 0x08;
pub const PARAM: u8 = 0x09;
pub const LOCAL: u8 = 0x19;
pub const STACK_ID: u8 = 0x0A;
pub const CONST: u8 = 0x1A;
pub const CONST_TEMP: u8 = 0x2F;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DataRef {
    pub owner: u8,
    pub value: u16,
}

/// How an owner's value is written after its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    /// `path[v]`
    Plain,
    /// `path[temp[v]]`: the index is read from temp `v`.
    Temp,
    /// `path[param[v]]`
    Param,
    /// `path`; the value must be 0.
    None,
    /// `path[v].index`, `path[v].data`, `path[v][temp[0]]` for object arrays.
    ArrayIndex,
    ArrayData,
    ArrayElement,
}

const OWNERS: &[(u8, &str, Access)] = &[
    (0x00, "me.attr", Access::Plain),
    (0x01, "stack.attr", Access::Plain),
    (0x02, "me.semi_attr", Access::Plain),
    (0x03, "me.data", Access::Plain),
    (0x04, "stack.data", Access::Plain),
    (0x05, "stack.semi_attr", Access::Plain),
    (0x06, "global", Access::Plain),
    (0x08, "temp", Access::Plain),
    (0x09, "param", Access::Plain),
    (0x0A, "stack.id", Access::None),
    (0x0B, "temp", Access::Temp),
    (0x0C, "advert.range", Access::Plain),
    (0x0D, "stack.temp", Access::Plain),
    (0x0E, "me.motive", Access::Plain),
    (0x0F, "stack.motive", Access::Plain),
    (0x10, "stack.slot", Access::Plain),
    (0x11, "stack.motive", Access::Temp),
    (0x12, "me.person", Access::Plain),
    (0x13, "stack.person", Access::Plain),
    (0x14, "me.slot", Access::Plain),
    (0x15, "stack.def", Access::Plain),
    (0x16, "stack.attr", Access::Param),
    (0x17, "room.data", Access::Plain),
    (0x18, "neighbor.data", Access::Plain),
    (0x19, "local", Access::Plain),
    (0x1C, "advert.variance", Access::Plain),
    (0x1D, "advert.min", Access::Plain),
    (0x1E, "me.person", Access::Temp),
    (0x1F, "stack.person", Access::Temp),
    (0x20, "neighbor.person", Access::Plain),
    (0x21, "job.data", Access::Plain),
    (0x22, "hood.data", Access::Plain),
    (0x23, "stack.function", Access::Plain),
    (0x24, "me.type_attr", Access::Plain),
    (0x25, "stack.type_attr", Access::Plain),
    (0x26, "neighbor.def", Access::Plain),
    (0x27, "me.token", Access::Plain),
    (0x28, "stack.token", Access::Plain),
    (0x29, "me.array", Access::ArrayIndex),
    (0x2A, "stack.array", Access::ArrayIndex),
    (0x2B, "me.array", Access::ArrayData),
    (0x2C, "stack.array", Access::ArrayData),
    (0x2D, "me.array", Access::ArrayElement),
    (0x2E, "stack.array", Access::ArrayElement),
    (0x30, "me.slot", Access::Temp),
    (0x31, "stack.slot", Access::Temp),
    (0x32, "stack.semi_attr", Access::Param),
    (0x33, "stack.master_def", Access::Plain),
];

/// Names for an owner's plain values, e.g. `global.hour` for `global[0]`.
fn field_names(owner: u8) -> Option<Names> {
    Some(match owner {
        0x03 | 0x04 => fields::OBJECT_DATA,
        0x06 => fields::GLOBALS,
        0x0C | 0x0E | 0x0F | 0x1C | 0x1D => MOTIVES,
        0x12 | 0x13 | 0x20 => fields::PERSON_DATA,
        0x15 | 0x26 | 0x33 => fields::DEFINITION_FIELDS,
        0x17 => fields::ROOM_DATA,
        0x18 => fields::NEIGHBOR_DATA,
        0x21 => fields::JOB_DATA,
        0x22 => fields::HOOD_DATA,
        0x23 => ENTRY_POINTS,
        0x27 | 0x28 => fields::TOKEN_DATA,
        _ => return None,
    })
}

/// Whether an owner's plain values can have names, fixed or from the context.
fn has_names(owner: u8) -> bool {
    matches!(owner, 0x00 | 0x02 | PARAM | LOCAL) || field_names(owner).is_some()
}

/// The name of a plain value: an engine field, or an attribute, parameter or local the
/// context names.
fn plain_name<'c>(owner: u8, value: u16, cx: Context<'c>) -> Option<&'c str> {
    match owner {
        0x00 => cx.symbols.attrs(Scope::Private)?.name(value),
        0x02 => cx.symbols.attrs(Scope::Semiglobal)?.name(value),
        PARAM => cx.frame.params.name(value),
        LOCAL => cx.frame.locals.name(value),
        _ => name_of(field_names(owner)?, value),
    }
}

fn plain_value(owner: u8, name: &str, cx: Context) -> Option<u16> {
    match owner {
        0x00 => cx.symbols.attrs(Scope::Private)?.value(name),
        0x02 => cx.symbols.attrs(Scope::Semiglobal)?.value(name),
        PARAM => cx.frame.params.value(name),
        LOCAL => cx.frame.locals.value(name),
        _ => value_of(field_names(owner)?, name),
    }
}

fn name_of(names: Names, value: u16) -> Option<&'static str> {
    names.iter().find(|(v, _)| *v == value as u32).map(|(_, n)| *n)
}

fn value_of(names: Names, name: &str) -> Option<u16> {
    names.iter().find(|(_, n)| *n == name).map(|(v, _)| *v as u16)
}

/// Path heads that take a `.field` part.
const OBJECTS: &[&str] = &["me", "stack", "room", "neighbor", "job", "hood", "advert"];

/// Constant scopes in the order of their 2-bit code, with the instance each one starts at.
const CONST_SCOPES: [(&str, u16); 4] = [
    ("private", 0x1000),
    ("semiglobal", 0x2000),
    ("global", 0x0100),
    ("unscoped", 0),
];

/// A BCON reference unpacked from the value of owner 0x1A or 0x2F.
struct ConstRef {
    scope: usize,
    instance: u16,
    /// Entry index (owner 0x1A) or the temp holding it (owner 0x2F).
    entry: u16,
}

impl ConstRef {
    fn unpack(owner: u8, v: u16) -> Self {
        let scope = ((v >> 13) & 3) as usize;
        let x = v >> 15;
        let (bits, entry) = if owner == CONST {
            (((v >> 7) & 0x3F) | (x << 6), v & 0x7F)
        } else {
            (((v >> 3) & 0x3FF) | (x << 10), v & 7)
        };
        Self {
            scope,
            instance: CONST_SCOPES[scope].1 + bits,
            entry,
        }
    }

    fn pack(&self, owner: u8) -> u16 {
        let bits = self.instance - CONST_SCOPES[self.scope].1;
        let scope = (self.scope as u16) << 13;
        if owner == CONST {
            ((bits >> 6) << 15) | scope | ((bits & 0x3F) << 7) | self.entry
        } else {
            ((bits >> 10) << 15) | scope | ((bits & 0x3FF) << 3) | self.entry
        }
    }
}

impl DataRef {
    pub const fn new(owner: u8, value: u16) -> Self {
        Self { owner, value }
    }

    /// Names for the bits of this value, if it is a known flag field (flag numbers are
    /// 1-based, as Expression's flag operators take them).
    pub fn flag_names(&self) -> Option<Names> {
        let table = match self.owner {
            0x03 | 0x04 => FieldTable::ObjectData,
            0x06 => FieldTable::Globals,
            0x12 | 0x13 | 0x20 => FieldTable::PersonData,
            0x15 | 0x26 | 0x33 => FieldTable::Definition,
            _ => return None,
        };
        fields::FLAG_FIELDS
            .iter()
            .find(|(t, field, _)| *t == table && *field == self.value)
            .map(|(.., names)| *names)
    }

    /// The BCON instance this reference reads, for owners 0x1A and 0x2F.
    pub fn const_instance(&self) -> Option<u16> {
        matches!(self.owner, CONST | CONST_TEMP).then(|| ConstRef::unpack(self.owner, self.value).instance)
    }

    /// The constant this reference reads, for owners 0x1A and 0x2F: the table's scope (`None`
    /// for the unscoped code), its instance, and the entry unless a temp holds it.
    pub fn constant(&self) -> Option<(Option<Scope>, u16, Option<u16>)> {
        if !matches!(self.owner, CONST | CONST_TEMP) {
            return None;
        }
        let r = ConstRef::unpack(self.owner, self.value);
        let scope = [Some(Scope::Private), Some(Scope::Semiglobal), Some(Scope::Global), None][r.scope];
        Some((scope, r.instance, (self.owner == CONST).then_some(r.entry)))
    }

    /// `bcon(scope instance, entry)`, if an operand can hold it.
    pub fn constant_entry(scope: Scope, instance: u16, entry: u16) -> Option<Self> {
        let s = scope as usize;
        let base = CONST_SCOPES[s].1;
        if !(base..base + 0x80).contains(&instance) || entry >= 0x80 {
            return None;
        }
        let r = ConstRef {
            scope: s,
            instance,
            entry,
        };
        Some(Self::new(CONST, r.pack(CONST)))
    }

    pub fn parse(c: &mut Cursor) -> Result<Self, AsmError> {
        if matches!(c.peek(), Some(ch) if ch == '-' || ch.is_ascii_digit()) {
            return Ok(Self::new(LITERAL, c.word()?));
        }
        c.skip_ws();
        let start = c.pos();
        let Some(head) = c.ident() else {
            return Err(c.error("expected a value"));
        };
        let head = if c.aliases.iter().any(|a| a == head) {
            "stack"
        } else {
            head
        };
        match head {
            "bcon" => return parse_const(c),
            "owner" => {
                c.expect("(")?;
                let owner = c.u8()?;
                c.expect(",")?;
                let value = c.word()?;
                c.expect(")")?;
                return Ok(Self::new(owner, value));
            }
            _ => {}
        }
        if !OBJECTS.contains(&head)
            && !OWNERS.iter().any(|(_, p, _)| *p == head)
            && let Some((scope, instance, labels)) = c.symbols.constant_by_name(head)
        {
            let labels = labels.clone();
            return parse_named_const(c, scope, instance, &labels);
        }
        // `semiglobal.tuning[1]`: a constant table named with its scope. `global.name` is a
        // simulator global unless no global has that name.
        if let Some(scope) = Scope::ALL.into_iter().find(|s| s.name() == head) {
            let at = c.pos();
            if c.eat_here(".")
                && let Some(name) = c.ident()
                && (scope != Scope::Global || value_of(fields::GLOBALS, name).is_none())
                && let Some((instance, labels)) = c.symbols.constant_in(scope, name)
            {
                let labels = labels.clone();
                return parse_named_const(c, scope, instance, &labels);
            }
            c.set_pos(at);
            if scope != Scope::Global {
                return Err(c.error_at(start, format!("no single {head} constant table named so")));
            }
        }
        let path = if OBJECTS.contains(&head) {
            if !c.eat_here(".") {
                return Err(c.error(format!("expected `.` after `{head}`")));
            }
            let field = c.ident().ok_or_else(|| c.error("expected a field name"))?;
            format!("{head}.{field}")
        } else {
            head.to_owned()
        };
        if !OWNERS.iter().any(|(_, p, _)| *p == path) {
            return Err(c.error_at(start, format!("unknown value `{path}`")));
        }
        // `path.name` for a named value; other paths leave the `.` to the caller (`.has_flag`).
        let named = OWNERS
            .iter()
            .find(|&&(owner, p, i)| p == path && i == Access::Plain && has_names(owner));
        if let Some(&(owner, ..)) = named
            && c.eat_here(".")
        {
            let name = c.ident().ok_or_else(|| c.error("expected a name"))?;
            let value = plain_value(owner, name, c.context())
                .ok_or_else(|| c.error_at(start, format!("`{path}` has no `{name}` here")))?;
            return Ok(Self::new(owner, value));
        }
        let (index, value) = if c.eat("[") {
            let (mut index, value) = if c.eat_keyword("temp") {
                (Access::Temp, bracketed(c)?)
            } else if c.eat_keyword("param") {
                (Access::Param, bracketed(c)?)
            } else {
                (Access::Plain, c.u16()?)
            };
            c.expect("]")?;
            if path.ends_with(".array") && index == Access::Plain {
                index = if c.eat_here(".index") {
                    Access::ArrayIndex
                } else if c.eat_here(".data") {
                    Access::ArrayData
                } else if c.eat_here("[") {
                    c.expect_keyword("temp")?;
                    if bracketed(c)? != 0 {
                        return Err(c.error("arrays are indexed by temp[0] only"));
                    }
                    c.expect("]")?;
                    Access::ArrayElement
                } else {
                    return Err(c.error("expected `.index`, `.data` or `[temp[0]]`"));
                };
            }
            (index, value)
        } else {
            (Access::None, 0)
        };
        OWNERS
            .iter()
            .find(|(_, p, i)| *p == path && *i == index)
            .map(|(owner, ..)| Self::new(*owner, value))
            .ok_or_else(|| c.error_at(start, format!("`{path}` doesn't take this kind of index")))
    }
}

fn bracketed(c: &mut Cursor) -> Result<u16, AsmError> {
    c.expect("[")?;
    let v = c.u16()?;
    c.expect("]")?;
    Ok(v)
}

/// `table.label`, `table[i]` or `table[temp[i]]` for a constant table the context names.
fn parse_named_const(
    c: &mut Cursor,
    scope: Scope,
    instance: u16,
    labels: &crate::symbols::Table,
) -> Result<DataRef, AsmError> {
    let scope = scope as usize;
    let at = c.pos();
    let (owner, entry, max_entry) = if c.eat_here(".") {
        let name = c.ident().ok_or_else(|| c.error("expected a label"))?;
        let entry = labels
            .value(name)
            .ok_or_else(|| c.error(format!("no constant `{name}` in this table")))?;
        (CONST, entry, 0x80)
    } else {
        c.expect("[")?;
        let r = if c.eat_keyword("temp") {
            (CONST_TEMP, bracketed(c)?, 8)
        } else {
            (CONST, c.u16()?, 0x80)
        };
        c.expect("]")?;
        r
    };
    if entry >= max_entry {
        return Err(c.error(format!("entry must be below {max_entry}")));
    }
    // Owner 0x1A reaches the first 128 tables of a scope, 0x2F the first 2048.
    let base = CONST_SCOPES[scope].1;
    let max_bits = if owner == CONST { 0x80 } else { 0x800 };
    if !(base..base + max_bits).contains(&instance) {
        return Err(c.error_at(at, "this constant table can't be reached this way"));
    }
    let r = ConstRef { scope, instance, entry };
    Ok(DataRef::new(owner, r.pack(owner)))
}

fn parse_const(c: &mut Cursor) -> Result<DataRef, AsmError> {
    c.expect("(")?;
    let scope_name = c.ident().ok_or_else(|| c.error("expected a scope"))?;
    let scope = CONST_SCOPES
        .iter()
        .position(|(name, _)| *name == scope_name)
        .ok_or_else(|| c.error("expected private, semiglobal, global or unscoped"))?;
    c.skip_ws();
    let at = c.pos();
    let instance = c.u16()?;
    c.expect(",")?;
    let (owner, entry, max_bits, max_entry) = if c.eat_keyword("temp") {
        (CONST_TEMP, bracketed(c)?, 0x800, 8)
    } else {
        (CONST, c.u16()?, 0x80, 0x80)
    };
    c.expect(")")?;
    let base = CONST_SCOPES[scope].1;
    if !(base..base + max_bits).contains(&instance) {
        return Err(c.error_at(
            at,
            format!("{scope_name} constants are 0x{base:04X}..0x{:04X}", base + max_bits),
        ));
    }
    if entry >= max_entry {
        return Err(c.error(format!("entry must be below {max_entry}")));
    }
    let r = ConstRef { scope, instance, entry };
    Ok(DataRef::new(owner, r.pack(owner)))
}

impl DataRef {
    /// The spelling, with the names `cx` gives.
    pub fn show(&self, cx: Context) -> String {
        let mut f = String::new();
        let v = self.value;
        match self.owner {
            LITERAL => write!(f, "{}", v as i16),
            owner @ (CONST | CONST_TEMP) => {
                let r = ConstRef::unpack(owner, v);
                let scope = Scope::ALL.get(r.scope).copied();
                let table = scope.and_then(|s| {
                    let (name, qualified) = cx.symbols.constant_table(s, r.instance)?;
                    // `global.name` must not read as a simulator global.
                    if qualified && s == Scope::Global && value_of(fields::GLOBALS, name).is_some() {
                        return None;
                    }
                    Some((
                        s,
                        if qualified {
                            format!("{}.{name}", s.name())
                        } else {
                            name.to_owned()
                        },
                    ))
                });
                match (table, owner) {
                    (Some((s, name)), CONST) => match cx.symbols.constant_label(s, r.instance, r.entry) {
                        Some(label) => write!(f, "{name}.{label}"),
                        None => write!(f, "{name}[{}]", r.entry),
                    },
                    (Some((_, name)), _) => write!(f, "{name}[temp[{}]]", r.entry),
                    (None, _) => {
                        write!(f, "bcon({} 0x{:04X}, ", CONST_SCOPES[r.scope].0, r.instance).unwrap();
                        if owner == CONST {
                            write!(f, "{})", r.entry)
                        } else {
                            write!(f, "temp[{}])", r.entry)
                        }
                    }
                }
            }
            owner => match OWNERS.iter().find(|(o, ..)| *o == owner) {
                Some((_, path, index)) => match index {
                    Access::Plain => match plain_name(owner, v, cx) {
                        Some(name) => write!(f, "{path}.{name}"),
                        None => write!(f, "{path}[{v}]"),
                    },
                    Access::Temp => write!(f, "{path}[temp[{v}]]"),
                    Access::Param => write!(f, "{path}[param[{v}]]"),
                    Access::None if v == 0 => write!(f, "{path}"),
                    Access::None => write!(f, "owner(0x{owner:02X}, {v})"),
                    Access::ArrayIndex => write!(f, "{path}[{v}].index"),
                    Access::ArrayData => write!(f, "{path}[{v}].data"),
                    Access::ArrayElement => write!(f, "{path}[{v}][temp[0]]"),
                },
                None => write!(f, "owner(0x{owner:02X}, {v})"),
            },
        }
        .unwrap();
        f
    }
}

impl fmt::Display for DataRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.show(Context::empty()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> DataRef {
        let mut c = Cursor::new(s);
        let r = DataRef::parse(&mut c).unwrap_or_else(|e| panic!("{s}: {e}"));
        assert!(c.at_end(), "{s}: trailing input");
        r
    }

    #[test]
    fn every_owner_and_value_round_trips() {
        for owner in 0..=0xFF {
            for value in [0, 1, 7, 0x7F, 0x80, 0x1234, 0x7FFF, 0x8000, 0xFFFF] {
                let r = DataRef::new(owner, value);
                let text = r.to_string();
                assert_eq!(parse(&text), r, "{text}");
            }
        }
    }

    #[test]
    fn spellings() {
        assert_eq!(DataRef::new(0x13, 58).to_string(), "stack.person.person_age");
        assert_eq!(DataRef::new(0x13, 0x7FFF).to_string(), "stack.person[32767]");
        assert_eq!(DataRef::new(0x06, 0).to_string(), "global.hour");
        assert_eq!(parse("me.data.category"), DataRef::new(0x03, 0x3B));
        assert_eq!(DataRef::new(0x00, 3).to_string(), "me.attr[3]");
        assert_eq!(DataRef::new(LITERAL, 0xFFFF).to_string(), "-1");
        assert_eq!(DataRef::new(0x0B, 2).to_string(), "temp[temp[2]]");
        assert_eq!(DataRef::new(0x2D, 3).to_string(), "me.array[3][temp[0]]");
        assert_eq!(DataRef::new(STACK_ID, 0).to_string(), "stack.id");
        assert_eq!(DataRef::new(0x40, 9).to_string(), "owner(0x40, 9)");
        // Scope 2 (global), instance bits 5, entry 2.
        let r = DataRef::new(CONST, (2 << 13) | (5 << 7) | 2);
        assert_eq!(r.to_string(), "bcon(global 0x0105, 2)");
        assert_eq!(r.const_instance(), Some(0x0105));
        assert_eq!(
            parse("bcon(private 0x17FF, temp[7])").to_string(),
            "bcon(private 0x17FF, temp[7])"
        );
        assert_eq!(parse("0x10"), DataRef::new(LITERAL, 16));
    }

    #[test]
    fn rejects_bad_forms() {
        for s in [
            "me.bogus[1]",
            "me.data.bogus",
            "me.attr.x",
            "local",
            "me.array[1]",
            "bcon(private 0x0100, 1)",
            "bcon(global 0x0105, 128)",
            "local[-1]",
            "me .attr[1]",
        ] {
            let mut c = Cursor::new(s);
            assert!(DataRef::parse(&mut c).is_err() || !c.at_end(), "{s} should fail");
        }
    }
}
