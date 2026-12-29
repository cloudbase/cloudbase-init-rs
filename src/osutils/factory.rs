//! Mirrors `cloudbaseinit.osutils.factory`.

use std::sync::Arc;

use crate::osutils::base::OsUtils;
#[cfg(not(windows))]
use crate::osutils::posix::PosixUtils;

/// Return the OS utilities implementation for the current platform.
///
/// In Python the factory maps `os.name` (`nt`/`posix`) to `WindowsUtils` or
/// `PosixUtils`.  On Windows the Rust port falls back to `PosixUtils` only in
/// the sense that it exposes the same trait; Windows-specific operations
/// return `UnsupportedPlatform` unless a Windows implementation is supplied.
pub fn get_os_utils() -> Arc<dyn OsUtils> {
    #[cfg(windows)]
    {
        Arc::new(crate::osutils::windows::WindowsUtils::new())
    }
    #[cfg(not(windows))]
    {
        Arc::new(PosixUtils::new())
    }
}
