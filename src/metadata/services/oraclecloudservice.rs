//! Mirrors `cloudbaseinit.metadata.services.oraclecloudservice`.

use std::sync::Arc;

use base64::Engine;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::{HttpBase, MetadataService, ServiceCore};
use crate::metadata::services::http::{HttpClient, HttpRequestError};
use crate::osutils::base::OsUtils;
use crate::utils::network;

pub const METADATA_VERSION: &str = "v2";

pub struct OracleCloudService {
    core: ServiceCore,
    base: HttpBase,
}

impl OracleCloudService {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let base_url = config.get_str("oraclecloud", "metadata_base_url");
        let insecure = config.get_bool("oraclecloud", "https_allow_insecure");
        let ca_bundle = config.get_str("oraclecloud", "https_ca_bundle");
        let core = ServiceCore::new("OracleCloudService", config, http, osutils, true);
        let base = HttpBase::new(base_url.as_deref(), insecure, ca_bundle.as_deref());
        Self { core, base }
    }

    fn auth_headers() -> Vec<(String, String)> {
        vec![("Authorization".to_string(), "Bearer Oracle".to_string())]
    }
}

impl MetadataService for OracleCloudService {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn http_base(&self) -> Option<&HttpBase> {
        Some(&self.base)
    }

    fn http_default_headers(&self) -> Vec<(String, String)> {
        Self::auth_headers()
    }

    fn load(&self) -> bool {
        self.core.reset_cache();
        if self
            .core
            .config
            .get_bool("oraclecloud", "add_metadata_private_ip_route")
        {
            if let Some(url) = self.core.config.get_str("oraclecloud", "metadata_base_url") {
                network::check_metadata_ip_route(&url, self.core.osutils.as_ref());
            }
        }
        match self.get_instance_id() {
            Ok(_) => true,
            Err(err) => {
                log::error!("Failed to load Oracle Cloud metadata: {err}");
                log::debug!(
                    "Metadata not found at URL '{}'",
                    self.core
                        .config
                        .get_str("oraclecloud", "metadata_base_url")
                        .unwrap_or_default()
                );
                false
            }
        }
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        self.core
            .get_cache_string(self, &format!("opc/{METADATA_VERSION}/instance/id"))
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        let raw = self
            .core
            .get_cache_bytes(self, &format!("opc/{METADATA_VERSION}/instance/metadata/user_data"))?;
        let cleaned: Vec<u8> = raw
            .into_iter()
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(&cleaned)
            .map_err(|err| CloudbaseError::CloudbaseInit(format!("invalid base64 user data: {err}")))?;
        Ok(Some(decoded))
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        self.core
            .get_cache_string(self, &format!("opc/{METADATA_VERSION}/instance/hostname"))
    }

    fn get_public_keys(&self) -> Result<Vec<String>> {
        let path = format!("opc/{METADATA_VERSION}/instance/metadata/ssh_authorized_keys");
        match self.core.get_cache_string(self, &path) {
            Ok(Some(data)) => Ok(data.lines().map(ToString::to_string).collect()),
            Ok(None) => Ok(Vec::new()),
            Err(CloudbaseError::NotExistingMetadata) => Ok(Vec::new()),
            Err(err) => Err(err),
        }
    }
}

/// Add the Oracle authorization header to an arbitrary header list.
pub fn add_auth_header(headers: &mut Vec<(String, String)>) {
    for (k, v) in OracleCloudService::auth_headers() {
        headers.push((k, v));
    }
}

/// Helper mirroring the custom `_http_request` override for callers that need
/// to build requests outside the trait default implementation.
pub fn request_headers() -> std::result::Result<Vec<(String, String)>, HttpRequestError> {
    Ok(OracleCloudService::auth_headers())
}
