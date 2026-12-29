//! Mirrors `cloudbaseinit.plugins.windows.displayidletimeout`.

use crate::exception::Result;
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::utils::windows::powercfg;

#[derive(Debug, Default, Clone, Copy)]
pub struct DisplayIdleTimeoutConfigPlugin;

impl DisplayIdleTimeoutConfigPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for DisplayIdleTimeoutConfigPlugin {
    fn name(&self) -> &'static str {
        "DisplayIdleTimeoutConfigPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((6, 2)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let timeout = ctx.config.get_int("DEFAULT", "display_idle_timeout");
        log::info!("Setting display idle timeout: {timeout}");
        powercfg::set_display_idle_timeout(timeout.max(0) as u32)?;
        Ok(PluginResult::execution_done())
    }
}
