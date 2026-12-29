//! Mirrors `cloudbaseinit.plugins.common.networkconfig`.

use std::collections::HashMap;
use std::net::Ipv6Addr;
use std::sync::OnceLock;

use regex::Regex;

use crate::exception::{CloudbaseError, Result};
use crate::models::network::{
    Link, NetworkDetails, NetworkDetailsV2, LINK_TYPE_BOND, LINK_TYPE_PHYSICAL, LINK_TYPE_VLAN,
};
use crate::osutils::base::OsUtils;
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::utils::network as network_utils;

pub const BOND_FORMAT_STR: &str = "bond_{}";

fn is_truthy_str(value: &Option<String>) -> bool {
    value.as_deref().map(|s| !s.is_empty()).unwrap_or(false)
}

fn name2idx(name: Option<&str>) -> Result<usize> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?i)eth(\d+)").expect("valid eth regex"));
    let name = name.ok_or_else(|| {
        CloudbaseError::CloudbaseInit(format!("invalid NetworkDetails name {name:?}"))
    })?;
    let caps = re.captures(name).ok_or_else(|| {
        CloudbaseError::CloudbaseInit(format!("invalid NetworkDetails name {name:?}"))
    })?;
    caps.get(1)
        .and_then(|m| m.as_str().parse::<usize>().ok())
        .ok_or_else(|| {
            CloudbaseError::CloudbaseInit(format!("invalid NetworkDetails name {name:?}"))
        })
}

/// Check NICs and fill missing data if possible.
pub fn preprocess_nics(
    network_details: &[NetworkDetails],
    network_adapters: &[(String, String)],
) -> Result<Vec<NetworkDetails>> {
    if network_adapters.is_empty() {
        return Err(CloudbaseError::CloudbaseInit(
            "no network adapters available".to_string(),
        ));
    }
    let mut adapters: Vec<(String, String)> = network_adapters.to_vec();
    adapters.sort_by(|a, b| a.0.cmp(&b.0));

    let mut refined_network_details = Vec::new();
    let total = adapters.len();

    for nic in network_details {
        // Mandatory requirement groups: ("name","mac"), ("address","address6"),
        // ("netmask","netmask6").
        let mut final_status = is_truthy_str(&nic.name) || is_truthy_str(&nic.mac);
        if final_status {
            final_status = is_truthy_str(&nic.address) || is_truthy_str(&nic.address6);
        }
        if final_status {
            final_status = is_truthy_str(&nic.netmask) || is_truthy_str(&nic.netmask6);
        }

        let mut address = nic.address.clone();
        let mut netmask = nic.netmask.clone();
        if final_status {
            // Additional check for info version.
            if !(is_truthy_str(&nic.address) && is_truthy_str(&nic.netmask)) {
                final_status = is_truthy_str(&nic.address6) && is_truthy_str(&nic.netmask6);
                if final_status {
                    if !is_truthy_str(&address) {
                        let address6 = nic.address6.as_deref().unwrap_or_default();
                        address = Some(network_utils::address6_to_4_truncate(address6)?);
                    }
                    if !is_truthy_str(&netmask) {
                        let netmask6 = nic.netmask6.as_deref().unwrap_or_default();
                        netmask = Some(network_utils::netmask6_to_4_truncate(netmask6)?);
                    }
                }
            }
        }
        if !final_status {
            log::error!("Incomplete NetworkDetails object {nic:?}");
            continue;
        }

        // Complete hardware address if missing by selecting the corresponding
        // MAC in terms of naming, then ordering.
        if !is_truthy_str(&nic.mac) {
            let mut mac: Option<String> = adapters
                .iter()
                .find(|adapter| adapter.0 == nic.name.clone().unwrap_or_default())
                .map(|adapter| adapter.1.clone());
            let idx = name2idx(nic.name.as_deref())?;
            if mac.is_none() && idx < total {
                mac = Some(adapters[idx].1.clone());
            }
            refined_network_details.push(NetworkDetails {
                name: nic.name.clone(),
                mac,
                address,
                address6: nic.address6.clone(),
                netmask,
                netmask6: nic.netmask6.clone(),
                broadcast: nic.broadcast.clone(),
                gateway: nic.gateway.clone(),
                gateway6: nic.gateway6.clone(),
                dnsnameservers: nic.dnsnameservers.clone(),
            });
        } else {
            refined_network_details.push(nic.clone());
        }
    }

    Ok(refined_network_details)
}

