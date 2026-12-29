//! Mirrors `cloudbaseinit.metadata.services.nocloudservice`.
//!
//! Includes the NoCloud config drive service and the network config v1/v2
//! parsers.  The parsing logic intentionally follows the Python implementation
//! closely (including warning messages and edge-case handling) so that
//! metadata written for cloudbase-init behaves identically.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::{MetadataService, ServiceCore};
use crate::metadata::services::baseconfigdrive::ConfigDriveBase;
use crate::metadata::services::http::HttpClient;
use crate::metadata::services::osconfigdrive::base::ConfigDriveManager;
use crate::models::network::{
    Bond, DnsNameserver, Link, NameServerService, Network, NetworkDetails, NetworkDetailsV2,
    Route, AVAILABLE_BOND_LACP_RATES, AVAILABLE_BOND_LB_ALGORITHMS, AVAILABLE_BOND_TYPES,
    BOND_TYPE_8023AD, LINK_TYPE_BOND, LINK_TYPE_PHYSICAL, LINK_TYPE_VLAN,
};
use crate::osutils::base::OsUtils;
use crate::utils::{debiface, network as network_utils, serialization};

pub const DEFAULT_GATEWAY_CIDR_IPV4: &str = "0.0.0.0/0";
pub const DEFAULT_GATEWAY_CIDR_IPV6: &str = "::/0";

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn opt_display(value: Option<&str>) -> String {
    value.unwrap_or("None").to_string()
}

fn valid_ipv6(address: &str) -> bool {
    address.parse::<Ipv6Addr>().is_ok()
}

fn valid_ipv4(address: &str) -> bool {
    address.parse::<Ipv4Addr>().is_ok()
}

fn parse_string_array(value: Option<&Value>) -> Option<Vec<String>> {
    value.and_then(Value::as_array).map(|items| {
        items
            .iter()
            .filter_map(|v| v.as_str().map(ToString::to_string))
            .collect()
    })
}

fn addr_vec(items: Vec<String>) -> Option<Vec<DnsNameserver>> {
    Some(items.into_iter().map(Into::into).collect())
}

/// Mirrors `NoCloudNetworkConfigV1Parser`.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoCloudNetworkConfigV1Parser;

impl NoCloudNetworkConfigV1Parser {
    pub const NETWORK_LINK_TYPE_PHY: &'static str = "physical";
    pub const NETWORK_LINK_TYPE_BOND: &'static str = "bond";
    pub const NETWORK_LINK_TYPE_VLAN: &'static str = "vlan";
    pub const NETWORK_SERVICE_NAMESERVER: &'static str = "nameserver";

