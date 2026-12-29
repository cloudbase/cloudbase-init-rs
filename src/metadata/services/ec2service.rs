//! Mirrors `cloudbaseinit.metadata.services.ec2service`.

use std::sync::Arc;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::{HttpBase, MetadataService, ServiceCore};
use crate::metadata::services::http::HttpClient;
use crate::osutils::base::OsUtils;
use crate::utils::network;

pub const METADATA_VERSION: &str = "2009-04-04";

pub struct EC2Service {
    core: ServiceCore,
    base: HttpBase,
}

impl EC2Service {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let base_url = config.get_str("ec2", "metadata_base_url");
        let insecure = config.get_bool("ec2", "https_allow_insecure");
        let ca_bundle = config.get_str("ec2", "https_ca_bundle");
        let core = ServiceCore::new("EC2Service", config, http, osutils, true);
        let base = HttpBase::new(base_url.as_deref(), insecure, ca_bundle.as_deref());
        Self { core, base }
    }
}

impl MetadataService for EC2Service {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn http_base(&self) -> Option<&HttpBase> {
        Some(&self.base)
    }

    fn load(&self) -> bool {
        self.core.reset_cache();
        if self.core.config.get_bool("ec2", "add_metadata_private_ip_route") {
            if let Some(url) = self.core.config.get_str("ec2", "metadata_base_url") {
                network::check_metadata_ip_route(&url, self.core.osutils.as_ref());
            }
        }
        match self.get_host_name() {
            Ok(_) => true,
            Err(err) => {
                log::error!("Failed to load EC2 metadata: {err}");
                log::debug!(
                    "Metadata not found at URL '{}'",
                    self.core
                        .config
                        .get_str("ec2", "metadata_base_url")
                        .unwrap_or_default()
                );
                false
            }
        }
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        self.core
            .get_cache_string(self, &format!("{METADATA_VERSION}/meta-data/local-hostname"))
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        self.core
            .get_cache_string(self, &format!("{METADATA_VERSION}/meta-data/instance-id"))
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        Ok(Some(
            self.core
                .get_cache_bytes(self, &format!("{METADATA_VERSION}/user-data"))?,
        ))
    }

    fn get_public_keys(&self) -> Result<Vec<String>> {
        let mut ssh_keys = Vec::new();
        let keys_info = self
            .core
            .get_cache_string(self, &format!("{METADATA_VERSION}/meta-data/public-keys"))?
            .unwrap_or_default();
        for key_info in keys_info.lines() {
            let Some((idx, _key_name)) = key_info.split_once('=') else {
                return Err(CloudbaseError::CloudbaseInit(format!(
                    "invalid public key info: {key_info}"
                )));
            };
            let path = format!("{METADATA_VERSION}/meta-data/public-keys/{idx}/openssh-key");
            let ssh_key = self.core.get_cache_string(self, &path)?.unwrap_or_default();
            ssh_keys.push(ssh_key.trim().to_string());
        }
        Ok(ssh_keys)
    }
}
