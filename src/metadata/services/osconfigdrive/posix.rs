//! POSIX config drive manager for the Rust port.
//!
//! The Python implementation only provides a Windows manager and raises
//! `NotImplementedError` elsewhere.  To keep the Rust port useful on Linux,
//! this manager discovers config drives mounted under common media locations
//! (or explicit search roots, which tests can inject).

use std::path::{Path, PathBuf};

use crate::metadata::services::osconfigdrive::base::{
    replace_dir_contents, BaseConfigDriveManager, ConfigDriveManager,
};

pub struct PosixConfigDriveManager {
    base: BaseConfigDriveManager,
    search_roots: Vec<PathBuf>,
    explicit_roots: bool,
}

impl Default for PosixConfigDriveManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PosixConfigDriveManager {
    pub fn new() -> Self {
        let env_roots: Vec<PathBuf> = std::env::var_os("CLOUDBASE_INIT_CONFIG_DRIVE_ROOT")
            .map(|value| std::env::split_paths(&value).collect())
            .unwrap_or_default();
        if !env_roots.is_empty() {
            return Self::with_search_roots(env_roots);
        }
        let roots = [
            "/media",
            "/mnt",
            "/run/media",
            "/run/cloud-init",
            "/var/lib/cloud",
            "/config",
        ]
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .collect();
        Self {
            base: BaseConfigDriveManager::new(),
            search_roots: roots,
            explicit_roots: false,
        }
    }

    /// Create a manager that looks only inside the provided roots.  The roots
    /// themselves are treated as config drive candidates (useful in tests).
    pub fn with_search_roots(roots: Vec<PathBuf>) -> Self {
        Self {
            base: BaseConfigDriveManager::new(),
            search_roots: roots,
            explicit_roots: true,
        }
    }

    fn collect_candidates(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for root in &self.search_roots {
            if self.explicit_roots {
                out.push(root.clone());
            } else if root.is_dir() {
                // The root itself may be the mounted drive (e.g. /config).
                out.push(root.clone());
            }
            collect_dirs(root, 0, 3, &mut out);
        }
        out
    }

    fn label_matches(candidate: &Path, drive_label: &str) -> bool {
        candidate
            .file_name()
            .and_then(|n| n.to_str())
            .map(|name| name.eq_ignore_ascii_case(drive_label))
            .unwrap_or(false)
    }

    fn find_drive(&self, drive_label: &str, metadata_file: &str) -> Option<PathBuf> {
        let rel_metadata = metadata_file.replace('\\', "/");
        let candidates = self.collect_candidates();

        // Prefer candidates whose label matches; in explicit mode accept the
        // provided root as a drive even if its directory name differs.
        for candidate in &candidates {
            let is_root = self.explicit_roots && self.search_roots.iter().any(|r| r == candidate);
            if (is_root || Self::label_matches(candidate, drive_label))
                && candidate.join(&rel_metadata).is_file()
            {
                return Some(candidate.clone());
            }
        }

        // Also check /dev/disk/by-label/<label> symlinks (may point to a
        // mounted directory in containers or test environments).
        let by_label = PathBuf::from("/dev/disk/by-label").join(drive_label);
        if let Ok(resolved) = std::fs::canonicalize(&by_label) {
            if resolved.is_dir() && resolved.join(&rel_metadata).is_file() {
                return Some(resolved);
            }
        }

        None
    }
}

fn collect_dirs(root: &Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if depth >= max_depth || !root.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // Avoid descending into huge pseudo filesystems or loops.
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if matches!(name, "proc" | "sys" | "dev" | "lost+found") {
                    continue;
                }
            }
            out.push(path.clone());
            collect_dirs(&path, depth + 1, max_depth, out);
        }
    }
}

impl ConfigDriveManager for PosixConfigDriveManager {
    fn get_config_drive_files(
        &self,
        drive_label: &str,
        metadata_file: &str,
        _searched_types: &[String],
        _searched_locations: &[String],
    ) -> bool {
        let Some(drive) = self.find_drive(drive_label, metadata_file) else {
            log::debug!("No config drive labelled '{drive_label}' with {metadata_file} found");
            return false;
        };
        log::info!("Config Drive found on {}", drive.display());
        match replace_dir_contents(&drive, &self.base.target_path) {
            Ok(()) => true,
            Err(err) => {
                log::warn!(
                    "Failed to copy Config Drive from {}: {err}",
                    drive.display()
                );
                false
            }
        }
    }

    fn target_path(&self) -> &Path {
        &self.base.target_path
    }
}