    pub const SUPPORTED_NETWORK_CONFIG_TYPES: &'static [&'static str] = &[
        Self::NETWORK_LINK_TYPE_PHY,
        Self::NETWORK_LINK_TYPE_BOND,
        Self::NETWORK_LINK_TYPE_VLAN,
        Self::NETWORK_SERVICE_NAMESERVER,
    ];

    pub fn new() -> Self {
        Self
    }

    fn parse_subnets(&self, subnets: Option<&Value>, link_name: &str) -> Result<Vec<Network>> {
        let mut networks = Vec::new();
        let Some(Value::Array(subnet_items)) = subnets else {
            log::warn!("Subnets '{subnets:?}' is empty or not a list.");
            return Ok(networks);
        };
        if subnet_items.is_empty() {
            log::warn!("Subnets '{subnets:?}' is empty or not a list.");
            return Ok(networks);
        }

        for subnet in subnet_items {
            if !subnet.is_object() {
                log::warn!("Subnet '{subnet}' is not a dictionary");
                continue;
            }
            if matches!(
                subnet.get("type").and_then(Value::as_str),
                Some("dhcp") | Some("dhcp6")
            ) {
                continue;
            }

            let mut routes = Vec::new();
            if let Some(Value::Array(route_items)) = subnet.get("routes") {
                for route_data in route_items {
                    let route_netmask = route_data
                        .get("netmask")
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    let route_network = route_data
                        .get("network")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let route_network_cidr = network_utils::ip_netmask_to_cidr(
                        route_network,
                        route_netmask.as_deref(),
                    )?;
                    let route_gateway = route_data
                        .get("gateway")
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    routes.push(Route {
                        network_cidr: route_network_cidr,
                        gateway: route_gateway,
                    });
                }
            }

            let mut address_cidr = subnet
                .get("address")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            if let Some(netmask) = subnet
                .get("netmask")
                .and_then(Value::as_str)
                .filter(|m| !m.is_empty())
            {
                address_cidr = Some(network_utils::ip_netmask_to_cidr(
                    address_cidr.as_deref().unwrap_or_default(),
                    Some(netmask),
                )?);
            }

            if let Some(gateway) = subnet
                .get("gateway")
                .and_then(Value::as_str)
                .filter(|g| !g.is_empty())
            {
                // Map the gateway as a default route depending on IP family.
                let gateway_net_cidr = if valid_ipv6(gateway) {
                    DEFAULT_GATEWAY_CIDR_IPV6
                } else {
                    DEFAULT_GATEWAY_CIDR_IPV4
                };
                routes.push(Route {
                    network_cidr: gateway_net_cidr.to_string(),
                    gateway: Some(gateway.to_string()),
                });
            }

            let dns_nameservers = parse_string_array(subnet.get("dns_nameservers"))
                .and_then(addr_vec);
            networks.push(Network {
                link: link_name.to_string(),
                address_cidr: address_cidr.unwrap_or_default(),
                dns_nameservers,
                routes,
            });
        }
        Ok(networks)
    }

    fn parse_physical_config_item(&self, item: &Value) -> Result<Option<NetworkDetailsV2>> {
        let Some(name) = item.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) else {
            log::warn!("Physical NIC does not have a name.");
            return Ok(None);
        };
        let link = Link {
            id: Some(name.to_string()),
            name: Some(name.to_string()),
            r#type: LINK_TYPE_PHYSICAL.to_string(),
            enabled: Some(true),
            mac_address: item
                .get("mac_address")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            mtu: item.get("mtu").and_then(Value::as_u64).map(|m| m as u32),
            bond: None,
            vlan_link: None,
            vlan_id: None,
        };
        let networks = self.parse_subnets(item.get("subnets"), name)?;
        Ok(Some(NetworkDetailsV2 {
            links: vec![link],
            networks,
            services: Vec::new(),
        }))
    }

    fn parse_bond_config_item(&self, item: &Value) -> Result<Option<NetworkDetailsV2>> {
        let Some(name) = item.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) else {
            log::warn!("Bond does not have a name.");
            return Ok(None);
        };
        let Some(bond_params) = item.get("params").filter(|p| p.is_object() && is_truthy(p)) else {
            log::warn!("Bond does not have parameters");
            return Ok(None);
        };
        let bond_mode = bond_params
            .get("bond-mode")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        if !bond_mode
            .as_deref()
            .map(|m| AVAILABLE_BOND_TYPES.contains(&m))
            .unwrap_or(false)
        {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "Unsupported bond mode: {}",
                opt_display(bond_mode.as_deref())
            )));
        }

        let mut bond_lacp_rate: Option<String> = None;
        if bond_mode.as_deref() == Some(BOND_TYPE_8023AD) {
            bond_lacp_rate = bond_params
                .get("bond-lacp-rate")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            if let Some(rate) = bond_lacp_rate.as_deref() {
                if !rate.is_empty() && !AVAILABLE_BOND_LACP_RATES.contains(&rate) {
                    return Err(CloudbaseError::CloudbaseInit(format!(
                        "Unsupported bond lacp rate: {rate}"
                    )));
                }
            }
        }

        let bond_xmit_hash_policy = bond_params
            .get("xmit_hash_policy")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        if let Some(policy) = bond_xmit_hash_policy.as_deref() {
            if !policy.is_empty() && !AVAILABLE_BOND_LB_ALGORITHMS.contains(&policy) {
                return Err(CloudbaseError::CloudbaseInit(format!(
                    "Unsupported bond hash policy: {policy}"
                )));
            }
        }

        let bond_interfaces = parse_string_array(item.get("bond_interfaces"));
        let bond = Bond {
            members: bond_interfaces,
            r#type: bond_mode.unwrap_or_default(),
            lb_algorithm: bond_xmit_hash_policy,
            lacp_rate: bond_lacp_rate,
        };
        let link = Link {
            id: Some(name.to_string()),
            name: Some(name.to_string()),
            r#type: LINK_TYPE_BOND.to_string(),
            enabled: Some(true),
            mac_address: item
                .get("mac_address")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            mtu: item.get("mtu").and_then(Value::as_u64).map(|m| m as u32),
            bond: Some(bond),
            vlan_link: None,
            vlan_id: None,
        };
        let networks = self.parse_subnets(item.get("subnets"), name)?;
        Ok(Some(NetworkDetailsV2 {
            links: vec![link],
            networks,
            services: Vec::new(),
        }))
    }

    fn parse_vlan_config_item(&self, item: &Value) -> Result<Option<NetworkDetailsV2>> {
        let Some(name) = item.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) else {
            log::warn!("VLAN NIC does not have a name.");
            return Ok(None);
        };
        let link = Link {
            id: Some(name.to_string()),
            name: Some(name.to_string()),
            r#type: LINK_TYPE_VLAN.to_string(),
            enabled: Some(true),
            mac_address: item
                .get("mac_address")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            mtu: item.get("mtu").and_then(Value::as_u64).map(|m| m as u32),
            bond: None,
            vlan_link: item
                .get("vlan_link")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            vlan_id: item.get("vlan_id").and_then(Value::as_u64).map(|v| v as u32),
        };
        let networks = self.parse_subnets(item.get("subnets"), name)?;
        Ok(Some(NetworkDetailsV2 {
            links: vec![link],
            networks,
            services: Vec::new(),
        }))
    }

    fn parse_nameserver_config_item(&self, item: &Value) -> NetworkDetailsV2 {
        NetworkDetailsV2 {
            links: Vec::new(),
            networks: Vec::new(),
            services: vec![NameServerService {
                addresses: parse_string_array(item.get("address")).unwrap_or_default(),
                search: item.get("search").cloned(),
            }],
        }
    }

    fn parse_config_item(&self, parser_type: &str, item: &Value) -> Result<Option<NetworkDetailsV2>> {
        match parser_type {
            Self::NETWORK_LINK_TYPE_PHY => self.parse_physical_config_item(item),
            Self::NETWORK_LINK_TYPE_BOND => self.parse_bond_config_item(item),
            Self::NETWORK_LINK_TYPE_VLAN => self.parse_vlan_config_item(item),
            Self::NETWORK_SERVICE_NAMESERVER => Ok(Some(self.parse_nameserver_config_item(item))),
            other => Err(CloudbaseError::CloudbaseInit(format!(
                "Network config parser '{other}' does not exist"
            ))),
        }
    }

    pub fn parse(&self, network_config: &Value) -> Result<Option<NetworkDetailsV2>> {
        let mut links = Vec::new();
        let mut networks = Vec::new();
        let mut services = Vec::new();

        let mut current = network_config.clone();
        if current.is_object() {
            if let Some(network) = current.get("network") {
                if is_truthy(network) {
                    current = network.clone();
                }
            }
        }
        if current.is_object() {
            current = current.get("config").cloned().unwrap_or(Value::Null);
        }

        if !is_truthy(&current) {
            log::warn!("Network configuration is empty");
            return Ok(None);
        }
        let Value::Array(items) = &current else {
            log::warn!("Network config '{current}' is not a list.");
            return Ok(None);
        };

        for network_config_item in items {
            if !network_config_item.is_object() {
                log::warn!("Network config item '{network_config_item}' is not a dictionary");
                continue;
            }
            let net_conf_type = network_config_item
                .get("type")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let Some(net_conf_type) = net_conf_type else {
                log::warn!(
                    "Network config type '{}' is not supported",
                    opt_display(None)
                );
                continue;
            };
            if !Self::SUPPORTED_NETWORK_CONFIG_TYPES.contains(&net_conf_type.as_str()) {
                log::warn!("Network config type '{net_conf_type}' is not supported");
                continue;
            }
            if let Some(details) = self.parse_config_item(&net_conf_type, network_config_item)? {
                links.extend(details.links);
                networks.extend(details.networks);
                services.extend(details.services);
            }
        }

        Ok(Some(NetworkDetailsV2 {
            links,
            networks,
            services,
        }))
    }
}

