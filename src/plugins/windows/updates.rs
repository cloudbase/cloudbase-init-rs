//! Mirrors `cloudbaseinit.plugins.windows.updates`.

use crate::exception::Result;
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::utils::windows::updates;

#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsAutoUpdatesPlugin;

impl WindowsAutoUpdatesPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for WindowsAutoUpdatesPlugin {
    fn name(&self) -> &'static str {
        "WindowsAutoUpdatesPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((5, 2)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        let mut enable_updates = service.get_enable_automatic_updates()?;
        if enable_updates.is_none() {
            enable_updates = ctx.config.get_opt_bool("DEFAULT", "enable_automatic_updates");
        }
        if let Some(enable_updates) = enable_updates {
            log::info!("Configuring automatic updates: {enable_updates}");
            updates::set_automatic_updates(enable_updates)?;
        }
        Ok(PluginResult::execution_done())
    }
}
