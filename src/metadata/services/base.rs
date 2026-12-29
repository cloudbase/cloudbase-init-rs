//! Mirrors `cloudbaseinit.metadata.services.base`.
//!
//! `BaseMetadataService` and `BaseHTTPMetadataService` are represented by the
//! [`MetadataService`] trait with default implementations plus shared state in
//! [`ServiceCore`] and [`HttpBase`].

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::http::{
    execute_http, map_http_error, merge_headers, HttpClient, HttpRequestError, HttpsVerify,
};
use crate::models::network::{NetworkDetails, NetworkDetailsV2};
use crate::osutils::base::OsUtils;
use crate::utils::encoding;

pub const EXPERIMENTAL_NOTICE: &str = "EXPERIMENTAL: The structure and format of content \
scoped under the 'ds' key may change in subsequent releases of cloud-init.";

pub const GZIP_MAGIC_NUMBER: [u8; 2] = [0x1f, 0x8b];

/// Result of a failed load (used by [`MetadataService::load`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WinrmListenerConfig {
    pub protocol: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_thumbprint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ServerCertificateInfo {
    pub store_name: String,
    pub store_location: String,
    pub certificate_id: String,
    pub name: String,
    #[serde(default)]
    pub pfx_data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VmAgentProvisioningData {
    pub provision: bool,
    pub package_name: Option<String>,
}

/// Shared HTTP settings for `BaseHTTPMetadataService` subclasses.
#[derive(Debug, Clone, Default)]
pub struct HttpBase {
    pub base_url: Option<String>,
    pub https_allow_insecure: bool,
    pub https_ca_bundle: Option<String>,
}

impl HttpBase {
    pub fn new(
        base_url: Option<&str>,
        https_allow_insecure: bool,
        https_ca_bundle: Option<&str>,
    ) -> Self {
        Self {
            base_url: base_url.map(ToString::to_string),
            https_allow_insecure,
            https_ca_bundle: https_ca_bundle
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
        }
    }

    pub fn verify(&self) -> HttpsVerify {
        if let Some(ca_bundle) = &self.https_ca_bundle {
            HttpsVerify::CaBundle(ca_bundle.clone())
        } else if self.https_allow_insecure {
            HttpsVerify::Insecure
        } else {
            HttpsVerify::Default
        }
    }
}

#[derive(Debug, Clone)]
enum CacheEntry {
    Bytes(Vec<u8>),
    Text(Option<String>),
}

/// State shared by every metadata service implementation.
pub struct ServiceCore {
    pub name: &'static str,
    pub config: Arc<Config>,
    pub http: Arc<dyn HttpClient>,
    pub osutils: Arc<dyn OsUtils>,
    pub enable_retry: bool,
    cache: Mutex<HashMap<(String, bool), CacheEntry>>,
}

impl std::fmt::Debug for ServiceCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceCore")
            .field("name", &self.name)
            .field("enable_retry", &self.enable_retry)
            .finish()
    }
}