fn process_network_details_v1(
    osutils: &dyn OsUtils,
    network_details: &[NetworkDetails],
) -> Result<PluginResult> {
    let network_adapters = osutils.get_network_adapters()?;
    let network_details = preprocess_nics(network_details, &network_adapters)?;
    let mut macnics: HashMap<Option<String>, NetworkDetails> = HashMap::new();
    for nic in network_details {
        macnics.insert(nic.mac.clone(), nic);
    }

    let adapter_macs: Vec<String> = network_adapters.iter().map(|pair| pair.1.clone()).collect();
    let mut reboot_required = false;
    let mut configured = false;
    for mac in adapter_macs {
        let Some(nic) = macnics.remove(&Some(mac.clone())) else {
            log::warn!("Missing details for adapter {mac}");
            continue;
        };
        let name = osutils.get_network_adapter_name_by_mac_address(&mac)?;
        log::info!("Configuring network adapter: {name}");

        if is_truthy_str(&nic.address) && is_truthy_str(&nic.netmask) {
            let reboot = osutils.set_static_network_config(
                &name,
                nic.address.as_deref().unwrap_or_default(),
                nic.netmask.as_deref().unwrap_or_default(),
                nic.gateway.as_deref(),
                nic.dnsnameservers.as_deref().unwrap_or(&[]),
            )?;
            reboot_required = reboot || reboot_required;
        }
        if is_truthy_str(&nic.address6) && is_truthy_str(&nic.netmask6) {
            let reboot = osutils.set_static_network_config(
                &name,
                nic.address6.as_deref().unwrap_or_default(),
                nic.netmask6.as_deref().unwrap_or_default(),
                nic.gateway6.as_deref(),
                &[],
            )?;
            reboot_required = reboot || reboot_required;
        }
        configured = true;
    }
    for mac in macnics.keys() {
        log::warn!("Details not used for adapter {mac:?}");
    }
    if !configured {
        log::error!("No adapters were configured");
    }
    Ok(PluginResult::execution_done_with_reboot(reboot_required))
}

fn process_link_common(osutils: &dyn OsUtils, link: &Link) -> Result<()> {
    if let Some(mtu) = link.mtu {
        log::debug!(
            "Setting MTU on network adapter \"{}\": {mtu}",
            link.name.as_deref().unwrap_or_default()
        );
        osutils.set_network_adapter_mtu(link.name.as_deref().unwrap_or_default(), mtu)?;
    }
    log::debug!(
        "Enable network adapter \"{}\": {:?}",
        link.name.as_deref().unwrap_or_default(),
        link.enabled
    );
    osutils.enable_network_adapter(
        link.name.as_deref().unwrap_or_default(),
        link.enabled.unwrap_or(false),
    )?;
    Ok(())
}

