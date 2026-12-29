//! Mirrors `cloudbaseinit.metadata.services.packet`.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::Value;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::{HttpBase, MetadataService, ServiceCore};
use crate::metadata::services::http::{map_http_error, HttpClient};
use crate::osutils::base::OsUtils;

pub struct PacketService {
    core: ServiceCore,
    base: HttpBase,
}

impl PacketService {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let base_url = config.get_str("packet", "metadata_base_url");
        let insecure = config.get_bool("packet", "https_allow_insecure");
        let ca_bundle = config.get_str("packet", "https_ca_bundle");
        let core = ServiceCore::new("PacketService", config, http, osutils, true);
        let base = HttpBase::new(base_url.as_deref(), insecure, ca_bundle.as_deref());
        Self { core, base }
    }

    fn get_meta_data(&self) -> Result<Option<Value>> {
        match self.core.get_cache_string(self, "metadata")? {
            Some(data) if !data.is_empty() => Ok(Some(serde_json::from_str(&data)?)),
            _ => Ok(None),
        }
    }

    fn get_phone_home_url(&self) -> Result<Option<String>> {
        Ok(self
            .get_meta_data()?
            .and_then(|meta| meta.get("phone_home_url").and_then(Value::as_str).map(ToString::to_string)))
    }
}

impl MetadataService for PacketService {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn http_base(&self) -> Option<&HttpBase> {
        Some(&self.base)
    }

    fn load(&self) -> bool {
        self.core.reset_cache();
        match self.get_meta_data() {
            Ok(_) => true,
            Err(err) => {
                log::debug!("Metadata not found at Packet URL: {err}");
                false
            }
        }
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        Ok(self
            .get_meta_data()?
            .and_then(|meta| meta.get("id").and_then(Value::as_str).map(ToString::to_string)))
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        Ok(self
            .get_meta_data()?
            .and_then(|meta| meta.get("hostname").and_then(Value::as_str).map(ToString::to_string)))
    }

    fn get_public_keys(&self) -> Result<Vec<String>> {
        let Some(meta) = self.get_meta_data()? else {
            return Ok(Vec::new());
        };
        let Some(ssh_keys) = meta.get("ssh_keys") else {
            return Ok(Vec::new());
        };
        let Some(keys) = ssh_keys.as_array() else {
            return Ok(Vec::new());
        };
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let unique: BTreeSet<String> = keys
            .iter()
            .filter_map(|k| k.as_str())
            .map(|k| k.trim().to_string())
            .collect();
        Ok(unique.into_iter().collect())
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        Ok(Some(self.core.get_cache_bytes(self, "userdata")?))
    }

    fn get_user_pwd_encryption_key(&self) -> Result<Option<String>> {
        let Some(phone_home_url) = self.get_phone_home_url()? else {
            return Err(CloudbaseError::CloudbaseInit(
                "phone_home_url missing from Packet metadata".to_string(),
            ));
        };
        let key_url = match url::Url::parse(&format!("{phone_home_url}/"))
            .and_then(|base| base.join("key"))
        {
            Ok(url) => url.to_string(),
            Err(_) => format!("{}/key", phone_home_url.trim_end_matches('/')),
        };
        self.core.get_cache_string(self, &key_url)
    }

    fn can_post_password(&self) -> bool {
        true
    }

    fn post_password(&self, enc_password_b64: &[u8]) -> Result<bool> {
        let Some(phone_home_url) = self.get_phone_home_url()? else {
            return Err(CloudbaseError::MetadataEndpoint(
                "Failed to post password to the metadata service".to_string(),
            ));
        };
        log::info!("Posting password to: {phone_home_url}");
        let password = String::from_utf8_lossy(enc_password_b64).to_string();
        let body = serde_json::json!({"password": password}).to_string();
        let body_bytes = body.as_bytes();
        self.core.exec_with_retry(|| {
            self.http_request(&phone_home_url, Some(body_bytes), None, None)
                .map_err(|err| {
                    CloudbaseError::MetadataEndpoint(format!(
                        "Failed to post password to the metadata service: {err}"
                    ))
                })?;
            Ok(true)
        })
    }

    fn provisioning_completed(&self) -> Result<()> {
        let Some(phone_home_url) = self.get_phone_home_url()? else {
            return Ok(());
        };
        log::info!("Calling home to: {phone_home_url}");
        self.core.exec_with_retry(|| {
            self.http_request(&phone_home_url, None, None, Some("post"))
                .map_err(|err| {
                    CloudbaseError::MetadataEndpoint(format!(
                        "Failed to call home to the metadata service: {err}"
                    ))
                })?;
            Ok(())
        })
    }
}

/// Parse a packet error helper to keep parity with imports from `map_http_error`.
pub fn map_packet_http_error(status: u16, message: &str) -> CloudbaseError {
    map_http_error(
        crate::metadata::services::http::HttpRequestError::status(status, message),
        false,
    )
}
