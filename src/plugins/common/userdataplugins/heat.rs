//! Mirrors `cloudbaseinit.plugins.common.userdataplugins.heat`.

use std::path::Path;

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::mime::MimePart;
use crate::plugins::common::userdataplugins::base::UserDataPlugin;
use crate::plugins::common::userdatautils;

pub const HEAT_USER_DATA_FILENAME: &str = "cfn-userdata";

#[derive(Debug, Default, Clone, Copy)]
pub struct HeatPlugin;

impl HeatPlugin {
    pub fn new() -> Self {
        Self
    }

    fn check_dir(file_name: &Path) -> Result<()> {
        if let Some(dir_name) = file_name.parent() {
            if !dir_name.as_os_str().is_empty() && !dir_name.exists() {
                std::fs::create_dir_all(dir_name)?;
            }
        }
        Ok(())
    }
}

impl UserDataPlugin for HeatPlugin {
    fn get_mime_type(&self) -> &'static str {
        "text/x-cfninitdata"
    }

    fn process(&self, ctx: &mut PluginContext<'_>, part: &MimePart) -> Result<Option<i32>> {
        let Some(filename) = part.filename() else {
            return Err(CloudbaseError::CloudbaseInit(
                "Heat part has no filename".to_string(),
            ));
        };
        let heat_config_dir = ctx
            .config
            .get_str("DEFAULT", "heat_config_dir")
            .unwrap_or_else(|| "C:\\cfn".to_string());
        let file_name = Path::new(&heat_config_dir).join(filename);
        Self::check_dir(&file_name)?;

        let payload = part.payload();
        std::fs::write(&file_name, payload)?;

        if filename == HEAT_USER_DATA_FILENAME {
            let ret_val = userdatautils::execute_user_data_script(ctx, payload);
            return Ok(Some(ret_val));
        }
        Ok(None)
    }
}
