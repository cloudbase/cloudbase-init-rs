//! Mirrors `cloudbaseinit.plugins.common.userdataplugins.parthandler`.
//!
//! The Python implementation dynamically imports user-supplied Python modules
//! to register part handlers.  Executing arbitrary Python is intentionally not
//! supported by the Rust port; the file is still written to the temporary
//! directory and a warning is logged.

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::mime::MimePart;
use crate::plugins::common::userdataplugins::base::UserDataPlugin;

#[derive(Debug, Default, Clone, Copy)]
pub struct PartHandlerPlugin;

impl PartHandlerPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl UserDataPlugin for PartHandlerPlugin {
    fn get_mime_type(&self) -> &'static str {
        "text/part-handler"
    }

    fn process(&self, _ctx: &mut PluginContext<'_>, part: &MimePart) -> Result<Option<i32>> {
        let Some(filename) = part.filename() else {
            return Err(CloudbaseError::CloudbaseInit(
                "part-handler has no filename".to_string(),
            ));
        };
        let part_handler_path = std::env::temp_dir().join(filename);
        std::fs::write(&part_handler_path, part.payload())?;
        log::warn!(
            "Part handler plugins require a Python interpreter and are not supported by the Rust port: {}",
            part_handler_path.display()
        );
        Ok(None)
    }
}