fn process_physical_links(osutils: &dyn OsUtils, network_details: &NetworkDetailsV2) -> Result<()> {
    for link in network_details
        .links
        .iter()
        .filter(|l| l.r#type == LINK_TYPE_PHYSICAL)
    {
        let adapter_name =
            osutils.get_network_adapter_name_by_mac_address(link.mac_address.as_deref().unwrap_or_default())?;
        let link_name = link.name.clone().unwrap_or_default();
        if adapter_name != link_name {
            log::info!("Renaming network adapter \"{adapter_name}\" to \"{link_name}\"");
            osutils.rename_network_adapter(&adapter_name, &link_name)?;
        }
        process_link_common(osutils, link)?;
    }
    Ok(())
}

fn process_bond_links(osutils: &dyn OsUtils, network_details: &NetworkDetailsV2) -> Result<()> {
    for link in network_details
        .links
        .iter()
        .filter(|l| l.r#type == LINK_TYPE_BOND)
    {
        let bond_name = BOND_FORMAT_STR.replace(
            "{}",
            link.id.as_deref().unwrap_or_default(),
        );
        let primary_nic_vlan_id = None;
        log::info!("Creating network team: {bond_name}");
        let bond = link
            .bond
            .as_ref()
            .ok_or_else(|| CloudbaseError::CloudbaseInit("bond link missing bond data".into()))?;
        osutils.create_network_team(
            &bond_name,
            &bond.r#type,
            bond.lb_algorithm.as_deref(),
            bond.members.as_deref().unwrap_or(&[]),
            link.mac_address.as_deref(),
            link.name.as_deref(),
            primary_nic_vlan_id,
            bond.lacp_rate.as_deref(),
        )?;
        process_link_common(osutils, link)?;
    }
    Ok(())
}

fn process_vlan_links(osutils: &dyn OsUtils, network_details: &NetworkDetailsV2) -> Result<()> {
    for link in network_details
        .links
        .iter()
        .filter(|l| l.r#type == LINK_TYPE_VLAN)
    {
        let bond_name = BOND_FORMAT_STR.replace(
            "{}",
            link.vlan_link.as_deref().unwrap_or_default(),
        );
        log::info!(
            "Creating bond network adapter \"{}\" on team \"{bond_name}\" with VLAN: {:?}",
            link.name.as_deref().unwrap_or_default(),
            link.vlan_id
        );
        osutils.add_network_team_nic(
            &bond_name,
            link.name.as_deref().unwrap_or_default(),
            link.vlan_id.unwrap_or(0),
        )?;
        process_link_common(osutils, link)?;
    }
    Ok(())
}

fn get_default_dns_nameservers(network_details: &NetworkDetailsV2) -> (Vec<String>, Vec<String>) {
    let mut ipv4_nameservers = Vec::new();
    let mut ipv6_nameservers = Vec::new();
    for service in &network_details.services {
        for nameserver in &service.addresses {
            if nameserver.parse::<Ipv6Addr>().is_ok() {
                ipv6_nameservers.push(nameserver.clone());
            } else {
                ipv4_nameservers.push(nameserver.clone());
            }
        }
    }
    (ipv4_nameservers, ipv6_nameservers)
}

fn process_networks(osutils: &dyn OsUtils, network_details: &NetworkDetailsV2) -> Result<bool> {
    let mut reboot_required = false;
    let (ipv4_ns, ipv6_ns) = get_default_dns_nameservers(network_details);

    for net in &network_details.networks {
        let Some((ip_address, prefix_len)) = net.address_cidr.split_once('/') else {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "invalid CIDR address: {}",
                net.address_cidr
            )));
        };

        let mut gateway: Option<String> = None;
        for route in &net.routes {
            let prefix_zero = route
                .network_cidr
                .parse::<ipnet::IpNet>()
                .map(|n| n.prefix_len() == 0)
                .unwrap_or(false);
            if prefix_zero {
                gateway = route.gateway.clone();
                break;
            }
        }

        let mut nameservers: Vec<String> = net
            .dns_nameservers
            .as_deref()
            .map(|list| {
                list.iter()
                    .flat_map(|entry| entry.addresses())
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default();
        if nameservers.is_empty() {
            if ip_address.parse::<Ipv6Addr>().is_ok() {
                nameservers = ipv6_ns.clone();
            } else {
                nameservers = ipv4_ns.clone();
            }
        }

        let gateway_display = gateway
            .clone()
            .unwrap_or_else(|| "None".to_string());
        log::info!(
            "Setting static IP configuration on network adapter \"{}\". IP: {ip_address}, prefix length: {prefix_len}, gateway: {gateway_display}, dns: {nameservers:?}",
            net.link
        );
        let reboot = osutils.set_static_network_config(
            &net.link,
            ip_address,
            prefix_len,
            gateway.as_deref(),
            &nameservers,
        )?;
        reboot_required = reboot || reboot_required;
    }
    Ok(reboot_required)
}

fn process_network_details_v2(
    osutils: &dyn OsUtils,
    network_details: &NetworkDetailsV2,
) -> Result<PluginResult> {
    process_physical_links(osutils, network_details)?;
    process_bond_links(osutils, network_details)?;
    process_vlan_links(osutils, network_details)?;
    let reboot_required = process_networks(osutils, network_details)?;
    Ok(PluginResult::execution_done_with_reboot(reboot_required))
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NetworkConfigPlugin;

impl NetworkConfigPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for NetworkConfigPlugin {
    fn name(&self) -> &'static str {
        "NetworkConfigPlugin"
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        if let Some(network_details) = service.get_network_details_v2()? {
            return process_network_details_v2(ctx.osutils, &network_details);
        }
        if let Some(network_details) = service.get_network_details()? {
            if !network_details.is_empty() {
                return process_network_details_v1(ctx.osutils, &network_details);
            }
        }
        Ok(PluginResult::execution_done())
    }
}
