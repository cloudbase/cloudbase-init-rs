//! Mirrors `cloudbaseinit.metadata.services.vmwareguestinfoservice`.

use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use base64::Engine;
use flate2::read::GzDecoder;
use serde_json::{Map, Value};

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::{MetadataService, ServiceCore};
use crate::metadata::services::http::HttpClient;
use crate::metadata::services::nocloudservice::NoCloudNetworkConfigParser;
use crate::models::network::NetworkDetailsV2;
use crate::osutils::base::OsUtils;
use crate::utils::{network, serialization};

pub struct VMwareGuestInfoService {
    core: ServiceCore,
    rpc_tool_path: Mutex<Option<String>>,
    meta_data: Mutex<Value>,
    user_data: Mutex<Option<Vec<u8>>>,
}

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

fn empty_object() -> Value {
    Value::Object(Map::new())
}

/// Expand `%VAR%` and `$VAR`/`${VAR}` environment references.
fn expand_vars(input: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '%' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&ch| ch == '%') {
                let end = i + 1 + rel_end;
                let name: String = chars[i + 1..end].iter().collect();
                if !name.is_empty() && name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
                    if let Ok(val) = std::env::var(&name) {
                        out.push_str(&val);
                        i = end + 1;
                        continue;
                    }
                }
            }
        } else if c == '$' && i + 1 < chars.len() {
            if chars[i + 1] == '{' {
                if let Some(rel_end) = chars[i + 2..].iter().position(|&ch| ch == '}') {
                    let end = i + 2 + rel_end;
                    let name: String = chars[i + 2..end].iter().collect();
                    if let Ok(val) = std::env::var(&name) {
                        out.push_str(&val);
                        i = end + 1;
                        continue;
                    }
                }
            } else {
                let mut end = i + 1;
                while end < chars.len()
                    && (chars[end].is_ascii_alphanumeric() || chars[end] == '_')
                {
                    end += 1;
                }
                if end > i + 1 {
                    let name: String = chars[i + 1..end].iter().collect();
                    if let Ok(val) = std::env::var(&name) {
                        out.push_str(&val);
                        i = end;
                        continue;
                    }
                }
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

impl VMwareGuestInfoService {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let core = ServiceCore::new("VMwareGuestInfoService", config, http, osutils, false);
        Self {
            core,
            rpc_tool_path: Mutex::new(None),
            meta_data: Mutex::new(empty_object()),
            user_data: Mutex::new(None),
        }
    }

    /// Decode raw data from base64 / ungzip.
    pub fn decode_data(
        raw_data: Option<&[u8]>,
        is_base64: bool,
        is_gzip: bool,
    ) -> Result<Option<Vec<u8>>> {
        let Some(raw_data) = raw_data else {
            return Ok(None);
        };
        if raw_data.is_empty() {
            return Ok(None);
        }
        let mut data = raw_data.to_vec();
        if is_base64 {
            let cleaned: Vec<u8> = data
                .into_iter()
                .filter(|b| !b.is_ascii_whitespace())
                .collect();
            data = base64::engine::general_purpose::STANDARD
                .decode(&cleaned)
                .map_err(|err| CloudbaseError::CloudbaseInit(format!("invalid base64 data: {err}")))?;
        }
        if is_gzip {
            let mut decoder = GzDecoder::new(data.as_slice());
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|err| CloudbaseError::CloudbaseInit(format!("gzip error: {err}")))?;
            data = out;
        }
        Ok(Some(data))
    }

    fn get_guestinfo_value(&self, key: &str) -> Option<Vec<u8>> {
        let rpc_tool_path = self.rpc_tool_path.lock().ok().and_then(|g| g.clone())?;
        let rpc_command = format!("info-get guestinfo.{key}");
        let args = vec![rpc_tool_path.clone(), rpc_command.clone()];
        let (data, stderr, exit_code) = match self
            .core
            .osutils
            .execute_process(&args, true, false)
        {
            Ok(result) => result,
            Err(err) => {
                log::debug!("Failed to execute rpctool: {err}");
                return None;
            }
        };
        if exit_code != 0 {
            log::debug!(
                "Failed to execute \"{rpc_tool_path} '{rpc_command}'\" with exit code: {exit_code}\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&data),
                String::from_utf8_lossy(&stderr)
            );
            return None;
        }
        Some(data)
    }

    fn get_guest_data(&self, key: &str) -> Result<Option<Vec<u8>>> {
        let mut is_base64 = false;
        let mut is_gzip = false;
        let encoding_plain_text = "plaintext";
        let raw_data = self.get_guestinfo_value(key);
        let raw_encoding = self.get_guestinfo_value(&format!("{key}.encoding"));

        let encoding = match raw_encoding {
            Some(bytes) => {
                let trimmed = String::from_utf8_lossy(&bytes).trim().to_string();
                if trimmed.is_empty() {
                    encoding_plain_text.to_string()
                } else {
                    trimmed
                }
            }
            None => encoding_plain_text.to_string(),
        };

        match encoding.as_str() {
            "gzip+base64" | "gz+b64" => {
                is_gzip = true;
                is_base64 = true;
            }
            "base64" | "b64" => {
                is_base64 = true;
            }
            "plaintext" => {}
            other => {
                return Err(CloudbaseError::CloudbaseInit(format!(
                    "Encoding {other} not supported"
                )))
            }
        }

        log::debug!("Decoding key {key}: encoding {encoding}");
        Self::decode_data(raw_data.as_deref(), is_base64, is_gzip)
    }

    fn decode(&self, key: &str, enc_type: Option<&str>, data: &[u8]) -> Result<String> {
        log::debug!(
            "Getting encoded data for key={key}, enc={}",
            enc_type.unwrap_or("plaintext")
        );
        let raw_data = match enc_type {
            Some("gzip+base64") | Some("gz+b64") => {
                log::debug!("Decoding gzip+base64 format {key}");
                Self::decode_data(Some(data), true, true)?.unwrap_or_default()
            }
            Some("base64") | Some("b64") => {
                log::debug!("Decoding base64 format {key}");
                Self::decode_b64(data)?
            }
            _ => {
                log::debug!("Plain-text data {key}");
                data.to_vec()
            }
        };
        String::from_utf8(raw_data)
            .map_err(|err| CloudbaseError::CloudbaseInit(format!("invalid UTF-8 data: {err}")))
    }

    fn decode_b64(source: &[u8]) -> Result<Vec<u8>> {
        let cleaned: Vec<u8> = source
            .iter()
            .copied()
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        base64::engine::general_purpose::STANDARD
            .decode(&cleaned)
            .map_err(|err| CloudbaseError::CloudbaseInit(format!("invalid base64 data: {err}")))
    }

    fn load_json_or_yaml(data: Option<&str>) -> Result<Value> {
        let Some(data) = data else {
            return Ok(empty_object());
        };
        if data.is_empty() {
            return Ok(empty_object());
        }
        serialization::parse_json_yaml(data.as_bytes())
    }

    /// Load and parse the optional `network` configuration from metadata.
    pub fn process_network_config(&self, data: &Value) -> Result<Value> {
        if !is_truthy(data) {
            return Ok(empty_object());
        }
        let network_value = match data.get("network") {
            Some(v) if is_truthy(v) => v.clone(),
            _ => return Ok(empty_object()),
        };
        let network_enc = data
            .get("network.encoding")
            .and_then(Value::as_str)
            .map(ToString::to_string);

        let network = if network_value.is_object() {
            network_value
        } else {
            let raw = network_value.as_str().map(|s| s.as_bytes()).unwrap_or(&[]);
            log::debug!("network data to be decoded {network_value}");
            let decoded = self.decode("metadata.network", network_enc.as_deref(), raw)?;
            Self::load_json_or_yaml(Some(&decoded))?
        };
        log::debug!("network data {network}");
        let mut result = Map::new();
        result.insert("network".to_string(), network);
        Ok(Value::Object(result))
    }

    pub fn meta_data(&self) -> Value {
        self.meta_data
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| empty_object())
    }

    pub fn parse_gce_like_meta_data(data: Option<&[u8]>) -> Result<Value> {
        match data {
            Some(bytes) if !bytes.is_empty() => serialization::parse_json_yaml(bytes),
            _ => Ok(empty_object()),
        }
    }
}

