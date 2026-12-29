//! Mirrors `cloudbaseinit.metadata.services.baseopenstackservice`.
//!
//! The Python class is a mixin: `HttpService` and `ConfigDriveService` both
//! inherit from it (along with another base class).  Rust has no multiple
//! inheritance, so the shared behaviour is exposed as free functions taking
//! any [`MetadataService`].

use std::collections::BTreeSet;

use serde_json::Value;

use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::MetadataService;
use crate::metadata::services::posix_join_norm;
use crate::models::network::{
    Bond, Link, NameServerService, Network, NetworkDetails, NetworkDetailsV2, Route,
    AVAILABLE_BOND_LB_ALGORITHMS, AVAILABLE_BOND_TYPES, LINK_TYPE_BOND, LINK_TYPE_PHYSICAL,
    LINK_TYPE_VLAN,
};
use crate::utils::{debiface, encoding, network as network_utils};
use crate::utils::x509constants;

pub const NETWORK_LINK_TYPE_PHYSICAL: &str = "phy";
pub const NETWORK_LINK_TYPE_BOND: &str = "bond";
pub const NETWORK_LINK_TYPE_VLAN: &str = "vlan";

pub const NETWORK_TYPE_IPV4: &str = "ipv4";
pub const NETWORK_TYPE_IPV4_DHCP: &str = "ipv4_dhcp";
pub const NETWORK_TYPE_IPV6: &str = "ipv6";
pub const NETWORK_TYPE_IPV6_DHCP: &str = "ipv6_dhcp";

pub const NETWORK_SERVICE_TYPE_DNS: &str = "dns";

fn opt_display(value: Option<&str>) -> String {
    value.unwrap_or("None").to_string()
}

pub fn get_content(svc: &dyn MetadataService, name: &str) -> Result<Vec<u8>> {
    let path = posix_join_norm(&["openstack", "content", name]);
    svc.core().get_cache_bytes(svc, &path)
}

pub fn get_user_data(svc: &dyn MetadataService) -> Result<Vec<u8>> {
    let path = posix_join_norm(&["openstack", "latest", "user_data"]);
    svc.core().get_cache_bytes(svc, &path)
}

pub fn get_openstack_json_data(
    svc: &dyn MetadataService,
    version: &str,
    file_name: &str,
) -> Result<Option<Value>> {
    let path = posix_join_norm(&["openstack", version, file_name]);
    let data = svc.core().get_cache_string(svc, &path)?;
    match data {
        Some(text) if !text.is_empty() => {
            let value: Value = serde_json::from_str(&text)?;
            Ok(Some(value))
        }
        _ => Ok(None),
    }
}

pub fn get_meta_data(svc: &dyn MetadataService, version: &str) -> Result<Value> {
    Ok(get_openstack_json_data(svc, version, "meta_data.json")?.unwrap_or(Value::Null))
}

pub fn get_network_data(svc: &dyn MetadataService, version: &str) -> Result<Value> {
    Ok(get_openstack_json_data(svc, version, "network_data.json")?.unwrap_or(Value::Null))
}

fn value_at<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key)
}

fn str_at(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(ToString::to_string)
}

pub fn get_instance_id(svc: &dyn MetadataService) -> Result<Option<String>> {
    Ok(str_at(&get_meta_data(svc, "latest")?, "uuid"))
}

pub fn get_host_name(svc: &dyn MetadataService) -> Result<Option<String>> {
    Ok(str_at(&get_meta_data(svc, "latest")?, "hostname"))
}

/// Get a list of all unique public keys found among the metadata.
pub fn get_public_keys(svc: &dyn MetadataService) -> Result<Vec<String>> {
    let meta_data = get_meta_data(svc, "latest")?;
    let mut public_keys: Vec<String> = Vec::new();

    if let Some(Value::Object(public_keys_dict)) = value_at(&meta_data, "public_keys") {
        for value in public_keys_dict.values() {
            if let Some(key) = value.as_str() {
                public_keys.push(key.to_string());
            }
        }
    }

    if let Some(Value::Array(keys)) = value_at(&meta_data, "keys") {
        for key_dict in keys {
            if key_dict.get("type").and_then(Value::as_str) == Some("ssh") {
                if let Some(data) = key_dict.get("data").and_then(Value::as_str) {
                    public_keys.push(data.to_string());
                }
            }
        }
    }

    let unique: BTreeSet<String> = public_keys
        .into_iter()
        .map(|key| key.trim().to_string())
        .collect();
    Ok(unique.into_iter().collect())
}

pub fn get_network_details(svc: &dyn MetadataService) -> Result<Option<Vec<NetworkDetails>>> {
    let meta_data = get_meta_data(svc, "latest")?;
    let Some(network_config) = meta_data.get("network_config") else {
        return Ok(None);
    };
    if network_config.is_null() {
        return Ok(None);
    }
    let Some(content_path) = network_config.get("content_path").and_then(Value::as_str) else {
        return Ok(None);
    };
    let content_name = content_path.rsplit('/').next().unwrap_or(content_path);
    let content = get_content(svc, content_name)?;
    let content = match encoding::get_as_string(Some(&content)) {
        Some(c) => c,
        None => return Ok(None),
    };
    Ok(debiface::parse(Some(&content)))
}

