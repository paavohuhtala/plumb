//! Screenshots: a copy of the frame the game is about to present, saved as a PNG.
//!
//! The executable imports `Direct3DCreate9`, so `d3d9.dll` is loaded before the plugin starts. A
//! detour on it hooks `IDirect3D9::CreateDevice`, which in turn hooks the device's `Present`. A
//! screenshot request sets a flag; the next `Present` copies the back buffer into system memory
//! before presenting it, and the requesting thread encodes and writes the PNG.
//!
//! Screenshots go only into `plumb-captures` in the temporary folder, under a name made safe; a
//! client copies the file to where it wants it.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use minhook::MinHook;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

use crate::detour::guarded;
use crate::log;

/// How long a request waits for the next frame. An unfocused game presents only a frame or two a
/// second.
const FRAME_TIMEOUT: Duration = Duration::from_secs(20);

// Vtable slots.
const D3D_CREATE_DEVICE: usize = 16;
const DEVICE_PRESENT: usize = 17;
const DEVICE_GET_BACK_BUFFER: usize = 18;
const DEVICE_CREATE_RENDER_TARGET: usize = 28;
const DEVICE_GET_RENDER_TARGET_DATA: usize = 32;
const DEVICE_STRETCH_RECT: usize = 34;
const DEVICE_CREATE_OFFSCREEN_PLAIN_SURFACE: usize = 36;
const UNKNOWN_RELEASE: usize = 2;
const SURFACE_GET_DESC: usize = 12;
const SURFACE_LOCK_RECT: usize = 13;
const SURFACE_UNLOCK_RECT: usize = 14;

const D3DFMT_A8R8G8B8: u32 = 21;
const D3DFMT_X8R8G8B8: u32 = 22;
const D3DFMT_R5G6B5: u32 = 23;
const D3DPOOL_SYSTEMMEM: u32 = 2;
const D3DTEXF_NONE: u32 = 0;
const D3DLOCK_READONLY: u32 = 0x10;

static ORIGINAL_CREATE9: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_CREATE_DEVICE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_PRESENT: AtomicUsize = AtomicUsize::new(0);
static DEVICE_HOOKED: AtomicBool = AtomicBool::new(false);
static PRESENT_HOOKED: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicBool = AtomicBool::new(false);
static WAITING: Mutex<Option<mpsc::Sender<Result<Frame, String>>>> = Mutex::new(None);

type Create9Fn = unsafe extern "system" fn(u32) -> usize;
type CreateDeviceFn = unsafe extern "system" fn(usize, u32, u32, usize, u32, usize, *mut usize) -> i32;
type PresentFn = unsafe extern "system" fn(usize, usize, usize, usize, usize) -> i32;

/// One captured frame, as RGB rows.
struct Frame {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

#[repr(C)]
#[derive(Default)]
struct SurfaceDesc {
    format: u32,
    kind: u32,
    usage: u32,
    pool: u32,
    multisample: u32,
    multisample_quality: u32,
    width: u32,
    height: u32,
}

#[repr(C)]
struct LockedRect {
    pitch: i32,
    bits: *const u8,
}

/// Hooks `Direct3DCreate9`. Called before the game's main thread runs.
pub fn install() -> Result<(), String> {
    unsafe {
        let d3d9 = GetModuleHandleA(c"d3d9.dll".as_ptr().cast());
        if d3d9.is_null() {
            return Err("d3d9.dll isn't loaded".into());
        }
        let create = GetProcAddress(d3d9, c"Direct3DCreate9".as_ptr().cast()).ok_or("no Direct3DCreate9")?;
        let target = create as *mut c_void;
        let original = MinHook::create_hook(target, create9_hook as Create9Fn as *mut c_void)
            .map_err(|status| format!("create Direct3DCreate9 hook: {status:?}"))?;
        ORIGINAL_CREATE9.store(original as usize, Ordering::Relaxed);
        MinHook::enable_hook(target).map_err(|status| format!("enable Direct3DCreate9 hook: {status:?}"))?;
    }
    Ok(())
}

/// The longest file name a client can give, without `.png`.
const MAX_NAME: usize = 64;

/// The folder screenshots go to.
fn capture_dir() -> PathBuf {
    std::env::temp_dir().join("plumb-captures")
}

/// A file name from a client's: letters, digits, `-` and `_`, with `.png` added.
fn file_name(name: Option<&str>) -> String {
    let name = name.unwrap_or_default();
    let name = name.strip_suffix(".png").unwrap_or(name);
    let safe: String = name
        .chars()
        .take(MAX_NAME)
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    if safe.is_empty() {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        format!("screenshot-{}-{ms}.png", std::process::id())
    } else {
        format!("{safe}.png")
    }
}

/// Captures the next frame and writes it into the capture folder as a PNG, named after `name`.
/// Returns the frame's size and the file's path.
pub fn screenshot(name: Option<&str>) -> Result<(u32, u32, PathBuf), String> {
    let dir = capture_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(file_name(name));
    if !PRESENT_HOOKED.load(Ordering::Relaxed) {
        return Err("the game hasn't created its Direct3D device yet".into());
    }
    let (sender, receiver) = mpsc::channel();
    *WAITING.lock().unwrap_or_else(|e| e.into_inner()) = Some(sender);
    PENDING.store(true, Ordering::Release);
    let frame = receiver
        .recv_timeout(FRAME_TIMEOUT)
        .map_err(|_| "the game didn't present a frame in time".to_string())??;
    write_png(&path, &frame)?;
    Ok((frame.width, frame.height, path))
}

fn write_png(path: &Path, frame: &Frame) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), frame.width, frame.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&frame.rgb).map_err(|e| e.to_string())
}

