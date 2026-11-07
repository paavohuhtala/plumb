//! Finding an install's packages, what each is to the game, and the order the game registers
//! them in ([r3-resource-loading.md](../../../docs/research/r3-resource-loading.md)).

use std::path::{Path, PathBuf};

use plumb_core::install::{InstalledPack, find_uc_packs};
use walkdir::WalkDir;

/// What a package is to the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Loaded: a layer of the effective view.
    Live,
    /// An older pack's copy of a folder the game reads from the newest pack only.
    History,
    /// A `Res/Locale/<language>/` variant, read only for the game's language.
    Locale,
    /// Shipped save data: the install's `Res/UserData/` and `Res/NeighborhoodTemplate/`.
    Template,
    /// The user's saves: the packages under the user folder's `Neighborhoods`.
    Save,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Live => "live",
            Role::History => "history",
            Role::Locale => "locale",
            Role::Template => "template",
            Role::Save => "save",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Role::Live, Role::History, Role::Locale, Role::Template, Role::Save]
            .into_iter()
            .find(|r| r.as_str() == s)
    }
}

/// A package of the install.
#[derive(Debug, Clone)]
pub struct Found {
    pub path: PathBuf,
    /// Pack code (`Base`, `EP1`, …).
    pub pack: &'static str,
    /// The pack's place in release order.
    pub pack_order: usize,
    /// The path under the pack's `TSData`, with `/`.
    pub rel: String,
    pub role: Role,
    /// The place in the game's registration order among live packages; the last registered
    /// wins. `None` unless live.
    pub position: Option<usize>,
}

/// Folders under `Res/` the game reads from the newest pack only.
const NEWEST_ONLY: [&str; 8] = [
    "Objects",
    "ObjectScripts",
    "Overrides",
    "Text",
    "Wants",
    "Materials",
    "GlobalLots",
    "Config",
];

/// Folders under `Res/` in the order the game's content loader visits them, each across every
/// pack before the next. Folders read by other routines (`Overrides`, `Wants`, `Lights`,
/// `Movies`, …) come after, in name order: their place is not traced.
/// `3D` is the path ID of `Sims3D` in the packs after the base game.
const LOAD_SEQUENCE: [&str; 14] = [
    "StuffPack",
    "Objects",
    "ObjectScripts",
    "Catalog",
    "LotTemplates",
    "GlobalLots",
    "Materials",
    "Terrain",
    "Effects",
    "Lighting",
    "Sims3D",
    "Text",
    "UI",
    "Sound",
];

/// Folders the game skips anywhere under the user-data root.
const USER_SKIPPED: [&str; 3] = ["characters", "lots", "lotcatalog"];

/// Every package under the user-data root `user_dir` (the Sims 2 folder in Documents), in the
/// order the game registers them, all after the game's. `Neighborhoods` holds save data, not
/// layers.
pub fn scan_user(user_dir: &Path) -> Vec<Found> {
    let mut found: Vec<Found> = packages_in_scan_order(user_dir, &USER_SKIPPED)
        .into_iter()
        .map(|path| {
            let rel = relative(user_dir, &path);
            let saves = rel
                .split('/')
                .next()
                .is_some_and(|f| f.eq_ignore_ascii_case("Neighborhoods"));
            Found {
                path,
                pack: USER_PACK,
                pack_order: USER_PACK_ORDER,
                rel,
                role: if saves { Role::Save } else { Role::Live },
                position: None,
            }
        })
        .collect();
    for (position, f) in found.iter_mut().filter(|f| f.role == Role::Live).enumerate() {
        f.position = Some(position);
    }
    found
}

/// The pack name and order of user content.
pub const USER_PACK: &str = "User";
const USER_PACK_ORDER: usize = 1000;

