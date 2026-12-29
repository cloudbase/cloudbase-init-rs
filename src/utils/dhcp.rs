//! Mirrors `cloudbaseinit.utils.dhcp`.

use std::collections::HashMap;
use std::net::UdpSocket;
use std::time::{Duration, Instant};

use crate::exception::{CloudbaseError, Result};
use crate::osutils::base::OsUtils;
use crate::utils::network;

const DHCP_COOKIE: &[u8] = b"\x63\x82\x53\x63";
const OPTION_END: u8 = 0xff;

pub const OPTION_MTU: u8 = 26;
pub const OPTION_NTP_SERVERS: u8 = 42;

const DEFAULT_VENDOR_ID: &str = "cloudbase-init";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_MAX_BIND_ATTEMPTS: u32 = 10;
const DEFAULT_BIND_RETRY_INTERVAL: Duration = Duration::from_secs(3);

fn parse_mac(mac_address: &str) -> Result<Vec<u8>> {
    let hex: String = mac_address.chars().filter(|&c| c != ':').collect();
    let bytes = crate::utils::encoding::hex_to_bytes(&hex)?;
    if bytes.len() != 6 {
        return Err(CloudbaseError::CloudbaseInit(format!(
            "invalid MAC address: {mac_address}"
        )));
    }
    Ok(bytes)
}

/// Build a DHCPDISCOVER/DHCPREQUEST packet in the exact layout used by the
/// Python implementation.
pub fn get_dhcp_request_data(
    id_req: u32,
    mac_address: &str,
    requested_options: &[u8],
    vendor_id: &str,
) -> Result<Vec<u8>> {
    let mac = parse_mac(mac_address)?;
    let mut data = Vec::with_capacity(300);
    data.push(0x01); // op: BOOTREQUEST
    data.push(0x01); // htype: Ethernet
    data.push(0x06); // hlen
    data.push(0x00); // hops
    data.extend_from_slice(&id_req.to_be_bytes());
    data.extend_from_slice(&[0u8; 2]); // secs
    data.extend_from_slice(&[0u8; 2]); // flags
    data.extend_from_slice(&[0u8; 4]); // ciaddr
    data.extend_from_slice(&[0u8; 4]); // yiaddr
    data.extend_from_slice(&[0u8; 4]); // siaddr
    data.extend_from_slice(&[0u8; 4]); // giaddr
    data.extend_from_slice(&mac);
    data.extend_from_slice(&[0u8; 10]); // chaddr padding
    data.extend_from_slice(&[0u8; 64]); // sname
    data.extend_from_slice(&[0u8; 128]); // file
    data.extend_from_slice(DHCP_COOKIE);
    data.extend_from_slice(&[0x35, 0x01, 0x01]); // DHCP message type: Discover

    if !vendor_id.is_empty() {
        let vendor_id_b = vendor_id.as_bytes();
        if vendor_id_b.len() > 255 {
            return Err(CloudbaseError::CloudbaseInit(
                "vendor id too long".to_string(),
            ));
        }
        data.push(0x3c);
        data.push(vendor_id_b.len() as u8);
        data.extend_from_slice(vendor_id_b);
    }

    data.extend_from_slice(&[0x3d, 0x07, 0x01]);
    data.extend_from_slice(&mac);
    data.push(0x37);
    data.push(requested_options.len() as u8);
    data.extend_from_slice(requested_options);
    data.push(OPTION_END);
    Ok(data)
}

/// Parse a DHCP reply, returning `(valid, options)` just like
/// `_parse_dhcp_reply`.
pub fn parse_dhcp_reply(data: &[u8], id_req: u32) -> (bool, HashMap<u8, Vec<u8>>) {
    let mut options = HashMap::new();
    if data.is_empty() {
        return (false, options);
    }
    let message_type = data[0];
    if message_type != 2 {
        return (false, options);
    }
    if data.len() < 240 {
        return (false, options);
    }
    let id_reply = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    if id_reply != id_req {
        return (false, options);
    }
    if &data[236..240] != DHCP_COOKIE {
        return (false, options);
    }

    let mut i = 240usize;
    let data_len = data.len();
    while i < data_len && data[i] != OPTION_END {
        if i + 1 >= data_len {
            break;
        }
        let id_option = data[i];
        let option_data_len = data[i + 1] as usize;
        i += 2;
        let end = std::cmp::min(i + option_data_len, data_len);
        options.insert(id_option, data[i..end].to_vec());
        i += option_data_len;
    }

    (true, options)
}

