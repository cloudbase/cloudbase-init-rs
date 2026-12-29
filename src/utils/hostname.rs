//! Mirrors `cloudbaseinit.utils.hostname`.

use crate::conf::Config;
use crate::exception::Result;
use crate::osutils::base::OsUtils;

pub const NETBIOS_HOST_NAME_MAX_LEN: usize = 15;

/// Obtain the current system host name.
pub fn current_hostname() -> String {
    if let Ok(name) = std::fs::read_to_string("/proc/sys/kernel/hostname") {
        return name.trim().to_string();
    }
    std::env::var("HOSTNAME").unwrap_or_default()
}

/// Change the hostname for the underlying platform.
///
/// Returns `(new_hostname, reboot_required)`.  When
/// `netbios_host_name_compatibility` is enabled, hostnames longer than 15
/// characters are truncated, mirroring the Python implementation.
pub fn set_hostname(
    osutils: &dyn OsUtils,
    hostname: &str,
    config: &Config,
) -> Result<(String, bool)> {
    let mut hostname = hostname.split('.').next().unwrap_or(hostname).to_string();

    if hostname.len() > NETBIOS_HOST_NAME_MAX_LEN
        && config.get_bool("DEFAULT", "netbios_host_name_compatibility")
    {
        let new_hostname = hostname[..NETBIOS_HOST_NAME_MAX_LEN].to_string();
        log::warn!(
            "Truncating host name for Netbios compatibility. Old name: {hostname}, new name: {new_hostname}"
        );
        hostname = new_hostname;
    }

    // Mirrors `re.sub(r'-$', '0', hostname)`: only the final trailing dash
    // (one character) is replaced.
    if let Some(stripped) = hostname.strip_suffix('-') {
        hostname = format!("{stripped}0");
    }

    let reboot_required = if current_hostname().to_lowercase() == hostname.to_lowercase() {
        log::debug!("Hostname already set to: {hostname}");
        false
    } else {
        log::info!("Setting hostname: {hostname}");
        osutils.set_host_name(&hostname)?
    };

    Ok((hostname, reboot_required))
}