/// Mirrors `NoCloudNetworkConfigV2Parser` (netplan format).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoCloudNetworkConfigV2Parser;

impl NoCloudNetworkConfigV2Parser {
    pub const NETWORK_LINK_TYPE_ETHERNET: &'static str = "ethernet";
    pub const NETWORK_LINK_TYPE_BOND: &'static str = "bond";
    pub const NETWORK_LINK_TYPE_VLAN: &'static str = "vlan";
    pub const NETWORK_LINK_TYPE_BRIDGE: &'static str = "bridge";

    pub const SUPPORTED_NETWORK_CONFIG_TYPES: &'static [(&'static str, &'static str)] = &[
        (Self::NETWORK_LINK_TYPE_ETHERNET, "ethernets"),
        (Self::NETWORK_LINK_TYPE_BOND, "bonds"),
        (Self::NETWORK_LINK_TYPE_VLAN, "vlans"),
    ];

    pub fn new() -> Self {
        Self
    }

    fn parse_mac_address(item: &Value) -> Option<String> {
        item.get("match")
            .and_then(|m| m.get("macaddress"))
            .and_then(Value::as_str)
            .map(ToString::to_string)
    }

    fn parse_addresses(&self, item: &Value, link_name: &str) -> (Vec<Network>, Vec<NameServerService>) {
        let mut networks = Vec::new();
        let mut services = Vec::new();
        let mut routes = Vec::new();

        // Handle route config in deprecated gateway4/gateway6.
        let gateway4 = item.get("gateway4").and_then(Value::as_str);
        let gateway6 = item.get("gateway6").and_then(Value::as_str);
        let mut default_route: Option<Route> = None;
        if let Some(gateway6) = gateway6.filter(|g| !g.is_empty()) {
            if valid_ipv6(gateway6) {
                default_route = Some(Route {
                    network_cidr: DEFAULT_GATEWAY_CIDR_IPV6.to_string(),
                    gateway: Some(gateway6.to_string()),
                });
            }
        } else if let Some(gateway4) = gateway4.filter(|g| !g.is_empty()) {
            if valid_ipv4(gateway4) {
                default_route = Some(Route {
                    network_cidr: DEFAULT_GATEWAY_CIDR_IPV4.to_string(),
                    gateway: Some(gateway4.to_string()),
                });
            }
        }
        if let Some(route) = default_route {
            routes.push(route);
        }

        // netplan format config.
        if let Some(Value::Array(routes_config)) = item.get("routes") {
            for route_config in routes_config {
                let mut network_cidr = route_config
                    .get("to")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let gateway = route_config
                    .get("via")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                if network_cidr.to_lowercase() == "default" {
                    let is_v6 = gateway
                        .as_deref()
                        .map(valid_ipv6)
                        .unwrap_or(false);
                    network_cidr = if is_v6 {
                        DEFAULT_GATEWAY_CIDR_IPV6.to_string()
                    } else {
                        DEFAULT_GATEWAY_CIDR_IPV4.to_string()
                    };
                }
                routes.push(Route {
                    network_cidr,
                    gateway,
                });
            }
        }

        let nameservers = item.get("nameservers").filter(|n| n.is_object());
        let nameserver_addresses: Vec<String> = nameservers
            .and_then(|n| parse_string_array(n.get("addresses")))
            .unwrap_or_default();
        let searches: Vec<String> = nameservers
            .and_then(|n| parse_string_array(n.get("search")))
            .unwrap_or_default();
        let search = if searches.is_empty() {
            None
        } else {
            Some(Value::String(searches.join(",")))
        };
        let service = NameServerService {
            addresses: nameserver_addresses.clone(),
            search,
        };
        services.push(service);

        let addresses = parse_string_array(item.get("addresses")).unwrap_or_default();
        for addr in addresses {
            networks.push(Network {
                link: link_name.to_string(),
                address_cidr: addr,
                dns_nameservers: addr_vec(nameserver_addresses.clone()),
                routes: routes.clone(),
            });
        }

        (networks, services)
    }

    fn parse_ethernet_config_item(&self, item: &Value) -> Option<NetworkDetailsV2> {
        let Some(name) = item.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) else {
            log::warn!("Ethernet does not have a name.");
            return None;
        };
        let eth_name = item
            .get("set-name")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
            .unwrap_or(name);

        let link = Link {
            id: Some(name.to_string()),
            name: Some(eth_name.to_string()),
            r#type: LINK_TYPE_PHYSICAL.to_string(),
            enabled: Some(true),
            mac_address: Self::parse_mac_address(item),
            mtu: item.get("mtu").and_then(Value::as_u64).map(|m| m as u32),
            bond: None,
            vlan_link: None,
            vlan_id: None,
        };
        let (networks, services) = self.parse_addresses(item, eth_name);
        Some(NetworkDetailsV2 {
            links: vec![link],
            networks,
            services,
        })
    }

    fn parse_bond_config_item(&self, item: &Value) -> Result<Option<NetworkDetailsV2>> {
        let Some(name) = item.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) else {
            log::warn!("Bond does not have a name.");
            return Ok(None);
        };
        let Some(bond_params) = item.get("parameters").filter(|p| p.is_object() && is_truthy(p)) else {
            log::warn!("Bond does not have parameters");
            return Ok(None);
        };
        let bond_mode = bond_params
            .get("mode")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        if !bond_mode
            .as_deref()
            .map(|m| AVAILABLE_BOND_TYPES.contains(&m))
            .unwrap_or(false)
        {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "Unsupported bond mode: {}",
                opt_display(bond_mode.as_deref())
            )));
        }

        let mut bond_lacp_rate: Option<String> = None;
        if bond_mode.as_deref() == Some(BOND_TYPE_8023AD) {
            bond_lacp_rate = bond_params
                .get("lacp-rate")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            if let Some(rate) = bond_lacp_rate.as_deref() {
                if !rate.is_empty() && !AVAILABLE_BOND_LACP_RATES.contains(&rate) {
                    return Err(CloudbaseError::CloudbaseInit(format!(
                        "Unsupported bond lacp rate: {rate}"
                    )));
                }
            }
        }

        let bond_xmit_hash_policy = bond_params
            .get("transmit-hash-policy")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        if let Some(policy) = bond_xmit_hash_policy.as_deref() {
            if !policy.is_empty() && !AVAILABLE_BOND_LB_ALGORITHMS.contains(&policy) {
                return Err(CloudbaseError::CloudbaseInit(format!(
                    "Unsupported bond hash policy: {policy}"
                )));
            }
        }

        let bond_interfaces = parse_string_array(item.get("interfaces"));
        let bond = Bond {
            members: bond_interfaces,
            r#type: bond_mode.unwrap_or_default(),
            lb_algorithm: bond_xmit_hash_policy,
            lacp_rate: bond_lacp_rate,
        };
        let link = Link {
            id: Some(name.to_string()),
            name: Some(name.to_string()),
            r#type: LINK_TYPE_BOND.to_string(),
            enabled: Some(true),
            mac_address: Self::parse_mac_address(item),
            mtu: item.get("mtu").and_then(Value::as_u64).map(|m| m as u32),
            bond: Some(bond),
            vlan_link: None,
            vlan_id: None,
        };
        let (networks, services) = self.parse_addresses(item, name);
        Ok(Some(NetworkDetailsV2 {
            links: vec![link],
            networks,
            services,
        }))
    }

    fn parse_vlan_config_item(&self, item: &Value) -> Option<NetworkDetailsV2> {
        let Some(name) = item.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) else {
            log::warn!("VLAN NIC does not have a name.");
            return None;
        };
        let link = Link {
            id: Some(name.to_string()),
            name: Some(name.to_string()),
            r#type: LINK_TYPE_VLAN.to_string(),
            enabled: Some(true),
            mac_address: Self::parse_mac_address(item),
            mtu: item.get("mtu").and_then(Value::as_u64).map(|m| m as u32),
            bond: None,
            vlan_link: item.get("link").and_then(Value::as_str).map(ToString::to_string),
            vlan_id: item.get("id").and_then(Value::as_u64).map(|v| v as u32),
        };
        let (networks, services) = self.parse_addresses(item, name);
        Some(NetworkDetailsV2 {
            links: vec![link],
            networks,
            services,
        })
    }

    fn parse_config_item(&self, parser_type: &str, item: &Value) -> Result<Option<NetworkDetailsV2>> {
        match parser_type {
            Self::NETWORK_LINK_TYPE_ETHERNET => Ok(self.parse_ethernet_config_item(item)),
            Self::NETWORK_LINK_TYPE_BOND => self.parse_bond_config_item(item),
            Self::NETWORK_LINK_TYPE_VLAN => Ok(self.parse_vlan_config_item(item)),
            other => Err(CloudbaseError::CloudbaseInit(format!(
                "Network config parser '{other}' does not exist"
            ))),
        }
    }

    pub fn parse(&self, network_config: &Value) -> Result<Option<NetworkDetailsV2>> {
        let mut links = Vec::new();
        let mut networks = Vec::new();
        let mut services = Vec::new();

        let mut current = network_config.clone();
        if current.is_object() {
            if let Some(network) = current.get("network") {
                if is_truthy(network) {
                    current = network.clone();
                }
            }
        }
        if !is_truthy(&current) {
            log::warn!("Network configuration is empty");
            return Ok(None);
        }
        if !current.is_object() {
            log::warn!("Network config '{current}' is not a dict.");
            return Ok(None);
        }

        for (singular, plural) in Self::SUPPORTED_NETWORK_CONFIG_TYPES {
            let Some(items) = current.get(*plural) else {
                continue;
            };
            if !is_truthy(items) {
                continue;
            }
            let Some(map) = items.as_object() else {
                log::warn!("Network config '{items}' is not a dict");
                continue;
            };
            for (name, network_config_item) in map {
                if !network_config_item.is_object() {
                    log::warn!(
                        "network config item '{network_config_item}' of type {singular} is not a dict"
                    );
                    continue;
                }
                let mut item = network_config_item.clone();
                if let Some(obj) = item.as_object_mut() {
                    obj.insert("name".to_string(), Value::String(name.clone()));
                }
                if let Some(details) = self.parse_config_item(singular, &item)? {
                    links.extend(details.links);
                    networks.extend(details.networks);
                    services.extend(details.services);
                }
            }
        }

        Ok(Some(NetworkDetailsV2 {
            links,
            networks,
            services,
        }))
    }
}

