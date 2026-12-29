//! Mirrors `cloudbaseinit.metadata.services.osconfigdrive.base`.

use std::path::{Path, PathBuf};

/// Create a unique temporary directory (mirrors `tempfile.mkdtemp()`).
pub fn make_temp_dir() -> PathBuf {
    let base = std::env::temp_dir();
    for _ in 0..100 {
        let candidate = base.join(format!("cloudbase-init-{:016x}", rand::random::<u64>()));
        if std::fs::create_dir(&candidate).is_ok() {
            return candidate;
        }
    }
    // Fall back to a process-specific directory if random collisions occur.
    let fallback = base.join(format!("cloudbase-init-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&fallback);
    fallback
}

/// Shared state for config drive managers.
#[derive(Debug, Clone)]
pub struct BaseConfigDriveManager {
    pub target_path: PathBuf,
}

impl Default for BaseConfigDriveManager {
    fn default() -> Self {
        Self::new()
    }
}

impl BaseConfigDriveManager {
    pub fn new() -> Self {
        Self {
            target_path: make_temp_dir(),
        }
    }
}

/// Contract mirroring `BaseConfigDriveManager`.
pub trait ConfigDriveManager: Send + Sync {
    fn get_config_drive_files(
        &self,
        drive_label: &str,
        metadata_file: &str,
        searched_types: &[String],
        searched_locations: &[String],
    ) -> bool;

    fn target_path(&self) -> &Path;
}

/// Recursively copy `src` into `dst`, creating directories as needed.
pub fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else if file_type.is_file() {
            std::fs::copy(&src_path, &dst_path)?;
        } else if file_type.is_symlink() {
            if let Ok(target) = std::fs::canonicalize(&src_path) {
                if target.is_dir() {
                    copy_dir_recursive(&target, &dst_path)?;
                } else if target.is_file() {
                    std::fs::copy(&target, &dst_path)?;
                }
            }
        }
    }
    Ok(())
}

/// Replace the contents of a target directory with a copy of `src`.
pub fn replace_dir_contents(src: &Path, target: &Path) -> std::io::Result<()> {
    if target.exists() {
        std::fs::remove_dir_all(target)?;
    }
    copy_dir_recursive(src, target)
}
