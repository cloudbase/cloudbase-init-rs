//! Mirrors `cloudbaseinit.metadata.services.baseconfigdrive`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::conf::Config;
use crate::constant;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::MetadataService;
use crate::metadata::services::osconfigdrive::base::ConfigDriveManager;
use crate::metadata::services::osconfigdrive::factory::get_config_drive_manager;

/// Shared implementation of `BaseConfigDriveService` for config drive backed
/// metadata services (OpenStack ConfigDrive and NoCloud).
pub struct ConfigDriveBase {
    pub drive_label: String,
    pub metadata_file: String,
    pub userdata_file: String,
    pub metadata_path: Mutex<Option<PathBuf>>,
    pub manager: Box<dyn ConfigDriveManager>,
}

impl ConfigDriveBase {
    pub fn new(drive_label: &str, metadata_file: &str, userdata_file: &str) -> Self {
        Self::with_manager(
            drive_label,
            metadata_file,
            userdata_file,
            get_config_drive_manager(),
        )
    }

    pub fn with_manager(
        drive_label: &str,
        metadata_file: &str,
        userdata_file: &str,
        manager: Box<dyn ConfigDriveManager>,
    ) -> Self {
        Self {
            drive_label: drive_label.to_string(),
            metadata_file: metadata_file.to_string(),
            userdata_file: userdata_file.to_string(),
            metadata_path: Mutex::new(None),
            manager,
        }
    }

    /// Mirrors `_preprocess_options`.
    pub fn preprocess_options(config: &Config) -> Result<(Vec<String>, Vec<String>)> {
        let mut searched_types: Vec<String> = config
            .get_list_or_empty("config_drive", "types")
            .into_iter()
            .collect();
        let mut searched_locations: Vec<String> = config
            .get_list_or_empty("config_drive", "locations")
            .into_iter()
            .collect();
        searched_types.sort();
        searched_types.dedup();
        searched_locations.sort();
        searched_locations.dedup();

        // Deprecation backward compatibility.
        if config.get_bool("config_drive", "cdrom") {
            searched_types.push("iso".to_string());
            searched_locations.push("cdrom".to_string());
        }
        if config.get_bool("config_drive", "raw_hdd") {
            searched_types.push("iso".to_string());
            searched_locations.push("hdd".to_string());
        }
        if config.get_bool("config_drive", "vfat") {
            searched_types.push("vfat".to_string());
            searched_locations.push("hdd".to_string());
        }

        // Check for invalid option values.
        let valid_types: std::collections::HashSet<&str> =
            constant::CD_TYPES.iter().copied().collect();
        if searched_types.iter().any(|t| !valid_types.contains(t.as_str())) {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "Invalid Config Drive types {searched_types:?}"
            )));
        }
        let valid_locations: std::collections::HashSet<&str> =
            constant::CD_LOCATIONS.iter().copied().collect();
        if searched_locations
            .iter()
            .any(|l| !valid_locations.contains(l.as_str()))
        {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "Invalid Config Drive locations {searched_locations:?}"
            )));
        }

        // Sort the order of the searched types/locations for deterministic
        // behaviour (mirrors issue #200 referenced in the Python source).
        searched_types.sort();
        searched_types.dedup();
        searched_locations.sort();
        searched_locations.dedup();
        Ok((searched_types, searched_locations))
    }

    pub fn load(&self, svc: &dyn MetadataService) -> bool {
        svc.core().reset_cache();
        let (searched_types, searched_locations) =
            match Self::preprocess_options(&svc.core().config) {
                Ok(v) => v,
                Err(err) => {
                    log::error!("Invalid config drive options: {err}");
                    return false;
                }
            };
        let found = self.manager.get_config_drive_files(
            &self.drive_label,
            &self.metadata_file,
            &searched_types,
            &searched_locations,
        );
        if found {
            let path = self.manager.target_path().to_path_buf();
            log::debug!("Metadata copied to folder: {:?}", path);
            if let Ok(mut guard) = self.metadata_path.lock() {
                *guard = Some(path);
            }
        } else if let Ok(mut guard) = self.metadata_path.lock() {
            *guard = None;
        }
        found
    }

    pub fn target_path(&self) -> &Path {
        self.manager.target_path()
    }

    pub fn current_metadata_path(&self) -> Option<PathBuf> {
        self.metadata_path.lock().ok().and_then(|guard| guard.clone())
    }

    /// Mirrors `_get_data`: read a file relative to the copied metadata folder.
    pub fn get_data(&self, path: &str) -> Result<Vec<u8>> {
        let base = self
            .current_metadata_path()
            .ok_or(CloudbaseError::NotExistingMetadata)?;
        let mut full = base;
        for component in path.replace('\\', "/").split('/') {
            match component {
                "" | "." => {}
                ".." => {
                    full.pop();
                }
                other => full.push(other),
            }
        }
        std::fs::read(&full).map_err(|_| CloudbaseError::NotExistingMetadata)
    }

    pub fn cleanup(&self) {
        let target = self.manager.target_path().to_path_buf();
        log::debug!("Deleting metadata folder: {:?}", target);
        let _ = std::fs::remove_dir_all(&target);
        if let Ok(mut guard) = self.metadata_path.lock() {
            *guard = None;
        }
    }
}
