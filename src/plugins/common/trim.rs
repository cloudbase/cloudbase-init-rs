//! Mirrors `cloudbaseinit.plugins.common.trim`.

use crate::exception::Result;
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};

#[derive(Debug, Default, Clone, Copy)]
pub struct TrimConfigPlugin;

impl TrimConfigPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for TrimConfigPlugin {
    fn name(&self) -> &'static str {
        "TrimConfigPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((6, 1)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let trim_enabled = ctx.config.get_bool("DEFAULT", "trim_enabled");
        ctx.osutils.enable_trim(trim_enabled)?;
        log::info!("TRIM enabled status: {trim_enabled}");
        Ok(PluginResult::execution_done())
    }
}
