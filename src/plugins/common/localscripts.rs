//! Mirrors `cloudbaseinit.plugins.common.localscripts`.

use std::path::{Path, PathBuf};

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult, PLUGIN_EXECUTION_DONE};
use crate::plugins::common::execcmd::get_plugin_return_value;
use crate::plugins::common::fileexecutils;

#[derive(Debug, Default, Clone, Copy)]
pub struct LocalScriptsPlugin;

impl LocalScriptsPlugin {
    pub fn new() -> Self {
        Self
    }

    pub fn get_files_in_dir(path: &Path) -> Result<Vec<PathBuf>> {
        let mut files: Vec<PathBuf> = Vec::new();
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let file_path = entry.path();
            if file_path.is_file() {
                files.push(file_path);
            }
        }
        files.sort();
        Ok(files)
    }
}

impl Plugin for LocalScriptsPlugin {
    fn name(&self) -> &'static str {
        "LocalScriptsPlugin"
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let mut plugin_status = PLUGIN_EXECUTION_DONE;
        let mut reboot = false;

        if let Some(local_scripts_path) = ctx.config.get_str("DEFAULT", "local_scripts_path") {
            if !local_scripts_path.is_empty() {
                let files = Self::get_files_in_dir(Path::new(&local_scripts_path))
                    .map_err(|err| CloudbaseError::Os(err.to_string()))?;
                for file_path in files {
                    let ret_val = fileexecutils::exec_file(ctx, &file_path);
                    let plugin_result = get_plugin_return_value(Some(ret_val as i64));
                    plugin_status = std::cmp::max(plugin_status, plugin_result.status);
                    reboot = reboot || plugin_result.reboot_required;
                    if reboot {
                        break;
                    }
                }
            }
        }
        Ok(PluginResult::new(plugin_status, reboot))
    }
}
