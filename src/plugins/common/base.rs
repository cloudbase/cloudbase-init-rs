//! Mirrors `cloudbaseinit.plugins.common.base`.

use std::collections::HashMap;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::MetadataService;
use crate::osutils::base::OsUtils;

pub const PLUGIN_EXECUTION_DONE: i32 = 1;
pub const PLUGIN_EXECUTE_ON_NEXT_BOOT: i32 = 2;

pub const PLUGIN_STAGE_PRE_NETWORKING: &str = "PRE_NETWORKING";
pub const PLUGIN_STAGE_PRE_METADATA_DISCOVERY: &str = "PRE_METADATA_DISCOVERY";
pub const PLUGIN_STAGE_MAIN: &str = "MAIN";

/// Shared data passed between plugins during a stage.  A value of `None`
/// represents an explicitly cleared entry (as used by the WinRM certificate
/// plugin after consuming the password).
pub type SharedData = HashMap<String, Option<String>>;

/// Result of a plugin execution: status code and whether a reboot is needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginResult {
    pub status: i32,
    pub reboot_required: bool,
}

impl PluginResult {
    pub fn execution_done() -> Self {
        Self {
            status: PLUGIN_EXECUTION_DONE,
            reboot_required: false,
        }
    }

    pub fn execution_done_with_reboot(reboot_required: bool) -> Self {
        Self {
            status: PLUGIN_EXECUTION_DONE,
            reboot_required,
        }
    }

    pub fn execute_on_next_boot(reboot_required: bool) -> Self {
        Self {
            status: PLUGIN_EXECUTE_ON_NEXT_BOOT,
            reboot_required,
        }
    }

    pub fn new(status: i32, reboot_required: bool) -> Self {
        Self {
            status,
            reboot_required,
        }
    }
}

/// Context passed to plugins, mirroring the global `CONF`, `osutils_factory`
/// and `(service, shared_data)` arguments of the Python implementation.
pub struct PluginContext<'a> {
    pub config: &'a Config,
    pub osutils: &'a dyn OsUtils,
    pub service: Option<&'a dyn MetadataService>,
    pub shared_data: &'a mut SharedData,
}

impl<'a> PluginContext<'a> {
    pub fn require_service(&self) -> Result<&'a dyn MetadataService> {
        self.service.ok_or_else(|| {
            CloudbaseError::CloudbaseInit("this plugin requires a metadata service".to_string())
        })
    }
}

/// Get a shared-data value, using `default` only when the key is absent.
/// An explicitly stored `None` is preserved as `None` (like `dict.get`).
pub fn shared_get(
    shared_data: &SharedData,
    key: &str,
    default: Option<&str>,
) -> Option<String> {
    match shared_data.get(key) {
        Some(value) => value.clone(),
        None => default.map(ToString::to_string),
    }
}

/// Plugin contract mirroring `BasePlugin`.
pub trait Plugin: Send + Sync {
    /// Python class name (used as the plugin identifier in plugin status).
    fn name(&self) -> &'static str;

    /// Execution stage (`PLUGIN_STAGE_*`).  Defaults to MAIN.
    fn execution_stage(&self) -> &'static str {
        PLUGIN_STAGE_MAIN
    }

    /// Returns `(required_platform, min_os_version)`.
    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (None, None)
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult>;
}
