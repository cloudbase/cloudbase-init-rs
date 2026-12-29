//! Mirrors `cloudbaseinit.plugins.windows.bootconfig`.

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::utils::windows::{bootconfig as bootconfig_utils, unsupported};

#[derive(Debug, Default, Clone, Copy)]
pub struct BootStatusPolicyPlugin;

impl BootStatusPolicyPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for BootStatusPolicyPlugin {
    fn name(&self) -> &'static str {
        "BootStatusPolicyPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((6, 0)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        if let Some(policy) = ctx
            .config
            .get_str("DEFAULT", "bcd_boot_status_policy")
            .filter(|p| !p.is_empty())
        {
            log::info!("Configuring boot status policy: {policy}");
            bootconfig_utils::set_boot_status_policy(&policy)?;
        }
        Ok(PluginResult::execution_done())
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct BCDConfigPlugin;

impl BCDConfigPlugin {
    pub fn new() -> Self {
        Self
    }

    fn set_unique_disk_id(phys_disk_path: &str) -> Result<()> {
        log::info!("Setting unique id on disk: {phys_disk_path}");
        unsupported::<()>("disk.set_unique_id")
    }
}

impl Plugin for BCDConfigPlugin {
    fn name(&self) -> &'static str {
        "BCDConfigPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((6, 0)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        if ctx.config.get_bool("DEFAULT", "set_unique_boot_disk_id") {
            let devices = bootconfig_utils::get_boot_system_devices()?;
            if devices.len() == 1 {
                log::info!("Configuring boot device");
                bootconfig_utils::set_current_bcd_device_to_boot_partition()?;
                Self::set_unique_disk_id("\\\\.\\PHYSICALDRIVE0")?;
            }
        }
        bootconfig_utils::enable_auto_recovery(
            ctx.config.get_bool("DEFAULT", "bcd_enable_auto_recovery"),
        )?;
        Ok(PluginResult::execution_done())
    }
}

/// Keep CloudbaseError relation checked for unsupported bootconfig helper.
pub fn boot_status_policy_error() -> CloudbaseError {
    CloudbaseError::UnsupportedPlatform("bootconfig".to_string())
}
