//! Locating game content on disk, and the order the game's scanner finds packages in.
//!
//! The pack order here is provisional: it follows release order, which is the working
//! assumption until research on the game's loader (R3) confirms the real override order.

use std::path::{Path, PathBuf};

use walkdir::WalkDir;

/// A base game, expansion pack (EP) or stuff pack (SP).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
pub struct Pack {
    /// Short code, e.g. `Base`, `EP1`, `SP9`.
    pub code: &'static str,
    pub name: &'static str,
    /// Folder relative to the install root in the Ultimate Collection layout.
    pub uc_dir: &'static str,
    /// Absent from the Legacy Collection (per community reports; unconfirmed).
    pub missing_from_legacy: bool,
}

/// Every pack in the Ultimate Collection, in release order.
pub const UC_PACKS: &[Pack] = &[
    pack("Base", "The Sims 2", "Double Deluxe/Base"),
    pack("EP1", "University", "University Life/EP1"),
    pack("EP2", "Nightlife", "Double Deluxe/EP2"),
    pack("EP3", "Open for Business", "Best of Business/EP3"),
    pack("SP1", "Family Fun Stuff", "Fun with Pets/SP1"),
    pack("SP2", "Glamour Life Stuff", "Glamour Life Stuff"),
    pack("EP4", "Pets", "Fun with Pets/EP4"),
    pack("EP5", "Seasons", "Seasons"),
    pack("SP4", "Celebration! Stuff", "Double Deluxe/SP4"),
    pack("SP5", "H&M Fashion Stuff", "Best of Business/SP5"),
    pack("EP6", "Bon Voyage", "Bon Voyage"),
    pack("SP6", "Teen Style Stuff", "University Life/SP6"),
    pack("SP7", "Kitchen & Bath Interior Design Stuff", "Best of Business/SP7"),
    pack("EP7", "FreeTime", "Free Time"),
    pack("SP8", "IKEA Home Stuff", "University Life/SP8"),
    pack("EP8", "Apartment Life", "Apartment Life"),
    // Planned as an expansion and shipped as a stuff pack, but with a new engine: the game
    // calls it EP9 (`Sims2EP9.exe`).
    pack("SP9", "Mansion & Garden Stuff", "Fun with Pets/SP9"),
];

const fn pack(code: &'static str, name: &'static str, uc_dir: &'static str) -> Pack {
    // Legacy Collection reportedly drops the H&M and IKEA stuff packs.
    let missing_from_legacy = matches!(code.as_bytes(), b"SP5" | b"SP8");
    Pack {
        code,
        name,
        uc_dir,
        missing_from_legacy,
    }
}

/// A pack found on disk.
#[derive(Debug, Clone)]
pub struct InstalledPack {
    pub pack: Pack,
    /// The pack's `TSData` folder.
    pub data_dir: PathBuf,
}

/// Finds the Ultimate Collection packs present under `game_dir`.
pub fn find_uc_packs(game_dir: &Path) -> Vec<InstalledPack> {
    UC_PACKS
        .iter()
        .filter_map(|pack| {
            let data_dir = game_dir.join(pack.uc_dir).join("TSData");
            if data_dir.is_dir() {
                Some(InstalledPack { pack: *pack, data_dir })
            } else {
                None
            }
        })
        .collect()
}

/// The `.package` files under `dir` in the order the game's scanner reaches them: each folder's
/// entries in NTFS directory order, files and folders mixed, a folder's contents where it appears
/// ([r3-resource-loading.md](../../../docs/research/r3-resource-loading.md)). The game doesn't
/// sort, so the order is the file system's: names upper-cased char by char and compared as UTF-16
/// code units ([`ntfs_key`]). `*.files`, `*.sgfiles` and `Thumbnails` folders hold loose files,
/// not packages, and folders named in `skip` (lower case) are left out. Links are not followed.
pub fn packages_in_scan_order(dir: &Path, skip: &[&str]) -> Vec<PathBuf> {
    walk(dir, |e| {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        let loose = name.ends_with(".files") || name.ends_with(".sgfiles") || name == "thumbnails";
        !(e.file_type().is_dir() && e.depth() > 0 && (loose || skip.contains(&name.as_str())))
    })
}

/// Every `.package` file under `dir`, those in folders the scanner skips too, in the scanner's
/// order: for surveys of all the files there are, not for anything that depends on what the game
/// loads.
pub fn every_package(dir: &Path) -> Vec<PathBuf> {
    walk(dir, |_| true)
}

/// The package files under `dir` in NTFS order, into the folders `enter` accepts.
fn walk(dir: &Path, enter: impl FnMut(&walkdir::DirEntry) -> bool) -> Vec<PathBuf> {
    WalkDir::new(dir)
        .sort_by(|a, b| {
            let key = |e: &walkdir::DirEntry| ntfs_key(&e.file_name().to_string_lossy());
            key(a).cmp(&key(b))
        })
        .into_iter()
        .filter_entry(enter)
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .filter(|p| p.file_name().is_some_and(|n| is_package_name(&n.to_string_lossy())))
        .collect()
}

