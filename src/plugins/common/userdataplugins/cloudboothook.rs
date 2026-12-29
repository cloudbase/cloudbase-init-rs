//! Mirrors `cloudbaseinit.plugins.common.userdataplugins.cloudboothook`.

use crate::exception::Result;
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::mime::MimePart;
use crate::plugins::common::userdataplugins::base::UserDataPlugin;

#[derive(Debug, Default, Clone, Copy)]
pub struct CloudBootHookPlugin;

impl CloudBootHookPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl UserDataPlugin for CloudBootHookPlugin {
    fn get_mime_type(&self) -> &'static str {
        "text/cloud-boothook"
    }

    fn process(&self, _ctx: &mut PluginContext<'_>, _part: &MimePart) -> Result<Option<i32>> {
        log::info!("{} content is currently not supported", self.get_mime_type());
        Ok(None)
    }
}
