//! Mirrors `cloudbaseinit.metadata.services.osconfigdrive.factory`.

use crate::metadata::services::osconfigdrive::base::ConfigDriveManager;

/// Return the config drive manager for the current platform.
///
/// Unlike the Python implementation (which raises `NotImplementedError` on
/// POSIX), the Rust port also provides a POSIX directory based manager.
pub fn get_config_drive_manager() -> Box<dyn ConfigDriveManager> {
    #[cfg(windows)]
    {
        let osutils = crate::osutils::factory::get_os_utils();
        Box::new(crate::metadata::services::osconfigdrive::windows::WindowsConfigDriveManager::new(osutils))
    }
    #[cfg(not(windows))]
    {
        Box::new(crate::metadata::services::osconfigdrive::posix::PosixConfigDriveManager::new())
    }
}
