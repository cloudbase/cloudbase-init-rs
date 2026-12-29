//! Mirrors `cloudbaseinit.plugins.common.ntpclient`.

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::{
    Plugin, PluginContext, PluginResult, PLUGIN_EXECUTION_DONE, PLUGIN_STAGE_PRE_NETWORKING,
};
use crate::utils::dhcp;

/// Unpack NTP server IPv4 addresses from a DHCP option payload.
pub fn unpack_ntp_hosts(ntp_option_data: &[u8]) -> Result<Vec<String>> {
    let mut hosts = Vec::new();
    for chunk in ntp_option_data.chunks(4) {
        if chunk.len() != 4 {
            return Err(CloudbaseError::CloudbaseInit(
                "invalid NTP option payload length".to_string(),
            ));
        }
        hosts.push(format!("{}.{}.{}.{}", chunk[0], chunk[1], chunk[2], chunk[3]));
    }
    Ok(hosts)
}

/// Shared NTP client logic.  `verify_time_service` is used by the Windows
/// subclass to configure the w32time service.
pub fn execute_ntp_client(
    ctx: &mut PluginContext<'_>,
    verify_time_service: Option<&dyn Fn(&PluginContext<'_>) -> Result<()>>,
) -> Result<PluginResult> {
    let mut reboot_required = false;

    let configured_utc = ctx.config.get_bool("DEFAULT", "real_time_clock_utc");
    if ctx.osutils.is_real_time_clock_utc()? != configured_utc {
        ctx.osutils.set_real_time_clock_utc(configured_utc)?;
        log::info!("RTC set to UTC: {configured_utc}");
        reboot_required = true;
    }

    if ctx.config.get_bool("DEFAULT", "ntp_enable_service") {
        if let Some(verify) = verify_time_service {
            verify(ctx)?;
        }
        log::info!("NTP client service enabled");
    }

    if ctx.config.get_bool("DEFAULT", "ntp_use_dhcp_config") {
        let dhcp_hosts = ctx.osutils.get_dhcp_hosts_in_use()?;
        let mut ntp_option_data: Option<Vec<u8>> = None;
        for (_adapter, _mac, dhcp_host) in dhcp_hosts {
            let options_data =
                dhcp::get_dhcp_options(ctx.osutils, Some(&dhcp_host), &[dhcp::OPTION_NTP_SERVERS]);
            if let Some(options_data) = options_data {
                if let Some(data) = options_data
                    .get(&dhcp::OPTION_NTP_SERVERS)
                    .filter(|d| !d.is_empty())
                {
                    ntp_option_data = Some(data.clone());
                    break;
                }
            }
        }

        let Some(ntp_option_data) = ntp_option_data else {
            log::debug!("Could not obtain the NTP configuration via DHCP");
            return Ok(PluginResult::new(
                crate::plugins::common::base::PLUGIN_EXECUTE_ON_NEXT_BOOT,
                reboot_required,
            ));
        };
        let ntp_hosts = unpack_ntp_hosts(&ntp_option_data)?;
        ctx.osutils.set_ntp_client_config(&ntp_hosts)?;
        log::info!("NTP client configured. Server(s): {ntp_hosts:?}");
    }

    Ok(PluginResult::new(PLUGIN_EXECUTION_DONE, reboot_required))
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NTPClientPlugin;

impl NTPClientPlugin {
    pub fn new() -> Self {
        Self
    }

    pub fn verify_time_service(&self, _ctx: &PluginContext<'_>) -> Result<()> {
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
        execute_ntp_client(ctx, None)
    }
}
