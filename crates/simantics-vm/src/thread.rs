use std::sync::Arc;

use simantics_ir::Tree;

use crate::program::DefId;
use crate::world::ObjectId;

/// A pushed tree.
#[derive(Debug, Clone)]
pub struct Frame {
    pub tree_id: u16,
    /// The game looks the tree up through the table at every step; the interpreter keeps it.
    pub tree: Arc<Tree>,
    pub table: DefId,
    pub node: u16,
    /// The primitive state word: zero when a node starts. A multi-tick primitive keeps its
    /// progress here, and a non-zero value makes the node run again when a frame it pushed
    /// returns.
    pub state: u16,
    pub stack_object: ObjectId,
    pub params: Vec<i16>,
    pub locals: Vec<i16>,
    /// The exit of the frame this one pushed, for a node that runs again to read it.
    pub returned: Option<bool>,
}

/// An object's thread: its frames, the 8 temps every frame shares, and the iteration counter.
#[derive(Debug, Clone, Default)]
pub struct Thread {
    pub temps: [i16; 8],
    pub frames: Vec<Frame>,
    pub iterations: u32,
}

impl Thread {
    pub fn is_idle(&self) -> bool {
        self.frames.is_empty()
    }
}
