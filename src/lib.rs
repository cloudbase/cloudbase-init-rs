//! Cloudbase-Init — Rust port of the Python `cloudbaseinit` package.
//!
//! The crate preserves the original architecture:
//! * providers under [`metadata`] discover and decode instance metadata,
//! * plugins under [`plugins`] perform provisioning steps in stages,
//! * configuration under [`conf`] mirrors the Python options and INI format.

pub mod conf;
pub mod constant;
pub mod exception;
pub mod init;
pub mod metadata;
pub mod models;
pub mod osutils;
pub mod plugins;
pub mod shell;
pub mod utils;
pub mod version;
