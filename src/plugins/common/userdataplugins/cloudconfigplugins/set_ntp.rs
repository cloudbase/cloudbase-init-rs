//! Mirrors `...cloudconfigplugins.set_ntp`.

use serde_json::Value;

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::userdataplugins::cloudconfigplugins::base::CloudConfigPlugin;

#[derive(Debug, Default, Clone, Copy)]
pub struct SetNtpPlugin;

impl SetNtpPlugin {
    pub fn new() -> Self {
        Self
    }

    fn collect_servers(data: &Value, key: &str) -> Vec<String> {
        data.get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl CloudConfigPlugin for SetNtpPlugin {
    fn process(&self, ctx: &mut PluginContext<'_>, data: &Value) -> Result<bool> {
        if !data.is_object() {
            return Err(CloudbaseError::CloudbaseInit(
                "set_ntp data must be a dictionary".into(),
            ));
        }
        let mut ntp_servers = Self::collect_servers(data, "servers");
        ntp_servers.extend(Self::collect_servers(data, "pools"));
        let enabled = data
            .get("enabled")
            .map(|v| match v {
                Value::Null => false,
                Value::Bool(b) => *b,
                Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
                Value::String(s) => !s.is_empty(),
                Value::Array(a) => !a.is_empty(),
                Value::Object(o) => !o.is_empty(),
            })
            .unwrap_or(true);
        if enabled && !ntp_servers.is_empty() {
            log::info!("Changing NTP servers to {ntp_servers:?}.");
            ctx.osutils.set_ntp_client_config(&ntp_servers)?;
        }
        Ok(false)
    }
}
