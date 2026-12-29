//! Mirrors `cloudbaseinit.utils.network`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};

use ipnet::IpNet;
use serde_json::{json, Map, Value};

use crate::exception::{CloudbaseError, Result};
use crate::models::network::{Link, NetworkDetailsV2, Route};
use crate::osutils::base::OsUtils;

pub const MAX_URL_CHECK_RETRIES: usize = 3;
pub const DEFAULT_GATEWAY_CIDR_IPV4: &str = "0.0.0.0/0";
pub const DEFAULT_GATEWAY_CIDR_IPV6: &str = "::/0";
pub const LOCAL_IPV4: &str = "local-ipv4";
pub const LOCAL_IPV6: &str = "local-ipv6";

/// Determine the local source IP used to reach `address`.  Mirrors
/// `network.get_local_ip`.
pub fn get_local_ip(address: Option<&str>) -> Result<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| CloudbaseError::Os(e.to_string()))?;
    let target_host = match address {
        None | Some("<broadcast>") => "255.255.255.255",
        Some(other) => other,
    };
    // Port 8000 is never contacted for a UDP socket; it only selects a route.
    let target = if target_host == "255.255.255.255" {
        "255.255.255.255:8000".to_string()
    } else {
        format!("{target_host}:8000")
    };
    sock.connect(&target)
        .map_err(|e| CloudbaseError::Os(e.to_string()))?;
    let local = sock
        .local_addr()
        .map_err(|e| CloudbaseError::Os(e.to_string()))?;
    Ok(local.ip().to_string())
}

/// Probe a URL with HTTP GET.  Matches the Python implementation which tries
/// `MAX_URL_CHECK_RETRIES` times (regardless of the parameter value) and
/// returns whether any request succeeded.
pub fn check_url(url: &str, _retries_count: usize) -> bool {
    let client = match reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    for _ in 0..MAX_URL_CHECK_RETRIES {
        log::debug!("Testing url: {url}");
        if let Ok(response) = client.get(url).send() {
            if response.status().is_success() {
                return true;
            }
        }
    }
    false
}

/// Work around routing issues for 169.254.x.x metadata endpoints on Windows.
pub fn check_metadata_ip_route(metadata_url: &str, osutils: &dyn OsUtils) {
    if osutils.platform() != "win32" {
        return;
    }
    match osutils.check_os_version(6, 0, 0) {
        Ok(true) => {}
        _ => return,
    }

    let host = url::Url::parse(metadata_url)
        .ok()
        .and_then(|u| u.host_str().map(ToString::to_string))
        .unwrap_or_default();
    if !host.starts_with("169.254.") {
        return;
    }

    let route_exists = osutils.check_static_route_exists(&host).unwrap_or(false);
    if route_exists || check_url(metadata_url, MAX_URL_CHECK_RETRIES) {
        return;
    }

    if let Ok((interface_index, gateway)) = osutils.get_default_gateway() {
        if let (Some(interface_index), Some(gateway)) = (interface_index, gateway) {
            log::debug!("Setting gateway for host: {host}");
            if let Err(err) = osutils.add_static_route(
                &host,
                "255.255.255.255",
                &gateway,
                interface_index,
                10,
            ) {
                // Ignore failures, mirroring the Python implementation.
                log::debug!("Failed to add metadata route: {err}");
            }
        }
    }
}

/// Obtain an IPv4 address from the last 32 bits of an IPv6 address.
pub fn address6_to_4_truncate(address6: &str) -> Result<String> {
    let chunks: Vec<&str> = address6.split(':').collect();
    if chunks.len() < 2 {
        return Err(CloudbaseError::CloudbaseInit(format!(
            "invalid IPv6 address: {address6}"
        )));
    }
    let hi = chunks[chunks.len() - 2];
    let lo = chunks[chunks.len() - 1];
    let hex = format!("{:0>4}{:0>4}", hi, lo);
    let bytes = crate::utils::encoding::hex_to_bytes(&hex)?;
    if bytes.len() != 4 {
        return Err(CloudbaseError::CloudbaseInit(format!(
            "invalid IPv6 address: {address6}"
        )));
    }
    Ok(Ipv4Addr::new(bytes[0], bytes[1], bytes[2], bytes[3]).to_string())
}

