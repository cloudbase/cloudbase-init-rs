//! Mirrors `cloudbaseinit.metadata.services.gceservice`.

use std::sync::Arc;

use base64::Engine;
use chrono::{NaiveDateTime, Utc};
use serde_json::Value;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::{HttpBase, MetadataService, ServiceCore};
use crate::metadata::services::http::HttpClient;
use crate::osutils::base::OsUtils;

pub const MD_INSTANCE: &str = "instance";
pub const MD_INSTANCE_ATTR: &str = "instance/attributes";
pub const MD_PROJECT_ATTR: &str = "project/attributes";

pub struct GCEService {
    core: ServiceCore,
    base: HttpBase,
}

impl GCEService {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let base_url = config.get_str("gce", "metadata_base_url");
        let insecure = config.get_bool("gce", "https_allow_insecure");
        let ca_bundle = config.get_str("gce", "https_ca_bundle");
        let core = ServiceCore::new("GCEService", config, http, osutils, true);
        let base = HttpBase::new(base_url.as_deref(), insecure, ca_bundle.as_deref());
        Self { core, base }
    }

    /// Whether an SSH key expiry timestamp is still valid.
    pub fn is_ssh_key_valid(expire_on: Option<&str>) -> bool {
        let Some(expire_on) = expire_on.filter(|s| !s.is_empty()) else {
            return true;
        };
        match NaiveDateTime::parse_from_str(expire_on, "%Y-%m-%dT%H:%M:%S+0000") {
            Ok(expire_time) => Utc::now().naive_utc() <= expire_time,
            Err(_) => true,
        }
    }

    /// Parse a GCE public key entry.  Returns `None` for invalid, expired or
    /// mismatched keys.
    pub fn parse_gce_ssh_key(&self, raw_ssh_key: &str) -> Option<String> {
        const INVALID_SSH_KEY_MSG: &str = "Skipping invalid SSH key {}";
        if raw_ssh_key.is_empty() {
            return None;
        }
        let ssh_key = raw_ssh_key.trim();
        let Some((header_username, remainder)) = ssh_key.split_once(':') else {
            log::warn!("{}", INVALID_SSH_KEY_MSG.replace("{}", ssh_key));
            return None;
        };
        let mut ssh_key = remainder.to_string();

        let key_parts: Vec<&str> = ssh_key.split(' ').collect();
        let len_key_parts = key_parts.len();
        let meta_username: String;

        if len_key_parts < 3 {
            log::warn!("{}", INVALID_SSH_KEY_MSG.replace("{}", &ssh_key));
            return None;
        } else if len_key_parts == 3 {
            meta_username = key_parts[2].to_string();
        } else {
            let delimiter = "google-ssh";
            let json_key_parts: Vec<&str> = ssh_key.split(delimiter).collect();
            if json_key_parts.len() == 2 && !json_key_parts[1].is_empty() {
                let metadata: Value = match serde_json::from_str(json_key_parts[1].trim()) {
                    Ok(v) => v,
                    Err(_) => {
                        log::warn!("{}", INVALID_SSH_KEY_MSG.replace("{}", &ssh_key));
                        return None;
                    }
                };
                let user_name = metadata
                    .get("userName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let expire_on = metadata.get("expireOn").and_then(Value::as_str);
                if !Self::is_ssh_key_valid(expire_on) {
                    log::warn!("Skipping expired key: {ssh_key}");
                    return None;
                }
                meta_username = user_name;
                ssh_key = format!("{} {}", json_key_parts[0].trim(), meta_username);
            } else {
                log::warn!("{}", INVALID_SSH_KEY_MSG.replace("{}", &ssh_key));
                return None;
            }
        }

        let configured_username = self
            .core
            .config
            .get_str("DEFAULT", "username")
            .unwrap_or_default();
        if !(header_username == meta_username && meta_username == configured_username) {
            log::warn!("Skipping key due to non matching username: {ssh_key}");
            return None;
        }

        Some(ssh_key)
    }

    fn get_ssh_keys(&self, locations: &[String]) -> Result<Vec<String>> {
        let mut ssh_keys = Vec::new();
        for location in locations {
            match self.core.get_cache_string(self, location) {
                Ok(Some(raw_ssh_keys)) => {
                    let trimmed = raw_ssh_keys.trim();
                    if !trimmed.is_empty() {
                        ssh_keys.extend(trimmed.split('\n').map(ToString::to_string));
                    }
                }
                Ok(None) => {}
                Err(CloudbaseError::NotExistingMetadata) => {
                    log::warn!("SSH keys not found at location {location}");
                }
                Err(err) => return Err(err),
            }
        }
        Ok(ssh_keys)
    }
}

