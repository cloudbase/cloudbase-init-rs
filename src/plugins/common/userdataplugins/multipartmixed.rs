//! Mirrors `cloudbaseinit.plugins.common.userdataplugins.multipartmixed`.

use crate::exception::Result;
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::mime::MimePart;
use crate::plugins::common::userdataplugins::base::UserDataPlugin;

#[derive(Debug, Default, Clone, Copy)]
pub struct MultipartMixedPlugin;

impl MultipartMixedPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl UserDataPlugin for MultipartMixedPlugin {
    fn get_mime_type(&self) -> &'static str {
        "multipart/mixed"
    }

    fn process(&self, _ctx: &mut PluginContext<'_>, _part: &MimePart) -> Result<Option<i32>> {
        Ok(None)
    }
}
