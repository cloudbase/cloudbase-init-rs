//! Mirrors `cloudbaseinit.metadata.services.osconfigdrive`.

pub mod base;
pub mod factory;
pub mod posix;
#[cfg(windows)]
pub mod windows;

pub use base::{BaseConfigDriveManager, ConfigDriveManager};
pub use factory::get_config_drive_manager;
