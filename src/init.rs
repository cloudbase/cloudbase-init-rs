//! Mirrors `cloudbaseinit.init`.

use std::path::Path;
use std::sync::Arc;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::factory as metadata_factory;
use crate::metadata::services::base::MetadataService;
use crate::metadata::services::http::HttpClient;
use crate::osutils::base::{OsUtils, LOGON32_LOGON_BATCH};
use crate::plugins::common::base::{
    Plugin, PluginContext, PluginResult, SharedData, PLUGIN_EXECUTION_DONE,
    PLUGIN_STAGE_MAIN, PLUGIN_STAGE_PRE_METADATA_DISCOVERY, PLUGIN_STAGE_PRE_NETWORKING,
};
use crate::plugins::factory as plugins_factory;
use crate::version;

pub const PLUGINS_CONFIG_SECTION: &str = "Plugins";

pub struct InitManager {
    pub config: Arc<Config>,
    pub osutils: Arc<dyn OsUtils>,
    pub http: Arc<dyn HttpClient>,
}

impl InitManager {
    pub fn new(config: Arc<Config>, osutils: Arc<dyn OsUtils>, http: Arc<dyn HttpClient>) -> Self {
        Self {
            config,
            osutils,
            http,
        }
    }

    /// Return the configuration section used to persist plugin status.
    pub fn get_plugins_section(instance_id: Option<&str>) -> String {
        match instance_id {
            None => PLUGINS_CONFIG_SECTION.to_string(),
            Some(id) if id.is_empty() => PLUGINS_CONFIG_SECTION.to_string(),
            Some(id) => format!("{id}/{PLUGINS_CONFIG_SECTION}"),
        }
    }

    pub fn get_plugin_status(
        &self,
        osutils: &dyn OsUtils,
        instance_id: Option<&str>,
        plugin_name: &str,
    ) -> Result<Option<i32>> {
        let section = Self::get_plugins_section(instance_id);
        let value = osutils.get_config_value(plugin_name, Some(&section))?;
        Ok(value.and_then(|v| v.trim().parse::<i32>().ok()))
    }

    pub fn set_plugin_status(
        &self,
        osutils: &dyn OsUtils,
        instance_id: Option<&str>,
        plugin_name: &str,
        status: i32,
    ) -> Result<()> {
        let section = Self::get_plugins_section(instance_id);
        osutils.set_config_value(plugin_name, &status.to_string(), Some(&section))
    }

    /// Execute one plugin, honouring persisted status when an instance id is
    /// known.  Returns `(success, reboot_required)`.
    pub fn exec_plugin(
        &self,
        osutils: &dyn OsUtils,
        service: Option<&dyn MetadataService>,
        plugin: &dyn Plugin,
        instance_id: Option<&str>,
        shared_data: &mut SharedData,
    ) -> (bool, bool) {
        let plugin_name = plugin.name();

        let mut success = true;
        let mut reboot_required = false;
        let mut status: Option<i32> = None;
        if instance_id.is_some() {
            match self.get_plugin_status(osutils, instance_id, plugin_name) {
                Ok(value) => status = value,
                Err(err) => {
                    log::error!(
                        "plugin '{plugin_name}' failed with error '{err}'"
                    );
                    return (false, false);
                }
            }
        }
        if status == Some(PLUGIN_EXECUTION_DONE) {
            log::debug!("Plugin '{plugin_name}' execution already done, skipping");
        } else {
            log::info!("Executing plugin '{plugin_name}'");
            let mut ctx = PluginContext {
                config: &self.config,
                osutils,
                service,
                shared_data,
            };
            match plugin.execute(&mut ctx) {
                Ok(result) => {
                    status = Some(result.status);
                    reboot_required = result.reboot_required;
                    if instance_id.is_some() {
                        if let Err(err) = self.set_plugin_status(
                            osutils,
                            instance_id,
                            plugin_name,
                            status.unwrap_or(PLUGIN_EXECUTION_DONE),
                        ) {
                            log::error!(
                                "plugin '{plugin_name}' failed with error '{err}'"
                            );
                            success = false;
                        }
                    }
                }
                Err(ex) => {
                    log::error!("plugin '{plugin_name}' failed with error '{ex}'");
                    log::debug!("{ex}");
                    success = false;
                }
            }
        }
        (success, reboot_required)
    }

