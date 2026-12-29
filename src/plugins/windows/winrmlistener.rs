//! Mirrors `cloudbaseinit.plugins.windows.winrmlistener`.

use crate::exception::Result;
use crate::metadata::services::base::{MetadataService, WinrmListenerConfig};
use crate::osutils::base::{
    OsUtils, PROTOCOL_TCP, SERVICE_START_MODE_AUTOMATIC, SERVICE_START_MODE_DISABLED,
    SERVICE_START_MODE_MANUAL, SERVICE_STATUS_STOPPED,
};
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::utils::windows::security::WindowsSecurityUtils;
use crate::utils::windows::winrmconfig::{self, WinRMConfig};
use crate::utils::windows::x509::CryptoAPICertManager;

const CERT_SUBJECT: &str = "CN=Cloudbase-Init WinRM";
const WINRM_SERVICE_NAME: &str = "WinRM";

#[derive(Debug, Default, Clone, Copy)]
pub struct ConfigWinRMListenerPlugin;

impl ConfigWinRMListenerPlugin {
    pub fn new() -> Self {
        Self
    }

    fn check_winrm_service(osutils: &dyn OsUtils) -> Result<bool> {
        if !osutils.check_service_exists(WINRM_SERVICE_NAME)? {
            log::warn!(
                "Cannot configure the WinRM listener as the service is not available"
            );
            return Ok(false);
        }
        let start_mode = osutils.get_service_start_mode(WINRM_SERVICE_NAME)?;
        if start_mode == SERVICE_START_MODE_MANUAL || start_mode == SERVICE_START_MODE_DISABLED {
            osutils.set_service_start_mode(WINRM_SERVICE_NAME, SERVICE_START_MODE_AUTOMATIC)?;
        }
        let service_status = osutils.get_service_status(WINRM_SERVICE_NAME)?;
        if service_status == SERVICE_STATUS_STOPPED {
            osutils.start_service(WINRM_SERVICE_NAME)?;
        }
        Ok(true)
    }

    fn get_winrm_listeners_config(
        ctx: &PluginContext<'_>,
        service: &dyn MetadataService,
    ) -> Result<Vec<WinrmListenerConfig>> {
        if let Some(listeners_config) = service.get_winrm_listeners_configuration()? {
            return Ok(listeners_config);
        }
        let mut listeners = Vec::new();
        if ctx.config.get_bool("DEFAULT", "winrm_configure_http_listener") {
            listeners.push(WinrmListenerConfig {
                protocol: winrmconfig::LISTENER_PROTOCOL_HTTP.to_string(),
                certificate_thumbprint: None,
            });
        }
        if ctx.config.get_bool("DEFAULT", "winrm_configure_https_listener") {
            listeners.push(WinrmListenerConfig {
                protocol: winrmconfig::LISTENER_PROTOCOL_HTTPS.to_string(),
                certificate_thumbprint: None,
            });
        }
        Ok(listeners)
    }

    fn create_self_signed_certificate() -> Result<String> {
        log::info!("Generating self signed certificate for WinRM HTTPS listener");
        let cert_manager = CryptoAPICertManager::new();
        let (cert_thumbprint, _) = cert_manager.create_self_signed_cert(
            CERT_SUBJECT,
            false,
            crate::utils::windows::x509::STORE_NAME_MY,
        )?;
        Ok(cert_thumbprint)
    }

    fn configure_winrm_listener(
        osutils: &dyn OsUtils,
        winrm_config: &WinRMConfig,
        protocol: &str,
        cert_thumbprint: Option<&str>,
    ) -> Result<()> {
        if winrm_config.get_listener(protocol)?.is_some() {
            winrm_config.delete_listener(protocol)?;
        }
        winrm_config.create_listener(cert_thumbprint, protocol)?;
        let listener_config = winrm_config.get_listener(protocol)?;
        let listener_port = listener_config
            .and_then(|c| c.get("Port").cloned())
            .and_then(|p| p.parse::<u32>().ok())
            .unwrap_or(0);
        let rule_name = format!("WinRM {protocol}");
        osutils.firewall_create_rule(&rule_name, listener_port, PROTOCOL_TCP, true)?;
        Ok(())
    }
}

impl Plugin for ConfigWinRMListenerPlugin {
    fn name(&self) -> &'static str {
        "ConfigWinRMListenerPlugin"
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        let osutils = ctx.osutils;
        if !Self::check_winrm_service(osutils)? {
            return Ok(PluginResult::execute_on_next_boot(false));
        }
        let listeners_config = Self::get_winrm_listeners_config(ctx, service)?;
        if listeners_config.is_empty() {
            log::info!("No WinRM listener configuration provided");
            return Ok(PluginResult::execution_done());
        }

        let security_utils = WindowsSecurityUtils;
        let disable_uac_remote_restrictions = osutils.check_os_version(6, 0, 0)?
            && !osutils.check_os_version(6, 2, 0)?
            && security_utils.get_uac_remote_restrictions();
        let execution_result: Result<()> = (|| {
            if disable_uac_remote_restrictions {
                log::debug!("Disabling UAC remote restrictions");
                security_utils.set_uac_remote_restrictions(false)?;
            }
            let winrm_config = WinRMConfig::new()?;
            winrm_config.set_auth_config(
                Some(ctx.config.get_bool("DEFAULT", "winrm_enable_basic_auth")),
                None,
            )?;
            for listener_config in listeners_config {
                let protocol = listener_config.protocol.to_uppercase();
                let mut cert_thumb: Option<String> = None;
                if protocol == winrmconfig::LISTENER_PROTOCOL_HTTPS {
                    cert_thumb = listener_config
                        .certificate_thumbprint
                        .filter(|t| !t.is_empty());
                    if cert_thumb.is_none() {
                        cert_thumb = Some(Self::create_self_signed_certificate()?);
                    }
                }
                log::info!(
                    "Configuring WinRM listener for protocol: {protocol}, certificate thumbprint: {cert_thumb:?}"
                );
                Self::configure_winrm_listener(
                    osutils,
                    &winrm_config,
                    &protocol,
                    cert_thumb.as_deref(),
                )?;
            }
            Ok(())
        })();
        if disable_uac_remote_restrictions {
            log::debug!("Enabling UAC remote restrictions");
            security_utils.set_uac_remote_restrictions(true)?;
        }
        execution_result?;
        Ok(PluginResult::execution_done())
    }
}
