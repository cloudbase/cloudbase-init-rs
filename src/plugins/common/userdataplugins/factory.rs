//! Mirrors `cloudbaseinit.plugins.common.userdataplugins.factory`.

use std::collections::HashMap;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::userdataplugins::base::UserDataPlugin;
use crate::plugins::common::userdataplugins::cloudboothook::CloudBootHookPlugin;
use crate::plugins::common::userdataplugins::cloudconfig::CloudConfigPlugin;
use crate::plugins::common::userdataplugins::heat::HeatPlugin;
use crate::plugins::common::userdataplugins::multipartmixed::MultipartMixedPlugin;
use crate::plugins::common::userdataplugins::parthandler::PartHandlerPlugin;
use crate::plugins::common::userdataplugins::shellscript::ShellScriptPlugin;

/// Create a userdata plugin from its configured class path.
pub fn create_plugin(class_path: &str) -> Option<Box<dyn UserDataPlugin>> {
    match class_path {
        "cloudbaseinit.plugins.common.userdataplugins.parthandler.PartHandlerPlugin" => {
            Some(Box::new(PartHandlerPlugin::new()))
        }
        "cloudbaseinit.plugins.common.userdataplugins.cloudconfig.CloudConfigPlugin" => {
            Some(Box::new(CloudConfigPlugin::new()))
        }
        "cloudbaseinit.plugins.common.userdataplugins.cloudboothook.CloudBootHookPlugin" => {
            Some(Box::new(CloudBootHookPlugin::new()))
        }
        "cloudbaseinit.plugins.common.userdataplugins.shellscript.ShellScriptPlugin" => {
            Some(Box::new(ShellScriptPlugin::new()))
        }
        "cloudbaseinit.plugins.common.userdataplugins.multipartmixed.MultipartMixedPlugin" => {
            Some(Box::new(MultipartMixedPlugin::new()))
        }
        "cloudbaseinit.plugins.common.userdataplugins.heat.HeatPlugin" => {
            Some(Box::new(HeatPlugin::new()))
        }
        _ => None,
    }
}

/// Load all userdata plugins configured in `user_data_plugins`, keyed by MIME
/// type.  Later entries override earlier ones with the same MIME type.
pub fn load_plugins(config: &Config) -> Result<HashMap<String, Box<dyn UserDataPlugin>>> {
    let mut plugins: HashMap<String, Box<dyn UserDataPlugin>> = HashMap::new();
    for class_path in config.get_list_or_empty("DEFAULT", "user_data_plugins") {
        let Some(plugin) = create_plugin(&class_path) else {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "Could not load userdata plugin class '{class_path}'"
            )));
        };
        let mime_type = plugin.get_mime_type().to_string();
        plugins.insert(mime_type, plugin);
    }
    Ok(plugins)
}
