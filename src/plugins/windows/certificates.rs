//! Mirrors `cloudbaseinit.plugins.windows.certificates`.

use crate::constant;
use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::utils::windows::x509::CryptoAPICertManager;

#[derive(Debug, Default, Clone, Copy)]
pub struct ServerCertificatesPlugin;

impl ServerCertificatesPlugin {
    pub fn new() -> Self {
        Self
    }

    pub fn use_machine_keyset(store_location: &str) -> Result<bool> {
        if store_location == constant::CERT_LOCATION_LOCAL_MACHINE {
            Ok(true)
        } else if store_location == constant::CERT_LOCATION_CURRENT_USER {
            Ok(false)
        } else {
            Err(CloudbaseError::ItemNotFound(format!(
                "Unsupported certificate store location: {store_location}"
            )))
        }
    }
}

impl Plugin for ServerCertificatesPlugin {
    fn name(&self) -> &'static str {
        "ServerCertificatesPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((5, 2)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        let certs_info = service.get_server_certs()?;
        let Some(certs_info) = certs_info else {
            log::info!("The metadata service does not provide server certificates");
            return Ok(PluginResult::execution_done());
        };
        let cert_mgr = CryptoAPICertManager::new();
        for cert_info in certs_info {
            let store_location = cert_info.store_location;
            let store_name = cert_info.store_name;
            let pfx_data = cert_info.pfx_data;
            let machine_keyset = Self::use_machine_keyset(&store_location)?;
            let pfx_password = None;
            log::info!(
                "Importing PFX certificate {} in store {}, {}",
                cert_info.name,
                store_location,
                store_name
            );
            cert_mgr.import_pfx_certificate(
                &pfx_data,
                pfx_password,
                machine_keyset,
                &store_name,
            )?;
        }
        Ok(PluginResult::execution_done())
    }
}
