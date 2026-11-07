//! The set of packages a survey runs over: every UC pack plus the user's Downloads.

use std::path::PathBuf;

use plumb_core::install;

use crate::config::Config;

pub struct PackageFile {
    /// Pack code (`Base`, `EP1`, ...) or `Downloads`.
    pub source: String,
    /// Folder the path is reported relative to.
    pub root: PathBuf,
    pub path: PathBuf,
}

impl PackageFile {
    pub fn relative_path(&self) -> String {
        self.path
            .strip_prefix(&self.root)
            .unwrap_or(&self.path)
            .display()
            .to_string()
            .replace('\\', "/")
    }
}

pub fn collect(config: &Config) -> Vec<PackageFile> {
    let mut files = Vec::new();
    for installed in install::find_uc_packs(&config.game_dir) {
        for path in install::every_package(&installed.data_dir) {
            files.push(PackageFile {
                source: installed.pack.code.to_owned(),
                root: installed.data_dir.clone(),
                path,
            });
        }
    }
    if let Some(downloads) = config.downloads_dir().filter(|d| d.is_dir()) {
        for path in install::every_package(&downloads) {
            files.push(PackageFile {
                source: "Downloads".to_owned(),
                root: downloads.clone(),
                path,
            });
        }
    }
    files
}
