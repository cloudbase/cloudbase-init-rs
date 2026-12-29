//! Windows config drive manager mirrored from
//! `cloudbaseinit.metadata.services.osconfigdrive.windows`.
//!
//! The Rust port implements the directory/volume based discovery path
//! (`cdrom_iso` for mounted volumes and partition volumes).  Low-level raw
//! disk ISO extraction and VFAT parsing are left as explicit unsupported
//! warnings unless the relevant OS utilities are available.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::metadata::services::osconfigdrive::base::{
    replace_dir_contents, BaseConfigDriveManager, ConfigDriveManager,
};
use crate::osutils::base::OsUtils;

pub struct WindowsConfigDriveManager {
    base: BaseConfigDriveManager,
    osutils: Arc<dyn OsUtils>,
}

impl WindowsConfigDriveManager {
    pub fn new(osutils: Arc<dyn OsUtils>) -> Self {
        Self {
            base: BaseConfigDriveManager::new(),
            osutils,
        }
    }

    fn check_for_config_drive(&self, drive: &str, required_label: &str, metadata_file: &str) -> bool {
        let label = self.osutils.get_volume_label(drive).ok().flatten();
        let label_matches = label
            .as_deref()
            .map(|l| l.eq_ignore_ascii_case(required_label))
            .unwrap_or(false);
        let metadata_path = Path::new(drive).join(metadata_file.replace('\\', "/"));
        if label_matches && metadata_path.exists() {
            log::info!("Config Drive found on {drive}");
            return true;
        }
        log::debug!(
            "Looking for a Config Drive with label '{required_label}' on '{drive}'. Found mismatching label '{}'.",
            label.unwrap_or_default()
        );
        false
    }

    fn copy_drive(&self, drive: &str) -> bool {
        match replace_dir_contents(Path::new(drive), &self.base.target_path) {
            Ok(()) => true,
            Err(err) => {
                log::warn!("Failed to copy config drive from {drive}: {err}");
                false
            }
        }
    }

    fn get_config_drive_from_cdrom_drive(&self, drive_label: &str, metadata_file: &str) -> bool {
        let drives = match self.osutils.get_cdrom_drives() {
            Ok(d) => d,
            Err(err) => {
                log::debug!("Cannot list cdrom drives: {err}");
                return false;
            }
        };
        for drive in drives {
            if self.check_for_config_drive(&drive, drive_label, metadata_file) && self.copy_drive(&drive) {
                return true;
            }
        }
        false
    }

    fn get_config_drive_from_volume(&self, drive_label: &str, metadata_file: &str) -> bool {
        let volumes = match self.osutils.get_volumes() {
            Ok(v) => v,
            Err(err) => {
                log::debug!("Cannot list volumes: {err}");
                return false;
            }
        };
        for volume in volumes {
            if self.check_for_config_drive(&volume, drive_label, metadata_file) && self.copy_drive(&volume) {
                return true;
            }
        }
        false
    }

    fn get_config_drive_from_raw_hdd(&self, _drive_label: &str, _metadata_file: &str) -> bool {
        log::debug!("Raw HDD ISO config drive extraction is not supported by this build");
        false
    }

    fn get_config_drive_from_vfat(&self, _drive_label: &str, _metadata_file: &str) -> bool {
        log::debug!("VFAT config drive extraction is not supported by this build");
        false
    }

    fn get_config_drive_from_partition(&self, _drive_label: &str, _metadata_file: &str) -> bool {
        log::debug!("Partition ISO config drive extraction is not supported by this build");
        false
    }

    fn dispatch(&self, drive_label: &str, metadata_file: &str, cd_type: &str, cd_location: &str) -> bool {
        let key = format!("{cd_location}_{cd_type}");
        match key.as_str() {
            "cdrom_iso" => self.get_config_drive_from_cdrom_drive(drive_label, metadata_file),
            "hdd_iso" => self.get_config_drive_from_raw_hdd(drive_label, metadata_file),
            "hdd_vfat" => self.get_config_drive_from_vfat(drive_label, metadata_file),
            "partition_iso" => self.get_config_drive_from_partition(drive_label, metadata_file),
            "partition_vfat" => self.get_config_drive_from_volume(drive_label, metadata_file),
            _ => {
                log::debug!(
                    "Irrelevant type {cd_type} in {cd_location} location; skip"
                );
                false
            }
        }
    }
}

impl ConfigDriveManager for WindowsConfigDriveManager {
    fn get_config_drive_files(
        &self,
        drive_label: &str,
        metadata_file: &str,
        searched_types: &[String],
        searched_locations: &[String],
    ) -> bool {
        for cd_type in searched_types {
            for cd_location in searched_locations {
                log::debug!(
                    "Looking for Config Drive {cd_type} in {cd_location} with expected label {drive_label}"
                );
                if self.dispatch(drive_label, metadata_file, cd_type, cd_location) {
                    return true;
                }
            }
        }
        false
    }

    fn target_path(&self) -> &Path {
        &self.base.target_path
    }
}

/// Helper mirroring the Python `config_drive_type_location` property.
pub fn config_drive_type_location_keys() -> Vec<&'static str> {
    vec![
        "cdrom_iso",
        "hdd_iso",
        "hdd_vfat",
        "partition_iso",
        "partition_vfat",
    ]
}

/// Provide a path helper for tests of drive labels.
pub fn tag_path(base_path: &str, tag: &str) -> PathBuf {
    Path::new(base_path).join(tag)
}
