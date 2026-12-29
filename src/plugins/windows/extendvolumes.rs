//! Mirrors `cloudbaseinit.plugins.windows.extendvolumes`.

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::utils::windows::storage::factory as storage_factory;

#[derive(Debug, Default, Clone, Copy)]
pub struct ExtendVolumesPlugin;

impl ExtendVolumesPlugin {
    pub fn new() -> Self {
        Self
    }

    pub fn get_volumes_to_extend(ctx: &PluginContext<'_>) -> Result<Option<Vec<u32>>> {
        let Some(volumes) = ctx.config.get_list("DEFAULT", "volumes_to_extend") else {
            return Ok(None);
        };
        let mut result = Vec::new();
        for value in volumes {
            let parsed = value.trim().parse::<u32>().map_err(|_| {
                CloudbaseError::CloudbaseInit(format!("invalid volume index: {value}"))
            })?;
            result.push(parsed);
        }
        Ok(Some(result))
    }
}

impl Plugin for ExtendVolumesPlugin {
    fn name(&self) -> &'static str {
        "ExtendVolumesPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((5, 2)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let volumes_indexes = Self::get_volumes_to_extend(ctx)?;
        let storage_manager = storage_factory::get_storage_manager()?;
        storage_manager.extend_volumes(volumes_indexes)?;
        Ok(PluginResult::execute_on_next_boot(false))
    }
}
