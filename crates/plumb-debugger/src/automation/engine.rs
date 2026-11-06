//! Engine entry points that automation calls or hooks, with bytes that identify them in the
//! Ultimate Collection executable. Behaviour and addresses: `docs/research/game-automation.md`.
//!
//! Everything here except [`verify`] must run on the game's main thread.

use std::ffi::CStr;

use crate::game::expect_bytes;

/// Starts an intro movie: `thiscall(intro state, &name, 1) -> bool started`. Its only callers are
/// the intro's two movies; when it returns false the intro moves on, as when the file is missing.
pub const MOVIE_START: usize = 0x005a_f9c6;
const MOVIE_START_BYTES: [u8; 8] = [0xb8, 0xd6, 0x86, 0x14, 0x01, 0xe8, 0x9c, 0xce];

/// The cheat service's `0x4A490E00` interface, cached by the game: `fastcall() -> interface`.
/// Slot 0x1C runs one console line.
const CHEAT_SERVICE: usize = 0x00cd_4260;
const CHEAT_SERVICE_BYTES: [u8; 8] = [0x51, 0xa1, 0x80, 0x86, 0x49, 0x01, 0x85, 0xc0];
const CHEAT_RUN_LINE: usize = 0x1c;

/// The game's `operator new`: `cdecl(size) -> memory`.
const OPERATOR_NEW: usize = 0x0040_126d;
const OPERATOR_NEW_BYTES: [u8; 5] = [0xe9, 0xb1, 0xd6, 0x00, 0x00];
/// The standard message's constructor: `thiscall(memory) -> message` (0x2C bytes, refcount 0).
const MESSAGE_CONSTRUCT: usize = 0x0040_fb17;
const MESSAGE_CONSTRUCT_BYTES: [u8; 10] = [0x8b, 0xc1, 0x33, 0xc9, 0xc7, 0x00, 0xc8, 0x41, 0x1d, 0x01];
const MESSAGE_ADD_REF: usize = 0x04;
const MESSAGE_RELEASE: usize = 0x08;
const MESSAGE_SET_TYPE: usize = 0x14;
const MESSAGE_SET_DATA1: usize = 0x2c;
const MESSAGE_SET_DATA2: usize = 0x40;
/// The framework's message server, cached: `fastcall() -> server`. Slot 0x10 posts `(message, 0)`.
const MESSAGE_SERVER: usize = 0x00ec_1d3f;
const MESSAGE_SERVER_BYTES: [u8; 10] = [0x55, 0x8b, 0xec, 0x51, 0x83, 0x3d, 0xe0, 0xc3, 0x4a, 0x01];
const MESSAGE_POST: usize = 0x10;

/// The game state machine, cached: `cdecl() -> manager`. Slot 0x14 returns the current state ID.
const GAME_MANAGER: usize = 0x0079_9b65;
const GAME_MANAGER_BYTES: [u8; 8] = [0xa1, 0xc0, 0x90, 0x48, 0x01, 0x85, 0xc0, 0x75];
const GAME_STATE: usize = 0x14;

/// The simulation clock, cached: `cdecl() -> clock`. Slot 0x54 returns the speed (2 normal,
/// 3 fast, 4 ultra) and slot 0x68 whether the game is paused.
const SIM_CLOCK: usize = 0x0079_9b80;
const SIM_CLOCK_BYTES: [u8; 8] = [0xa1, 0xc4, 0x90, 0x48, 0x01, 0x85, 0xc0, 0x75];
const SIM_SPEED: usize = 0x54;
const SIM_PAUSED: usize = 0x68;

/// Opens the notice about expansion packs without an associated sub-neighbourhood, when a
/// neighbourhood view loads: `thiscall(view)`, result unused by its two callers.
pub const PACK_NOTICE: usize = 0x0061_b646;
const PACK_NOTICE_BYTES: [u8; 10] = [0xb8, 0xf4, 0xfd, 0x14, 0x01, 0xe8, 0x1c, 0x12, 0x84, 0x00];

/// The lot mode manager (system service `0xE92DB716`), cached: `fastcall() -> manager`.
/// Slot 0x64 sets the mode: `thiscall(manager, mode, 1)`.
const MODE_MANAGER: usize = 0x0079_9a38;
const MODE_MANAGER_BYTES: [u8; 10] = [0x55, 0x8b, 0xec, 0x51, 0x83, 0x3d, 0xa4, 0x90, 0x48, 0x01];
pub const MODE_SET: usize = 0x64;

/// Checks every address above before anything is called or hooked.
pub fn verify() -> Result<(), String> {
    expect_bytes("intro movie start", MOVIE_START, &MOVIE_START_BYTES)?;
    expect_bytes("pack notice", PACK_NOTICE, &PACK_NOTICE_BYTES)?;
    expect_bytes("cheat service", CHEAT_SERVICE, &CHEAT_SERVICE_BYTES)?;
    expect_bytes("operator new", OPERATOR_NEW, &OPERATOR_NEW_BYTES)?;
    expect_bytes("message constructor", MESSAGE_CONSTRUCT, &MESSAGE_CONSTRUCT_BYTES)?;
    expect_bytes("message server", MESSAGE_SERVER, &MESSAGE_SERVER_BYTES)?;
    expect_bytes("game manager", GAME_MANAGER, &GAME_MANAGER_BYTES)?;
    expect_bytes("simulation clock", SIM_CLOCK, &SIM_CLOCK_BYTES)?;
    expect_bytes("mode manager", MODE_MANAGER, &MODE_MANAGER_BYTES)
}

