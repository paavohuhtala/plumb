//! Building a [`Program`] from game resources: object definitions from OBJDs with their GLOBs'
//! semi-global groups and their OBJfs, and the BHAVs and BCONs, keyed the way the resource
//! manager keys them. The caller supplies the resources that win the override stack.

use std::collections::HashMap;

use plumb_core::TypeId;
use plumb_resources::bcon::Bcon;
use plumb_resources::bhav::Bhav;
use plumb_resources::glob::Glob;
use plumb_resources::objd::{Objd, field};
use plumb_resources::objf::Objf;
use simantics_ir::Tree;

use crate::program::{Def, EntryPoint, Program};

/// One resource: its key and decompressed contents.
#[derive(Debug, Clone, Copy)]
pub struct Resource<'a> {
    pub type_id: TypeId,
    pub group: u32,
    pub instance: u32,
    pub data: &'a [u8],
}

/// What loading skipped.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LoadReport {
    pub defs: usize,
    pub trees: usize,
    pub constants: usize,
    /// Resources that didn't parse, by key.
    pub unreadable: Vec<(TypeId, u32, u32)>,
}

impl Program {
    /// Loads object definitions with their OBJfs, trees and constants. A definition's
    /// semi-global group comes from a GLOB in its group; the game takes the first one it finds,
    /// here the one with the lowest instance (**inferred** order). Its OBJf has the OBJD's
    /// group and instance.
    pub fn load<'a>(resources: impl IntoIterator<Item = Resource<'a>>) -> (Self, LoadReport) {
        let mut program = Program::new();
        let mut report = LoadReport::default();
        let mut objds = Vec::new();
        let mut globs: HashMap<u32, (u32, Option<u32>)> = HashMap::new();
        let mut objfs: HashMap<(u32, u32), Vec<EntryPoint>> = HashMap::new();
        for r in resources {
            let unreadable = |report: &mut LoadReport| report.unreadable.push((r.type_id, r.group, r.instance));
            match r.type_id {
                TypeId::BHAV => match Bhav::parse(r.data) {
                    Ok(bhav) if r.instance <= u16::MAX as u32 => {
                        program.add_tree(r.group, r.instance as u16, Tree::from_bhav(&bhav));
                        report.trees += 1;
                    }
                    Ok(_) => {}
                    Err(_) => unreadable(&mut report),
                },
                TypeId::BCON => match Bcon::parse(r.data) {
                    Ok(bcon) if r.instance <= u16::MAX as u32 => {
                        program.add_bcon(r.group, r.instance as u16, bcon.values);
                        report.constants += 1;
                    }
                    Ok(_) => {}
                    Err(_) => unreadable(&mut report),
                },
                TypeId::GLOB => match Glob::parse(r.data) {
                    Ok(glob) => {
                        let entry = globs.entry(r.group).or_insert((u32::MAX, None));
                        if r.instance < entry.0 {
                            *entry = (r.instance, glob.semiglobal_group());
                        }
                    }
                    Err(_) => unreadable(&mut report),
                },
                TypeId::OBJF => match Objf::parse(r.data) {
                    Ok(objf) => {
                        let entries = objf.hooks.iter().map(|h| EntryPoint {
                            action: h.action,
                            check: h.guard,
                        });
                        objfs.insert((r.group, r.instance), entries.collect());
                    }
                    Err(_) => unreadable(&mut report),
                },
                TypeId::OBJD => match Objd::parse(r.data) {
                    Ok(objd) => objds.push((r.group, r.instance, objd)),
                    Err(_) => unreadable(&mut report),
                },
                _ => {}
            }
        }
        for (group, instance, objd) in objds {
            let mut def = Def::new(objd.guid(), group, globs.get(&group).and_then(|g| g.1));
            def.functions = objfs.get(&(group, instance)).cloned().unwrap_or_default();
            def.attributes = objd.fields[field::NUM_ATTRIBUTES] as usize;
            def.arrays = objd.fields[field::NUM_OBJECT_ARRAYS] as usize;
            def.type_attributes = objd.fields.get(field::NUM_TYPE_ATTRIBUTES).map_or(0, |&n| n as usize);
            def.original_guid = objd.field_u32(field::ORIGINAL_GUID);
            program.add_def(def);
            report.defs += 1;
        }
        (program, report)
    }
}
