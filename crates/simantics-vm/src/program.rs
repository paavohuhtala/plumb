//! The code a world runs: object definitions, whose tree tables resolve tree IDs and constants,
//! and the BHAVs and BCONs by (group, instance).

use std::collections::HashMap;
use std::sync::Arc;

use simantics_asm::AsmError;
use simantics_asm::symbols::Scope;
use simantics_ir::Tree;

use crate::error::Error;

/// The group of global trees and constants.
pub const GLOBAL_GROUP: u32 = 0x7FD4_6CD0;

/// Highest tree ID a call can reach; calls above it raise 17.
const MAX_TREE_ID: u16 = 0x2710;

/// An object definition, as far as its tree table goes: the group it was loaded from and its
/// GLOB's semi-global group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Def {
    pub guid: u32,
    pub group: u32,
    pub semi: Option<u32>,
    /// The definition's OBJf: an action and a check tree per entry point, by entry number.
    /// Shared by every instance; a definition without one has none.
    pub functions: Vec<EntryPoint>,
    /// The definition Test Object Type compares second, when the object's own GUID doesn't
    /// match; presumably a multi-tile object's master (**inferred**). `None` is the
    /// definition itself.
    pub master: Option<DefId>,
    /// The definition's original GUID (OBJD field `0x46`); with flag `0x01` Test Object Type
    /// compares the definition it names first. 0 is none.
    pub original_guid: u32,
    /// Attribute, object array and type attribute counts (OBJD fields `0x3A`, `0x3B` and
    /// `0x5A`). The first two size a new object's attributes (at least 8) and arrays.
    pub attributes: usize,
    pub arrays: usize,
    pub type_attributes: usize,
}

impl Def {
    /// A definition with no entry points.
    pub fn new(guid: u32, group: u32, semi: Option<u32>) -> Self {
        Self {
            guid,
            group,
            semi,
            functions: Vec::new(),
            master: None,
            original_guid: 0,
            attributes: 0,
            arrays: 0,
            type_attributes: 0,
        }
    }
}

/// An OBJf entry: its action tree and its check (guard) tree; 0 is none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EntryPoint {
    pub action: u16,
    pub check: u16,
}

/// An object definition's index in its [`Program`]; also names its tree table.
pub type DefId = usize;

#[derive(Debug, Default, Clone)]
pub struct Program {
    defs: Vec<Def>,
    trees: HashMap<(u32, u16), Arc<Tree>>,
    bcons: HashMap<(u32, u16), Vec<i16>>,
}

impl Program {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_def(&mut self, def: Def) -> DefId {
        self.defs.push(def);
        self.defs.len() - 1
    }

    pub fn def(&self, id: DefId) -> &Def {
        &self.defs[id]
    }

    pub fn def_mut(&mut self, id: DefId) -> &mut Def {
        &mut self.defs[id]
    }

    /// The first definition with this GUID.
    pub fn def_by_guid(&self, guid: u32) -> Option<DefId> {
        self.defs.iter().position(|d| d.guid == guid)
    }

    pub fn add_tree(&mut self, group: u32, id: u16, tree: Tree) {
        self.trees.insert((group, id), Arc::new(tree));
    }

    /// Adds every block of `.sasm` source to `group`.
    pub fn add_sasm(&mut self, group: u32, src: &str) -> Result<(), AsmError> {
        for block in simantics_asm::assemble(src)? {
            self.add_tree(group, block.instance as u16, Tree::from_bhav(&block.bhav));
        }
        Ok(())
    }

    pub fn add_bcon(&mut self, group: u32, id: u16, values: Vec<i16>) {
        self.bcons.insert((group, id), values);
    }

    /// The group an ID's scope selects through `table`.
    fn group(&self, table: DefId, scope: Scope) -> Option<u32> {
        let def = &self.defs[table];
        match scope {
            Scope::Private => Some(def.group),
            Scope::Semiglobal => def.semi,
            Scope::Global => Some(GLOBAL_GROUP),
        }
    }

    /// The tree a call of `id` runs through `table`. A missing tree, an ID outside the call
    /// ranges and a semi-global ID without a GLOB all raise 17.
    pub fn resolve(&self, table: DefId, id: u16) -> Result<Arc<Tree>, Error> {
        let scope = match id {
            0x0100..=0x0FFF => Scope::Global,
            0x1000..=0x1FFF => Scope::Private,
            0x2000..=MAX_TREE_ID => Scope::Semiglobal,
            _ => return Err(Error::Vm(17)),
        };
        self.group(table, scope)
            .and_then(|g| self.trees.get(&(g, id)))
            .cloned()
            .ok_or(Error::Vm(17))
    }

    /// A BCON entry through `table`; a missing table or entry raises 46.
    pub fn constant(&self, table: DefId, scope: Scope, instance: u16, entry: u16) -> Result<i16, Error> {
        self.group(table, scope)
            .and_then(|g| self.bcons.get(&(g, instance)))
            .and_then(|values| values.get(entry as usize).copied())
            .ok_or(Error::Vm(46))
    }
}
