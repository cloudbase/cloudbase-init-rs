//! Mirrors `cloudbaseinit.metadata.services.opennebulaservice`.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::{MetadataService, ServiceCore};
use crate::metadata::services::http::HttpClient;
use crate::models::network::{NetworkDetails, NetworkDetailsV2};
use crate::osutils::base::OsUtils;

pub const CONTEXT_FILE: &str = "context.sh";
pub const INSTANCE_ID: &str = "iid-dsopennebula";
pub const IF_FORMAT: &str = "eth{iid}";

pub const HOST_NAME: &[&str] = &["SET_HOSTNAME", "HOSTNAME"];
pub const USER_DATA: &[&str] = &["USER_DATA", "USERDATA"];
pub const PUBLIC_KEY: &[&str] = &["SSH_PUBLIC_KEY", "SSH_KEY"];
pub const MAC: &[&str] = &["ETH{iid}_MAC"];
pub const ADDRESS: &[&str] = &["ETH{iid}_IP"];
pub const NETMASK: &[&str] = &["ETH{iid}_MASK"];
pub const GATEWAY: &[&str] = &["ETH{iid}_GATEWAY"];
pub const DNSNS: &[&str] = &["ETH{iid}_DNS"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellValue {
    Text(Vec<u8>),
    Int(i64),
}

impl ShellValue {
    fn is_truthy(&self) -> bool {
        match self {
            ShellValue::Text(bytes) => !bytes.is_empty(),
            ShellValue::Int(v) => *v != 0,
        }
    }

    fn as_bytes(&self) -> Vec<u8> {
        match self {
            ShellValue::Text(bytes) => bytes.clone(),
            ShellValue::Int(v) => v.to_string().into_bytes(),
        }
    }
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_space_byte(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// Split bytes like Python `bytes.splitlines()`.
fn split_lines_bytes(content: &[u8]) -> Vec<&[u8]> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < content.len() {
        match content[i] {
            b'\n' => {
                lines.push(&content[start..i]);
                i += 1;
                start = i;
            }
            b'\r' => {
                lines.push(&content[start..i]);
                if i + 1 < content.len() && content[i + 1] == b'\n' {
                    i += 2;
                } else {
                    i += 1;
                }
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < content.len() {
        lines.push(&content[start..]);
    }
    lines
}

/// Check the regex lookahead `(?=\s+\w+=)` at `pos`.
fn lookahead_key_equals(data: &[u8], mut pos: usize) -> bool {
    let start = pos;
    while pos < data.len() && is_space_byte(data[pos]) {
        pos += 1;
    }
    if pos == start {
        return false;
    }
    let word_start = pos;
    while pos < data.len() && is_word_byte(data[pos]) {
        pos += 1;
    }
    pos > word_start && pos < data.len() && data[pos] == b'='
}

/// Find the next closing quote that is followed by the key lookahead.
fn find_closing_quote(data: &[u8], start: usize, quote: u8) -> Option<(usize, usize)> {
    let mut i = start;
    while i < data.len() {
        if data[i] == quote && lookahead_key_equals(data, i + 1) {
            return Some((i, i + 1));
        }
        i += 1;
    }
    None
}

/// Parse shell variable assignments from an OpenNebula `context.sh`.
///
/// Mirrors `_parse_shell_variables`: only simple literals (quoted strings and
/// unquoted integers) are recognized, comments and empty lines are skipped.
pub fn parse_shell_variables(content: &[u8]) -> HashMap<String, ShellValue> {
    let sep: &[u8] = if content.windows(2).any(|w| w == b"\r\n") {
        b"\r\n"
    } else {
        b"\n"
    };
    let mut lines: Vec<&[u8]> = Vec::new();
    for line in split_lines_bytes(content) {
        if line.is_empty() || line.starts_with(b"#") {
            continue;
        }
        lines.push(line);
    }
    lines.push(b"__REGEX_DUMMY__='__regex_dummy__'");

    let mut new_content: Vec<u8> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            new_content.extend_from_slice(sep);
        }
        new_content.extend_from_slice(line);
    }

    let data = &new_content;
    let mut pairs = HashMap::new();
    let mut pos = 0usize;

    while pos < data.len() {
        // Find the leftmost `\w+=` candidate starting at or after `pos`.
        let mut candidate: Option<(usize, usize)> = None; // (key_start, eq_index)
        for i in pos..data.len() {
            if data[i] == b'=' && i > pos && is_word_byte(data[i - 1]) {
                let mut key_start = i - 1;
                while key_start > pos && is_word_byte(data[key_start - 1]) {
                    key_start -= 1;
                }
                candidate = Some((key_start, i));
                break;
            } else if data[i] == b'=' && i > 0 && i == pos {
                // A key cannot start before pos, so no valid match here.
            }
        }
        // If the '=' is immediately at pos but a key starts before pos, that
        // match was already consumed.  Handle '=' at pos with word bytes
        // before it only if pos == 0 (impossible) — otherwise skip it.
        let Some((key_start, eq)) = candidate else {
            break;
        };

        let value_start = eq + 1;
        let mut matched: Option<(ShellValue, usize)> = None;

        // Integer alternative: \d+ followed by the lookahead.
        if value_start < data.len() && data[value_start].is_ascii_digit() {
            let mut end = value_start;
            while end < data.len() && data[end].is_ascii_digit() {
                end += 1;
            }
            if lookahead_key_equals(data, end) {
                let text = std::str::from_utf8(&data[value_start..end]).unwrap_or("0");
                let value = text.parse::<i64>().unwrap_or(0);
                matched = Some((ShellValue::Int(value), end));
            }
        }

        // Quoted string alternative.
        if matched.is_none()
            && value_start < data.len()
            && (data[value_start] == b'\'' || data[value_start] == b'"')
        {
            let quote = data[value_start];
            if let Some((close, end)) = find_closing_quote(data, value_start + 1, quote) {
                matched = Some((
                    ShellValue::Text(data[value_start + 1..close].to_vec()),
                    end,
                ));
            }
        }

        match matched {
            Some((value, end)) => {
                let key = String::from_utf8_lossy(&data[key_start..eq]).to_string();
                pairs.insert(key, value);
                pos = end;
            }
            None => {
                // Advance one byte and try again, like the regex engine would.
                pos = key_start + 1;
            }
        }
    }

    pairs
}

pub struct OpenNebulaService {
    core: ServiceCore,
    context_path: Mutex<Option<String>>,
    raw_content: Mutex<Option<Vec<u8>>>,
    dict_content: Mutex<HashMap<String, ShellValue>>,
}

impl OpenNebulaService {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let core = ServiceCore::new("OpenNebulaService", config, http, osutils, false);
        Self {
            core,
            context_path: Mutex::new(None),
            raw_content: Mutex::new(None),
            dict_content: Mutex::new(HashMap::new()),
        }
    }

    /// Direct constructor for tests that want to set a context file path.
    pub fn set_context_path(&self, path: &str) {
        if let Ok(mut guard) = self.context_path.lock() {
            *guard = Some(path.to_string());
        }
    }

    fn parse_shell_variables_fn(&self, content: &[u8]) -> HashMap<String, ShellValue> {
        parse_shell_variables(content)
    }

    pub fn parse_context(&self) -> Result<()> {
        let needs_parse = self
            .raw_content
            .lock()
            .map(|g| g.is_none())
            .unwrap_or(true);
        if needs_parse {
            let path = self
                .context_path
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .ok_or_else(|| {
                    let msg = "No metadata file path found".to_string();
                    log::debug!("{msg}");
                    CloudbaseError::NotExistingMetadata
                })?;
            let content = std::fs::read(&path)?;
            let vardict = self.parse_shell_variables_fn(&content);
            if let Ok(mut dict) = self.dict_content.lock() {
                dict.extend(vardict);
            }
            if let Ok(mut raw) = self.raw_content.lock() {
                *raw = Some(content);
            }
        }
        Ok(())
    }

    fn get_data(&self, name: &str) -> Result<Vec<u8>> {
        let dict = self
            .dict_content
            .lock()
            .map_err(|_| CloudbaseError::CloudbaseInit("context lock poisoned".into()))?;
        match dict.get(name) {
            Some(value) => Ok(value.as_bytes()),
            None => {
                log::debug!("Metadata {name} not found");
                Err(CloudbaseError::NotExistingMetadata)
            }
        }
    }

    fn fetch_names(&self, names: &[&str], iid: Option<usize>, decode: bool) -> Result<Option<Vec<u8>>> {
        let mut formatted: Vec<String> = Vec::new();
        for name in names {
            let value = match iid {
                Some(id) => name.replace("{iid}", &id.to_string()),
                None => name.to_string(),
            };
            formatted.push(value);
        }
        for name in &formatted {
            let result = if decode {
                self.core
                    .get_cache_string(self, name)
                    .map(|opt| opt.map(|s| s.into_bytes()))
            } else {
                self.core.get_cache_bytes(self, name).map(Some)
            };
            match result {
                Ok(Some(data)) => return Ok(Some(data)),
                Ok(None) => return Ok(None),
                Err(CloudbaseError::NotExistingMetadata) => continue,
                Err(err) => return Err(err),
            }
        }
        let msg = format!("None of {} metadata was found", formatted.join(", "));
        log::debug!("{msg}");
        Err(CloudbaseError::NotExistingMetadata)
    }

    fn fetch_string(&self, names: &[&str], iid: Option<usize>) -> Result<String> {
        match self.fetch_names(names, iid, true)? {
            Some(data) => String::from_utf8(data)
                .map_err(|err| CloudbaseError::CloudbaseInit(format!("invalid UTF-8 metadata: {err}"))),
            None => Err(CloudbaseError::CloudbaseInit(
                "metadata could not be decoded".into(),
            )),
        }
    }

    fn nic_count(&self) -> usize {
        let dict = match self.dict_content.lock() {
            Ok(d) => d,
            Err(_) => return 0,
        };
        let mut iid = 0usize;
        while let Some(value) = dict.get(&MAC[0].replace("{iid}", &iid.to_string())) {
            if !value.is_truthy() {
                break;
            }
            iid += 1;
        }
        iid
    }

    /// Try to determine a default netmask from IP and gateway addresses.
    pub fn calculate_netmask(address: &str, gateway: &str) -> String {
        let address_chunks: Vec<&str> = address.split('.').collect();
        let gateway_chunks: Vec<&str> = gateway.split('.').collect();
        let mut netmask_chunks = Vec::new();
        for (achunk, gchunk) in address_chunks.iter().zip(gateway_chunks.iter()) {
            if achunk == gchunk {
                netmask_chunks.push("255");
            } else {
                netmask_chunks.push("0");
            }
        }
        netmask_chunks.join(".")
    }

    pub fn compute_broadcast(address: &str, netmask: &str) -> Result<String> {
        let address_ip: Ipv4Addr = address
            .parse()
            .map_err(|_| CloudbaseError::CloudbaseInit(format!("invalid address: {address}")))?;
        let netmask_ip: Ipv4Addr = netmask
            .parse()
            .map_err(|_| CloudbaseError::CloudbaseInit(format!("invalid netmask: {netmask}")))?;
        let address_ulong = u32::from(address_ip);
        let netmask_ulong = u32::from(netmask_ip);
        let broadcast_ulong = address_ulong | (!netmask_ulong & 0xFFFF_FFFF);
        Ok(Ipv4Addr::from(broadcast_ulong).to_string())
    }

    pub fn parse_shell_variables_method(&self, content: &[u8]) -> HashMap<String, ShellValue> {
        parse_shell_variables(content)
    }
}

impl MetadataService for OpenNebulaService {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn load(&self) -> bool {
        // Mirrors `super(OpenNebulaService, self).__init__()` inside load.
        self.core.reset_cache();
        if let Ok(mut g) = self.context_path.lock() {
            *g = None;
        }
        if let Ok(mut g) = self.raw_content.lock() {
            *g = None;
        }
        if let Ok(mut g) = self.dict_content.lock() {
            g.clear();
        }

        log::debug!("Searching for a drive containing OpenNebula context data");
        let drives = match self.core.osutils.get_cdrom_drives() {
            Ok(drives) => drives,
            Err(err) => {
                log::error!("Failed to list cdrom drives: {err}");
                log::error!("No drive or context file found");
                return false;
            }
        };
        for drive in drives {
            let label = self
                .core
                .osutils
                .get_volume_label(&drive)
                .ok()
                .flatten()
                .unwrap_or_default();
            let file_path = std::path::Path::new(&drive).join(CONTEXT_FILE);
            if file_path.is_file() {
                log::info!(
                    "Found drive {label} ({drive}) with OpenNebula metadata file {}",
                    file_path.display()
                );
                if let Ok(mut g) = self.context_path.lock() {
                    *g = Some(file_path.to_string_lossy().to_string());
                }
                if let Err(err) = self.parse_context() {
                    log::error!("Failed to parse OpenNebula context: {err}");
                    return false;
                }
                return true;
            }
        }
        log::error!("No drive or context file found");
        false
    }

    fn get_raw_data(&self, name: &str) -> Result<Vec<u8>> {
        self.get_data(name)
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        Ok(Some(INSTANCE_ID.to_string()))
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        Ok(Some(self.fetch_string(HOST_NAME, None)?))
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        self.fetch_names(USER_DATA, None, false)
    }

    fn get_public_keys(&self) -> Result<Vec<String>> {
        let keys = self.fetch_string(PUBLIC_KEY, None)?;
        Ok(keys.lines().map(ToString::to_string).collect())
    }

    fn get_network_details(&self) -> Result<Option<Vec<NetworkDetails>>> {
        let mut network_details = Vec::new();
        let ncount = self.nic_count();
        for iid in 0..ncount {
            let result: Result<NetworkDetails> = (|| {
                let mac = self.fetch_string(MAC, Some(iid))?.to_uppercase();
                let address = self.fetch_string(ADDRESS, Some(iid))?;
                let gateway = match self.fetch_string(GATEWAY, Some(iid)) {
                    Ok(g) => Some(g),
                    Err(CloudbaseError::NotExistingMetadata) => None,
                    Err(err) => return Err(err),
                };
                let netmask = match self.fetch_string(NETMASK, Some(iid)) {
                    Ok(m) => m,
                    Err(CloudbaseError::NotExistingMetadata) => {
                        if gateway.is_none() {
                            return Err(CloudbaseError::NotExistingMetadata);
                        }
                        Self::calculate_netmask(&address, gateway.as_deref().unwrap_or_default())
                    }
                    Err(err) => return Err(err),
                };
                let broadcast = Self::compute_broadcast(&address, &netmask)?;
                let dns = self.fetch_string(DNSNS, Some(iid))?;
                Ok(NetworkDetails {
                    name: Some(IF_FORMAT.replace("{iid}", &iid.to_string())),
                    mac: Some(mac),
                    address: Some(address),
                    address6: None,
                    netmask: Some(netmask),
                    netmask6: None,
                    broadcast: Some(broadcast),
                    gateway,
                    gateway6: None,
                    dnsnameservers: Some(dns.split(' ').map(ToString::to_string).collect()),
                })
            })();
            match result {
                Ok(details) => network_details.push(details),
                Err(CloudbaseError::NotExistingMetadata) => {
                    log::debug!("Incomplete NIC details");
                }
                Err(err) => return Err(err),
            }
        }
        Ok(Some(network_details))
    }

    fn get_network_details_v2(&self) -> Result<Option<NetworkDetailsV2>> {
        Ok(None)
    }
}

/// Convenience helper for tests to parse context content into a service-visible
/// dictionary.
pub fn parse_context_content(content: &[u8]) -> HashMap<String, ShellValue> {
    parse_shell_variables(content)
}

/// Helper to get a mutable reference to the parsed content in tests.
impl OpenNebulaService {
    pub fn dict_len(&self) -> usize {
        self.dict_content.lock().map(|g| g.len()).unwrap_or(0)
    }
}