/// Every package of the Ultimate Collection install at `game_dir`, live ones in registration
/// order first. The thumbnail caches shipped in `Res/UserData/Thumbnails` are templates too, so
/// that the index knows every shipped package's provenance.
pub fn scan_install(game_dir: &Path) -> Vec<Found> {
    let packs = find_uc_packs(game_dir);
    let newest = packs.last().map(|p| p.pack.code);
    let mut found = Vec::new();
    for (order, installed) in packs.iter().enumerate() {
        let thumbnails = installed.data_dir.join("Res/UserData/Thumbnails");
        let mut paths = packages_in_scan_order(&installed.data_dir, &[]);
        if thumbnails.is_dir() {
            paths.extend(packages_in_scan_order(&thumbnails, &[]));
        }
        for path in paths {
            let rel = relative(&installed.data_dir, &path);
            let role = role(installed, &rel, newest);
            found.push(Found {
                path,
                pack: installed.pack.code,
                pack_order: order,
                rel,
                role,
                position: None,
            });
        }
    }
    // Registration: folder by folder in the loader's sequence, each base game first, then the
    // packs; within a folder, the order the folder is scanned in.
    let folder = |f: &Found| {
        f.rel
            .strip_prefix("Res/")
            .and_then(|r| r.split('/').next())
            .map(str::to_owned)
    };
    let rank = |f: &Found| {
        let name = match folder(f).unwrap_or_default() {
            n if n.eq_ignore_ascii_case("3D") => "Sims3D".to_owned(),
            n => n,
        };
        match LOAD_SEQUENCE.iter().position(|s| s.eq_ignore_ascii_case(&name)) {
            Some(i) => (0, i, String::new()),
            None => (1, 0, name.to_ascii_lowercase()),
        }
    };
    let mut live: Vec<usize> = (0..found.len()).filter(|&i| found[i].role == Role::Live).collect();
    // Stable: within a folder and pack, the scan order found them in.
    live.sort_by_key(|&i| (rank(&found[i]), found[i].pack_order));
    for (position, i) in live.into_iter().enumerate() {
        found[i].position = Some(position);
    }
    found.sort_by_key(|f| (f.position.is_none(), f.position, f.pack_order));
    found
}

fn role(installed: &InstalledPack, rel: &str, newest: Option<&str>) -> Role {
    let folder = rel
        .strip_prefix("Res/")
        .and_then(|r| r.split('/').next())
        .unwrap_or_default();
    let is = |name: &str| folder.eq_ignore_ascii_case(name);
    if is("Locale") {
        Role::Locale
    } else if is("UserData") || is("NeighborhoodTemplate") {
        Role::Template
    } else if NEWEST_ONLY.iter().any(|f| is(f)) && Some(installed.pack.code) != newest {
        Role::History
    } else {
        Role::Live
    }
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The `.package` files under `dir` in the order the game's scanner reaches them: each folder's
/// entries in NTFS directory order, files and folders mixed, a folder's contents where it appears.
/// The game doesn't sort, so the order is the file system's: names upper-cased char by char and
/// compared as UTF-16 code units ([`ntfs_key`]). `*.files`, `*.sgfiles` and `Thumbnails` folders hold loose files, not packages, and
/// folders named in `skip` (lower case) are left out.
pub fn packages_in_scan_order(dir: &Path, skip: &[&str]) -> Vec<PathBuf> {
    WalkDir::new(dir)
        .sort_by(|a, b| {
            let key = |e: &walkdir::DirEntry| ntfs_key(&e.file_name().to_string_lossy());
            key(a).cmp(&key(b))
        })
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            let loose = name.ends_with(".files") || name.ends_with(".sgfiles") || name == "thumbnails";
            !(e.file_type().is_dir() && e.depth() > 0 && (loose || skip.contains(&name.as_str())))
        })
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .filter(|p| p.file_name().is_some_and(|n| is_package_name(&n.to_string_lossy())))
        .collect()
}

/// A file name's NTFS sort key. NTFS upper-cases through a one-to-one table, so a char whose
/// upper case is several chars (`ß`) stays as it is, and compares UTF-16 code units.
fn ntfs_key(name: &str) -> Vec<u16> {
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
fn is_package_name(name: &str) -> bool {
    let ext = ".package";
    name.len() >= ext.len()
        && name.is_char_boundary(name.len() - ext.len())
        && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext)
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
}