unsafe fn vtable_fn(object: usize, slot: usize) -> usize {
    unsafe { *((*(object as *const usize)) as *const usize).add(slot) }
}

unsafe fn release(object: usize) {
    if object != 0 {
        let release: unsafe extern "system" fn(usize) -> u32 =
            unsafe { std::mem::transmute(vtable_fn(object, UNKNOWN_RELEASE)) };
        unsafe { release(object) };
    }
}

unsafe extern "system" fn create9_hook(version: u32) -> usize {
    let original: Create9Fn = unsafe { std::mem::transmute(ORIGINAL_CREATE9.load(Ordering::Relaxed)) };
    let d3d = unsafe { original(version) };
    if d3d != 0 && !DEVICE_HOOKED.swap(true, Ordering::AcqRel) {
        guarded("Direct3DCreate9 hook", (), || unsafe { hook_create_device(d3d) });
    }
    d3d
}

unsafe fn hook_create_device(d3d: usize) {
    {
        unsafe {
            let target = vtable_fn(d3d, D3D_CREATE_DEVICE) as *mut c_void;
            match MinHook::create_hook(target, create_device_hook as CreateDeviceFn as *mut c_void) {
                Ok(original) => {
                    ORIGINAL_CREATE_DEVICE.store(original as usize, Ordering::Relaxed);
                    if let Err(status) = MinHook::enable_hook(target) {
                        log::line(format_args!("enable CreateDevice hook: {status:?}"));
                    }
                }
                Err(status) => log::line(format_args!("create CreateDevice hook: {status:?}")),
            }
        }
    }
}

unsafe extern "system" fn create_device_hook(
    d3d: usize,
    adapter: u32,
    kind: u32,
    window: usize,
    flags: u32,
    parameters: usize,
    device: *mut usize,
) -> i32 {
    let original: CreateDeviceFn = unsafe { std::mem::transmute(ORIGINAL_CREATE_DEVICE.load(Ordering::Relaxed)) };
    let result = unsafe { original(d3d, adapter, kind, window, flags, parameters, device) };
    if result >= 0 && !device.is_null() && !PRESENT_HOOKED.load(Ordering::Relaxed) {
        guarded("CreateDevice hook", (), || unsafe { hook_present(*device) });
    }
    result
}

unsafe fn hook_present(device: usize) {
    {
        unsafe {
            let target = vtable_fn(device, DEVICE_PRESENT) as *mut c_void;
            match MinHook::create_hook(target, present_hook as PresentFn as *mut c_void) {
                Ok(original) => {
                    ORIGINAL_PRESENT.store(original as usize, Ordering::Relaxed);
                    match MinHook::enable_hook(target) {
                        Ok(()) => {
                            PRESENT_HOOKED.store(true, Ordering::Release);
                            log::line(format_args!("screenshots ready"));
                        }
                        Err(status) => log::line(format_args!("enable Present hook: {status:?}")),
                    }
                }
                Err(status) => log::line(format_args!("create Present hook: {status:?}")),
            }
        }
    }
}

unsafe extern "system" fn present_hook(device: usize, source: usize, dest: usize, window: usize, dirty: usize) -> i32 {
    if PENDING.swap(false, Ordering::AcqRel) {
        guarded("Present hook", (), || {
            let frame = guarded("the capture", Err("the capture panicked".into()), || unsafe {
                capture(device)
            });
            if let Some(sender) = WAITING.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = sender.send(frame);
            }
        });
    }
    let original: PresentFn = unsafe { std::mem::transmute(ORIGINAL_PRESENT.load(Ordering::Relaxed)) };
    unsafe { original(device, source, dest, window, dirty) }
}

