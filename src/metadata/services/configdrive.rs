//! Mirrors `cloudbaseinit.metadata.services.configdrive`.

use std::sync::Arc;

use crate::conf::Config;
use crate::exception::Result;
use crate::metadata::services::base::{MetadataService, ServiceCore};
use crate::metadata::services::baseconfigdrive::ConfigDriveBase;
use crate::metadata::services::baseopenstackservice as baseos;
use crate::metadata::services::http::HttpClient;
use crate::metadata::services::osconfigdrive::base::ConfigDriveManager;
use crate::models::network::{NetworkDetails, NetworkDetailsV2};
use crate::osutils::base::OsUtils;

pub struct ConfigDriveService {
    core: ServiceCore,
    drive: ConfigDriveBase,
}

impl ConfigDriveService {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let core = ServiceCore::new("ConfigDriveService", config, http, osutils, false);
        let drive = ConfigDriveBase::new("config-2", "openstack\\latest\\meta_data.json", "user-data");
        Self { core, drive }
    }

    pub fn with_manager(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
        manager: Box<dyn ConfigDriveManager>,
    ) -> Self {
        let core = ServiceCore::new("ConfigDriveService", config, http, osutils, false);
        let drive = ConfigDriveBase::with_manager(
            "config-2",
            "openstack\\latest\\meta_data.json",
            "user-data",
            manager,
        );
        Self { core, drive }
    }

    pub fn drive(&self) -> &ConfigDriveBase {
        &self.drive
    }
}

impl MetadataService for ConfigDriveService {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn load(&self) -> bool {
        self.drive.load(self)
    }

    fn get_raw_data(&self, path: &str) -> Result<Vec<u8>> {
        self.drive.get_data(path)
    }

    fn cleanup(&self) {
        self.drive.cleanup();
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
}
