//! Mirrors `cloudbaseinit.plugins.common.ephemeraldisk`.

use std::path::Path;

use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::MetadataService;
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};

#[derive(Debug, Default, Clone, Copy)]
pub struct EphemeralDiskPlugin;

impl EphemeralDiskPlugin {
    pub fn new() -> Self {
        Self
    }

    fn get_ephemeral_disk_volume_by_mount_point(
        ctx: &PluginContext<'_>,
    ) -> Result<Option<String>> {
        if let Some(mount_point) = ctx
            .config
            .get_str("DEFAULT", "ephemeral_disk_volume_mount_point")
            .filter(|m| !m.is_empty())
        {
            match ctx
                .osutils
                .get_volume_path_names_by_mount_point(&mount_point)
            {
                Ok(paths) => {
                    if let Some(first) = paths.into_iter().next() {
                        return Ok(Some(first));
                    }
                }
                Err(CloudbaseError::ItemNotFound(_)) => {
                    log::debug!("Ephemeral disk mount point not found: {mount_point}");
                }
                Err(err) => return Err(err),
            }
        }
        Ok(None)
    }

    fn get_ephemeral_disk_volume_by_label(ctx: &PluginContext<'_>) -> Result<Option<String>> {
        if let Some(label_cfg) = ctx
            .config
            .get_str("DEFAULT", "ephemeral_disk_volume_label")
            .filter(|l| !l.is_empty())
        {
            let logical_drives = ctx.osutils.get_logical_drives()?;
            for logical_drive in logical_drives {
                let label = ctx.osutils.get_volume_label(&logical_drive)?;
                if let Some(label) = label {
                    if label.to_uppercase() == label_cfg.to_uppercase() {
                        return Ok(Some(logical_drive));
                    }
                }
            }
        }
        Ok(None)
    }

    fn get_ephemeral_disk_volume_path(ctx: &PluginContext<'_>) -> Result<Option<String>> {
        match Self::get_ephemeral_disk_volume_by_mount_point(ctx)? {
            Some(path) => Ok(Some(path)),
            None => Self::get_ephemeral_disk_volume_by_label(ctx),
        }
    }

    fn set_ephemeral_disk_data_loss_warning(
        service: &dyn MetadataService,
        disk_warning_path: &Path,
    ) -> Result<()> {
        log::debug!(
            "Setting ephemeral disk data loss warning: {}",
            disk_warning_path.display()
        );
        let data_loss_warning = match service.get_ephemeral_disk_data_loss_warning() {
            Ok(content) => content,
            Err(CloudbaseError::NotExistingMetadata) => {
                log::debug!(
                    "Metadata service does not provide an ephemeral disk data loss warning content"
                );
                Vec::new()
            }
            Err(err) => return Err(err),
        };
        std::fs::write(disk_warning_path, data_loss_warning)?;
        Ok(())
    }
}

impl Plugin for EphemeralDiskPlugin {
    fn name(&self) -> &'static str {
        "EphemeralDiskPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((5, 2)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        match service.get_ephemeral_disk_data_loss_warning() {
            Ok(_) => {}
            Err(CloudbaseError::NotExistingMetadata) => {
                return Ok(PluginResult::execution_done())
            }
            Err(err) => return Err(err),
        }

        let ephemeral_disk_volume_path = Self::get_ephemeral_disk_volume_path(ctx)?;
        match ephemeral_disk_volume_path {
            None => log::info!("Ephemeral disk volume not found"),
            Some(volume_path) => {
                if let Some(warning_rel) = ctx
                    .config
                    .get_str("DEFAULT", "ephemeral_disk_data_loss_warning_path")
                    .filter(|p| !p.is_empty())
                {
                    let disk_warning_path = Path::new(&volume_path).join(warning_rel);
                    Self::set_ephemeral_disk_data_loss_warning(service, &disk_warning_path)?;
                }
            }
        }
        Ok(PluginResult::execution_done())
    }
}