/// Mirrors `NoCloudNetworkConfigParser`.
pub struct NoCloudNetworkConfigParser;

impl NoCloudNetworkConfigParser {
    pub fn parse(network_data: &Value) -> Result<Option<NetworkDetailsV2>> {
        let mut current = network_data.clone();
        if current.is_object() {
            if let Some(network) = current.get("network") {
                if is_truthy(network) {
                    current = network.clone();
                }
            }
        }
        let version = if current.is_object() {
            current.get("version")
        } else {
            None
        };
        match version.and_then(Value::as_i64) {
            Some(1) => NoCloudNetworkConfigV1Parser::new().parse(&current),
            Some(2) => NoCloudNetworkConfigV2Parser::new().parse(&current),
            _ => Err(CloudbaseError::CloudbaseInit(format!(
                "Unsupported network_data_version: '{}'",
                version
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "None".to_string())
            ))),
        }
    }

    /// Converts `NetworkDetails` objects to a `NetworkDetailsV2` object.
    pub fn network_details_v1_to_v2(
        v1_networks: Option<&[NetworkDetails]>,
    ) -> Result<Option<NetworkDetailsV2>> {
        let Some(v1_networks) = v1_networks.filter(|n| !n.is_empty()) else {
            return Ok(None);
        };
        let mut links = Vec::new();
        let mut networks = Vec::new();
        let mut services = Vec::new();

        for nic in v1_networks {
            let link = Link {
                id: nic.name.clone(),
                name: nic.name.clone(),
                r#type: LINK_TYPE_PHYSICAL.to_string(),
                enabled: None,
                mac_address: nic.mac.clone(),
                mtu: None,
                bond: None,
                vlan_link: None,
                vlan_id: None,
            };
            links.push(link.clone());

            let mut dns_addresses_v4 = Vec::new();
            let mut dns_addresses_v6 = Vec::new();
            if let Some(nameservers) = &nic.dnsnameservers {
                for ns in nameservers {
                    if valid_ipv6(ns) {
                        dns_addresses_v6.push(ns.clone());
                    } else {
                        dns_addresses_v4.push(ns.clone());
                    }
                }
            }

            let mut dns_services_v6: Option<Vec<DnsNameserver>> = None;
            if !dns_addresses_v6.is_empty() {
                let service = NameServerService {
                    addresses: dns_addresses_v6,
                    search: None,
                };
                services.push(service.clone());
                dns_services_v6 = Some(vec![service.into()]);
            }

            let mut dns_services_v4: Option<Vec<DnsNameserver>> = None;
            if !dns_addresses_v4.is_empty() {
                let service = NameServerService {
                    addresses: dns_addresses_v4,
                    search: None,
                };
                services.push(service.clone());
                dns_services_v4 = Some(vec![service.into()]);
            }

            let mut default_route_v6: Option<Route> = None;
            let mut default_route_v4: Option<Route> = None;
            if let Some(gateway6) = nic.gateway6.as_deref().filter(|g| !g.is_empty()) {
                default_route_v6 = Some(Route {
                    network_cidr: DEFAULT_GATEWAY_CIDR_IPV6.to_string(),
                    gateway: Some(gateway6.to_string()),
                });
            }
            if let Some(gateway) = nic.gateway.as_deref().filter(|g| !g.is_empty()) {
                if valid_ipv6(gateway) {
                    default_route_v6 = Some(Route {
                        network_cidr: DEFAULT_GATEWAY_CIDR_IPV6.to_string(),
                        gateway: Some(gateway.to_string()),
                    });
                } else {
                    default_route_v4 = Some(Route {
                        network_cidr: DEFAULT_GATEWAY_CIDR_IPV4.to_string(),
                        gateway: Some(gateway.to_string()),
                    });
                }
            }
            let routes_v6: Vec<Route> = default_route_v6.into_iter().collect();
            let routes_v4: Vec<Route> = default_route_v4.into_iter().collect();
            let link_name = link.name.clone().unwrap_or_default();

            if let Some(address6) = nic.address6.as_deref().filter(|a| !a.is_empty()) {
                let address_cidr =
                    network_utils::ip_netmask_to_cidr(address6, nic.netmask6.as_deref())?;
                networks.push(Network {
                    link: link_name.clone(),
                    address_cidr,
                    routes: routes_v6.clone(),
                    dns_nameservers: dns_services_v6.clone(),
                });
            }

            if let Some(address) = nic.address.as_deref().filter(|a| !a.is_empty()) {
                let address_cidr =
                    network_utils::ip_netmask_to_cidr(address, nic.netmask.as_deref())?;
                let (routes, dns) = if valid_ipv6(address) {
                    (routes_v6, dns_services_v6)
                } else {
                    (routes_v4, dns_services_v4)
                };
                networks.push(Network {
                    link: link_name,
                    address_cidr,
                    routes,
                    dns_nameservers: dns,
                });
            }
        }

        Ok(Some(NetworkDetailsV2 {
            links,
            networks,
            services,
        }))
    }
}