fn parse_string_array(value: Option<&Value>) -> Option<Vec<String>> {
    value.and_then(Value::as_array).map(|items| {
        items
            .iter()
            .filter_map(|v| v.as_str().map(ToString::to_string))
            .collect()
    })
}

/// Mirrors `BaseOpenStackService._parse_network_data_links`.
pub fn parse_network_data_links(links_data: &[Value]) -> Result<Vec<Link>> {
    let mut links = Vec::new();
    for link_data in links_data {
        let link_id = str_at(link_data, "id");
        let mut mac = str_at(link_data, "ethernet_mac_address");
        let mtu = link_data.get("mtu").and_then(Value::as_u64).map(|m| m as u32);
        let openstack_link_type = str_at(link_data, "type");

        let mut bond = None;
        let mut vlan_id = None;
        let mut vlan_link = None;
        let link_type;

        if openstack_link_type.as_deref() == Some(NETWORK_LINK_TYPE_BOND) {
            link_type = LINK_TYPE_BOND.to_string();
            let bond_links = parse_string_array(link_data.get("bond_links"));
            let bond_mode = str_at(link_data, "bond_mode");
            let bond_xmit_hash_policy = str_at(link_data, "bond_xmit_hash_policy");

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
            if let Some(policy) = bond_xmit_hash_policy.as_deref() {
                if !AVAILABLE_BOND_LB_ALGORITHMS.contains(&policy) {
                    return Err(CloudbaseError::CloudbaseInit(format!(
                        "Unsupported bond hash policy: {policy}"
                    )));
                }
            }
            bond = Some(Bond {
                members: bond_links,
                r#type: bond_mode.unwrap_or_default(),
                lb_algorithm: bond_xmit_hash_policy,
                lacp_rate: None,
            });
        } else if openstack_link_type.as_deref() == Some(NETWORK_LINK_TYPE_VLAN) {
            link_type = LINK_TYPE_VLAN.to_string();
            vlan_id = link_data.get("vlan_id").and_then(Value::as_u64).map(|v| v as u32);
            vlan_link = str_at(link_data, "vlan_link");
            if let Some(vlan_mac_address) = str_at(link_data, "vlan_mac_address") {
                mac = Some(vlan_mac_address);
            }
        } else {
            link_type = LINK_TYPE_PHYSICAL.to_string();
        }

        links.push(Link {
            id: link_id.clone(),
            name: link_id,
            r#type: link_type,
            enabled: Some(true),
            mac_address: mac,
            mtu,
            bond,
            vlan_link,
            vlan_id,
        });
    }
    Ok(links)
}

/// Mirrors `BaseOpenStackService._parse_dns_data`.
pub fn parse_dns_data(services_data: &[Value]) -> Vec<String> {
    let mut dns_nameservers = Vec::new();
    for service_data in services_data {
        let service_type = str_at(service_data, "type");
        if service_type.as_deref() != Some(NETWORK_SERVICE_TYPE_DNS) {
            log::warn!(
                "Skipping unsupported service type: {}",
                opt_display(service_type.as_deref())
            );
            continue;
        }
        if let Some(address) = service_data.get("address").and_then(Value::as_str) {
            dns_nameservers.push(address.to_string());
        }
    }
    dns_nameservers
}

/// Mirrors `BaseOpenStackService._parse_network_data_networks`.
pub fn parse_network_data_networks(networks_data: &[Value]) -> Result<Vec<Network>> {
    let mut networks = Vec::new();
    for network_data in networks_data {
        let network_type = str_at(network_data, "type");
        if !matches!(network_type.as_deref(), Some(NETWORK_TYPE_IPV4) | Some(NETWORK_TYPE_IPV6))
        {
            continue;
        }
        let link_id = str_at(network_data, "link").unwrap_or_default();
        let ip_address = str_at(network_data, "ip_address").unwrap_or_default();
        let netmask = str_at(network_data, "netmask");
        let address_cidr = network_utils::ip_netmask_to_cidr(&ip_address, netmask.as_deref())?;

        let mut routes = Vec::new();
        if let Some(Value::Array(route_items)) = network_data.get("routes") {
            for route_data in route_items {
                let gateway = str_at(route_data, "gateway");
                let network = str_at(route_data, "network").unwrap_or_default();
                let netmask = str_at(route_data, "netmask");
                let network_cidr = network_utils::ip_netmask_to_cidr(&network, netmask.as_deref())?;
                routes.push(Route {
                    network_cidr,
                    gateway,
                });
            }
        }

        let services: &[Value] = network_data
            .get("services")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let dns_nameservers = parse_dns_data(services);

        networks.push(Network {
            link: link_id,
            address_cidr,
            dns_nameservers: Some(dns_nameservers.into_iter().map(Into::into).collect()),
            routes,
        });
    }
    Ok(networks)
}

