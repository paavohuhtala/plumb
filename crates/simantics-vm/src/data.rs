//! Data-owner access: reading and writing the values operands name.
//!
//! Confirmed (`docs/research/r3-vm-runtime.md`): temps 0–7 (error 2 outside), params and locals
//! within the frame's counts (error 8), the missing-stack-object errors 10 and 21, constants
//! (error 46), literals and constants read-only (error 19), every word wraps to 16 bits,
//! motives are floats clamped to ±100 on Sims only (error 28) and read rounded half away from
//! zero, attributes past the object's count (error 6), object data 11 as a plain field, object
//! arrays' iterators and elements (error 109), semi-attributes without a GLOB (error 6) and type
//! attributes past the definition's count (error 64). Owners whose meaning isn't confirmed
//! (other semi-attributes and type attributes, another thread's temps, slots, rooms,
//! neighbours, tokens, advertisements, definitions) and indices past the modelled arrays are
//! unmodelled.

use simantics_asm::operands::Expr;
use simantics_asm::owner::{CONST, CONST_TEMP, DataRef, LITERAL, LOCAL, PARAM, STACK_ID, TEMP};

use crate::error::Error;
use crate::program::Program;
use crate::thread::{Frame, Thread};
use crate::world::{ObjectId, World};

const MY_ATTR: u8 = 0x00;
const STACK_ATTR: u8 = 0x01;
const MY_DATA: u8 = 0x03;
const STACK_DATA: u8 = 0x04;
const MY_SEMI_ATTR: u8 = 0x02;
const STACK_SEMI_ATTR: u8 = 0x05;
const GLOBAL: u8 = 0x06;
const TEMP_TEMP: u8 = 0x0B;
const MY_MOTIVE: u8 = 0x0E;
const STACK_MOTIVE: u8 = 0x0F;
const STACK_MOTIVE_TEMP: u8 = 0x11;
const MY_PERSON: u8 = 0x12;
const STACK_PERSON: u8 = 0x13;
const STACK_ATTR_PARAM: u8 = 0x16;
const MY_PERSON_TEMP: u8 = 0x1E;
const STACK_PERSON_TEMP: u8 = 0x1F;
const MY_TYPE_ATTR: u8 = 0x24;
const STACK_TYPE_ATTR: u8 = 0x25;
const MY_ARRAY_INDEX: u8 = 0x29;
const STACK_ARRAY_INDEX: u8 = 0x2A;
const MY_ARRAY_DATA: u8 = 0x2B;
const STACK_ARRAY_DATA: u8 = 0x2C;
const MY_ARRAY_ELEMENT: u8 = 0x2D;
const STACK_ARRAY_ELEMENT: u8 = 0x2E;
const STACK_SEMI_ATTR_PARAM: u8 = 0x32;

/// What a thread's running primitive sees: the world, its object, its thread and top frame.
pub struct Cx<'a> {
    pub program: &'a Program,
    pub world: &'a mut World,
    /// The object whose thread runs (Me).
    pub me: ObjectId,
    pub thread: &'a mut Thread,
}

/// Where a reference's value lives.
enum Place {
    Temp(usize),
    Param(usize),
    Local(usize),
    StackId,
    Attr(ObjectId, usize),
    Data(ObjectId, usize),
    Global(usize),
    PersonData(ObjectId, usize),
    Motive(ObjectId, usize),
    /// An object array's iterator, by array.
    ArrayIndex(ObjectId, usize),
    /// An object array's element, by array and index.
    Element(ObjectId, usize, usize),
    /// A literal or constant's value: readable, not writable.
    Value(i16),
}

