//! Mirrors `cloudbaseinit.plugins.common.userdataplugins.cloudconfig`.

use serde_json::Value;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::execcmd::{NO_REBOOT, RET_END};
use crate::plugins::common::mime::MimePart;
use crate::plugins::common::userdataplugins::base::UserDataPlugin;
use crate::plugins::common::userdataplugins::cloudconfigplugins::factory as cc_factory;
use crate::utils::serialization;

pub const DEFAULT_ORDER_VALUE: i64 = 999;

pub type CloudConfigError = CloudbaseError;

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// A simple executor class for processing cloud-config plugins.
#[derive(Debug, Clone)]
pub struct CloudConfigPluginExecutor {
    expected_plugins: Vec<(String, Value)>,
}

impl CloudConfigPluginExecutor {
    /// `_lookup_priority` closure behaviour.
    fn lookup_priority(config: &Config, plugin: &str) -> i64 {
        let configured = config.get_list("DEFAULT", "cloud_config_plugins");
        let all_plugins: Vec<String> = match configured {
            Some(list) if !list.is_empty() => list,
            _ => cc_factory::plugin_names()
                .into_iter()
                .map(ToString::to_string)
                .collect(),
        };
        all_plugins
            .iter()
            .position(|p| p == plugin)
            .map(|idx| idx as i64)
            .unwrap_or(DEFAULT_ORDER_VALUE)
    }

    /// Initialize from a YAML/JSON mapping of plugin names to values.
    pub fn from_mapping(
        mapping: serde_json::Map<String, Value>,
        config: &Config,
    ) -> Self {
        let mut expected: Vec<(String, Value)> = mapping.into_iter().collect();
        expected.sort_by_key(|(plugin, _)| Self::lookup_priority(config, plugin));
        Self {
            expected_plugins: expected,
        }
    }

    /// Initialize an executor from a yaml stream.
    pub fn from_yaml(stream: &[u8], config: &Config) -> Result<Self> {
        let content = serialization::parse_yaml(stream)
            .map_err(|_| CloudbaseError::CloudConfig("Invalid yaml stream provided.".to_string()))?;
        if !is_truthy(&content) {
            return Err(CloudbaseError::CloudConfig(
                "Empty yaml stream provided.".to_string(),
            ));
        }
        let Value::Object(mapping) = content else {
            return Err(CloudbaseError::CloudConfig(
                "Invalid yaml stream provided.".to_string(),
            ));
        };
        Ok(Self::from_mapping(mapping, config))
    }

    /// Call each plugin, in the order defined by `_lookup_priority`.
    pub fn execute(&self, ctx: &mut PluginContext<'_>) -> i32 {
        let mut reboot = NO_REBOOT;
        let mut plugins = cc_factory::load_plugins();
        let configured: Option<Vec<String>> = ctx
            .config
            .get_list("DEFAULT", "cloud_config_plugins")
            .filter(|v| !v.is_empty());

        for (plugin_name, value) in &self.expected_plugins {
            if let Some(configured) = &configured {
                if !configured.iter().any(|p| p == plugin_name) {
                    log::info!("Plugin '{plugin_name:?}' is disabled");
                    continue;
                }
            }
            let Some(method) = plugins.get_mut(plugin_name.as_str()) else {
                log::error!("Plugin '{plugin_name:?}' is currently not supported");
                continue;
            };
            match method.process(ctx, value) {
                Ok(requires_reboot) => {
                    if requires_reboot {
                        reboot = RET_END;
                    }
                }
                Err(err) => {
                    log::error!("Processing plugin {plugin_name} failed");
                    log::debug!("{err}");
                }
            }
        }
        reboot
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct CloudConfigPlugin;

impl CloudConfigPlugin {
    pub fn new() -> Self {
        Self
    }

    /// Process non-multipart cloud-config payload.
    pub fn process_non_multipart(
        &self,
        ctx: &mut PluginContext<'_>,
        part: &[u8],
    ) -> Result<Option<i32>> {
        match CloudConfigPluginExecutor::from_yaml(part, ctx.config) {
            Ok(executor) => Ok(Some(executor.execute(ctx))),
            Err(ex) => {
                log::error!("Could not process part type 'bytes': {ex:?}");
                Ok(None)
            }
        }
    }
}

impl UserDataPlugin for CloudConfigPlugin {
    fn get_mime_type(&self) -> &'static str {
        "text/cloud-config"
    }

    fn process(&self, ctx: &mut PluginContext<'_>, part: &MimePart) -> Result<Option<i32>> {
        self.process_non_multipart(ctx, part.payload())
    }

    fn process_non_multipart(
        &self,
        ctx: &mut PluginContext<'_>,
        data: &[u8],
    ) -> Result<Option<i32>> {
        CloudConfigPlugin::process_non_multipart(self, ctx, data)
    }
}
