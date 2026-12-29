//! Mirrors `cloudbaseinit.plugins.common.userdataplugins.base`.

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::mime::MimePart;

/// Contract for MIME content-type userdata plugins.
pub trait UserDataPlugin: Send + Sync {
    fn get_mime_type(&self) -> &'static str;

    /// Process one MIME part.  Returns the optional script/plugin return code
    /// used by `execcmd.get_plugin_return_value`.
    fn process(&self, ctx: &mut PluginContext<'_>, part: &MimePart) -> Result<Option<i32>>;

    /// Process non-multipart userdata (only cloud-config implements this).
    fn process_non_multipart(
        &self,
        _ctx: &mut PluginContext<'_>,
        _data: &[u8],
    ) -> Result<Option<i32>> {
        Err(CloudbaseError::NotImplemented(
            "process_non_multipart".to_string(),
        ))
    }
}
