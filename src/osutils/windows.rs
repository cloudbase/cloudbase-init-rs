//! Windows OS utilities placeholder for the `cloudbaseinit.osutils.windows`
//! module.
//!
//! The full Python implementation is built on ctypes/win32 APIs (user
//! management, networking, services, registry, storage).  This cross-platform
//! build keeps the module available when compiling for Windows and uses the
//! trait defaults for unimplemented operations, which return
//! `UnsupportedPlatform` rather than silently succeeding.

use crate::constant;
use crate::exception::Result;
use crate::osutils::base::OsUtils;

#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsUtils;

impl WindowsUtils {
    pub fn new() -> Self {
        Self
    }
}

impl OsUtils for WindowsUtils {
    fn reboot(&self) -> Result<()> {
        self.execute_process(
            &["shutdown".to_string(), "/r".to_string(), "/t".to_string(), "0".to_string()],
            false,
            false,
        )?;
        Ok(())
    }

    fn get_default_script_exec_header(&self) -> Result<String> {
        Ok(constant::SCRIPT_HEADER_CMD.to_string())
    }
}