impl ServiceCore {
    pub fn new(
        name: &'static str,
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
        enable_retry: bool,
    ) -> Self {
        Self {
            name,
            config,
            http,
            osutils,
            enable_retry,
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn reset_cache(&self) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
    }

    /// Mirrors `_exec_with_retry`: retries on any error except
    /// `NotExistingMetadataException` while retries remain.
    pub fn exec_with_retry<T, F>(&self, mut action: F) -> Result<T>
    where
        F: FnMut() -> Result<T>,
    {
        let mut i: i64 = 0;
        loop {
            match action() {
                Ok(value) => return Ok(value),
                Err(err) if err.is_not_existing_metadata() => return Err(err),
                Err(err) => {
                    if self.enable_retry && i < self.config.get_int("DEFAULT", "retry_count") {
                        i += 1;
                        let interval = self.config.get_float("DEFAULT", "retry_count_interval");
                        if interval > 0.0 {
                            std::thread::sleep(Duration::from_secs_f64(interval));
                        }
                    } else {
                        return Err(err);
                    }
                }
            }
        }
    }

    fn fetch_with_retry(&self, svc: &dyn MetadataService, path: &str) -> Result<Vec<u8>> {
        self.exec_with_retry(|| svc.get_raw_data(path))
    }

    /// `_get_cache_data(path, decode=False)`.
    pub fn get_cache_bytes(&self, svc: &dyn MetadataService, path: &str) -> Result<Vec<u8>> {
        let key = (path.to_string(), false);
        if let Ok(cache) = self.cache.lock() {
            if let Some(CacheEntry::Bytes(data)) = cache.get(&key) {
                log::debug!("Using cached copy of metadata: '{path}'");
                return Ok(data.clone());
            }
        }
        let data = self.fetch_with_retry(svc, path)?;
        if let Ok(mut cache) = self.cache.lock() {
            cache.insert(key, CacheEntry::Bytes(data.clone()));
        }
        Ok(data)
    }

    /// `_get_cache_data(path, decode=True)`.
    pub fn get_cache_string(
        &self,
        svc: &dyn MetadataService,
        path: &str,
    ) -> Result<Option<String>> {
        let key = (path.to_string(), true);
        if let Ok(cache) = self.cache.lock() {
            if let Some(CacheEntry::Text(text)) = cache.get(&key) {
                log::debug!("Using cached copy of metadata: '{path}'");
                return Ok(text.clone());
            }
        }
        let data = self.get_cache_bytes(svc, path)?;
        let text = encoding::get_as_string(Some(&data));
        if let Ok(mut cache) = self.cache.lock() {
            cache.insert(key, CacheEntry::Text(text.clone()));
        }
        Ok(text)
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn opt_string_value(value: &Option<String>) -> Value {
    match value {
        Some(s) => Value::String(s.clone()),
        None => Value::Null,
    }
}

/// Contract mirroring `BaseMetadataService` / `BaseHTTPMetadataService`.
pub trait MetadataService: Send + Sync {
    /// Shared state accessor.
    fn core(&self) -> &ServiceCore;

    /// HTTP settings; `None` for services that do not use HTTP.
    fn http_base(&self) -> Option<&HttpBase> {
        None
    }

    /// Default headers appended to every HTTP request (e.g. GCE/Oracle).
    fn http_default_headers(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Low-level data fetch (`_get_data`).  The default implementation performs
    /// an HTTP GET for services exposing an [`HttpBase`].
    fn get_raw_data(&self, path: &str) -> Result<Vec<u8>> {
        self.http_request(path, None, None, None)
            .map_err(|err| map_http_error(err, true))
    }

    fn http_request(
        &self,
        url: &str,
        data: Option<&[u8]>,
        headers: Option<&[(String, String)]>,
        method: Option<&str>,
    ) -> std::result::Result<Vec<u8>, HttpRequestError> {
        default_http_request(self, url, data, headers, method)
    }

    /// Resets the cache.  Concrete services override `load`; this default
    /// mirrors the base class returning a falsy value.
    fn load(&self) -> bool {
        self.core().reset_cache();
        false
    }

    fn get_name(&self) -> &str {
        self.core().name
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        Ok(None)
    }

    fn get_content(&self, _name: &str) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }

    fn get_decoded_user_data(&self) -> Result<Option<Vec<u8>>> {
        let Some(user_data) = self.get_user_data()? else {
            return Ok(None);
        };
        if user_data.len() >= 2 && user_data[..2] == GZIP_MAGIC_NUMBER {
            let mut decoder = GzDecoder::new(user_data.as_slice());
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|err| CloudbaseError::CloudbaseInit(format!("gzip error: {err}")))?;
            return Ok(Some(out));
        }
        Ok(Some(user_data))
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        Ok(None)
    }

    /// Returns a list of space-stripped public keys.
    fn get_public_keys(&self) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    fn get_user_pwd_encryption_key(&self) -> Result<Option<String>> {
        let keys = self.get_public_keys()?;
        Ok(keys.into_iter().next())
    }

    fn get_network_details(&self) -> Result<Option<Vec<NetworkDetails>>> {
        Ok(None)
    }

    fn get_network_details_v2(&self) -> Result<Option<NetworkDetailsV2>> {
        Ok(None)
    }

    fn get_admin_username(&self) -> Result<Option<String>> {
        Ok(None)
    }

    fn get_admin_password(&self) -> Result<Option<String>> {
        Ok(None)
    }

    fn can_post_password(&self) -> bool {
        false
    }

    fn is_password_set(&self) -> Result<bool> {
        Ok(false)
    }

    fn post_password(&self, _enc_password_b64: &[u8]) -> Result<bool> {
        Ok(false)
    }

    fn get_winrm_listeners_configuration(&self) -> Result<Option<Vec<WinrmListenerConfig>>> {
        Ok(None)
    }

    fn get_server_certs(&self) -> Result<Option<Vec<ServerCertificateInfo>>> {
        Ok(None)
    }

    fn get_vm_agent_package_provisioning_data(&self) -> Result<Option<VmAgentProvisioningData>> {
        Ok(None)
    }

    fn get_client_auth_certs(&self) -> Result<Option<Vec<String>>> {
        Ok(None)
    }

    fn cleanup(&self) {}

    fn can_update_password(&self) -> bool {
        false
    }

    fn is_password_changed(&self) -> Result<bool> {
        Ok(false)
    }

    fn provisioning_started(&self) -> Result<()> {
        Ok(())
    }

    fn provisioning_completed(&self) -> Result<()> {
        Ok(())
    }

    fn provisioning_failed(&self) -> Result<()> {
        Ok(())
    }

    fn can_post_rdp_cert_thumbprint(&self) -> bool {
        false
    }

    fn post_rdp_cert_thumbprint(&self, _thumbprint: &str) -> Result<()> {
        Ok(())
    }

    fn get_kms_host(&self) -> Result<Option<String>> {
        Ok(None)
    }

    fn get_use_avma_licensing(&self) -> Result<Option<bool>> {
        Ok(None)
    }

    fn get_enable_automatic_updates(&self) -> Result<Option<bool>> {
        Ok(None)
    }

    fn get_ephemeral_disk_data_loss_warning(&self) -> Result<Vec<u8>> {
        Err(CloudbaseError::NotExistingMetadata)
    }

    /// Datasource specific instance data (see `_get_datasource_instance_meta_data`).
    fn get_datasource_instance_meta_data(&self) -> Option<Value> {
        None
    }

    /// Returns instance data following the cloud-init instance-data layout.
    fn get_instance_data(&self) -> Result<Value> {
        let instance_id = self.get_instance_id()?;
        let hostname = self.get_host_name()?;
        let public_keys = self.get_public_keys()?;

        let mut v1_data = Map::new();
        v1_data.insert("instance-id".to_string(), opt_string_value(&instance_id));
        v1_data.insert("instance_id".to_string(), opt_string_value(&instance_id));
        v1_data.insert("local-hostname".to_string(), opt_string_value(&hostname));
        v1_data.insert("local_hostname".to_string(), opt_string_value(&hostname));

        let ds_meta_data = match self.get_datasource_instance_meta_data() {
            Some(value) if truthy(&value) => value,
            _ => {
                let mut fallback = v1_data.clone();
                fallback.insert("hostname".to_string(), opt_string_value(&hostname));
                Value::Object(fallback)
            }
        };

        v1_data.insert(
            "public_ssh_keys".to_string(),
            Value::Array(public_keys.iter().cloned().map(Value::String).collect()),
        );

        let mut ds = Map::new();
        ds.insert("_doc".to_string(), Value::String(EXPERIMENTAL_NOTICE.to_string()));
        ds.insert("meta_data".to_string(), ds_meta_data);

        let mut md = Map::new();
        md.insert("v1".to_string(), Value::Object(v1_data));
        md.insert("ds".to_string(), Value::Object(ds));
        md.insert("instance-id".to_string(), opt_string_value(&instance_id));
        md.insert("instance_id".to_string(), opt_string_value(&instance_id));
        md.insert("local-hostname".to_string(), opt_string_value(&hostname));
        md.insert("local_hostname".to_string(), opt_string_value(&hostname));
        md.insert(
            "public_ssh_keys".to_string(),
            Value::Array(public_keys.into_iter().map(Value::String).collect()),
        );

        Ok(Value::Object(md))
    }
}

/// Default `http_request` implementation (equivalent to
/// `BaseHTTPMetadataService._http_request`).
pub fn default_http_request<S: MetadataService + ?Sized>(
    service: &S,
    url: &str,
    data: Option<&[u8]>,
    headers: Option<&[(String, String)]>,
    method: Option<&str>,
) -> std::result::Result<Vec<u8>, HttpRequestError> {
    let Some(base) = service.http_base() else {
        return Err(HttpRequestError::other("service does not use HTTP"));
    };
    let passed = headers.map(|h| h.to_vec()).unwrap_or_default();
    let defaults = service.http_default_headers();
    let all_headers = merge_headers(&passed, &defaults);
    let effective_method = match method {
        Some(m) => m.to_string(),
        None => {
            if data.is_some() {
                "POST".to_string()
            } else {
                "GET".to_string()
            }
        }
    };
    execute_http(
        service.core(),
        base.base_url.as_deref(),
        &base.verify(),
        url,
        data,
        &all_headers,
        Some(&effective_method),
    )
}

/// `_verify_https_request` helper for services needing explicit verify values.
pub fn verify_for(base: &HttpBase) -> HttpsVerify {
    base.verify()
}

/// Empty metadata service implementation.
pub struct EmptyMetadataService {
    core: ServiceCore,
}

impl EmptyMetadataService {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        Self {
            core: ServiceCore::new("EmptyMetadataService", config, http, osutils, false),
        }
    }
}

impl MetadataService for EmptyMetadataService {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn load(&self) -> bool {
        true
    }

    fn get_raw_data(&self, _path: &str) -> Result<Vec<u8>> {
        Ok(Vec::new())
    }

    fn get_admin_username(&self) -> Result<Option<String>> {
        Err(CloudbaseError::NotExistingMetadata)
    }

    fn get_admin_password(&self) -> Result<Option<String>> {
        Err(CloudbaseError::NotExistingMetadata)
    }

    fn is_password_changed(&self) -> Result<bool> {
        Err(CloudbaseError::NotExistingMetadata)
    }
}
