//! `PLUMB_PATCH_SEGMENTS`: a per-key memo for `TSPersist_FindDBSegmentForKey` (`0x740570`).
//!
//! The lookup hashes the key's group (its type for the local group `0x1C0532FA`) to the group's
//! segment list, then asks each segment in order whether it holds the key; each segment takes its
//! own lock to answer. The first segment that holds it wins. With many packages sharing a group,
//! a lookup asks hundreds of segments.
//!
//! - `memo`: while the game is loading (outside the neighbourhood view and lots), the patch
//!   remembers which position in the group's list answered for each key, or that none did. A
//!   remembered position is used only while the list has the same storage and length and still
//!   holds the same segment there, and that segment is asked again, so it costs one segment
//!   lock instead of one per segment. Leaving or entering a loading state forgets everything,
//!   since resources are written outside loading.
//! - `count`: no change; counts lookups, the segments asked and the distinct keys.
//!
//! Both count the lookups made inside the prefetch pump when `PLUMB_PATCH_PREFETCH` is set too.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use minhook::MinHook;
use serde_json::{Value, json};

const VARIABLE: &str = "PLUMB_PATCH_SEGMENTS";
const FIND: usize = 0x0074_0570;
const FIND_BYTES: [u8; 7] = [0x6a, 0xff, 0x68, 0x78, 0xa4, 0x15, 0x01];
const LOCAL_GROUP: u32 = 0x1c05_32fa;
/// The persist manager's lock object, whose vtable has lock at +4 and unlock at +8.
const MANAGER_LOCK: usize = 0x50;
/// The group hash table, a vector of bucket heads.
const GROUP_TABLE: usize = 0x104;
const GROUP_TABLE_END: usize = 0x108;
/// Segment vtable: add a reference, and whether it holds a key.
const SEGMENT_ADD_REF: usize = 0x04;
const SEGMENT_HAS_KEY: usize = 0x50;

type FindFn = unsafe extern "thiscall" fn(usize, *const u32, *mut usize) -> u32;
type Method0 = unsafe extern "thiscall" fn(usize) -> usize;
type Method1 = unsafe extern "thiscall" fn(usize, usize) -> usize;

/// 0 off, 1 memo, 2 count.
static MODE: AtomicU8 = AtomicU8::new(0);
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// Bumped on every state change; entries from an older generation are ignored.
static GENERATION: AtomicU32 = AtomicU32::new(0);
static LOOKUPS: AtomicU64 = AtomicU64::new(0);
static IN_PUMP: AtomicU64 = AtomicU64::new(0);
static ASKED: AtomicU64 = AtomicU64::new(0);
static HITS: AtomicU64 = AtomicU64::new(0);
static NEGATIVE_HITS: AtomicU64 = AtomicU64::new(0);
static STALE: AtomicU64 = AtomicU64::new(0);
static PASSED: AtomicU64 = AtomicU64::new(0);
static TICKS: AtomicU64 = AtomicU64::new(0);
static LONGEST: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy)]
struct Entry {
    generation: u32,
    begin: usize,
    end: usize,
    /// The position that answered, and the segment there, or `None` when none did.
    found: Option<(usize, usize)>,
}

static MEMO: Mutex<Option<HashMap<[u32; 4], Entry>>> = Mutex::new(None);

pub fn enabled() -> bool {
    MODE.load(Ordering::Relaxed) != 0
}

pub fn install() -> Result<Option<String>, String> {
    let (mode, name) = match super::var(VARIABLE).as_deref() {
        None | Some("0") => return Ok(None),
        Some("memo") | Some("1") => (1, "per-key memo while loading"),
        Some("count") => (2, "counting only"),
        Some(v) => return Err(format!("{VARIABLE}={v}: expected memo or count")),
    };
    crate::game::expect_bytes("segment lookup", FIND, &FIND_BYTES)?;
    *MEMO.lock().unwrap_or_else(|e| e.into_inner()) = Some(HashMap::with_capacity(1 << 16));
    unsafe {
        let target = FIND as *mut c_void;
        let original = MinHook::create_hook(target, find_hook as FindFn as *mut c_void)
            .map_err(|status| format!("create hook: {status:?}"))?;
        ORIGINAL.store(original as usize, Ordering::Relaxed);
        MODE.store(mode, Ordering::Relaxed);
        MinHook::enable_hook(target).map_err(|status| format!("enable hook: {status:?}"))?;
    }
    Ok(Some(name.into()))
}

/// Forgets the memo when the game state changes.
pub fn on_state(_state: u32) {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    if let Some(memo) = MEMO.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        memo.clear();
    }
}

unsafe fn slot(object: usize, offset: usize) -> usize {
    unsafe { *((*(object as *const usize)) as *const usize).add(offset / 4) }
}

unsafe fn call0(object: usize, offset: usize) -> usize {
    unsafe { std::mem::transmute::<usize, Method0>(slot(object, offset))(object) }
}

unsafe fn has_key(segment: usize, key: *const u32) -> bool {
    ASKED.fetch_add(1, Ordering::Relaxed);
    unsafe { std::mem::transmute::<usize, Method1>(slot(segment, SEGMENT_HAS_KEY))(segment, key as usize) as u8 != 0 }
}

