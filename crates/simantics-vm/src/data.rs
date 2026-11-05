//! Data-owner access: reading and writing the values operands name.
//!
//! Confirmed (`docs/research/r3-vm-runtime.md`): temps 0–7 (error 2 outside), params and locals
//! within the frame's counts (error 8), the missing-stack-object errors 10 and 21, constants
//! (error 46), literals and constants read-only (error 19), every word wraps to 16 bits,
//! motives are floats clamped to ±100 on Sims only (error 28) and read rounded half away from
//! zero. Owners whose meaning isn't confirmed (semi-attributes, type attributes, another
//! thread's temps, slots, rooms, neighbours, arrays, tokens, advertisements, definitions) and
//! indices past the modelled arrays are unmodelled.

use simantics_asm::operands::Expr;
use simantics_asm::owner::{CONST, CONST_TEMP, DataRef, LITERAL, LOCAL, PARAM, STACK_ID, TEMP};

use crate::error::Error;
use crate::program::Program;
use crate::thread::{Frame, Thread};
use crate::world::{ID_FIELD, ObjectId, World};

const MY_ATTR: u8 = 0x00;
const STACK_ATTR: u8 = 0x01;
const MY_DATA: u8 = 0x03;
const STACK_DATA: u8 = 0x04;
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
            // Error 10 without a stack object is **inferred** (owner 0x16 isn't in the
            // confirmed list); the param index raises 8 like any param read.
            STACK_ATTR_PARAM => {
                let stack = self.stack(10)?;
                Place::Attr(stack, self.param(v as usize)? as u16 as usize)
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
            Place::Attr(id, i) => {
                let a = self.object(id).attrs.get(i).copied();
                a.ok_or_else(|| Self::out_of_range("attribute", i))?
            }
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
            Place::Data(_, i) if i == ID_FIELD as usize => {
                return Err(Error::unmodelled("writing an object's ID field"));
            }
            Place::Temp(i) => &mut self.thread.temps[i],
            Place::Param(i) => self.frame_mut().params.get_mut(i).ok_or(Error::Vm(8))?,
            Place::Local(i) => self.frame_mut().locals.get_mut(i).ok_or(Error::Vm(8))?,
            Place::Attr(id, i) => {
                let a = self.world.object_mut(id).attrs.get_mut(i);
                a.ok_or_else(|| Self::out_of_range("attribute", i))?
            }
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

    /// The reference one word past `r`, for Assign 32bit Value. The game raises 19 or 120 when
    /// either side isn't two writable words; which one when is not known.
    pub(crate) fn next_word(r: DataRef) -> Result<DataRef, Error> {
        match r.owner {
            LITERAL | CONST | CONST_TEMP | STACK_ID => Err(Error::unmodelled(
                "a 32-bit copy with a side that isn't two writable words",
            )),
            _ => Ok(DataRef::new(r.owner, r.value.wrapping_add(1))),
        }
    }

    /// Runs an Expression node, giving its exit.
    pub(crate) fn expression(&mut self, e: &Expr) -> Result<bool, Error> {
        crate::expr::run(self, e)
    }
}