/// Harshly convert a 128-bit prefix length into a 32-bit IPv4 netmask.
pub fn netmask6_to_4_truncate(netmask6: &str) -> Result<String> {
    let prefix: u32 = netmask6
        .parse()
        .map_err(|_| CloudbaseError::CloudbaseInit(format!("invalid prefix: {netmask6}")))?;
    let length = prefix / 4;
    if length > 32 {
        return Err(CloudbaseError::CloudbaseInit(format!(
            "invalid prefix: {netmask6}"
        )));
    }
    let mask: u32 = if length == 0 {
        0
    } else {
        u32::MAX << (32 - length)
    };
    Ok(Ipv4Addr::from(mask.to_be_bytes()).to_string())
}

fn ipv4_prefix_from_netmask(netmask: &str) -> Result<u8> {
    if let Ok(prefix) = netmask.parse::<u8>() {
        if prefix <= 32 {
            return Ok(prefix);
        }
        return Err(CloudbaseError::CloudbaseInit(format!(
            "invalid netmask: {netmask}"
        )));
    }
    let mask: Ipv4Addr = netmask
        .parse()
        .map_err(|_| CloudbaseError::CloudbaseInit(format!("invalid netmask: {netmask}")))?;
    let bits = u32::from(mask);
    let ones = bits.count_ones() as u8;
    let expected: u32 = if ones == 0 {
        0
    } else {
        u32::MAX << (32 - ones as u32)
    };
    if expected != bits {
        return Err(CloudbaseError::CloudbaseInit(format!(
            "invalid netmask: {netmask}"
        )));
    }
    Ok(ones)
}

fn ipv6_prefix_from_netmask(netmask: &str) -> Result<u8> {
    if let Ok(prefix) = netmask.parse::<u8>() {
        if prefix <= 128 {
            return Ok(prefix);
        }
        return Err(CloudbaseError::CloudbaseInit(format!(
            "invalid netmask: {netmask}"
        )));
    }
    let mask: Ipv6Addr = netmask
        .parse()
        .map_err(|_| CloudbaseError::CloudbaseInit(format!("invalid netmask: {netmask}")))?;
    let bits = u128::from(mask);
    let ones = bits.count_ones() as u8;
    let expected: u128 = if ones == 0 {
        0
    } else {
        u128::MAX << (128 - ones as u32)
    };
    if expected != bits {
        return Err(CloudbaseError::CloudbaseInit(format!(
            "invalid netmask: {netmask}"
        )));
    }
    Ok(ones)
}

/// Convert an IP address and netmask (or prefix) to CIDR notation.
///
/// Mirrors `network.ip_netmask_to_cidr`, preserving the original address
/// string and returning it unchanged when no netmask is provided.
pub fn ip_netmask_to_cidr(ip_address: &str, netmask: Option<&str>) -> Result<String> {
    let Some(netmask) = netmask.filter(|m| !m.is_empty()) else {
        return Ok(ip_address.to_string());
    };
    if let Ok(ip) = ip_address.parse::<Ipv4Addr>() {
        let _ = ip;
        let prefix = ipv4_prefix_from_netmask(netmask)?;
        return Ok(format!("{ip_address}/{prefix}"));
    }
    if let Ok(ip) = ip_address.parse::<Ipv6Addr>() {
        let _ = ip;
        let prefix = ipv6_prefix_from_netmask(netmask)?;
        return Ok(format!("{ip_address}/{prefix}"));
    }
    Err(CloudbaseError::CloudbaseInit(format!(
        "invalid IP address: {ip_address}"
    )))
}

fn address_acceptable(addr: IpAddr) -> bool {
    match addr {
        IpAddr::V4(v4) => !v4.is_unspecified() && !v4.is_multicast() && !v4.is_broadcast(),
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            // Not unspecified (::) and not multicast (ff00::/8).
            !v6.is_unspecified() && (first & 0xff00) != 0xff00
        }
    }
}

