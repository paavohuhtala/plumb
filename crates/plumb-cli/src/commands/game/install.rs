//! The install side of a game run: the launcher's folder, and the plugin deployed into the
//! loader's `mods` folder next to it, the only file written to the install.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use plumb_core::install::find_uc_packs;

/// The plugin's file in the loader's folder.
const PLUGIN_FILE: &str = "plumb-debugger.asi";
/// Earlier builds of the plugin, removed when it is deployed.
const OLD_PLUGIN_FILES: [&str; 1] = ["plumb-live.asi"];
pub(super) const LAUNCHER: &str = "Sims2RPC.exe";

/// The newest pack's `TSBin`, where Sims2RPC and its `mods` folder live.
pub(super) fn launcher_dir(game_dir: &Path) -> Result<PathBuf> {
    find_uc_packs(game_dir)
        .into_iter()
        .rev()
        .filter_map(|pack| pack.data_dir.parent().map(|p| p.join("TSBin")))
        .find(|bin| bin.join(LAUNCHER).is_file())
        .with_context(|| format!("no TSBin with {LAUNCHER} under {}", game_dir.display()))
}

/// The i686 plugin build in the target folder this executable was built into.
pub(super) fn default_plugin() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let profile_dir = exe.parent().context("no executable folder")?;
    let target = profile_dir.parent().context("no target folder")?;
    ["release", "debug"]
        .iter()
        .map(|profile| {
            target
                .join("i686-pc-windows-msvc")
                .join(profile)
                .join("plumb_debugger.dll")
        })
        .find(|path| path.is_file())
        .context("no plugin build; run `cargo build -p plumb-debugger --target i686-pc-windows-msvc --release`")
}

/// Copies the plugin into the loader's folder, replacing earlier builds of it.
pub(super) fn deploy_plugin(plugin: &Path, mods: &Path) -> Result<()> {
    ensure!(mods.is_dir(), "no loader folder {}", mods.display());
    for old in OLD_PLUGIN_FILES {
        let path = mods.join(old);
        if path.is_file() {
            std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        }
    }
    let target = mods.join(PLUGIN_FILE);
    std::fs::copy(plugin, &target).with_context(|| format!("copying the plugin to {}", target.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::TempDir;

    #[test]
    fn deploying_the_plugin_replaces_earlier_builds_only() {
        let dir = TempDir::new("game-deploy");
        let plugin = dir.0.join("plumb_debugger.dll");
        std::fs::write(&plugin, "new").unwrap();
        let mods = dir.0.join("mods");
        assert!(deploy_plugin(&plugin, &mods).is_err(), "no loader folder");

        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("plumb-live.asi"), "old").unwrap();
        std::fs::write(mods.join(PLUGIN_FILE), "older").unwrap();
        std::fs::write(mods.join("other.asi"), "kept").unwrap();
        deploy_plugin(&plugin, &mods).unwrap();
        assert_eq!(std::fs::read_to_string(mods.join(PLUGIN_FILE)).unwrap(), "new");
        assert!(!mods.join("plumb-live.asi").exists());
        assert_eq!(std::fs::read_to_string(mods.join("other.asi")).unwrap(), "kept");
    }

    #[test]
    fn the_launcher_needs_a_pack_with_sims2rpc() {
        let dir = TempDir::new("game-launcher");
        assert!(launcher_dir(&dir.0).is_err());
    }
}
