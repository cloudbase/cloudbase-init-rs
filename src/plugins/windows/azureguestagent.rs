//! Mirrors `cloudbaseinit.plugins.windows.azureguestagent`.

use std::path::Path;

use crate::exception::Result;
use crate::osutils::base::{OsUtils, SERVICE_STATUS_STOPPED};
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::utils::windows::unsupported;

const SERVICE_NAME_RDAGENT: &str = "RdAgent";
const SERVICE_NAME_WAGUESTAGENT: &str = "WindowsAzureGuestAgent";
const SERVICE_NAME_WA_TELEMETRY: &str = "WindowsAzureTelemetryService";

#[derive(Debug, Default, Clone, Copy)]
pub struct AzureGuestAgentPlugin;

impl AzureGuestAgentPlugin {
    pub fn new() -> Self {
        Self
    }

    fn check_delete_service(osutils: &dyn OsUtils, service_name: &str) -> Result<()> {
        if osutils.check_service_exists(service_name)? {
            let svc_status = osutils.get_service_status(service_name)?;
            if svc_status != SERVICE_STATUS_STOPPED {
                osutils.stop_service(service_name, true)?;
            }
            osutils.delete_service(service_name)?;
        }
        Ok(())
    }

    fn remove_agent_services(osutils: &dyn OsUtils) -> Result<()> {
        log::info!("Stopping and removing any existing Azure guest agent services");
        for service_name in [
            SERVICE_NAME_RDAGENT,
            SERVICE_NAME_WAGUESTAGENT,
            SERVICE_NAME_WA_TELEMETRY,
        ] {
            Self::check_delete_service(osutils, service_name)?;
        }
        Ok(())
    }

    fn remove_azure_dirs() {
        if let Ok(system_drive) = std::env::var("SystemDrive") {
            for path in ["WindowsAzure", "Packages"] {
                let full_path = Path::new(&system_drive).join("\\").join(path);
                if full_path.exists() {
                    log::info!("Removing folder: {}", full_path.display());
                    if let Err(err) = std::fs::remove_dir_all(&full_path) {
                        log::error!(
                            "Failed to remove path: {}: {err}",
                            full_path.display()
                        );
                    }
                }
            }
        }
    }
}

impl Plugin for AzureGuestAgentPlugin {
    fn name(&self) -> &'static str {
        "AzureGuestAgentPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((6, 1)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        let provisioning_data = service.get_vm_agent_package_provisioning_data()?;
        let Some(provisioning_data) = provisioning_data else {
            log::info!("Azure guest agent provisioning data not present");
            return Ok(PluginResult::execution_done());
        };
        if !provisioning_data.provision {
            log::info!("Skipping Azure guest agent provisioning as by metadata request");
            return Ok(PluginResult::execution_done());
        }
        let osutils = ctx.osutils;
        Self::remove_agent_services(osutils)?;
        Self::remove_azure_dirs();
        if provisioning_data.package_name.is_none() {
            return Err(crate::exception::CloudbaseError::ItemNotFound(
                "Azure guest agent package_name not found in metadata".to_string(),
            ));
        }
        // Guest agent package installation relies on Windows-specific registry,
        // zip extraction and service APIs.  The control flow up to this point
        // matches the Python plugin.
        unsupported::<()>("AzureGuestAgentPlugin.install_guest_agent")?;
        Ok(PluginResult::execution_done())
    }
}
