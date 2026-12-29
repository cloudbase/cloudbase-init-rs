//! Mirrors `cloudbaseinit.plugins.windows.winrmcertificateauth`.

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::MetadataService;
use crate::plugins::common::base::{shared_get, Plugin, PluginContext, PluginResult, SharedData};
use crate::plugins::common::constants::{SHARED_DATA_PASSWORD, SHARED_DATA_USERNAME};
use crate::utils::windows::security::WindowsSecurityUtils;
use crate::utils::windows::winrmconfig::WinRMConfig;
use crate::utils::windows::x509::{CryptoAPICertManager, STORE_NAME_ROOT};

#[derive(Debug, Default, Clone, Copy)]
pub struct ConfigWinRMCertificateAuthPlugin;

impl ConfigWinRMCertificateAuthPlugin {
    pub fn new() -> Self {
        Self
    }

    /// Extract credentials from shared data / metadata, clearing the password
    /// from shared data afterwards for security.
    pub fn get_credentials(
        service: &dyn MetadataService,
        shared_data: &mut SharedData,
        config: &Config,
    ) -> Result<(String, String)> {
        let configured_user = config
            .get_str("DEFAULT", "username")
            .unwrap_or_default();
        let user_name = shared_get(shared_data, SHARED_DATA_USERNAME, Some(&configured_user))
            .filter(|u| !u.is_empty())
            .ok_or_else(|| {
                CloudbaseError::CloudbaseInit(
                    "Cannot execute plugin as the username has not been set in the plugins shared data, nor it was found in config file."
                        .to_string(),
                )
            })?;

        let mut password = shared_get(shared_data, SHARED_DATA_PASSWORD, None)
            .filter(|p| !p.is_empty());
        if password.is_none() {
            password = service
                .get_admin_password()?
                .filter(|p| !p.is_empty());
            if password.is_none() {
                return Err(CloudbaseError::CloudbaseInit(
                    "Cannot execute plugin as the password has not been set in the plugins shared data, nor it was retrieved from the metadata service."
                        .to_string(),
                ));
            }
        }
        // For security reasons unset the password in shared_data.
        shared_data.insert(SHARED_DATA_PASSWORD.to_string(), None);

        Ok((user_name, password.unwrap_or_default()))
    }

    fn configure(
        ctx: &PluginContext<'_>,
        _service: &dyn MetadataService,
        user_name: &str,
        password: &str,
        certs_data: &[String],
    ) -> Result<()> {
        let osutils = ctx.osutils;
        let security_utils = WindowsSecurityUtils;
        let disable_uac_remote_restrictions = osutils.check_os_version(6, 0, 0)?
            && !osutils.check_os_version(6, 2, 0)?
            && security_utils.get_uac_remote_restrictions();
        let result: Result<()> = (|| {
            if disable_uac_remote_restrictions {
                log::debug!("Disabling UAC remote restrictions");
                security_utils.set_uac_remote_restrictions(false)?;
            }
            let winrm_config = WinRMConfig::new()?;
            winrm_config.set_auth_config(None, Some(true))?;
            for cert_data in certs_data {
                let cert_manager = CryptoAPICertManager::new();
                let (cert_thumbprint, cert_upn) = cert_manager.import_cert(cert_data, STORE_NAME_ROOT)?;
                let Some(cert_upn) = cert_upn.filter(|u| !u.is_empty()) else {
                    log::error!(
                        "WinRM certificate authentication cannot be configured as the provided certificate lacks a subject alt name containing an UPN (OID 1.3.6.1.4.1.311.20.2.3)"
                    );
                    continue;
                };
                if winrm_config.get_cert_mapping(&cert_thumbprint, &cert_upn)?.is_some() {
                    winrm_config.delete_cert_mapping(&cert_thumbprint, &cert_upn)?;
                }
                log::info!(
                    "Creating WinRM certificate mapping for user {user_name} with UPN {cert_upn}"
                );
                winrm_config.create_cert_mapping(
                    &cert_thumbprint,
                    &cert_upn,
                    user_name,
                    password,
                )?;
            }
            Ok(())
        })();
        if disable_uac_remote_restrictions {
            log::debug!("Enabling UAC remote restrictions");
            security_utils.set_uac_remote_restrictions(true)?;
        }
        result
    }
}

impl Plugin for ConfigWinRMCertificateAuthPlugin {
    fn name(&self) -> &'static str {
        "ConfigWinRMCertificateAuthPlugin"
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        let (user_name, password) =
            Self::get_credentials(service, ctx.shared_data, ctx.config)?;
        let certs_data = service.get_client_auth_certs()?.unwrap_or_default();
        if certs_data.is_empty() {
            log::info!(
                "WinRM certificate authentication cannot be configured as a certificate has not been provided in the metadata"
            );
            return Ok(PluginResult::execution_done());
        }
        Self::configure(ctx, service, &user_name, &password, &certs_data)?;
        Ok(PluginResult::execution_done())
    }
}
