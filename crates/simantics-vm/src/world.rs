//! The data-only world: objects and the simulator globals.

use std::collections::BTreeMap;

use crate::program::{DefId, Program};
use crate::thread::Thread;

/// An object's ID, as the stack-object register and object data field `0x0B` hold it; 0 is
/// no object.
pub type ObjectId = i16;

/// Object data field holding the object's ID.
pub(crate) const ID_FIELD: u16 = 0x0B;

#[derive(Debug, Clone, Default)]
pub struct Person {
    /// Person data fields (STR# `0xC8`).
    pub data: Vec<i16>,
    /// Motives, stored as floats (`docs/research/r3-vm-runtime.md`, "Values").
    pub motives: Vec<f32>,
}

#[derive(Debug, Clone)]
pub struct Object {
    pub def: DefId,
    pub attrs: Vec<i16>,
    /// Object data fields (STR# `0x8D`); field `0x0B` is the ID.
    pub data: Vec<i16>,
    /// Object arrays by ID (names in STR# `0x118`).
    pub arrays: Vec<Vec<i16>>,
    /// Each array's iterator (`array[a].index`), which names the element `array[a].data`
    /// reads; -1 in a new array.
    pub array_index: Vec<i16>,
    pub person: Option<Person>,
    pub thread: Thread,
    /// The simulator's sleep counter for the object: Notify Stack Object out of Idle sets it
    /// to 0, which ends the Sleep it reads. -1 holds nothing (**inferred**: what the game
    /// starts an object with isn't known).
    pub sleep_counter: i16,
}

#[derive(Debug, Clone)]
pub struct World {
    pub objects: BTreeMap<ObjectId, Object>,
    pub globals: Vec<i16>,
    /// The current household's funds.
    pub funds: i32,
    /// The simulation flag clear, as while the clock is paused (**inferred**): Sleep yields
    /// without counting.
    pub paused: bool,
}

/// Default sizes; the game's are not known, so indices past them are unmodelled.
const OBJECT_DATA_FIELDS: usize = 128;
const GLOBALS: usize = 128;
const PERSON_DATA_FIELDS: usize = 256;
const MOTIVES: usize = 16;
/// An object has at least this many attributes, whatever its definition's count.
const MIN_ATTRIBUTES: usize = 8;

impl Default for World {
    fn default() -> Self {
        Self {
            objects: BTreeMap::new(),
            globals: vec![0; GLOBALS],
            funds: 0,
            paused: false,
        }
    }
}

impl World {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an object with `attrs` zeroed attributes, but at least 8, and returns its ID.
    pub fn add_object(&mut self, def: DefId, attrs: usize) -> ObjectId {
        let id = self.objects.keys().next_back().map_or(1, |&k| k + 1);
        let mut data = vec![0; OBJECT_DATA_FIELDS];
        data[ID_FIELD as usize] = id;
        self.objects.insert(
            id,
            Object {
                def,
                attrs: vec![0; attrs.max(MIN_ATTRIBUTES)],
                data,
                arrays: Vec::new(),
                array_index: Vec::new(),
                person: None,
                thread: Thread::default(),
                sleep_counter: -1,
            },
        );
        id
    }

    /// Adds an object of `def`, with the attributes and arrays its definition declares.
    pub fn instantiate(&mut self, program: &Program, def: DefId) -> ObjectId {
        let d = program.def(def);
        let id = self.add_object(def, d.attributes);
        let o = self.object_mut(id);
        o.arrays = vec![Vec::new(); d.arrays];
        o.array_index = vec![-1; d.arrays];
        id
    }

    /// Adds a Sim: an object with person data and motives.
    pub fn add_person(&mut self, def: DefId, attrs: usize) -> ObjectId {
        let id = self.add_object(def, attrs);
        self.objects.get_mut(&id).expect("just added").person = Some(Person {
            data: vec![0; PERSON_DATA_FIELDS],
            motives: vec![0.0; MOTIVES],
        });
        id
    }

    pub fn object(&self, id: ObjectId) -> &Object {
        &self.objects[&id]
    }

    pub fn object_mut(&mut self, id: ObjectId) -> &mut Object {
        self.objects.get_mut(&id).expect("no such object")
    }
}