pub struct NoCloudConfigDriveService {
    core: ServiceCore,
    drive: ConfigDriveBase,
    network_file: String,
    meta_data: Mutex<Option<Value>>,
}

impl NoCloudConfigDriveService {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let metadata_file = config
            .get_str("nocloud", "metadata_file")
            .unwrap_or_else(|| "meta-data".to_string());
        let userdata_file = config
            .get_str("nocloud", "userdata_file")
            .unwrap_or_else(|| "user-data".to_string());
        let network_file = config
            .get_str("nocloud", "network_file")
            .unwrap_or_else(|| "network-config".to_string());
        let drive = ConfigDriveBase::new("cidata", &metadata_file, &userdata_file);
        let core = ServiceCore::new("NoCloudConfigDriveService", config, http, osutils, false);
        Self {
            core,
            drive,
            network_file,
            meta_data: Mutex::new(None),
        }
    }

    pub fn with_manager(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
        manager: Box<dyn ConfigDriveManager>,
    ) -> Self {
        let metadata_file = config
            .get_str("nocloud", "metadata_file")
            .unwrap_or_else(|| "meta-data".to_string());
        let userdata_file = config
            .get_str("nocloud", "userdata_file")
            .unwrap_or_else(|| "user-data".to_string());
        let network_file = config
            .get_str("nocloud", "network_file")
            .unwrap_or_else(|| "network-config".to_string());
        let drive = ConfigDriveBase::with_manager("cidata", &metadata_file, &userdata_file, manager);
        let core = ServiceCore::new("NoCloudConfigDriveService", config, http, osutils, false);
        Self {
            core,
            drive,
            network_file,
            meta_data: Mutex::new(None),
        }
    }

    pub fn drive(&self) -> &ConfigDriveBase {
        &self.drive
    }

    pub fn network_file(&self) -> &str {
        &self.network_file
    }

    fn get_meta_data(&self) -> Result<Value> {
        if let Ok(guard) = self.meta_data.lock() {
            if let Some(value) = guard.as_ref() {
                if is_truthy(value) {
                    return Ok(value.clone());
                }
            }
        }

        let raw_meta_data = self
            .core
            .get_cache_string(self, &self.drive.metadata_file)?;
        let Some(raw_meta_data) = raw_meta_data else {
            return Ok(Value::Object(serde_json::Map::new()));
        };
        let parsed = match serialization::parse_json_yaml(raw_meta_data.as_bytes()) {
            Ok(value) => value,
            Err(err) => {
                log::error!("Metadata could not be parsed");
                log::debug!("{err}");
                let previous = self
                    .meta_data
                    .lock()
                    .ok()
                    .and_then(|g| g.clone())
                    .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
                return Ok(previous);
            }
        };
        if let Ok(mut guard) = self.meta_data.lock() {
            *guard = Some(parsed.clone());
        }
        Ok(parsed)
    }
}

