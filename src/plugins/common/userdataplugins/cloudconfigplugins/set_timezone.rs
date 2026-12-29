//! Mirrors `...cloudconfigplugins.set_timezone`.

use serde_json::Value;

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::userdataplugins::cloudconfigplugins::base::CloudConfigPlugin;

#[derive(Debug, Default, Clone, Copy)]
pub struct SetTimezonePlugin;

impl SetTimezonePlugin {
    pub fn new() -> Self {
        Self
    }
}

impl CloudConfigPlugin for SetTimezonePlugin {
    fn process(&self, ctx: &mut PluginContext<'_>, data: &Value) -> Result<bool> {
        let Some(timezone) = data.as_str() else {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "invalid timezone value: {data}"
            )));
        };
        log::info!("Changing timezone to {timezone:?}");
        ctx.osutils.set_timezone(timezone)?;
        Ok(false)
    }
}
