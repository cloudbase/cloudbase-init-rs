//! Mirrors the `cloudbaseinit.osutils` package.

pub mod base;
pub mod factory;
pub mod posix;
#[cfg(windows)]
pub mod windows;

pub use base::OsUtils;