impl MetadataService for NoCloudConfigDriveService {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn load(&self) -> bool {
        self.drive.load(self)
    }

    fn get_raw_data(&self, path: &str) -> Result<Vec<u8>> {
        self.drive.get_data(path)
    }

    fn cleanup(&self) {
        self.drive.cleanup();
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        let path = self.drive.userdata_file.clone();
        Ok(Some(self.core.get_cache_bytes(self, &path)?))
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        Ok(self
            .get_meta_data()?
            .get("local-hostname")
            .and_then(Value::as_str)
            .map(ToString::to_string))
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        Ok(self
            .get_meta_data()?
            .get("instance-id")
            .and_then(Value::as_str)
            .map(ToString::to_string))
    }

    fn get_public_keys(&self) -> Result<Vec<String>> {
        let meta_data = self.get_meta_data()?;
        let Some(raw_ssh_keys) = meta_data.get("public-keys") else {
            return Ok(Vec::new());
        };
        if !is_truthy(raw_ssh_keys) {
            return Ok(Vec::new());
        }
        if let Value::Array(items) = raw_ssh_keys {
            return Ok(items
                .iter()
                .filter_map(|v| v.as_str().map(ToString::to_string))
                .collect());
        }
        let mut keys = Vec::new();
        if let Value::Object(map) = raw_ssh_keys {
            for value in map.values() {
                if let Some(text) = value.as_str() {
                    keys.push(text.to_string());
                } else if let Some(openssh_key) = value.get("openssh-key").and_then(Value::as_str) {
                    keys.push(openssh_key.to_string());
                }
            }
        }
        Ok(keys)
    }