/// Return the first default-route IPv4 and IPv6 addresses found in the
/// network details.
pub fn get_default_ip_addresses(network_details: Option<&NetworkDetailsV2>) -> (Option<String>, Option<String>) {
    let mut ipv4_address: Option<String> = None;
    let mut ipv6_address: Option<String> = None;

    let Some(details) = network_details else {
        return (None, None);
    };

    for net in &details.networks {
        let Ok(ip_net) = net.address_cidr.parse::<IpNet>() else {
            continue;
        };
        let addr = match ip_net {
            IpNet::V4(ref n) => IpAddr::V4(n.addr()),
            IpNet::V6(ref n) => IpAddr::V6(n.addr()),
        };
        let mut default_route = false;
        for route in &net.routes {
            if addr.is_ipv6() && route.network_cidr == DEFAULT_GATEWAY_CIDR_IPV6 {
                default_route = true;
            } else if addr.is_ipv4() && route.network_cidr == DEFAULT_GATEWAY_CIDR_IPV4 {
                default_route = true;
            }
        }
        if !default_route {
            continue;
        }
        if ipv6_address.is_none() && addr.is_ipv6() && address_acceptable(addr) {
            ipv6_address = Some(addr.to_string());
        }
        if ipv4_address.is_none() && addr.is_ipv4() && address_acceptable(addr) {
            ipv4_address = Some(addr.to_string());
        }
    }

    (ipv4_address, ipv6_address)
}

fn insert_ordered(map: &mut Map<String, Value>, key: String, value: Value) {
    map.insert(key, value);
}

