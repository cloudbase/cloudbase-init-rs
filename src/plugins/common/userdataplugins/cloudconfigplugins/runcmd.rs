//! Mirrors `...cloudconfigplugins.runcmd`.

use serde_json::Value;

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::execcmd::get_plugin_return_value;
use crate::plugins::common::userdataplugins::cloudconfigplugins::base::CloudConfigPlugin;
use crate::plugins::common::userdatautils;

#[derive(Debug, Default, Clone, Copy)]
pub struct RunCmdPlugin;

fn py_str(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Null => "None".to_string(),
        other => other.to_string(),
    }
}

impl RunCmdPlugin {
    pub fn new() -> Self {
        Self
    }

    pub fn unify_scripts(commands: &[Value], env_header: &str) -> Result<String> {
        let linesep = if cfg!(windows) { "\r\n" } else { "\n" };
        let mut script_content = format!("{env_header}{linesep}");
        let mut entries = 0usize;
        for command in commands {
            match command {
                Value::String(s) => script_content.push_str(s),
                Value::Array(subcommands) => {
                    let parts: Vec<String> = subcommands.iter().map(py_str).collect();
                    script_content.push_str(&parts.join(" "));
                }
                other => {
                    return Err(CloudbaseError::CloudbaseInit(format!(
                        "Unrecognized type '{}' in cmd content",
                        match other {
                            Value::Object(_) => "dict",
                            Value::Bool(_) => "bool",
                            Value::Number(_) => "int",
                            Value::Null => "NoneType",
                            _ => "unknown",
                        }
                    )))
                }
            }
            script_content.push_str(linesep);
            entries += 1;
        }
        log::info!("Found {entries} cloud-config runcmd entries.");
        Ok(script_content)
    }

    fn process_inner(ctx: &mut PluginContext<'_>, data: &Value) -> Result<bool> {
        if !data.is_array() {
            return Err(CloudbaseError::CloudbaseInit(
                "runcmd entries must be a list".into(),
            ));
        }
        let commands = data.as_array().cloned().unwrap_or_default();
        if commands.is_empty() {
            log::info!("No cloud-config runcmd entries found.");
            return Ok(false);
        }
        log::info!("Running cloud-config runcmd entries.");
        let env_header = ctx.osutils.get_default_script_exec_header()?;
        let script = Self::unify_scripts(&commands, &env_header)?;
        let ret_val = userdatautils::execute_user_data_script(ctx, script.as_bytes());
        let result = get_plugin_return_value(Some(ret_val as i64));
        Ok(result.reboot_required)
    }
}

impl CloudConfigPlugin for RunCmdPlugin {
    fn process(&self, ctx: &mut PluginContext<'_>, data: &Value) -> Result<bool> {
        if !is_truthy(data) {
            if data.is_array() && data.as_array().map(|a| a.is_empty()).unwrap_or(false) {
                log::info!("No cloud-config runcmd entries found.");
                return Ok(false);
            }
            if data.is_null() || data.as_array().map(|a| a.is_empty()).unwrap_or(false) {
                log::info!("No cloud-config runcmd entries found.");
                return Ok(false);
            }
        }
        match Self::process_inner(ctx, data) {
            Ok(reboot) => Ok(reboot),
            Err(ex) => {
                log::warn!("An error occurred during runcmd execution: '{ex}'");
                Ok(false)
            }
        }
    }
}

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