    fn get_network_details(&self) -> Result<Option<Vec<NetworkDetails>>> {
        let meta_data = self.get_meta_data()?;
        let Some(debian_net_config) = meta_data.get("network-interfaces") else {
            return Ok(None);
        };
        if !is_truthy(debian_net_config) {
            return Ok(None);
        }
        let Some(text) = debian_net_config.as_str() else {
            return Ok(None);
        };
        Ok(debiface::parse(Some(text)))
    }

    fn get_network_details_v2(&self) -> Result<Option<NetworkDetailsV2>> {
        let network_file = self.network_file.clone();
        let raw_network_data = match self.core.get_cache_string(self, &network_file) {
            Ok(data) => data,
            Err(CloudbaseError::NotExistingMetadata) => {
                log::info!("V2 network metadata not found");
                return Ok(None);
            }
            Err(err) => return Err(err),
        };
        let Some(raw_network_data) = raw_network_data else {
            log::info!("V2 network metadata is empty");
            return Ok(None);
        };
        let network_data = match serialization::parse_json_yaml(raw_network_data.as_bytes()) {
            Ok(value) => value,
            Err(err) => {
                log::error!("V2 network metadata could not be deserialized");
                log::debug!("{err}");
                return Ok(None);
            }
        };
        if !is_truthy(&network_data) {
            log::info!("V2 network metadata is empty");
            return Ok(None);
        }
        if !network_data.is_object() {
            log::warn!("V2 network metadata is not a dictionary");
            return Ok(None);
        }
        NoCloudNetworkConfigParser::parse(&network_data)
    }
}
