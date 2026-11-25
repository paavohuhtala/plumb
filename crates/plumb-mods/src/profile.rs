//! Profiles: an install, a user-data root and the packages it loads.

use std::path::PathBuf;

use crate::Install;

/// `default@<install id>`, or a profile's own id.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProfileId(pub String);

impl std::fmt::Display for ProfileId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone)]
pub struct Profile {
    pub id: ProfileId,
    pub name: String,
    /// The install's id.
    pub install: String,
    pub dev: bool,
    /// The user-data root the game runs on.
    pub user_dir: PathBuf,
}

impl Profile {
    /// The install's default profile: its default user folder, read in place and unmanaged.
    pub fn default_of(install: &Install) -> Self {
        Self {
            id: ProfileId(format!("default@{}", install.id)),
            name: "Default".into(),
            install: install.id.clone(),
            dev: false,
            user_dir: install.user_dir.clone(),
        }
    }
}