/// The group's segment list, `[begin, end)`, or `None` if the table doesn't have the group yet.
unsafe fn segments(this: usize, group: u32) -> Option<(usize, usize)> {
    unsafe {
        let table = *((this + GROUP_TABLE) as *const usize);
        let buckets = (*((this + GROUP_TABLE_END) as *const usize)).wrapping_sub(table) / 4;
        if table == 0 || buckets == 0 {
            return None;
        }
        let mut node = *((table + (group as usize % buckets) * 4) as *const usize);
        while node != 0 {
            let fields = node as *const usize;
            if *fields.add(1) as u32 == group {
                return Some((*fields.add(2), *fields.add(3)));
            }
            node = *fields;
        }
        None
    }
}

unsafe extern "thiscall" fn find_hook(this: usize, key: *const u32, out: *mut usize) -> u32 {
    let original: FindFn = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Relaxed)) };
    LOOKUPS.fetch_add(1, Ordering::Relaxed);
    if super::prefetch::in_pump() {
        IN_PUMP.fetch_add(1, Ordering::Relaxed);
    }
    let mode = MODE.load(Ordering::Relaxed);
    if mode != 1 || !super::loading() {
        if mode == 2 {
            unsafe { count(this, key) };
        }
        PASSED.fetch_add(1, Ordering::Relaxed);
        return unsafe { original(this, key, out) };
    }
    let start = super::ticks();
    let lock = this + MANAGER_LOCK;
    unsafe { call0(lock, 4) };
    let result = unsafe { memo_find(this, key, out) };
    unsafe { call0(lock, 8) };
    TICKS.fetch_add(super::ticks() - start, Ordering::Relaxed);
    match result {
        Some(found) => found as u32,
        None => {
            PASSED.fetch_add(1, Ordering::Relaxed);
            unsafe { original(this, key, out) }
        }
    }
}

/// The lookup with the memo, under the manager's lock. `None` leaves it to the game's lookup.
unsafe fn memo_find(this: usize, key: *const u32, out: *mut usize) -> Option<bool> {
    let k = unsafe { [*key, *key.add(1), *key.add(2), *key.add(3)] };
    let group = if k[1] == LOCAL_GROUP { k[0] } else { k[1] };
    let (begin, end) = unsafe { segments(this, group) }?;
    let len = end.wrapping_sub(begin) / 4;
    LONGEST.fetch_max(len, Ordering::Relaxed);
    let generation = GENERATION.load(Ordering::Relaxed);
    let cached = MEMO
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(&k)
        .copied();
    if let Some(entry) = cached.filter(|e| e.generation == generation && e.begin == begin && e.end == end) {
        match entry.found {
            None => {
                NEGATIVE_HITS.fetch_add(1, Ordering::Relaxed);
                return Some(false);
            }
            Some((i, segment)) => {
                if i < len
                    && unsafe { *((begin + i * 4) as *const usize) } == segment
                    && unsafe { has_key(segment, key) }
                {
                    HITS.fetch_add(1, Ordering::Relaxed);
                    unsafe { found(segment, out) };
                    return Some(true);
                }
                STALE.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    let mut answer = None;
    for i in 0..len {
        let segment = unsafe { *((begin + i * 4) as *const usize) };
        if unsafe { has_key(segment, key) } {
            answer = Some((i, segment));
            break;
        }
    }
    if let Some(memo) = MEMO.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        memo.insert(
            k,
            Entry {
                generation,
                begin,
                end,
                found: answer,
            },
        );
    }
    if let Some((_, segment)) = answer {
        unsafe { found(segment, out) };
    }
    Some(answer.is_some())
}

/// What the game's lookup does with the answer: hands out a reference.
unsafe fn found(segment: usize, out: *mut usize) {
    unsafe {
        *out = segment;
        call0(segment, SEGMENT_ADD_REF);
    }
}

/// `count` mode: the list length and the distinct keys, without asking any segment.
unsafe fn count(this: usize, key: *const u32) {
    let k = unsafe { [*key, *key.add(1), *key.add(2), *key.add(3)] };
    let group = if k[1] == LOCAL_GROUP { k[0] } else { k[1] };
    let lock = this + MANAGER_LOCK;
    unsafe { call0(lock, 4) };
    let len = unsafe { segments(this, group) }.map_or(0, |(b, e)| e.wrapping_sub(b) / 4);
    unsafe { call0(lock, 8) };
    LONGEST.fetch_max(len, Ordering::Relaxed);
    ASKED.fetch_add(len as u64, Ordering::Relaxed);
    if let Some(memo) = MEMO.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        memo.entry(k).or_insert(Entry {
            generation: 0,
            begin: 0,
            end: 0,
            found: None,
        });
    }
}

pub fn report() -> Value {
    let mode = ["off", "memo", "count"][MODE.load(Ordering::Relaxed) as usize];
    let keys = MEMO
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map_or(0, HashMap::len);
    json!({
        "mode": mode,
        "lookups": LOOKUPS.load(Ordering::Relaxed),
        "in_prefetch_pump": IN_PUMP.load(Ordering::Relaxed),
        "segments_asked": ASKED.load(Ordering::Relaxed),
        "longest_list": LONGEST.load(Ordering::Relaxed),
        "hits": HITS.load(Ordering::Relaxed),
        "negative_hits": NEGATIVE_HITS.load(Ordering::Relaxed),
        "stale": STALE.load(Ordering::Relaxed),
        "passed_to_game": PASSED.load(Ordering::Relaxed),
        "memo_keys": keys,
        "memo_ms": super::ms(TICKS.load(Ordering::Relaxed)),
    })
}
