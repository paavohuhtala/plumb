//! Locating game content on disk.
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

/// All `.package` files below `dir`, sorted by path for deterministic output.
pub fn find_packages(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = WalkDir::new(dir)
        .follow_links(true)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .filter(|p| p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("package")))
        .collect();
    paths.sort();
    paths
}
