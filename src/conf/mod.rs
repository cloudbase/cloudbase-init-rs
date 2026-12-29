//! Mirrors the `cloudbaseinit.conf` package.
//!
//! All options from the Python `cloudbaseinit.conf.*` modules are registered
//! in [`options::registry`].  `Config` provides environment-independent
//! instances (no global mutable state), which makes parallel tests reliable.

pub mod config;
pub mod default;
pub mod factory;
pub mod group_options;
pub mod options;

pub use config::{CliAction, Config};
pub use options::{registry, ConfigValue, OptDef, OptType};