impl MetadataService for VMwareGuestInfoService {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn load(&self) -> bool {
        self.core.reset_cache();
        let configured = self
            .core
            .config
            .get_str("vmwareguestinfo", "vmware_rpctool_path");
        let Some(configured) = configured.filter(|p| !p.is_empty()) else {
            log::info!("rpctool_path is empty. Please provide a value for VMware rpctool path.");
            return false;
        };
        let expanded = expand_vars(&configured);
        let path = PathBuf::from(&expanded);
        let abs_path = if path.is_absolute() {
            path
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(path)
        };
        let rpc_path = abs_path.to_string_lossy().to_string();
        if !Path::new(&rpc_path).exists() {
            log::info!(
                "{rpc_path} does not exist. Please provide a valid value for VMware rpctool path."
            );
            return false;
        }
        if let Ok(mut guard) = self.rpc_tool_path.lock() {
            *guard = Some(rpc_path);
        }

        let metadata = match self.get_guest_data("metadata") {
            Ok(m) => m,
            Err(err) => {
                log::error!("Failed to get VMware metadata: {err}");
                return false;
            }
        };
        let mut parsed = match &metadata {
            Some(bytes) if !bytes.is_empty() => {
                match serialization::parse_json_yaml(bytes) {
                    Ok(v) => v,
                    Err(err) => {
                        log::error!("Failed to parse VMware metadata: {err}");
                        return false;
                    }
                }
            }
            _ => empty_object(),
        };
        if !parsed.is_object() {
            log::warn!("Instance metadata is not a dictionary.");
            parsed = empty_object();
        }
        if let Ok(mut guard) = self.meta_data.lock() {
            *guard = parsed;
        }

