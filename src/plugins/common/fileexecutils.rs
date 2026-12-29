//! Mirrors `cloudbaseinit.plugins.common.fileexecutils`.

use std::path::Path;

use crate::plugins::common::base::PluginContext;
use crate::plugins::common::userdatautils;

/// Execute a file (script/userdata) and return its exit code.
pub fn exec_file(ctx: &PluginContext<'_>, file_path: &Path) -> i32 {
    let mut ret_val = 0;
    let path_str = file_path.to_string_lossy().to_string();
    let Some(command) = userdatautils::get_command_from_path(file_path) else {
        log::debug!("No valid extension or header found in the userdata: {path_str}");
        return ret_val;
    };
    match command.execute(ctx.osutils) {
        Ok((out, err, code)) => {
            ret_val = code;
            log::debug!("User_data stdout:\n{}", String::from_utf8_lossy(&out));
            log::debug!("User_data stderr:\n{}", String::from_utf8_lossy(&err));
        }
        Err(exc) => {
            log::warn!("An error occurred during file execution: '{exc}'");
        }
    }
    log::info!("Script \"{path_str}\" ended with exit code: {ret_val}");
    ret_val
}