    /// Check whether a plugin supports the current platform / OS version.
    pub fn check_plugin_os_requirements(osutils: &dyn OsUtils, plugin: &dyn Plugin) -> bool {
        let mut supported = false;
        let plugin_name = plugin.name();
        let (required_platform, min_os_version) = plugin.get_os_requirements();
        if let Some(platform) = required_platform {
            if osutils.platform() != platform {
                log::debug!("Skipping plugin: '{plugin_name}'. Platform not supported");
                return false;
            }
        }
        match min_os_version {
            None => supported = true,
            Some((os_major, os_minor)) => {
                if osutils.check_os_version(os_major, os_minor, 0).unwrap_or(false) {
                    supported = true;
                } else {
                    log::debug!("Skipping plugin: '{plugin_name}'. OS version not supported");
                }
            }
        }
        supported
    }

    pub fn check_latest_version(&self) {
        if self.config.get_bool("DEFAULT", "check_latest_version") {
            version::check_latest_version(|new_version| {
                log::info!("Found new version of cloudbase-init {new_version}");
            });
        }
    }

    /// Execute all plugins of a stage.  Returns `(stage_success, reboot_required)`.
    pub fn handle_plugins_stage(
        &self,
        osutils: &dyn OsUtils,
        service: Option<&dyn MetadataService>,
        instance_id: Option<&str>,
        stage: &str,
    ) -> (bool, bool) {
        let mut plugins_shared_data: SharedData = SharedData::new();
        let mut reboot_required = false;
        let mut stage_success = true;
        let plugins = plugins_factory::load_plugins(&self.config, Some(stage));

        log::info!("Executing plugins for stage {stage:?}:");

        for plugin in &plugins {
            if Self::check_plugin_os_requirements(osutils, plugin.as_ref()) {
                let (success, plugin_reboot) = self.exec_plugin(
                    osutils,
                    service,
                    plugin.as_ref(),
                    instance_id,
                    &mut plugins_shared_data,
                );
                reboot_required = plugin_reboot;
                if !success {
                    stage_success = false;
                }
                if reboot_required && self.config.get_bool("DEFAULT", "allow_reboot") {
                    break;
                }
            }
        }

        (stage_success, reboot_required)
    }

    /// Avoid pass the hash attacks from cloned instances.
    ///
    /// Returns `Some(exit_code)` when the process should be re-executed under
    /// the service account (the caller exits with this code).
    pub fn reset_service_password_and_respawn(
        osutils: &dyn OsUtils,
        args: &[String],
    ) -> Result<Option<i32>> {
        let Some((service_domain, service_user, service_password)) =
            osutils.reset_service_password()?
        else {
            return Ok(None);
        };

        let (_, current_user) = osutils.get_current_user()?;
        if current_user != service_user {
            log::debug!(
                "No need to respawn process. Current user: {current_user}. Service user: {service_user}"
            );
            return Ok(None);
        }

        crate::utils::log::release_logging_handlers("cloudbaseinit");

        let mut arguments: Vec<String> = args.to_vec();
        arguments.push("--noreset_service_password".to_string());
        if arguments.is_empty() {
            arguments.push(
                std::env::current_exe()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default(),
            );
        }
        if Path::new(&arguments[0])
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.ends_with(".py"))
            .unwrap_or(false)
        {
            arguments.insert(
                0,
                std::env::current_exe()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default(),
            );
        }