        let user_data = match self.get_guest_data("userdata") {
            Ok(u) => u,
            Err(err) => {
                log::error!("Failed to get VMware userdata: {err}");
                return false;
            }
        };
        let has_user_data = user_data
            .as_ref()
            .map(|u| !u.is_empty())
            .unwrap_or(false);
        if let Ok(mut guard) = self.user_data.lock() {
            *guard = user_data;
        }

        let has_meta = self
            .meta_data
            .lock()
            .map(|g| is_truthy(&g))
            .unwrap_or(false);
        has_meta || has_user_data
    }

    fn get_raw_data(&self, _path: &str) -> Result<Vec<u8>> {
        Ok(Vec::new())
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        Ok(self
            .meta_data()
            .get("instance-id")
            .and_then(Value::as_str)
            .map(ToString::to_string))
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        Ok(self.user_data.lock().ok().and_then(|g| g.clone()))
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        Ok(self
            .meta_data()
            .get("local-hostname")
            .and_then(Value::as_str)
            .map(ToString::to_string))
    }

    fn get_public_keys(&self) -> Result<Vec<String>> {
        let meta = self.meta_data();
        let Some(public_keys_data) = meta.get("public-keys-data").and_then(Value::as_str) else {
            return Ok(Vec::new());
        };
        if public_keys_data.is_empty() {
            return Ok(Vec::new());
        }
        let unique: BTreeSet<String> = public_keys_data
            .lines()
            .map(|key| key.trim().to_string())
            .collect();
        Ok(unique.into_iter().collect())
    }

    fn get_admin_username(&self) -> Result<Option<String>> {
        Ok(self
            .meta_data()
            .get("admin-username")
            .and_then(Value::as_str)
            .map(ToString::to_string))
    }

    fn get_admin_password(&self) -> Result<Option<String>> {
        Ok(self
            .meta_data()
            .get("admin-password")
            .and_then(Value::as_str)
            .map(ToString::to_string))
    }

    fn get_network_details_v2(&self) -> Result<Option<NetworkDetailsV2>> {
        let meta = self.meta_data();
        let network_config = self.process_network_config(&meta)?;
        if !is_truthy(&network_config) {
            log::info!("V2 network metadata not found");
            return Ok(None);
        }
        // `process_network_config` returns `{}` when network is missing.
        if network_config
            .get("network")
            .map(is_truthy)
            .unwrap_or(false)
            == false
        {
            log::info!("V2 network metadata not found");
            return Ok(None);
        }
        NoCloudNetworkConfigParser::parse(&network_config)
    }

    fn get_datasource_instance_meta_data(&self) -> Option<Value> {
        let network_details = self.get_network_details_v2().ok().flatten();
        let hostname = self.get_host_name().ok().flatten();
        let host_info = network::get_host_info(hostname.as_deref(), network_details.as_ref());
        let mut ds = Map::new();
        if let Value::Object(map) = host_info {
            for (k, v) in map {
                ds.insert(k, v);
            }
        }
        Some(Value::Object(ds))
    }
}

/// Helper for tests and callers that decode guestinfo values directly.
pub fn decode_guest_data(
    raw_data: Option<&[u8]>,
    raw_encoding: Option<&[u8]>,
) -> Result<Option<Vec<u8>>> {
    let encoding = raw_encoding
        .map(|b| String::from_utf8_lossy(b).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "plaintext".to_string());
    let (is_base64, is_gzip) = match encoding.as_str() {
        "gzip+base64" | "gz+b64" => (true, true),
        "base64" | "b64" => (true, false),
        "plaintext" => (false, false),
        other => {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "Encoding {other} not supported"
            )))
        }
    };
    VMwareGuestInfoService::decode_data(raw_data, is_base64, is_gzip)
}

/// Helper mirroring the Python `_load_json_or_yaml` static helper.
pub fn load_json_or_yaml(data: Option<&str>) -> Result<Value> {
    VMwareGuestInfoService::load_json_or_yaml(data)
}

/// Convenience map type alias used by tests.
pub type GuestInfoMap = HashMap<String, Vec<u8>>;
