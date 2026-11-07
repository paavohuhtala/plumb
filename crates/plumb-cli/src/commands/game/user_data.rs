//! The user data a game runs on: copied from the documents folder, which is only read, into a
//! scratch root, and the documents folder's snapshot that proves it stayed untouched.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};

use super::session::Scratch;

/// The scratch user data root: the neighbourhood, the neighbourhood manager, the user's settings
/// and the accessory cache, copied from the documents folder, which is only read.
pub(super) fn prepare_user_data(documents: &Path, scratch: &Scratch, hood: &str, fresh: bool) -> Result<()> {
    let root = scratch.path();
    let target = root.join("Neighborhoods").join(hood);
    if target.is_dir() && !fresh {
        return Ok(());
    }
    let source = documents.join("Neighborhoods").join(hood);
    ensure!(source.is_dir(), "no neighbourhood {}", source.display());
    scratch.clear()?;
    copy_tree(&source, &target)?;
    copy_file(
        &documents.join("Neighborhoods/NeighborhoodManager.package"),
        &root.join("Neighborhoods"),
    )?;
    copy_file(&documents.join("Config/userProps.xml"), &root.join("Config"))?;
    let accessory = documents.join("Accessory.cache");
    if accessory.is_file() {
        copy_file(&accessory, root)?;
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    for entry in walkdir::WalkDir::new(from) {
        let entry = entry?;
        let target = to.join(entry.path().strip_prefix(from)?);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&target)?;
        } else {
            std::fs::copy(entry.path(), &target).with_context(|| format!("copying {}", entry.path().display()))?;
        }
    }
    Ok(())
}

fn copy_file(file: &Path, folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let name = file.file_name().context("no file name")?;
    std::fs::copy(file, folder.join(name)).with_context(|| format!("copying {}", file.display()))?;
    Ok(())
}

/// `Config/userStartup.cheat` under the scratch root, which the game runs at startup.
pub(super) fn write_startup_cheats(root: &Path, cheats: &[String]) -> Result<()> {
    let config = root.join("Config");
    std::fs::create_dir_all(&config)?;
    let mut text = cheats.join("\r\n");
    text.push_str("\r\n");
    std::fs::write(config.join("userStartup.cheat"), text)?;
    Ok(())
}

/// Every file under a folder with its size and modification time.
pub(super) type Snapshot = std::collections::BTreeMap<PathBuf, (u64, std::time::SystemTime)>;

/// Every file under the documents folder with its size and modification time.
pub(super) fn snapshot(documents: &Path) -> Result<Snapshot> {
    let mut files = Snapshot::new();
    for entry in walkdir::WalkDir::new(documents) {
        let entry = entry?;
        if entry.file_type().is_file() {
            let metadata = entry.metadata()?;
            files.insert(entry.path().to_owned(), (metadata.len(), metadata.modified()?));
        }
    }
    Ok(files)
}

/// The files added, changed or removed between two snapshots.
pub(super) fn changes(before: &Snapshot, after: &Snapshot) -> Vec<String> {
    let mut changed: Vec<String> = after
        .iter()
        .filter(|(path, stamp)| before.get(*path) != Some(stamp))
        .map(|(path, _)| path.display().to_string())
        .collect();
    changed.extend(
        before
            .keys()
            .filter(|path| !after.contains_key(*path))
            .map(|path| format!("{} (removed)", path.display())),
    );
    changed
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::paths::TempDir;

    #[test]
    fn changes_list_added_changed_and_removed_files() {
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        let before = Snapshot::from([
            (PathBuf::from("same"), (1, t)),
            (PathBuf::from("resized"), (1, t)),
            (PathBuf::from("touched"), (1, t)),
            (PathBuf::from("gone"), (1, t)),
        ]);
        let after = Snapshot::from([
            (PathBuf::from("same"), (1, t)),
            (PathBuf::from("resized"), (2, t)),
            (PathBuf::from("touched"), (1, t + Duration::from_secs(1))),
            (PathBuf::from("new"), (1, t)),
        ]);
        assert_eq!(
            changes(&before, &after),
            ["new", "resized", "touched", "gone (removed)"]
        );
        assert!(changes(&before, &before).is_empty());
    }

    #[test]
    fn snapshots_see_every_file_and_its_changes() {
        let dir = TempDir::new("game-snapshot");
        std::fs::create_dir_all(dir.0.join("Neighborhoods/N001")).unwrap();
        std::fs::write(dir.0.join("Neighborhoods/N001/N001_Neighborhood.package"), "hood").unwrap();
        let before = snapshot(&dir.0).unwrap();
        assert_eq!(before.len(), 1);
        std::fs::write(
            dir.0.join("Neighborhoods/N001/N001_Neighborhood.package"),
            "hood, longer",
        )
        .unwrap();
        std::fs::write(dir.0.join("new.txt"), "").unwrap();
        let after = snapshot(&dir.0).unwrap();
        assert_eq!(changes(&before, &after).len(), 2);
    }

    #[test]
    fn copies_keep_the_folder_layout() {
        let dir = TempDir::new("game-copy");
        let from = dir.0.join("from");
        std::fs::create_dir_all(from.join("Lots/Empty")).unwrap();
        std::fs::write(from.join("N001_Neighborhood.package"), "hood").unwrap();
        std::fs::write(from.join("Lots/N001_Lot1.package"), "lot").unwrap();
        let to = dir.0.join("to");
        copy_tree(&from, &to).unwrap();
        assert_eq!(
            std::fs::read_to_string(to.join("Lots/N001_Lot1.package")).unwrap(),
            "lot"
        );
        assert!(to.join("Lots/Empty").is_dir());
        copy_file(&from.join("N001_Neighborhood.package"), &dir.0.join("one/two")).unwrap();
        assert!(dir.0.join("one/two/N001_Neighborhood.package").is_file());
    }

    #[test]
    fn startup_cheats_are_one_per_line() {
        let dir = TempDir::new("game-cheats");
        write_startup_cheats(
            &dir.0,
            &["boolProp testingCheatsEnabled true".into(), "aging off".into()],
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.0.join("Config/userStartup.cheat")).unwrap(),
            "boolProp testingCheatsEnabled true\r\naging off\r\n"
        );
    }
}
