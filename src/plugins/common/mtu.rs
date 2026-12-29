//! Mirrors `cloudbaseinit.plugins.common.mtu`.

use crate::exception::Result;
use crate::plugins::common::base::{
    Plugin, PluginContext, PluginResult, PLUGIN_STAGE_PRE_METADATA_DISCOVERY,
};
use crate::utils::dhcp;

#[derive(Debug, Default, Clone, Copy)]
pub struct MTUPlugin;

impl MTUPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for MTUPlugin {
    fn name(&self) -> &'static str {
        "MTUPlugin"
    }

    fn execution_stage(&self) -> &'static str {
        PLUGIN_STAGE_PRE_METADATA_DISCOVERY
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        if ctx.config.get_bool("DEFAULT", "mtu_use_dhcp_config") {
            let dhcp_hosts = ctx.osutils.get_dhcp_hosts_in_use()?;
            for (adapter_name, mac_address, dhcp_host) in dhcp_hosts {
                let options_data =
                    dhcp::get_dhcp_options(ctx.osutils, Some(&dhcp_host), &[dhcp::OPTION_MTU]);
                if let Some(options_data) = options_data {
                    let mtu_option_data = options_data
                        .get(&dhcp::OPTION_MTU)
                        .filter(|d| !d.is_empty());
                    if let Some(mtu_option_data) = mtu_option_data {
                        if let Some(mtu) = dhcp::unpack_mtu(mtu_option_data) {
                            ctx.osutils
                                .set_network_adapter_mtu(&adapter_name, mtu as u32)?;
                        } else {
                            log::debug!(
                                "Could not obtain the MTU configuration via DHCP for interface \"{mac_address}\""
                            );
                        }
                    } else {
                        log::debug!(
                            "Could not obtain the MTU configuration via DHCP for interface \"{mac_address}\""
                        );
                    }
                }
            }
        }
        Ok(PluginResult::execute_on_next_boot(false))
    }
}