fn bind_dhcp_client_socket(
    max_bind_attempts: u32,
    bind_retry_interval: Duration,
) -> std::io::Result<UdpSocket> {
    let mut bind_attempts = 1;
    loop {
        match UdpSocket::bind(("0.0.0.0", 68)) {
            Ok(socket) => return Ok(socket),
            Err(err) => {
                let retryable = matches!(err.raw_os_error(), Some(48) | Some(98) | Some(10048));
                if bind_attempts >= max_bind_attempts || !retryable {
                    return Err(err);
                }
                bind_attempts += 1;
                log::error!("{err}");
                log::info!(
                    "Retrying to bind DHCP client port in {} seconds",
                    bind_retry_interval.as_secs()
                );
                std::thread::sleep(bind_retry_interval);
            }
        }
    }
}

/// Request DHCP options from `dhcp_host` (or broadcast).
///
/// Returns `None` when no reply was received before `timeout`.
#[allow(clippy::too_many_arguments)]
pub fn get_dhcp_options_with(
    osutils: &dyn OsUtils,
    dhcp_host: Option<&str>,
    requested_options: &[u8],
    timeout: Duration,
    vendor_id: &str,
    max_bind_attempts: u32,
    bind_retry_interval: Duration,
) -> Option<HashMap<u8, Vec<u8>>> {
    let id_req: u32 = rand::random();
    let socket = match bind_dhcp_client_socket(max_bind_attempts, bind_retry_interval) {
        Ok(s) => s,
        Err(err) => {
            log::debug!("Failed to bind DHCP client socket: {err}");
            return None;
        }
    };
    let _ = socket.set_broadcast(dhcp_host.is_none());
    let _ = socket.set_read_timeout(Some(timeout));
    let _ = socket.set_write_timeout(Some(timeout));

    let local_ip = match network::get_local_ip(dhcp_host) {
        Ok(ip) => ip,
        Err(err) => {
            log::debug!("Failed to get local IP address: {err}");
            return None;
        }
    };
    let mac_address = match osutils.get_mac_address_by_local_ip(&local_ip) {
        Ok(mac) => mac,
        Err(err) => {
            log::debug!("Failed to get MAC address: {err}");
            return None;
        }
    };
    let data = match get_dhcp_request_data(id_req, &mac_address, requested_options, vendor_id) {
        Ok(d) => d,
        Err(err) => {
            log::debug!("Failed to build DHCP request: {err}");
            return None;
        }
    };
    let target = dhcp_host.unwrap_or("255.255.255.255");
    if let Err(err) = socket.send_to(&data, (target, 67)) {
        log::debug!("Failed to send DHCP request: {err}");
        return None;
    }

    let start = Instant::now();
    let mut buf = [0u8; 1024];
    while start.elapsed() < timeout {
        match socket.recv(&mut buf) {
            Ok(size) => {
                let (replied, options) = parse_dhcp_reply(&buf[..size], id_req);
                if replied {
                    return Some(options);
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                break;
            }
            Err(err) => {
                log::debug!("DHCP receive error: {err}");
                break;
            }
        }
    }
    None
}

/// Convenience wrapper with the Python defaults.
pub fn get_dhcp_options(
    osutils: &dyn OsUtils,
    dhcp_host: Option<&str>,
    requested_options: &[u8],
) -> Option<HashMap<u8, Vec<u8>>> {
    get_dhcp_options_with(
        osutils,
        dhcp_host,
        requested_options,
        DEFAULT_TIMEOUT,
        DEFAULT_VENDOR_ID,
        DEFAULT_MAX_BIND_ATTEMPTS,
        DEFAULT_BIND_RETRY_INTERVAL,
    )
}

/// Unpack DNS/NTP IPv4 addresses from a DHCP option payload (4 bytes each).
pub fn unpack_ipv4_list(data: &[u8]) -> Vec<String> {
    data.chunks_exact(4)
        .map(|chunk| format!("{}.{}.{}.{}", chunk[0], chunk[1], chunk[2], chunk[3]))
        .collect()
}

/// Unpack a 16-bit big-endian MTU option value.
pub fn unpack_mtu(data: &[u8]) -> Option<u16> {
    if data.len() < 2 {
        return None;
    }
    Some(u16::from_be_bytes([data[0], data[1]]))
}
