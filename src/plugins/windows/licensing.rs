//! Mirrors `cloudbaseinit.plugins.windows.licensing`.

use crate::constant;
use crate::exception::Result;
use crate::metadata::services::base::MetadataService;
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::utils::windows::licensing;

#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsLicensingPlugin;

impl WindowsLicensingPlugin {
    pub fn new() -> Self {
        Self
    }

    fn set_product_key(
        &self,
        ctx: &PluginContext<'_>,
        service: &dyn MetadataService,
        manager: &licensing::LicensingManager,
    ) -> Result<()> {
        let set_kms = ctx.config.get_bool("DEFAULT", "set_kms_product_key");
        let set_avma = ctx.config.get_bool("DEFAULT", "set_avma_product_key");
        if !set_kms && !set_avma {
            return Ok(());
        }
        let (description, license_family, is_current) = manager.get_kms_product()?;
        if is_current {
            log::info!(
                "Product \"{description}\" is already the current one, no need to set a product key"
            );
            return Ok(());
        }
        let use_avma = service
            .get_use_avma_licensing()?
            .unwrap_or(set_avma);
        log::debug!("Use AVMA: {use_avma}");

        let mut product_key: Option<String> = None;
        if use_avma {
            product_key =
                manager.get_volume_activation_product_key(&license_family, constant::VOL_ACT_AVMA)?;
            if product_key.is_none() {
                log::error!("AVMA product key not found for this OS");
            }
        }
        if product_key.is_none() && set_kms {
            product_key =
                manager.get_volume_activation_product_key(&license_family, constant::VOL_ACT_KMS)?;
            if product_key.is_none() {
                log::error!("KMS product key not found for this OS");
            }
        }
        if let Some(product_key) = product_key {
            log::info!("Setting product key: {product_key}");
            manager.set_product_key(&product_key)?;
        }
        Ok(())
    }

    fn set_kms_host(
        &self,
        ctx: &PluginContext<'_>,
        service: &dyn MetadataService,
        manager: &licensing::LicensingManager,
    ) -> Result<()> {
        let kms_host = service
            .get_kms_host()?
            .or_else(|| ctx.config.get_str("DEFAULT", "kms_host"))
            .filter(|h| !h.is_empty());
        if let Some(kms_host) = kms_host {
            log::info!("Setting KMS host: {kms_host}");
            let mut parts = kms_host.split(':');
            let host = parts.next().unwrap_or("");
            let port = parts.next();
            manager.set_kms_host(host, port)?;
        }
        Ok(())
    }

    fn activate_windows(&self, manager: &licensing::LicensingManager) -> Result<()> {
        log::info!("Activating Windows");
        let activation_result = manager.activate_windows()?;
        log::debug!("Activation result:\n{activation_result}");
        Ok(())
    }

    fn log_licensing_info(&self, manager: &licensing::LicensingManager) -> Result<()> {
        let license_info = manager.get_licensing_info()?;
        log::info!("Microsoft Windows license info:\n{license_info}");
        Ok(())
    }
}

impl Plugin for WindowsLicensingPlugin {
    fn name(&self) -> &'static str {
        "WindowsLicensingPlugin"
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        let osutils = ctx.osutils;
        if osutils.is_nano_server()? {
            log::info!("Licensing info and activation are not available on Nano Server");
            return Ok(PluginResult::execution_done());
        }
        let manager = licensing::get_licensing_manager()?;
        self.set_product_key(ctx, service, &manager)?;
        self.set_kms_host(ctx, service, &manager)?;
        if ctx.config.get_bool("DEFAULT", "activate_windows") {
            self.activate_windows(&manager)?;
        }
        if ctx.config.get_bool("DEFAULT", "log_licensing_info") {
            manager.refresh_status()?;
            self.log_licensing_info(&manager)?;
        }
        Ok(PluginResult::execution_done())
    }
}
