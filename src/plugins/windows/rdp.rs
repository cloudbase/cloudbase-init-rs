//! Mirrors `cloudbaseinit.plugins.windows.rdp`.

use crate::exception::Result;
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::utils::windows::rdp;

#[derive(Debug, Default, Clone, Copy)]
pub struct RDPSettingsPlugin;

impl RDPSettingsPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for RDPSettingsPlugin {
    fn name(&self) -> &'static str {
        "RDPSettingsPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((5, 2)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let keepalive = ctx.config.get_bool("DEFAULT", "rdp_set_keepalive");
        log::info!("Setting RDP KeepAlive: {keepalive}");
        rdp::set_rdp_keepalive(keepalive)?;
        Ok(PluginResult::execution_done())
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct RDPPostCertificateThumbprintPlugin;

impl RDPPostCertificateThumbprintPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for RDPPostCertificateThumbprintPlugin {
    fn name(&self) -> &'static str {
        "RDPPostCertificateThumbprintPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((5, 2)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        if !service.can_post_rdp_cert_thumbprint() {
            log::info!(
                "The service does not provide the capability to post the RDP certificate thumbprint"
            );
        } else {
            let cert_thumb = rdp::get_rdp_certificate_thumbprint()?;
            log::info!("Posting the RDP certificate thumbprint: {cert_thumb}");
            service.post_rdp_cert_thumbprint(&cert_thumb)?;
        }
        Ok(PluginResult::execution_done())
    }
}