/// Return host information such as the host name and network interfaces.
///
/// Mirrors `network.get_host_info` and produces the cloud-init compatible
/// instance data structure.
pub fn get_host_info(hostname: Option<&str>, network_details: Option<&NetworkDetailsV2>) -> Value {
    let mut interfaces = Map::new();
    interfaces.insert("by-mac".to_string(), Value::Object(Map::new()));
    interfaces.insert("by-ipv4".to_string(), Value::Object(Map::new()));
    interfaces.insert("by-ipv6".to_string(), Value::Object(Map::new()));
    let mut network_obj = Map::new();
    network_obj.insert("interfaces".to_string(), Value::Object(interfaces));
    let mut host_info = Map::new();
    host_info.insert("network".to_string(), Value::Object(network_obj));

    if let Some(hostname) = hostname.filter(|h| !h.is_empty()) {
        host_info.insert("hostname".to_string(), Value::String(hostname.to_string()));
        host_info.insert(
            "local-hostname".to_string(),
            Value::String(hostname.to_string()),
        );
        host_info.insert(
            "local_hostname".to_string(),
            Value::String(hostname.to_string()),
        );
    }

    let Some(details) = network_details else {
        return Value::Object(host_info);
    };

    let (default_ipv4, default_ipv6) = get_default_ip_addresses(Some(details));
    if let Some(ip) = &default_ipv4 {
        host_info.insert(LOCAL_IPV4.to_string(), Value::String(ip.clone()));
        host_info.insert("local_ipv4".to_string(), Value::String(ip.clone()));
    }
    if let Some(ip) = &default_ipv6 {
        host_info.insert(LOCAL_IPV6.to_string(), Value::String(ip.clone()));
        host_info.insert("local_ipv6".to_string(), Value::String(ip.clone()));
    }

    let interfaces = host_info
        .get_mut("network")
        .and_then(|n| n.get_mut("interfaces"))
        .and_then(Value::as_object_mut)
        .expect("interfaces object exists");

    let mut mac_by_link_names: std::collections::HashMap<&str, Option<&str>> =
        std::collections::HashMap::new();
    for link in &details.links {
        if let Some(name) = &link.name {
            mac_by_link_names.insert(name.as_str(), link.mac_address.as_deref());
        }
    }

    for net in &details.networks {
        let mac = mac_by_link_names
            .get(net.link.as_str())
            .copied()
            .flatten();

        if mac == Some("00:00:00:00:00:00") {
            continue;
        }

        let Ok(ip_net) = net.address_cidr.parse::<IpNet>() else {
            continue;
        };
        let is_v6 = matches!(ip_net, IpNet::V6(_));
        let is_v4 = matches!(ip_net, IpNet::V4(_));
        let addr = match ip_net {
            IpNet::V4(ref n) => IpAddr::V4(n.addr()),
            IpNet::V6(ref n) => IpAddr::V6(n.addr()),
        };
        let netmask = ip_net.netmask().to_string();
        let broadcast = ip_net.broadcast().to_string();
        let mac_value = mac.map(|m| Value::String(m.to_string())).unwrap_or(Value::Null);

        if let Some(mac) = mac.filter(|m| !m.is_empty()) {
            let by_mac = interfaces
                .get_mut("by-mac")
                .and_then(Value::as_object_mut)
                .expect("by-mac exists");
            let mut val = by_mac
                .get(mac)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if is_v4 {
                let mut ipv4 = Map::new();
                ipv4.insert("addr".to_string(), Value::String(addr.to_string()));
                ipv4.insert("netmask".to_string(), Value::String(netmask.clone()));
                ipv4.insert("broadcast".to_string(), Value::String(broadcast.clone()));
                val.insert("ipv4".to_string(), Value::Object(ipv4));
            } else if is_v6 {
                let broadcast = broadcast.clone();
                let mut ipv6 = Map::new();
                ipv6.insert("addr".to_string(), Value::String(addr.to_string()));
                ipv6.insert("broadcast".to_string(), Value::String(broadcast.clone()));
                val.insert("ipv6".to_string(), Value::Object(ipv6));
            }
            insert_ordered(by_mac, mac.to_string(), Value::Object(val));
        }

        if is_v4 {
            let mut entry = Map::new();
            entry.insert("mac".to_string(), mac_value.clone());
            entry.insert("netmask".to_string(), Value::String(netmask));
            entry.insert("broadcast".to_string(), Value::String(broadcast.clone()));
            let by_ipv4 = interfaces
                .get_mut("by-ipv4")
                .and_then(Value::as_object_mut)
                .expect("by-ipv4 exists");
            by_ipv4.insert(addr.to_string(), Value::Object(entry));
        }

        if is_v6 {
            let mut entry = Map::new();
            entry.insert("mac".to_string(), mac_value);
            entry.insert("broadcast".to_string(), Value::String(broadcast));
            let by_ipv6 = interfaces
                .get_mut("by-ipv6")
                .and_then(Value::as_object_mut)
                .expect("by-ipv6 exists");
            by_ipv6.insert(addr.to_string(), Value::Object(entry));
        }
    }

    Value::Object(host_info)
}

/// Serialize network details to a JSON value (useful for diagnostics/tests).
pub fn network_details_to_json(details: &NetworkDetailsV2) -> Value {
    serde_json::to_value(details).unwrap_or(Value::Null)
}

/// Build a default-route route entry for tests and helpers.
pub fn default_route(gateway: &str, ipv6: bool) -> Route {
    Route::new(
        if ipv6 {
            DEFAULT_GATEWAY_CIDR_IPV6
        } else {
            DEFAULT_GATEWAY_CIDR_IPV4
        },
        Some(gateway),
    )
}

/// Build a physical link helper used in tests.
pub fn physical_link(name: &str, mac: Option<&str>) -> Link {
    Link {
        id: Some(name.to_string()),
        name: Some(name.to_string()),
        r#type: crate::models::network::LINK_TYPE_PHYSICAL.to_string(),
        enabled: None,
        mac_address: mac.map(ToString::to_string),
        mtu: None,
        bond: None,
        vlan_link: None,
        vlan_id: None,
    }
}

/// Helper exposing `json!` macro construction for callers that need a raw
/// host info skeleton.
pub fn empty_host_info() -> Value {
    json!({
        "network": {
            "interfaces": {
                "by-mac": {},
                "by-ipv4": {},
                "by-ipv6": {},
            }
        }
    })
}