impl Cx<'_> {
    pub fn frame(&self) -> &Frame {
        self.thread.frames.last().expect("a running thread has a frame")
    }

    pub fn frame_mut(&mut self) -> &mut Frame {
        self.thread.frames.last_mut().expect("a running thread has a frame")
    }

    pub fn stack_object(&self) -> ObjectId {
        self.frame().stack_object
    }

    fn temp_index(&self, i: u16) -> Result<usize, Error> {
        if i < 8 { Ok(i as usize) } else { Err(Error::Vm(2)) }
    }

    /// The temp a temp-indexed owner names: the value of temp `i`.
    fn temp_value(&self, i: u16) -> Result<u16, Error> {
        Ok(self.thread.temps[self.temp_index(i)?] as u16)
    }

    /// The stack object, for owners that raise `code` without one.
    fn stack(&self, code: u16) -> Result<ObjectId, Error> {
        let id = self.stack_object();
        if self.world.objects.contains_key(&id) {
            Ok(id)
        } else {
            Err(Error::Vm(code))
        }
    }

    fn place(&self, r: DataRef) -> Result<Place, Error> {
        let v = r.value;
        Ok(match r.owner {
            LITERAL => Place::Value(v as i16),
            TEMP => Place::Temp(self.temp_index(v)?),
            TEMP_TEMP => Place::Temp(self.temp_index(self.temp_value(v)?)?),
            PARAM => Place::Param(v as usize),
            LOCAL => Place::Local(v as usize),
            STACK_ID if v != 0 => return Err(Error::Vm(15)),
            STACK_ID => Place::StackId,
            MY_ATTR => Place::Attr(self.me, v as usize),
            STACK_ATTR => Place::Attr(self.stack(10)?, v as usize),
            // The param index raises 8 like any param read.
            STACK_ATTR_PARAM => {
                let stack = self
                    .stack(10)
                    .map_err(|_| Error::unmodelled("stack.attr[param] without a stack object, which hangs the game"))?;
                Place::Attr(stack, self.param(v as usize)? as u16 as usize)
            }
            // A definition without a GLOB has no semi-attributes; that the stack object's
            // owners raise 6 like Me's is **inferred**.
            MY_SEMI_ATTR | STACK_SEMI_ATTR | STACK_SEMI_ATTR_PARAM => {
                let id = if r.owner == MY_SEMI_ATTR {
                    self.me
                } else {
                    self.stack(10)?
                };
                if self.program.def(self.object(id).def).semi.is_some() {
                    return Err(Error::unmodelled("semi-attributes"));
                }
                return Err(Error::Vm(6));
            }
            // Error 10 without a stack object is **inferred**.
            MY_TYPE_ATTR | STACK_TYPE_ATTR => {
                let id = if r.owner == MY_TYPE_ATTR {
                    self.me
                } else {
                    self.stack(10)?
                };
                if v as usize >= self.program.def(self.object(id).def).type_attributes {
                    return Err(Error::Vm(64));
                }
                return Err(Error::unmodelled("type attributes"));
            }
            MY_ARRAY_INDEX | STACK_ARRAY_INDEX => {
                let id = self.array_owner(r.owner == MY_ARRAY_INDEX, v)?;
                Place::ArrayIndex(id, v as usize)
            }
            MY_ARRAY_DATA | STACK_ARRAY_DATA => {
                let id = self.array_owner(r.owner == MY_ARRAY_DATA, v)?;
                let i = self.object(id).array_index[v as usize];
                self.element(id, v as usize, i)?
            }
            MY_ARRAY_ELEMENT | STACK_ARRAY_ELEMENT => {
                let id = self.array_owner(r.owner == MY_ARRAY_ELEMENT, v)?;
                self.element(id, v as usize, self.thread.temps[0])?
            }
            MY_DATA => Place::Data(self.me, v as usize),
            STACK_DATA => Place::Data(self.stack(10)?, v as usize),
            GLOBAL => Place::Global(v as usize),
            MY_MOTIVE => Place::Motive(self.me, v as usize),
            STACK_MOTIVE => Place::Motive(self.stack(21)?, v as usize),
            STACK_MOTIVE_TEMP => Place::Motive(self.stack(21)?, self.temp_value(v)? as usize),
            MY_PERSON => Place::PersonData(self.me, v as usize),
            STACK_PERSON => Place::PersonData(self.stack(21)?, v as usize),
            MY_PERSON_TEMP => Place::PersonData(self.me, self.temp_value(v)? as usize),
            STACK_PERSON_TEMP => Place::PersonData(self.stack(21)?, self.temp_value(v)? as usize),
            CONST | CONST_TEMP => Place::Value(self.constant(r)?),
            o => return Err(Error::unmodelled(format!("data owner {o:#04X}"))),
        })
    }

    /// The object whose array `a` an array owner names. Which errors a missing stack object or
    /// array raise isn't known.
    fn array_owner(&self, me: bool, a: u16) -> Result<ObjectId, Error> {
        let id = if me {
            self.me
        } else {
            self.stack(10)
                .map_err(|_| Error::unmodelled("a stack object's array without a stack object"))?
        };
        if a as usize >= self.object(id).arrays.len() {
            return Err(Error::unmodelled("an array owner past the object's arrays"));
        }
        Ok(id)
    }

    /// Element `i` of an object's array; outside it, the iterator's -1 included, raises 109.
    fn element(&self, id: ObjectId, a: usize, i: i16) -> Result<Place, Error> {
        if i < 0 || i as usize >= self.object(id).arrays[a].len() {
            return Err(Error::Vm(109));
        }
        Ok(Place::Element(id, a, i as usize))
    }

    fn param(&self, i: usize) -> Result<i16, Error> {
        self.frame().params.get(i).copied().ok_or(Error::Vm(8))
    }

    fn constant(&self, r: DataRef) -> Result<i16, Error> {
        let (scope, instance, entry) = r.constant().expect("a constant owner");
        let Some(scope) = scope else {
            return Err(Error::unmodelled("constant with the unscoped code"));
        };
        let entry = match entry {
            Some(e) => e,
            None => self.temp_value(r.value & 7)?,
        };
        self.program.constant(self.frame().table, scope, instance, entry)
    }

    fn object(&self, id: ObjectId) -> &crate::world::Object {
        &self.world.objects[&id]
    }

    fn person(&self, id: ObjectId) -> Result<&crate::world::Person, Error> {
        self.object(id).person.as_ref().ok_or(Error::Vm(28))
    }

    fn out_of_range(what: &str, i: usize) -> Error {
        Error::unmodelled(format!("{what} {i} past the modelled ones"))
    }

    /// A motive's stored float, or `None` if `r` isn't a motive.
    pub(crate) fn motive(&self, r: DataRef) -> Result<Option<(ObjectId, usize, f32)>, Error> {
        match self.place(r)? {
            Place::Motive(id, i) => {
                let m = self.person(id)?.motives.get(i).copied();
                let m = m.ok_or_else(|| Self::out_of_range("motive", i))?;
                Ok(Some((id, i, m)))
            }
            _ => Ok(None),
        }
    }

    pub(crate) fn set_motive(&mut self, id: ObjectId, i: usize, value: f32) {
        let p = self.world.object_mut(id).person.as_mut().expect("checked by motive()");
        p.motives[i] = value.clamp(-100.0, 100.0);
    }

    /// Reads the value `r` names.
    pub fn read(&self, r: DataRef) -> Result<i16, Error> {
        Ok(match self.place(r)? {
            Place::Value(v) => v,
            Place::Temp(i) => self.thread.temps[i],
            Place::Param(i) => self.param(i)?,
            Place::Local(i) => self.frame().locals.get(i).copied().ok_or(Error::Vm(8))?,
            Place::StackId => self.stack_object(),
            Place::Attr(id, i) => self.object(id).attrs.get(i).copied().ok_or(Error::Vm(6))?,
            Place::Data(id, i) => {
                let d = self.object(id).data.get(i).copied();
                d.ok_or_else(|| Self::out_of_range("object data field", i))?
            }
            Place::Global(i) => {
                let g = self.world.globals.get(i).copied();
                g.ok_or_else(|| Self::out_of_range("global", i))?
            }
            Place::PersonData(id, i) => {
                let d = self.person(id)?.data.get(i).copied();
                d.ok_or_else(|| Self::out_of_range("person data field", i))?
            }
            Place::Motive(id, i) => {
                let m = self.person(id)?.motives.get(i).copied();
                m.ok_or_else(|| Self::out_of_range("motive", i))?.round() as i16
            }
            Place::ArrayIndex(id, a) => self.object(id).array_index[a],
            Place::Element(id, a, i) => self.object(id).arrays[a][i],
        })
    }

    /// Writes `value` where `r` names.
    pub fn write(&mut self, r: DataRef, value: i16) -> Result<(), Error> {
        let slot: &mut i16 = match self.place(r)? {
            Place::Value(_) => return Err(Error::Vm(19)),
            Place::Motive(id, i) => {
                self.motive(r)?;
                self.set_motive(id, i, value as f32);
                return Ok(());
            }
            Place::StackId => {
                self.frame_mut().stack_object = value;
                return Ok(());
            }
            Place::Temp(i) => &mut self.thread.temps[i],
            Place::Param(i) => self.frame_mut().params.get_mut(i).ok_or(Error::Vm(8))?,
            Place::Local(i) => self.frame_mut().locals.get_mut(i).ok_or(Error::Vm(8))?,
            Place::Attr(id, i) => self.world.object_mut(id).attrs.get_mut(i).ok_or(Error::Vm(6))?,
            Place::ArrayIndex(id, a) => &mut self.world.object_mut(id).array_index[a],
            Place::Element(id, a, i) => &mut self.world.object_mut(id).arrays[a][i],
            Place::Data(id, i) => {
                let d = self.world.object_mut(id).data.get_mut(i);
                d.ok_or_else(|| Self::out_of_range("object data field", i))?
            }
            Place::Global(i) => {
                let g = self.world.globals.get_mut(i);
                g.ok_or_else(|| Self::out_of_range("global", i))?
            }
            Place::PersonData(id, i) => {
                let p = self.world.object_mut(id).person.as_mut().ok_or(Error::Vm(28))?;
                p.data
                    .get_mut(i)
                    .ok_or_else(|| Self::out_of_range("person data field", i))?
            }
        };
        *slot = value;
        Ok(())
    }

    /// The reference one word past `r`, for Assign 32bit Value; `None` when `r` doesn't start
    /// two words: a literal, a constant, the stack object register or temp 7. That other owners
    /// past their ends raise the owner's own error is **inferred**.
    pub(crate) fn next_word(r: DataRef) -> Option<DataRef> {
        match (r.owner, r.value) {
            (LITERAL | CONST | CONST_TEMP | STACK_ID, _) | (TEMP, 7..) => None,
            _ => Some(DataRef::new(r.owner, r.value.wrapping_add(1))),
        }
    }

    /// Runs an Expression node, giving its exit.
    pub(crate) fn expression(&mut self, e: &Expr) -> Result<bool, Error> {
        crate::expr::run(self, e)
    }
}
