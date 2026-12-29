//! Mirrors `cloudbaseinit.plugins`.

pub mod common;
pub mod factory;
pub mod windows;

pub use common::base::{
    Plugin, PluginContext, PluginResult, SharedData, PLUGIN_EXECUTE_ON_NEXT_BOOT,
    PLUGIN_EXECUTION_DONE, PLUGIN_STAGE_MAIN, PLUGIN_STAGE_PRE_METADATA_DISCOVERY,
    PLUGIN_STAGE_PRE_NETWORKING,
};