/// Copies the back buffer into system memory and converts it to RGB.
unsafe fn capture(device: usize) -> Result<Frame, String> {
    type GetBackBufferFn = unsafe extern "system" fn(usize, u32, u32, u32, *mut usize) -> i32;
    type GetDescFn = unsafe extern "system" fn(usize, *mut SurfaceDesc) -> i32;
    type CreateRenderTargetFn =
        unsafe extern "system" fn(usize, u32, u32, u32, u32, u32, i32, *mut usize, usize) -> i32;
    type StretchRectFn = unsafe extern "system" fn(usize, usize, usize, usize, usize, u32) -> i32;
    type CreatePlainFn = unsafe extern "system" fn(usize, u32, u32, u32, u32, *mut usize, usize) -> i32;
    type GetRenderTargetDataFn = unsafe extern "system" fn(usize, usize, usize) -> i32;
    type LockRectFn = unsafe extern "system" fn(usize, *mut LockedRect, usize, u32) -> i32;
    type UnlockRectFn = unsafe extern "system" fn(usize) -> i32;

    unsafe {
        let call = |slot| vtable_fn(device, slot);
        let mut back = 0;
        let get_back: GetBackBufferFn = std::mem::transmute(call(DEVICE_GET_BACK_BUFFER));
        check(get_back(device, 0, 0, 0, &mut back), "GetBackBuffer")?;
        let mut resolved = 0;
        let mut plain = 0;
        let result = (|| {
            let mut desc = SurfaceDesc::default();
            let get_desc: GetDescFn = std::mem::transmute(vtable_fn(back, SURFACE_GET_DESC));
            check(get_desc(back, &mut desc), "GetDesc")?;
            let mut source = back;
            if desc.multisample != 0 {
                // GetRenderTargetData can't read a multisampled surface; resolve it first.
                let create: CreateRenderTargetFn = std::mem::transmute(call(DEVICE_CREATE_RENDER_TARGET));
                check(
                    create(device, desc.width, desc.height, desc.format, 0, 0, 0, &mut resolved, 0),
                    "CreateRenderTarget",
                )?;
                let stretch: StretchRectFn = std::mem::transmute(call(DEVICE_STRETCH_RECT));
                check(stretch(device, back, 0, resolved, 0, D3DTEXF_NONE), "StretchRect")?;
                source = resolved;
            }
            let create_plain: CreatePlainFn = std::mem::transmute(call(DEVICE_CREATE_OFFSCREEN_PLAIN_SURFACE));
            check(
                create_plain(
                    device,
                    desc.width,
                    desc.height,
                    desc.format,
                    D3DPOOL_SYSTEMMEM,
                    &mut plain,
                    0,
                ),
                "CreateOffscreenPlainSurface",
            )?;
            let get_data: GetRenderTargetDataFn = std::mem::transmute(call(DEVICE_GET_RENDER_TARGET_DATA));
            check(get_data(device, source, plain), "GetRenderTargetData")?;
            let mut locked = LockedRect {
                pitch: 0,
                bits: std::ptr::null(),
            };
            let lock: LockRectFn = std::mem::transmute(vtable_fn(plain, SURFACE_LOCK_RECT));
            check(lock(plain, &mut locked, 0, D3DLOCK_READONLY), "LockRect")?;
            let frame = convert(&desc, &locked);
            let unlock: UnlockRectFn = std::mem::transmute(vtable_fn(plain, SURFACE_UNLOCK_RECT));
            unlock(plain);
            frame
        })();
        release(plain);
        release(resolved);
        release(back);
        result
    }
}

fn check(result: i32, what: &str) -> Result<(), String> {
    if result < 0 {
        return Err(format!("{what} failed (0x{:08X})", result as u32));
    }
    Ok(())
}

unsafe fn convert(desc: &SurfaceDesc, locked: &LockedRect) -> Result<Frame, String> {
    let (width, height) = (desc.width as usize, desc.height as usize);
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        let row = unsafe { locked.bits.offset(locked.pitch as isize * y as isize) };
        match desc.format {
            D3DFMT_A8R8G8B8 | D3DFMT_X8R8G8B8 => {
                let row = unsafe { std::slice::from_raw_parts(row, width * 4) };
                for &[b, g, r, _] in row.as_chunks::<4>().0 {
                    rgb.extend_from_slice(&[r, g, b]);
                }
            }
            D3DFMT_R5G6B5 => {
                let row = unsafe { std::slice::from_raw_parts(row, width * 2) };
                for &pixel in row.as_chunks::<2>().0 {
                    let value = u16::from_le_bytes(pixel);
                    let (r, g, b) = ((value >> 11) & 0x1F, (value >> 5) & 0x3F, value & 0x1F);
                    rgb.extend_from_slice(&[(r * 255 / 31) as u8, (g * 255 / 63) as u8, (b * 255 / 31) as u8]);
                }
            }
            other => return Err(format!("unsupported back-buffer format {other}")),
        }
    }
    Ok(Frame {
        width: desc.width,
        height: desc.height,
        rgb,
    })
}
