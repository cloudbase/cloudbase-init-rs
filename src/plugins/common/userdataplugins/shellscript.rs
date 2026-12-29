//! Mirrors `cloudbaseinit.plugins.common.userdataplugins.shellscript`.

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::fileexecutils;
use crate::plugins::common::mime::MimePart;
use crate::plugins::common::userdataplugins::base::UserDataPlugin;

#[derive(Debug, Default, Clone, Copy)]
pub struct ShellScriptPlugin;

impl ShellScriptPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl UserDataPlugin for ShellScriptPlugin {
    fn get_mime_type(&self) -> &'static str {
        "text/x-shellscript"
    }

    fn process(&self, ctx: &mut PluginContext<'_>, part: &MimePart) -> Result<Option<i32>> {
        let Some(file_name) = part.filename() else {
            return Err(CloudbaseError::CloudbaseInit(
                "shellscript part has no filename".to_string(),
            ));
        };
        let target_path = std::env::temp_dir().join(file_name);

        let result: Result<i32> = (|| {
            std::fs::write(&target_path, part.payload())?;
            Ok(fileexecutils::exec_file(ctx, &target_path))
        })();

        let exists = target_path.exists();
        if exists {
            let _ = std::fs::remove_file(&target_path);
        }

        match result {
            Ok(ret_val) => Ok(Some(ret_val)),
            Err(ex) => {
                log::warn!("An error occurred during user_data execution: '{ex}'");
                Ok(None)
            }
        }
    }
}
