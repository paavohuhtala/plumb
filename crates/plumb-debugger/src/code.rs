//! Writing into the game's code and data while other threads may be running it.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Overwrites code at `address` after checking that it holds `expected`.
pub unsafe fn patch(address: usize, expected: &[u8], new: &[u8]) -> Result<(), String> {
    crate::game::expect_bytes("patch site", address, expected)?;
    unsafe { write(address, new) }
}

/// Writes `bytes` at `address` in one atomic store, lifting the page protection for it, so a
/// thread running or reading the bytes sees either the old or the new ones. The bytes must be
/// an aligned 4-byte value or lie within one aligned 8-byte block.
pub unsafe fn write(address: usize, bytes: &[u8]) -> Result<(), String> {
    let block = address & !7;
    let offset = address - block;
    let aligned_u32 = bytes.len() == 4 && address.is_multiple_of(4);
    if !aligned_u32 && offset + bytes.len() > 8 {
        return Err(format!(
            "{} bytes at {address:#x} can't be written in one store",
            bytes.len()
        ));
    }
    unsafe {
        let mut old = 0;
        if VirtualProtect(block as _, 8, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(format!("VirtualProtect {address:#x} failed"));
        }
        if aligned_u32 {
            let value = u32::from_le_bytes(bytes.try_into().unwrap());
            (*(address as *const AtomicU32)).store(value, Ordering::SeqCst);
        } else {
            // `lock cmpxchg8b` on the block.
            let cell = &*(block as *const AtomicU64);
            let mut current = cell.load(Ordering::SeqCst);
            loop {
                let mut new = current.to_le_bytes();
                new[offset..offset + bytes.len()].copy_from_slice(bytes);
                match cell.compare_exchange(current, u64::from_le_bytes(new), Ordering::SeqCst, Ordering::SeqCst) {
                    Ok(_) => break,
                    Err(now) => current = now,
                }
            }
        }
        VirtualProtect(block as _, 8, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), block as _, 8);
    }
    Ok(())
}