/// The function in slot `offset` of an object's vtable.
unsafe fn slot(object: usize, offset: usize) -> usize {
    unsafe { *((*(object as *const usize)) as *const usize).add(offset / 4) }
}

type Getter = unsafe extern "C" fn() -> usize;
type FastGetter = unsafe extern "fastcall" fn(usize) -> usize;
type Method0 = unsafe extern "thiscall" fn(usize) -> usize;
type Method1 = unsafe extern "thiscall" fn(usize, usize) -> usize;
type Method2 = unsafe extern "thiscall" fn(usize, usize, usize) -> usize;

unsafe fn call_getter(address: usize) -> usize {
    unsafe { std::mem::transmute::<usize, Getter>(address)() }
}

unsafe fn call_fast_getter(address: usize) -> usize {
    unsafe { std::mem::transmute::<usize, FastGetter>(address)(0) }
}

unsafe fn call0(object: usize, offset: usize) -> usize {
    unsafe { std::mem::transmute::<usize, Method0>(slot(object, offset))(object) }
}

unsafe fn call1(object: usize, offset: usize, a: usize) -> usize {
    unsafe { std::mem::transmute::<usize, Method1>(slot(object, offset))(object, a) }
}

unsafe fn call2(object: usize, offset: usize, a: usize, b: usize) -> usize {
    unsafe { std::mem::transmute::<usize, Method2>(slot(object, offset))(object, a, b) }
}

/// Runs one cheat console line, as typed into the console. Output goes to the console and its log.
pub fn run_cheat(line: &CStr) -> Result<(), String> {
    unsafe {
        let service = call_fast_getter(CHEAT_SERVICE);
        if service == 0 {
            return Err("the cheat service isn't running yet".into());
        }
        call1(service, CHEAT_RUN_LINE, line.as_ptr() as usize);
    }
    Ok(())
}

/// Posts a standard framework message, as the UI's key bindings do.
pub fn post_message(kind: u32, data1: u32, data2: u32) -> Result<(), String> {
    unsafe {
        let server = call_fast_getter(MESSAGE_SERVER);
        if server == 0 {
            return Err("the message server isn't running yet".into());
        }
        let new: unsafe extern "C" fn(usize) -> usize = std::mem::transmute(OPERATOR_NEW);
        let memory = new(0x2c);
        if memory == 0 {
            return Err("out of memory".into());
        }
        let construct: Method0 = std::mem::transmute(MESSAGE_CONSTRUCT);
        let message = construct(memory);
        call0(message, MESSAGE_ADD_REF);
        call1(message, MESSAGE_SET_TYPE, kind as usize);
        call1(message, MESSAGE_SET_DATA1, data1 as usize);
        call1(message, MESSAGE_SET_DATA2, data2 as usize);
        call2(server, MESSAGE_POST, message, 0);
        call0(message, MESSAGE_RELEASE);
    }
    Ok(())
}

/// Where [`GAME_MANAGER`] caches the state machine (its `mov eax, [0x014890C0]`).
const GAME_MANAGER_CACHE: usize = 0x0148_90c0;

/// The current game state ID, without creating the state machine when it doesn't exist yet.
pub fn game_state_if_created() -> Option<u32> {
    unsafe {
        let manager = *(GAME_MANAGER_CACHE as *const usize);
        (manager != 0).then(|| call0(manager, GAME_STATE) as u32)
    }
}

/// The current game state ID, if the state machine exists yet.
pub fn game_state() -> Option<u32> {
    unsafe {
        let manager = call_getter(GAME_MANAGER);
        (manager != 0).then(|| call0(manager, GAME_STATE) as u32)
    }
}

/// Whether the simulation clock is paused.
pub fn paused() -> Option<bool> {
    unsafe {
        let clock = call_getter(SIM_CLOCK);
        (clock != 0).then(|| call0(clock, SIM_PAUSED) as u8 != 0)
    }
}

/// The clock's speed: 1 normal, 2 fast, 3 ultra.
pub fn speed() -> Option<u32> {
    unsafe {
        let clock = call_getter(SIM_CLOCK);
        (clock != 0).then(|| (call0(clock, SIM_SPEED) as i16 as i32 - 1).max(0) as u32)
    }
}

/// The lot mode manager's set-mode function, to hook.
pub fn mode_setter() -> Option<usize> {
    unsafe {
        let manager = call_fast_getter(MODE_MANAGER);
        (manager != 0).then(|| slot(manager, MODE_SET))
    }
}

/// A NUL-terminated copy of a line for the console.
pub fn c_line(line: &str) -> Result<std::ffi::CString, String> {
    std::ffi::CString::new(line).map_err(|_| "the line contains a NUL character".into())
}
