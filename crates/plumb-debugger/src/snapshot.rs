//! Reading a VM thread's state: its frame stack, temps and iteration counter, for the snapshot of
//! a VM error. The layouts are in `docs/debugger.md`'s sources; everything is read through
//! [`Memory`], so the walk is host-tested against a fake memory.
//!
//! Nothing here assumes the memory is valid: every read can fail, and a frame that can't be read
//! ends the walk with the snapshot marked truncated.

use std::collections::HashMap;

use plumb_debugger_protocol::{FrameSnapshot, MAX_FRAMES};

/// The game's memory, 32-bit addresses.
pub trait Memory {
    /// Fills `out` from `address`, or fails without faulting.
    fn read(&self, address: u32, out: &mut [u8]) -> bool;

    /// The GUID of the object definition a tree table belongs to, if `table` is a tree table.
    fn owner_guid(&self, table: u32) -> Option<u32>;

    fn u8(&self, address: u32) -> Option<u8> {
        let mut bytes = [0; 1];
        self.read(address, &mut bytes).then_some(bytes[0])
    }

    fn u16(&self, address: u32) -> Option<u16> {
        let mut bytes = [0; 2];
        self.read(address, &mut bytes).then(|| u16::from_le_bytes(bytes))
    }

    fn u32(&self, address: u32) -> Option<u32> {
        let mut bytes = [0; 4];
        self.read(address, &mut bytes).then(|| u32::from_le_bytes(bytes))
    }
}

// Thread layout.
const THREAD_ITERATIONS: u32 = 0x0c;
/// The frame pointer vector: begin at +0x1C, end at +0x20.
const THREAD_FRAMES_BEGIN: u32 = 0x1c;
const THREAD_FRAMES_END: u32 = 0x20;
/// A pointer to the 8 temps.
const THREAD_TEMPS: u32 = 0x30;

/// A frame as the game holds it.
pub struct Frame {
    pub tree: u16,
    pub tree_flag: bool,
    pub node: u16,
    pub stack_object: u16,
    pub state: u32,
    pub objects: [u16; 3],
    pub tree_table: u32,
    pub params: Vec<u16>,
    pub locals: Vec<u16>,
}

/// The frame at `frame`: tree ID and flag, node, stack object, state, three object IDs, tree table,
/// and the params and locals vectors.
pub fn read_frame(memory: &dyn Memory, frame: u32) -> Option<Frame> {
    let tree = memory.u16(frame + 0x08)?;
    Some(Frame {
        tree: tree & 0x7fff,
        tree_flag: tree & 0x8000 != 0,
        node: memory.u16(frame + 0x0c)?,
        stack_object: memory.u16(frame + 0x0a)?,
        state: memory.u32(frame + 0x10)?,
        objects: [
            memory.u16(frame + 0x18)?,
            memory.u16(frame + 0x1a)?,
            memory.u16(frame + 0x1c)?,
        ],
        tree_table: memory.u32(frame + 0x20)?,
        params: read_words(memory, frame + 0x24, memory.u8(frame + 0x15)?)?,
        locals: read_words(memory, frame + 0x30, memory.u8(frame + 0x14)?)?,
    })
}

/// A `vector<u16>` (begin, end, capacity), at most `count` values.
fn read_words(memory: &dyn Memory, vector: u32, count: u8) -> Option<Vec<u16>> {
    let begin = memory.u32(vector)?;
    let end = memory.u32(vector + 4)?;
    let length = (end.saturating_sub(begin) / 2).min(count as u32);
    (0..length).map(|i| memory.u16(begin + 2 * i)).collect()
}

/// The thread's frame pointer vector: where it ends, and how many frames it holds.
fn frame_vector(memory: &dyn Memory, thread: u32) -> Option<(u32, u32)> {
    let begin = memory.u32(thread + THREAD_FRAMES_BEGIN)?;
    let end = memory.u32(thread + THREAD_FRAMES_END)?;
    (end >= begin).then(|| (end, (end - begin) / 4))
}

/// Number of frames on a thread.
pub fn depth(memory: &dyn Memory, thread: u32) -> Option<u32> {
    frame_vector(memory, thread).map(|(_, depth)| depth)
}

