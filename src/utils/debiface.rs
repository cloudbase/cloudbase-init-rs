//! Mirrors `cloudbaseinit.utils.debiface`.
//!
//! Parses Debian `/etc/network/interfaces`-style configuration found in
//! OpenStack and NoCloud metadata into [`NetworkDetails`] records.  The control
//! flow intentionally mirrors the Python implementation, including its
//! handling of `inet6` blocks, so that the output matches the reference
//! implementation for existing metadata.

use std::sync::OnceLock;

use regex::Regex;

use crate::models::network::NetworkDetails;

const NAME: &str = "name";
const MAC: &str = "mac";
const ADDRESS: &str = "address";
const ADDRESS6: &str = "address6";
const NETMASK: &str = "netmask";
const NETMASK6: &str = "netmask6";
const BROADCAST: &str = "broadcast";
const GATEWAY: &str = "gateway";
const GATEWAY6: &str = "gateway6";
const DNSNS: &str = "dnsnameservers";

struct FieldRegex {
    field: &'static str,
    regex: Regex,
}

fn field_regexes() -> &'static Vec<FieldRegex> {
    static FIELDS: OnceLock<Vec<FieldRegex>> = OnceLock::new();
    FIELDS.get_or_init(|| {
        let specs = [
            (
                NAME,
                r"^iface\s+(?P<name>\S+)\s+inet6?\s+static",
            ),
            (MAC, r"^hwaddress\s+ether\s+(?P<mac>\S+)"),
            (ADDRESS, r"^address\s+(?P<address>\S+)"),
            (
                ADDRESS6,
                r"^post-up ip -6 addr add (?P<address6>[^/]+)/(\d+) dev",
            ),
            (NETMASK, r"^netmask\s+(?P<netmask>\S+)"),
            (
                NETMASK6,
                r"^post-up ip -6 addr add ([^/]+)/(?P<netmask6>\d+) dev",
            ),
            (BROADCAST, r"^broadcast\s+(?P<broadcast>\S+)"),
            (GATEWAY, r"^gateway\s+(?P<gateway>\S+)"),
            (
                GATEWAY6,
                r"^post-up ip -6 route add default via (?P<gateway6>.+) dev",
            ),
            (DNSNS, r"^dns-nameservers\s+(?P<dnsnameservers>.+)"),
        ];
        specs
            .into_iter()
            .map(|(field, pattern)| FieldRegex {
                field,
                regex: Regex::new(pattern).expect("valid debiface regex"),
            })
            .collect()
    })
}

fn v6_proxy(field: &str) -> Option<&'static str> {
    match field {
        ADDRESS => Some(ADDRESS6),
        NETMASK => Some(NETMASK6),
        GATEWAY => Some(GATEWAY6),
        NAME => Some(NAME),
        MAC => Some(MAC),
        _ => None,
    }
}

/// Return interface blocks as pairs of v4 and v6 line lists.
///
/// Note: the Python implementation resets `crt_lines = lines` after every
/// `iface` line, so the v6 list is always empty.  The Rust port keeps the same
/// behaviour (and the same return shape) for byte-for-byte output parity.
fn get_iface_blocks(data: &str) -> Vec<(Vec<String>, Vec<String>)> {
    let mut result = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let lines6: Vec<String> = Vec::new();

    for raw in data.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.contains("iface") {
            if !lines.is_empty() {
                result.push((lines.clone(), lines6.clone()));
            }
            lines.clear();
        }
        lines.push(line.to_string());
    }
    if !lines.is_empty() {
        result.push((lines, lines6));
    }
    result
}

/// Yield `(field, value)` pairs for one line, checking regexes in the same
/// order as the Python `FIELDS` dictionary.
fn get_fields(line: &str) -> Vec<(&'static str, String)> {
    let mut found = Vec::new();
    for spec in field_regexes() {
        if let Some(caps) = spec.regex.captures(line) {
            if let Some(m) = caps.name(spec.field) {
                found.push((spec.field, m.as_str().to_string()));
            }
        }
    }
    found
}

/// Parse the received content and obtain network details.
///
/// Returns `None` for empty or non-string input, matching the Python
/// implementation which logs and returns `None`.
pub fn parse(data: Option<&str>) -> Option<Vec<NetworkDetails>> {
    let Some(data) = data else {
        log::error!("Invalid Debian config to parse:\n{data:?}");
        return None;
    };
    if data.is_empty() {
        log::error!("Invalid Debian config to parse:\n{data}");
        return None;
    }

    log::info!("Parsing Debian config...\n{data}");
    let mut nics = Vec::new();

    for (lines, lines6) in get_iface_blocks(data) {
        let mut iface = NetworkDetails::default();
        let mut any_field = false;

        for (block_lines, use_proxy) in [(&lines, false), (&lines6, true)] {
            for line in block_lines {
                for (field, value) in get_fields(line) {
                    let field = if use_proxy {
                        match v6_proxy(field) {
                            Some(mapped) => mapped,
                            None => continue,
                        }
                    } else {
                        field
                    };

                    let value = if value == "None" { None } else { Some(value) };

                    match field {
                        MAC => iface.mac = value.map(|v| v.to_uppercase()),
                        DNSNS => {
                            iface.dnsnameservers = value
                                .map(|v| v.split_whitespace().map(ToString::to_string).collect());
                        }
                        NAME => iface.name = value,
                        ADDRESS => iface.address = value,
                        ADDRESS6 => iface.address6 = value,
                        NETMASK => iface.netmask = value,
                        NETMASK6 => iface.netmask6 = value,
                        BROADCAST => iface.broadcast = value,
                        GATEWAY => iface.gateway = value,
                        GATEWAY6 => iface.gateway6 = value,
                        _ => {}
                    }
                    any_field = true;
                }
            }
        }

        // `_add_nic` skips interfaces with no information gathered.
        if any_field {
            log::debug!("Found new interface: {iface:?}");
            nics.push(iface);
        }
    }

    Some(nics)
}