        log::info!("Respawning current process with updated credentials.");
        let token = osutils.create_user_logon_session(
            &service_user,
            &service_password,
            Some(&service_domain),
            Some(LOGON32_LOGON_BATCH),
        )?;
        let exit_code = osutils.execute_process_as_user(token, &arguments)?;
        log::info!("Process execution ended with exit code: {exit_code}");
        Ok(Some(exit_code))
    }

    /// Run the full provisioning sequence.
    pub fn configure_host(&self) -> Result<()> {
        let osutils = self.osutils.clone();
        let config = self.config.clone();

        if config.get_bool("DEFAULT", "reset_service_password") && osutils.platform() == "win32" {
            let args: Vec<String> = std::env::args().collect();
            if let Some(exit_code) = Self::reset_service_password_and_respawn(osutils.as_ref(), &args)? {
                std::process::exit(exit_code);
            }
        }

        log::info!("Cloudbase-Init version: {}", version::get_version());
        osutils.wait_for_boot_completion()?;

        let mut service: Option<Box<dyn MetadataService>> = None;
        let mut stage_success;
        let mut reboot_required;

        let (s, r) = self.handle_plugins_stage(
            osutils.as_ref(),
            None,
            None,
            PLUGIN_STAGE_PRE_NETWORKING,
        );
        stage_success = s;
        reboot_required = r;

        self.check_latest_version();

        if !(reboot_required && config.get_bool("DEFAULT", "allow_reboot")) {
            let (s, r) = self.handle_plugins_stage(
                osutils.as_ref(),
                None,
                None,
                PLUGIN_STAGE_PRE_METADATA_DISCOVERY,
            );
            stage_success = s;
            reboot_required = r;
        }

        if !(reboot_required && config.get_bool("DEFAULT", "allow_reboot")) {
            match metadata_factory::get_metadata_service(
                config.clone(),
                self.http.clone(),
                osutils.clone(),
            ) {
                Ok(found) => service = Some(found),
                Err(CloudbaseError::MetadataNotFound(_)) => {
                    log::error!("No metadata service found");
                }
                Err(err) => return Err(err),
            }
        }

        if let Some(svc) = &service {
            log::info!("Metadata service loaded: '{}'", svc.get_name());
            if config.get_bool("DEFAULT", "metadata_report_provisioning_started") {
                log::info!("Reporting provisioning started");
                svc.provisioning_started()?;
            }
            let instance_id = svc.get_instance_id()?;
            log::debug!(
                "Instance id: {}",
                instance_id.as_deref().unwrap_or("None")
            );

            let (s, r) = self.handle_plugins_stage(
                osutils.as_ref(),
                Some(svc.as_ref()),
                instance_id.as_deref(),
                PLUGIN_STAGE_MAIN,
            );
            stage_success = s;
            reboot_required = r;
            svc.cleanup();

            if config.get_bool("DEFAULT", "metadata_report_provisioning_completed")
                && !stage_success
            {
                log::info!("Reporting provisioning failed");
                if let Err(ex) = svc.provisioning_failed() {
                    log::error!("{ex}");
                }
            }
        }

        if reboot_required && config.get_bool("DEFAULT", "allow_reboot") {
            log::info!("Rebooting");
            if let Err(ex) = osutils.reboot() {
                log::error!("reboot failed with error '{ex}'");
            }
        } else {
            log::info!("Plugins execution done");
            if let Some(svc) = &service {
                if config.get_bool("DEFAULT", "metadata_report_provisioning_completed")
                    && stage_success
                {
                    log::info!("Reporting provisioning completed");
                    if let Err(ex) = svc.provisioning_completed() {
                        log::error!("{ex}");
                    }
                }
            }
            if config.get_bool("DEFAULT", "stop_service_on_exit") {
                log::info!("Stopping Cloudbase-Init service");
                osutils.terminate()?;
            }
        }
        Ok(())
    }
}

/// Helper used in tests to build a successful plugin result.
pub fn plugin_done() -> PluginResult {
    PluginResult::execution_done()
}