/// Mirrors `BaseOpenStackService._parse_network_data_services`.
pub fn parse_network_data_services(services_data: &[Value]) -> Vec<NameServerService> {
    let dns_nameservers = parse_dns_data(services_data);
    if dns_nameservers.is_empty() {
        Vec::new()
    } else {
        vec![NameServerService {
            addresses: dns_nameservers,
            search: None,
        }]
    }
}

pub fn get_network_details_v2(svc: &dyn MetadataService) -> Result<Option<NetworkDetailsV2>> {
    let network_data = match get_network_data(svc, "latest") {
        Ok(v) => v,
        Err(CloudbaseError::NotExistingMetadata) => {
            log::info!("V2 network metadata not found");
            return Ok(None);
        }
        Err(err) => return Err(err),
    };
    if !network_data.is_object() {
        return Ok(None);
    }

    let empty = Vec::new();
    let links_data = network_data
        .get("links")
        .and_then(Value::as_array)
        .unwrap_or(&empty);
    let networks_data = network_data
        .get("networks")
        .and_then(Value::as_array)
        .unwrap_or(&empty);
    let services_data = network_data
        .get("services")
        .and_then(Value::as_array)
        .unwrap_or(&empty);

    let links = parse_network_data_links(links_data)?;
    let networks = parse_network_data_networks(networks_data)?;
    let services = parse_network_data_services(services_data);

    Ok(Some(NetworkDetailsV2 {
        links,
        networks,
        services,
    }))
}

pub fn get_admin_username(svc: &dyn MetadataService) -> Result<Option<String>> {
    let meta_data = get_meta_data(svc, "latest")?;
    Ok(meta_data
        .get("meta")
        .and_then(|meta| meta.get("admin_username"))
        .and_then(Value::as_str)
        .map(ToString::to_string))
}

pub fn get_admin_password(svc: &dyn MetadataService) -> Result<Option<String>> {
    let meta_data = get_meta_data(svc, "latest")?;
    if let Some(Value::Object(meta)) = meta_data.get("meta") {
        if let Some(password) = meta.get("admin_pass") {
            return Ok(password.as_str().map(ToString::to_string));
        }
    }
    if let Some(password) = meta_data.get("admin_pass") {
        return Ok(password.as_str().map(ToString::to_string));
    }
    Ok(None)
}

/// Gather all unique certificates found among the metadata.
pub fn get_client_auth_certs(svc: &dyn MetadataService) -> Result<Option<Vec<String>>> {
    let mut certs: Vec<String> = Vec::new();
    let meta_data = get_meta_data(svc, "latest")?;

    if let Some(Value::Object(meta)) = meta_data.get("meta") {
        let mut cert_chunks: Vec<String> = Vec::new();
        let mut idx = 0usize;
        loop {
            let key = format!("admin_cert{idx}");
            let chunk = meta.get(&key).and_then(Value::as_str);
            match chunk {
                Some(text) if !text.is_empty() => cert_chunks.push(text.to_string()),
                _ => break,
            }
            idx += 1;
        }
        if !cert_chunks.is_empty() {
            certs.push(cert_chunks.concat());
        }
    }

    if let Some(Value::Array(keys)) = meta_data.get("keys") {
        for key_dict in keys {
            if key_dict.get("type").and_then(Value::as_str) == Some("x509") {
                if let Some(data) = key_dict.get("data").and_then(Value::as_str) {
                    certs.push(data.to_string());
                }
            }
        }
    }

    if certs.is_empty() {
        match svc.get_user_data() {
            Ok(Some(user_data)) => {
                let trimmed_bytes = trim_ascii_start(&user_data);
                if trimmed_bytes.starts_with(x509constants::PEM_HEADER.as_bytes()) {
                    if let Some(text) = encoding::get_as_string(Some(&user_data)) {
                        certs.push(text);
                    }
                }
            }
            Ok(None) => {}
            Err(CloudbaseError::NotExistingMetadata) => {
                log::debug!("user_data metadata not present");
            }
            Err(err) => return Err(err),
        }
    }

    let unique: BTreeSet<String> = certs.into_iter().map(|c| c.trim().to_string()).collect();
    Ok(Some(unique.into_iter().collect()))
}

fn trim_ascii_start(data: &[u8]) -> &[u8] {
    let mut start = 0;
    while start < data.len() && data[start].is_ascii_whitespace() {
        start += 1;
    }
    &data[start..]
}

pub fn get_kms_host(svc: &dyn MetadataService) -> Result<Option<String>> {
    let meta_data = get_meta_data(svc, "latest")?;
    if let Some(Value::Object(meta)) = meta_data.get("meta") {
        if let Some(host) = meta.get("kms_host") {
            return Ok(host.as_str().map(ToString::to_string));
        }
    }
    if let Some(host) = meta_data.get("kms_host") {
        return Ok(host.as_str().map(ToString::to_string));
    }
    Ok(None)
}
