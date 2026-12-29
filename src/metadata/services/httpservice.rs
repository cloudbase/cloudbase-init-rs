//! Mirrors `cloudbaseinit.metadata.services.httpservice`.

use std::sync::Arc;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::{
    HttpBase, MetadataService, ServiceCore, WinrmListenerConfig,
};
use crate::metadata::services::baseopenstackservice as baseos;
use crate::metadata::services::http::{map_http_error, HttpClient};
use crate::models::network::{NetworkDetails, NetworkDetailsV2};
use crate::osutils::base::OsUtils;
use crate::utils::network;

pub const POST_PASSWORD_MD_VER: &str = "2013-04-04";

pub struct HttpService {
    core: ServiceCore,
    base: HttpBase,
}

impl HttpService {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let base_url = config.get_str("openstack", "metadata_base_url");
        let insecure = config.get_bool("openstack", "https_allow_insecure");
        let ca_bundle = config.get_str("openstack", "https_ca_bundle");
        let core = ServiceCore::new("HttpService", config, http, osutils, true);
        let base = HttpBase::new(base_url.as_deref(), insecure, ca_bundle.as_deref());
        Self { core, base }
    }

    pub fn post_data(&self, path: &str, data: &[u8]) -> Result<bool> {
        self.http_request(path, Some(data), None, None)
            .map_err(|err| map_http_error(err, false))?;
        Ok(true)
    }

    pub fn get_password_path(&self) -> String {
        format!("openstack/{POST_PASSWORD_MD_VER}/password")
    }
}

impl MetadataService for HttpService {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn http_base(&self) -> Option<&HttpBase> {
        Some(&self.base)
    }

    fn load(&self) -> bool {
        self.core.reset_cache();
        if self.core.config.get_bool("openstack", "add_metadata_private_ip_route") {
            if let Some(url) = self.core.config.get_str("openstack", "metadata_base_url") {
                network::check_metadata_ip_route(&url, self.core.osutils.as_ref());
            }
        }
        match baseos::get_meta_data(self, "latest") {
            Ok(_) => true,
            Err(err) => {
                log::debug!(
                    "Metadata not found at URL '{}': {err}",
                    self.core
                        .config
                        .get_str("openstack", "metadata_base_url")
                        .unwrap_or_default()
                );
                false
            }
        }
    }

    fn get_content(&self, name: &str) -> Result<Option<Vec<u8>>> {
        Ok(Some(baseos::get_content(self, name)?))
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        Ok(Some(baseos::get_user_data(self)?))
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        baseos::get_instance_id(self)
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        baseos::get_host_name(self)
    }

    fn get_public_keys(&self) -> Result<Vec<String>> {
        baseos::get_public_keys(self)
    }

    fn get_network_details(&self) -> Result<Option<Vec<NetworkDetails>>> {
        baseos::get_network_details(self)
    }

    fn get_network_details_v2(&self) -> Result<Option<NetworkDetailsV2>> {
        baseos::get_network_details_v2(self)
    }

    fn get_admin_username(&self) -> Result<Option<String>> {
        baseos::get_admin_username(self)
    }

    fn get_admin_password(&self) -> Result<Option<String>> {
        baseos::get_admin_password(self)
    }

    fn get_client_auth_certs(&self) -> Result<Option<Vec<String>>> {
        baseos::get_client_auth_certs(self)
    }

    fn get_kms_host(&self) -> Result<Option<String>> {
        baseos::get_kms_host(self)
    }

    fn can_post_password(&self) -> bool {
        match baseos::get_meta_data(self, POST_PASSWORD_MD_VER) {
            Ok(_) => true,
            Err(CloudbaseError::NotExistingMetadata) => false,
            Err(err) => {
                log::warn!("Failed to check password posting support: {err}");
                false
            }
        }
    }

    fn is_password_set(&self) -> Result<bool> {
        let path = self.get_password_path();
        let data = self.core.get_cache_bytes(self, &path)?;
        Ok(!data.is_empty())
    }

    fn post_password(&self, enc_password_b64: &[u8]) -> Result<bool> {
        let path = self.get_password_path();
        self.core.exec_with_retry(|| {
            match self.http_request(&path, Some(enc_password_b64), None, None) {
                Ok(_) => Ok(true),
                // Password already set.
                Err(err) if err.status == Some(409) => Ok(false),
                Err(err) => Err(map_http_error(err, false)),
            }
        })
    }

    fn get_winrm_listeners_configuration(&self) -> Result<Option<Vec<WinrmListenerConfig>>> {
        Ok(None)
    }
}