/// The top frame of a thread.
pub fn top_frame(memory: &dyn Memory, thread: u32) -> Option<u32> {
    let (end, depth) = frame_vector(memory, thread)?;
    (depth > 0).then_some(())?;
    memory.u32(end - 4)
}

/// The thread's 8 temps.
pub fn temps(memory: &dyn Memory, thread: u32) -> Option<[u16; 8]> {
    let at = memory.u32(thread + THREAD_TEMPS)?;
    let mut temps = [0; 8];
    for (i, temp) in temps.iter_mut().enumerate() {
        *temp = memory.u16(at + 2 * i as u32)?;
    }
    Some(temps)
}

/// What a thread held when it was captured.
#[derive(Debug, PartialEq, Eq)]
pub struct Captured {
    /// The thread's frame count.
    pub depth: u32,
    pub iterations: u32,
    pub temps: [u16; 8],
    /// Top first, at most [`MAX_FRAMES`].
    pub frames: Vec<FrameSnapshot>,
    /// Whether `frames` is shorter than `depth`: the cap, or a frame that couldn't be read.
    pub frames_truncated: bool,
}

/// Reads the thread's frames (top first), temps and iteration counter. Whatever can't be read
/// comes back as zero or missing, never as an error: a snapshot of a broken thread is still worth
/// having.
pub fn capture(memory: &dyn Memory, thread: u32) -> Captured {
    let iterations = memory.u32(thread + THREAD_ITERATIONS).unwrap_or(0);
    let temps = temps(memory, thread).unwrap_or([0; 8]);
    let Some((end, depth)) = frame_vector(memory, thread) else {
        return Captured {
            depth: 0,
            iterations,
            temps,
            frames: Vec::new(),
            frames_truncated: true,
        };
    };
    let mut guids: HashMap<u32, Option<u32>> = HashMap::new();
    let mut frames = Vec::new();
    for i in 0..depth.min(MAX_FRAMES as u32) {
        let Some(frame) = memory
            .u32(end - 4 * (i + 1))
            .and_then(|pointer| read_frame(memory, pointer))
        else {
            break;
        };
        let owner_guid = *guids
            .entry(frame.tree_table)
            .or_insert_with(|| memory.owner_guid(frame.tree_table));
        frames.push(FrameSnapshot {
            tree: frame.tree,
            tree_flag: frame.tree_flag,
            node: frame.node,
            state: frame.state,
            stack_object: frame.stack_object,
            objects: frame.objects,
            owner_guid,
            params: frame.params,
            locals: frame.locals,
        });
    }
    Captured {
        depth,
        iterations,
        temps,
        frames_truncated: (frames.len() as u32) < depth,
        frames,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// Memory as a set of little-endian bytes at addresses, and tree tables with GUIDs.
    #[derive(Default)]
    struct Fake {
        bytes: HashMap<u32, u8>,
        guids: HashMap<u32, u32>,
        guid_calls: Cell<u32>,
    }

    impl Fake {
        fn put(&mut self, address: u32, bytes: &[u8]) {
            for (i, byte) in bytes.iter().enumerate() {
                self.bytes.insert(address + i as u32, *byte);
            }
        }

        fn put16(&mut self, address: u32, value: u16) {
            self.put(address, &value.to_le_bytes());
        }

        fn put32(&mut self, address: u32, value: u32) {
            self.put(address, &value.to_le_bytes());
        }

        /// A frame at `at` with its params and locals vectors stored after it.
        fn frame(&mut self, at: u32, tree: u16, node: u16, table: u32, params: &[u16], locals: &[u16]) {
            self.put16(at + 0x08, tree);
            self.put16(at + 0x0a, 0);
            self.put16(at + 0x0c, node);
            self.put32(at + 0x10, 7);
            self.put(at + 0x14, &[locals.len() as u8, params.len() as u8]);
            for (i, id) in [145u16, 146, 4].into_iter().enumerate() {
                self.put16(at + 0x18 + 2 * i as u32, id);
            }
            self.put32(at + 0x20, table);
            for (vector, values) in [(at + 0x24, params), (at + 0x30, locals)] {
                let data = at + 0x100 + (vector - at);
                self.put32(vector, data);
                self.put32(vector + 4, data + 2 * values.len() as u32);
                for (i, value) in values.iter().enumerate() {
                    self.put16(data + 2 * i as u32, *value);
                }
            }
        }

        /// A thread at `at` whose frame pointer vector lists `frames`, bottom first.
        fn thread(&mut self, at: u32, frames: &[u32], temps: [u16; 8]) {
            let vector = at + 0x1000;
            self.put32(at + 0x0c, 17);
            self.put32(at + 0x1c, vector);
            self.put32(at + 0x20, vector + 4 * frames.len() as u32);
            for (i, frame) in frames.iter().enumerate() {
                self.put32(vector + 4 * i as u32, *frame);
            }
            self.put32(at + 0x30, at + 0x2000);
            for (i, temp) in temps.into_iter().enumerate() {
                self.put16(at + 0x2000 + 2 * i as u32, temp);
            }
        }
    }

    impl Memory for Fake {
        fn read(&self, address: u32, out: &mut [u8]) -> bool {
            for (i, byte) in out.iter_mut().enumerate() {
                match self.bytes.get(&(address + i as u32)) {
                    Some(value) => *byte = *value,
                    None => return false,
                }
            }
            true
        }

        fn owner_guid(&self, table: u32) -> Option<u32> {
            self.guid_calls.set(self.guid_calls.get() + 1);
            self.guids.get(&table).copied()
        }
    }

    const THREAD: u32 = 0x1d0d_a008;
    const TABLE: u32 = 0x1d0e_0000;

    #[test]
    fn two_frames_top_first() {
        let mut memory = Fake::default();
        memory.frame(0x10_0000, 0x0F20, 3, TABLE, &[], &[5]);
        memory.frame(0x20_0000, 0x0F21, 2, TABLE, &[11, 22], &[3]);
        memory.thread(THREAD, &[0x10_0000, 0x20_0000], [7, 9, 0, 0, 0, 0, 0, 0xFFFF]);
        memory.guids.insert(TABLE, 0x50C2_FC01);
        let captured = capture(&memory, THREAD);
        assert_eq!(captured.depth, 2);
        assert_eq!(captured.iterations, 17);
        assert_eq!(captured.temps, [7, 9, 0, 0, 0, 0, 0, 0xFFFF]);
        assert!(!captured.frames_truncated);
        let top = &captured.frames[0];
        assert_eq!((top.tree, top.node), (0x0F21, 2));
        assert_eq!(
            (top.params.as_slice(), top.locals.as_slice()),
            (&[11, 22][..], &[3][..])
        );
        assert_eq!(top.objects, [145, 146, 4]);
        assert_eq!(top.state, 7);
        assert_eq!(top.owner_guid, Some(0x50C2_FC01));
        let caller = &captured.frames[1];
        assert_eq!(
            (caller.tree, caller.node, caller.locals.as_slice()),
            (0x0F20, 3, &[5][..])
        );
        assert!(caller.params.is_empty());
    }

    #[test]
    fn the_flag_bit_is_split_off_the_tree_id() {
        let mut memory = Fake::default();
        memory.frame(0x10_0000, 0x8F21, 0xFFFD, TABLE, &[], &[]);
        memory.thread(THREAD, &[0x10_0000], [0; 8]);
        let captured = capture(&memory, THREAD);
        assert_eq!((captured.frames[0].tree, captured.frames[0].tree_flag), (0x0F21, true));
        assert_eq!(captured.frames[0].node, 0xFFFD);
    }

    #[test]
    fn a_table_is_asked_once_per_snapshot() {
        let mut memory = Fake::default();
        for i in 0..5u32 {
            memory.frame(0x10_0000 + i * 0x1000, 0x0F20 + i as u16, 0, TABLE, &[], &[]);
        }
        let frames: Vec<u32> = (0..5).map(|i| 0x10_0000 + i * 0x1000).collect();
        memory.thread(THREAD, &frames, [0; 8]);
        let captured = capture(&memory, THREAD);
        assert_eq!(captured.frames.len(), 5);
        assert_eq!(memory.guid_calls.get(), 1);
        // Not a tree table the plugin knows: no GUID, and the frame is still there.
        assert!(captured.frames.iter().all(|f| f.owner_guid.is_none()));
    }

    #[test]
    fn deep_stacks_are_capped() {
        let mut memory = Fake::default();
        let count = MAX_FRAMES as u32 + 6;
        let frames: Vec<u32> = (0..count).map(|i| 0x10_0000 + i * 0x1000).collect();
        for (i, &at) in frames.iter().enumerate() {
            memory.frame(at, i as u16, i as u16, TABLE, &[], &[]);
        }
        memory.thread(THREAD, &frames, [0; 8]);
        let captured = capture(&memory, THREAD);
        assert_eq!(captured.depth, count);
        assert_eq!(captured.frames.len(), MAX_FRAMES);
        assert!(captured.frames_truncated);
        // Top first: the last frame pushed leads.
        assert_eq!(captured.frames[0].tree, (count - 1) as u16);
        assert_eq!(captured.frames[MAX_FRAMES - 1].tree, (count - MAX_FRAMES as u32) as u16);
    }

    #[test]
    fn an_unreadable_frame_ends_the_walk() {
        let mut memory = Fake::default();
        memory.frame(0x10_0000, 0x0F20, 3, TABLE, &[], &[]);
        // The middle frame's pointer points nowhere; the top one is fine.
        memory.frame(0x30_0000, 0x0F22, 0, TABLE, &[], &[]);
        memory.thread(THREAD, &[0x10_0000, 0x99_0000, 0x30_0000], [1; 8]);
        let captured = capture(&memory, THREAD);
        assert_eq!(captured.depth, 3);
        assert_eq!(captured.frames.len(), 1);
        assert_eq!(captured.frames[0].tree, 0x0F22);
        assert!(captured.frames_truncated);
        assert_eq!(captured.temps, [1; 8]);
    }

    #[test]
    fn an_unreadable_thread_gives_an_empty_truncated_snapshot() {
        let memory = Fake::default();
        let captured = capture(&memory, THREAD);
        assert_eq!(
            captured,
            Captured {
                depth: 0,
                iterations: 0,
                temps: [0; 8],
                frames: Vec::new(),
                frames_truncated: true
            }
        );
    }

    #[test]
    fn an_empty_stack_is_not_truncated() {
        let mut memory = Fake::default();
        memory.thread(THREAD, &[], [0; 8]);
        let captured = capture(&memory, THREAD);
        assert_eq!(captured.depth, 0);
        assert!(captured.frames.is_empty() && !captured.frames_truncated);
        assert_eq!(top_frame(&memory, THREAD), None);
        assert_eq!(depth(&memory, THREAD), Some(0));
    }

    #[test]
    fn a_reversed_vector_is_unreadable() {
        let mut memory = Fake::default();
        memory.put32(THREAD + 0x1c, 0x2000);
        memory.put32(THREAD + 0x20, 0x1000);
        assert_eq!(depth(&memory, THREAD), None);
        assert!(capture(&memory, THREAD).frames_truncated);
    }

    #[test]
    fn counts_bound_the_params_and_locals() {
        let mut memory = Fake::default();
        memory.frame(0x10_0000, 1, 0, TABLE, &[1, 2, 3], &[4, 5, 6]);
        // The frame says 1 param and 2 locals; the vectors hold more.
        memory.put(0x10_0000 + 0x14, &[2, 1]);
        memory.thread(THREAD, &[0x10_0000], [0; 8]);
        let frame = &capture(&memory, THREAD).frames[0];
        assert_eq!(
            (frame.params.as_slice(), frame.locals.as_slice()),
            (&[1][..], &[4, 5][..])
        );
    }

    #[test]
    fn the_top_frame_is_the_vectors_last() {
        let mut memory = Fake::default();
        memory.thread(THREAD, &[0x10_0000, 0x20_0000], [0; 8]);
        assert_eq!(top_frame(&memory, THREAD), Some(0x20_0000));
        assert_eq!(depth(&memory, THREAD), Some(2));
    }
}
