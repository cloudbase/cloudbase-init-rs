//! Mirrors `cloudbaseinit.metadata.factory`.

use std::sync::Arc;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::azureservice::AzureService;
use crate::metadata::services::base::{EmptyMetadataService, MetadataService};
use crate::metadata::services::cloudstack::CloudStack;
use crate::metadata::services::configdrive::ConfigDriveService;
use crate::metadata::services::ec2service::EC2Service;
use crate::metadata::services::gceservice::GCEService;
use crate::metadata::services::http::HttpClient;
use crate::metadata::services::httpservice::HttpService;
use crate::metadata::services::maasservice::MaaSHttpService;
use crate::metadata::services::nocloudservice::NoCloudConfigDriveService;
use crate::metadata::services::opennebulaservice::OpenNebulaService;
use crate::metadata::services::oraclecloudservice::OracleCloudService;
use crate::metadata::services::ovfservice::OvfService;
use crate::metadata::services::packet::PacketService;
use crate::metadata::services::vmwareguestinfoservice::VMwareGuestInfoService;
use crate::osutils::base::OsUtils;

/// Instantiate a metadata service from its Python class path.
pub fn create_service(
    class_path: &str,
    config: Arc<Config>,
    http: Arc<dyn HttpClient>,
    osutils: Arc<dyn OsUtils>,
) -> Result<Box<dyn MetadataService>> {
    match class_path {
        "cloudbaseinit.metadata.services.httpservice.HttpService" => Ok(Box::new(HttpService::new(
            config, http, osutils,
        ))),
        "cloudbaseinit.metadata.services.configdrive.ConfigDriveService" => Ok(Box::new(
            ConfigDriveService::new(config, http, osutils),
        )),
        "cloudbaseinit.metadata.services.ec2service.EC2Service" => {
            Ok(Box::new(EC2Service::new(config, http, osutils)))
        }
        "cloudbaseinit.metadata.services.maasservice.MaaSHttpService" => Ok(Box::new(
            MaaSHttpService::new(config, http, osutils),
        )),
        "cloudbaseinit.metadata.services.cloudstack.CloudStack" => {
            Ok(Box::new(CloudStack::new(config, http, osutils)))
        }
        "cloudbaseinit.metadata.services.opennebulaservice.OpenNebulaService" => Ok(Box::new(
            OpenNebulaService::new(config, http, osutils),
        )),
        "cloudbaseinit.metadata.services.azureservice.AzureService" => Ok(Box::new(
            AzureService::new(config, http, osutils),
        )),
        "cloudbaseinit.metadata.services.gceservice.GCEService" => {
            Ok(Box::new(GCEService::new(config, http, osutils)))
        }
        "cloudbaseinit.metadata.services.oraclecloudservice.OracleCloudService" => Ok(Box::new(
            OracleCloudService::new(config, http, osutils),
        )),
        "cloudbaseinit.metadata.services.packet.PacketService" => {
            Ok(Box::new(PacketService::new(config, http, osutils)))
        }
        "cloudbaseinit.metadata.services.ovfservice.OvfService" => {
            Ok(Box::new(OvfService::new(config, http, osutils)))
        }
        "cloudbaseinit.metadata.services.vmwareguestinfoservice.VMwareGuestInfoService" => {
            Ok(Box::new(VMwareGuestInfoService::new(config, http, osutils)))
        }
        "cloudbaseinit.metadata.services.nocloudservice.NoCloudConfigDriveService" => Ok(
            Box::new(NoCloudConfigDriveService::new(config, http, osutils)),
        ),
        "cloudbaseinit.metadata.services.base.EmptyMetadataService" => Ok(Box::new(
            EmptyMetadataService::new(config, http, osutils),
        )),
        other => Err(CloudbaseError::CloudbaseInit(format!(
            "Could not load metadata service class '{other}'"
        ))),
    }
}

/// Return the first metadata service that loads successfully.
pub fn get_metadata_service(
    config: Arc<Config>,
    http: Arc<dyn HttpClient>,
    osutils: Arc<dyn OsUtils>,
) -> Result<Box<dyn MetadataService>> {
    let class_paths = config.get_list_or_empty("DEFAULT", "metadata_services");
    for class_path in class_paths {
        let service = create_service(&class_path, config.clone(), http.clone(), osutils.clone())?;
        if service.load() {
            return Ok(service);
        }
    }
    Err(CloudbaseError::MetadataNotFound(
        "No available service found".to_string(),
    ))
}

/// Class paths understood by [`create_service`].
pub fn known_service_classes() -> &'static [&'static str] {
    &[
        "cloudbaseinit.metadata.services.httpservice.HttpService",
        "cloudbaseinit.metadata.services.configdrive.ConfigDriveService",
        "cloudbaseinit.metadata.services.ec2service.EC2Service",
        "cloudbaseinit.metadata.services.maasservice.MaaSHttpService",
        "cloudbaseinit.metadata.services.cloudstack.CloudStack",
        "cloudbaseinit.metadata.services.opennebulaservice.OpenNebulaService",
        "cloudbaseinit.metadata.services.azureservice.AzureService",
        "cloudbaseinit.metadata.services.gceservice.GCEService",
        "cloudbaseinit.metadata.services.oraclecloudservice.OracleCloudService",
        "cloudbaseinit.metadata.services.packet.PacketService",
        "cloudbaseinit.metadata.services.ovfservice.OvfService",
        "cloudbaseinit.metadata.services.vmwareguestinfoservice.VMwareGuestInfoService",
        "cloudbaseinit.metadata.services.nocloudservice.NoCloudConfigDriveService",
        "cloudbaseinit.metadata.services.base.EmptyMetadataService",
    ]
}
