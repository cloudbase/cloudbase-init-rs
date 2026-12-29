//! Mirrors `...cloudconfigplugins.set_hostname`.

use serde_json::Value;

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::userdataplugins::cloudconfigplugins::base::CloudConfigPlugin;
use crate::utils::hostname;

#[derive(Debug, Default, Clone, Copy)]
pub struct SetHostnamePlugin;

impl SetHostnamePlugin {
    pub fn new() -> Self {
        Self
    }
}

impl CloudConfigPlugin for SetHostnamePlugin {
    fn process(&self, ctx: &mut PluginContext<'_>, data: &Value) -> Result<bool> {
        let Some(hostname_value) = data.as_str() else {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "invalid hostname value: {data}"
            )));
        };
        log::info!("Changing hostname to {hostname_value:?}");
        let (_, reboot_required) =
            hostname::set_hostname(ctx.osutils, hostname_value, ctx.config)?;
        Ok(reboot_required)
    }
}