/// A file name's NTFS sort key. NTFS upper-cases through a one-to-one table, so a char whose
/// upper case is several chars (`ß`) stays as it is, and compares UTF-16 code units.
pub fn ntfs_key(name: &str) -> Vec<u16> {
    let upper = name.chars().map(|c| {
        let mut up = c.to_uppercase();
        match (up.next(), up.next()) {
            (Some(u), None) => u,
            _ => c,
        }
    });
    upper.collect::<String>().encode_utf16().collect()
}

/// Whether the game's scanner loads a file of this name: it ends in `.package`, any case, which
/// includes a file named just `.package`.
pub fn is_package_name(name: &str) -> bool {
    let ext = ".package";
    name.len() >= ext.len()
        && name.is_char_boundary(name.len() - ext.len())
        && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext)
}

/// The game folder the final engine's installer registered: the App Paths entry of
/// `Sims2EP9.exe` names the newest pack's folder, two levels under the game folder in the
/// Ultimate Collection layout. `None` off Windows or without the entry.
pub fn registered_game_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let pack = registry::string(
            registry::LOCAL_MACHINE,
            r"Software\Microsoft\Windows\CurrentVersion\App Paths\Sims2EP9.exe",
            "Path",
        )?;
        let pack = PathBuf::from(pack.trim().trim_end_matches('\\'));
        pack.parent()?.parent().map(Path::to_path_buf)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The STR# language ID the game plays in, read as the game reads it
/// (`docs/research/r3-game-language.md`): the installer language number `Language` under
/// `HKLM\<game key>\1.0`, where the game key is the `Game Registry` value of the executable's
/// App Paths entry. The game's `-l` switch, which comes first, is not visible here. `None` off
/// Windows or without the value; the game then plays in English.
pub fn game_language() -> Option<u8> {
    #[cfg(windows)]
    {
        let game_key = registry::string(
            registry::LOCAL_MACHINE,
            r"Software\Microsoft\Windows\CurrentVersion\App Paths\Sims2EP9.exe",
            "Game Registry",
        )?;
        let key = format!(r"{}\1.0", game_key.trim().trim_end_matches('\\'));
        installer_language(registry::dword(registry::LOCAL_MACHINE, &key, "Language")?)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The STR# language ID of an installer language number, as the game maps it.
pub fn installer_language(number: u32) -> Option<u8> {
    const IDS: [u8; 24] = [
        1, 3, 4, 5, 6, 9, 11, 7, 8, 35, 26, 0, 0, 15, 20, 13, 17, 18, 2, 16, 19, 10, 14, 28,
    ];
    let i = usize::try_from(number).ok()?.checked_sub(1)?;
    IDS.get(i).copied().filter(|&id| id != 0)
}

#[cfg(windows)]
mod registry {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY, RegGetValueW,
    };

    pub const LOCAL_MACHINE: HKEY = HKEY_LOCAL_MACHINE;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// A string value, read from the 32-bit view the game's installer writes to.
    pub fn string(root: HKEY, key: &str, value: &str) -> Option<String> {
        let (key, value) = (wide(key), wide(value));
        let mut buffer = [0u16; 256];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: the key and value names are NUL-terminated and the buffer holds `size` bytes.
        let status = unsafe {
            RegGetValueW(
                root,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ | RRF_SUBKEY_WOW6432KEY,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let len = (size as usize / 2).min(buffer.len());
        let text = String::from_utf16_lossy(&buffer[..len]);
        Some(text.trim_end_matches('\0').to_owned())
    }

    /// A DWORD value, read from the 32-bit view.
    pub fn dword(root: HKEY, key: &str, value: &str) -> Option<u32> {
        let (key, value) = (wide(key), wide(value));
        let mut data = 0u32;
        let mut size = 4u32;
        // SAFETY: the key and value names are NUL-terminated and `data` holds `size` bytes.
        let status = unsafe {
            RegGetValueW(
                root,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6432KEY,
                std::ptr::null_mut(),
                (&raw mut data).cast(),
                &mut size,
            )
        };
        (status == ERROR_SUCCESS).then_some(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ntfs_order() {
        let mut names = ["_u", "c", "B", "a", "ßa", "st", "\u{1F600}", "\u{FF21}"];
        names.sort_by_key(|n| ntfs_key(n));
        assert_eq!(names, ["a", "B", "c", "st", "_u", "ßa", "\u{1F600}", "\u{FF21}"]);
    }

    #[test]
    fn package_names() {
        assert!(is_package_name("x.PACKAGE"));
        assert!(is_package_name("z.bundle.package"));
        assert!(is_package_name(".package"));
        assert!(!is_package_name("y.package.off"));
        assert!(!is_package_name("package"));
    }

    #[test]
    fn maps_installer_language_numbers() {
        assert_eq!(installer_language(1), Some(1));
        assert_eq!(installer_language(7), Some(11));
        assert_eq!(installer_language(10), Some(35));
        assert_eq!(installer_language(12), None);
        assert_eq!(installer_language(24), Some(28));
        assert_eq!(installer_language(0), None);
        assert_eq!(installer_language(25), None);
    }
}
