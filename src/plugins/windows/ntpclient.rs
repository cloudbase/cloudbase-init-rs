//! Mirrors `cloudbaseinit.plugins.windows.ntpclient`.

use std::time::Duration;

use crate::exception::{CloudbaseError, Result};
use crate::osutils::base::{
    OsUtils, SERVICE_START_MODE_AUTOMATIC, SERVICE_STATUS_RUNNING, SERVICE_STATUS_STOPPED,
};
use crate::plugins::common::base::{
    Plugin, PluginContext, PluginResult, PLUGIN_STAGE_PRE_NETWORKING,
};
use crate::plugins::common::ntpclient as common_ntp;

const W32TIME_SERVICE: &str = "w32time";

#[derive(Debug, Default, Clone, Copy)]
pub struct NTPClientPlugin;

impl NTPClientPlugin {
    pub fn new() -> Self {
        Self
    }

    /// Set the trigger mode for the w32time service to network availability.
    fn set_ntp_trigger_mode(osutils: &dyn OsUtils) -> Result<()> {
        osutils.execute_system32_process(
            &[
                "sc.exe".to_string(),
                "triggerinfo".to_string(),
                W32TIME_SERVICE.to_string(),
                "delete".to_string(),
            ],
            true,
            false,
        )?;
        osutils.execute_system32_process(
            &[
                "sc.exe".to_string(),
                "triggerinfo".to_string(),
                W32TIME_SERVICE.to_string(),
                "start/networkon".to_string(),
                "stop/networkoff".to_string(),
            ],
            true,
            false,
        )?;
        Ok(())
    }

    /// Verify that the time service is up and try to start it.
    pub fn verify_time_service(ctx: &PluginContext<'_>) -> Result<()> {
        let osutils = ctx.osutils;
        let svc_start_mode = osutils.get_service_start_mode(W32TIME_SERVICE)?;
        if svc_start_mode != SERVICE_START_MODE_AUTOMATIC {
            osutils.set_service_start_mode(W32TIME_SERVICE, SERVICE_START_MODE_AUTOMATIC)?;
        }
        if osutils.check_os_version(6, 1, 0)? {
            Self::set_ntp_trigger_mode(osutils)?;
        }
        let mut svc_status = osutils.get_service_status(W32TIME_SERVICE)?;
        if svc_status == SERVICE_STATUS_STOPPED {
            osutils.start_service(W32TIME_SERVICE)?;
            let mut i = 0;
            let max_retries = 30;
            while svc_status != SERVICE_STATUS_RUNNING {
                if i >= max_retries {
                    return Err(CloudbaseError::CloudbaseInit(format!(
                        "Service {W32TIME_SERVICE} did not start"
                    )));
                }
                std::thread::sleep(Duration::from_secs(1));
                svc_status = osutils.get_service_status(W32TIME_SERVICE)?;
                i += 1;
            }
        }
        Ok(())
    }
}

impl Plugin for NTPClientPlugin {
    fn name(&self) -> &'static str {
        "NTPClientPlugin"
    }

    fn execution_stage(&self) -> &'static str {
        PLUGIN_STAGE_PRE_NETWORKING
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let verifier = |c: &PluginContext<'_>| -> Result<()> { Self::verify_time_service(c) };
        common_ntp::execute_ntp_client(ctx, Some(&verifier))
    }
}