impl MetadataService for GCEService {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn http_base(&self) -> Option<&HttpBase> {
        Some(&self.base)
    }

    fn http_default_headers(&self) -> Vec<(String, String)> {
        vec![("Metadata-Flavor".to_string(), "Google".to_string())]
    }

    fn load(&self) -> bool {
        self.core.reset_cache();
        match self.get_host_name() {
            Ok(_) => true,
            Err(CloudbaseError::NotExistingMetadata) => {
                log::debug!(
                    "Metadata not found at URL '{}'",
                    self.core
                        .config
                        .get_str("gce", "metadata_base_url")
                        .unwrap_or_default()
                );
                false
            }
            Err(err) => {
                log::error!("Failed to load GCE metadata: {err}");
                false
            }
        }
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        self.core
            .get_cache_string(self, &format!("{MD_INSTANCE}/name"))
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        self.core
            .get_cache_string(self, &format!("{MD_INSTANCE}/id"))
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        let mut user_data = self
            .core
            .get_cache_bytes(self, &format!("{MD_INSTANCE_ATTR}/user-data"))?;
        match self
            .core
            .get_cache_string(self, &format!("{MD_INSTANCE_ATTR}/user-data-encoding"))
        {
            Ok(Some(encoding)) if !encoding.is_empty() => {
                if encoding == "base64" {
                    let cleaned: Vec<u8> = user_data
                        .into_iter()
                        .filter(|b| !b.is_ascii_whitespace())
                        .collect();
                    user_data = base64::engine::general_purpose::STANDARD
                        .decode(&cleaned)
                        .map_err(|err| {
                            CloudbaseError::CloudbaseInit(format!(
                                "invalid base64 user data: {err}"
                            ))
                        })?;
                } else {
                    log::warn!(
                        "Encoding '{encoding}' not supported. Falling back to plaintext"
                    );
                }
            }
            Ok(_) => {}
            Err(CloudbaseError::NotExistingMetadata) => {
                log::info!("Userdata encoding could not be found in the metadata.");
            }
            Err(err) => return Err(err),
        }
        Ok(Some(user_data))
    }

    fn get_public_keys(&self) -> Result<Vec<String>> {
        let mut ssh_keys = Vec::new();
        let mut block_project_keys = false;
        let mut key_locations = vec![format!("{MD_INSTANCE_ATTR}/ssh-keys")];

        let block_key = format!("{MD_INSTANCE_ATTR}/block-project-ssh-keys");
        match self.core.get_cache_string(self, &block_key) {
            Ok(Some(value)) => {
                if value == "true" {
                    block_project_keys = true;
                }
            }
            Ok(None) => {}
            Err(CloudbaseError::NotExistingMetadata) => {
                log::debug!("block-project-ssh-keys not present");
            }
            Err(err) => return Err(err),
        }

        if !block_project_keys {
            key_locations.push(format!("{MD_PROJECT_ATTR}/ssh-keys"));
        }

        let raw_ssh_keys = self.get_ssh_keys(&key_locations)?;
        for raw_ssh_key in &raw_ssh_keys {
            if let Some(ssh_key) = self.parse_gce_ssh_key(raw_ssh_key) {
                ssh_keys.push(ssh_key);
            }
        }
        Ok(ssh_keys)
    }
}
