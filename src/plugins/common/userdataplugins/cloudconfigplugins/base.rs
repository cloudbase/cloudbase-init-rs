//! Mirrors
//! `cloudbaseinit.plugins.common.userdataplugins.cloudconfigplugins.base`.

use serde_json::Value;

use crate::exception::Result;
use crate::plugins::common::base::PluginContext;

/// Base plugin class for cloud-config sections.
pub trait CloudConfigPlugin: Send + Sync {
    /// Process the section data; returns whether a reboot is required.
    fn process(&self, ctx: &mut PluginContext<'_>, data: &Value) -> Result<bool>;
}
