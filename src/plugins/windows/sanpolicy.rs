//! Mirrors `cloudbaseinit.plugins.windows.sanpolicy`.

use crate::constant;
use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::utils::windows::storage::base as storage_base;
use crate::utils::windows::storage::factory as storage_factory;

#[derive(Debug, Default, Clone, Copy)]
pub struct SANPolicyPlugin;

impl SANPolicyPlugin {
    pub fn new() -> Self {
        Self
    }

    pub fn map_san_policy(policy: &str) -> Result<u32> {
        match policy {
            constant::SAN_POLICY_ONLINE_STR => Ok(storage_base::SAN_POLICY_ONLINE),
            constant::SAN_POLICY_OFFLINE_STR => Ok(storage_base::SAN_POLICY_OFFLINE),
            constant::SAN_POLICY_OFFLINE_SHARED_STR => Ok(storage_base::SAN_POLICY_OFFLINE_SHARED),
            other => Err(CloudbaseError::CloudbaseInit(format!(
                "Unsupported SAN policy: {other}"
            ))),
        }
    }
}

impl Plugin for SANPolicyPlugin {
    fn name(&self) -> &'static str {
        "SANPolicyPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((6, 1)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        if let Some(policy) = ctx
            .config
            .get_str("DEFAULT", "san_policy")
            .filter(|p| !p.is_empty())
        {
            let storage_manager = storage_factory::get_storage_manager()?;
            let new_san_policy = Self::map_san_policy(&policy)?;
            if storage_manager.get_san_policy()? != new_san_policy {
                storage_manager.set_san_policy(new_san_policy)?;
                log::info!("SAN policy set to: {new_san_policy}");
            }
        }
        Ok(PluginResult::execution_done())
    }
}
