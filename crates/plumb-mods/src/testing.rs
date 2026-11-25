//! Test helpers: temporary folders and small packages.

use std::path::Path;

use plumb_core::{
    ResourceKey, TypeId,
    dbpf::{Compression, IndexFormat, PackageWriter},
};

/// A folder under the system temp folder, removed on drop.
pub struct TempDir(std::path::PathBuf);

impl TempDir {
    pub fn new(name: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("plumb-mods-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes a package of BHAVs, one per `(instance, data)`.
pub fn write_package(path: &Path, entries: &[(u32, &[u8])]) {
    let mut writer = PackageWriter::new(IndexFormat::Long);
    for &(instance, data) in entries {
        writer
            .add(
                ResourceKey::new(TypeId(0x4247_4E50), 0x7FD4_6CD0, instance, 0),
                data,
                Compression::None,
            )
            .unwrap();
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, writer.write().unwrap()).unwrap();
}
