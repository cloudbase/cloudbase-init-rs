//! Mirrors `cloudbaseinit.plugins.common.sethostname`.

use crate::exception::Result;
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::utils::hostname as hostname_utils;

#[derive(Debug, Default, Clone, Copy)]
pub struct SetHostNamePlugin;

impl SetHostNamePlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for SetHostNamePlugin {
    fn name(&self) -> &'static str {
        "SetHostNamePlugin"
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        let metadata_host_name = service.get_host_name()?;
        let Some(metadata_host_name) = metadata_host_name.filter(|h| !h.is_empty()) else {
            log::debug!("Hostname not found in metadata");
            return Ok(PluginResult::execution_done());
        };
        let (_, reboot_required) =
            hostname_utils::set_hostname(ctx.osutils, &metadata_host_name, ctx.config)?;
        Ok(PluginResult::new(
            crate::plugins::common::base::PLUGIN_EXECUTION_DONE,
            reboot_required,
        ))
    }
}
