//! Mirrors `cloudbaseinit.plugins.common.setuserpassword`.

use crate::conf::Config;
use crate::constant;
use crate::exception::Result;
use crate::metadata::services::base::MetadataService;
use crate::osutils::base::OsUtils;
use crate::plugins::common::base::{
    shared_get, Plugin, PluginContext, PluginResult, SharedData,
    PLUGIN_EXECUTE_ON_NEXT_BOOT, PLUGIN_EXECUTION_DONE,
};
use crate::plugins::common::constants::{SHARED_DATA_PASSWORD, SHARED_DATA_USERNAME};
use crate::utils::crypt::CryptManager;

#[derive(Debug, Default, Clone, Copy)]
pub struct SetUserPasswordPlugin;

impl SetUserPasswordPlugin {
    pub fn new() -> Self {
        Self
    }

    pub fn encrypt_password(ssh_pub_key: &str, password: &str) -> Result<Vec<u8>> {
        let cm = CryptManager::new();
        cm.public_encrypt(ssh_pub_key, password)
    }

    fn get_password(
        &self,
        service: &dyn MetadataService,
        shared_data: &SharedData,
        config: &Config,
    ) -> Result<(Option<String>, bool)> {
        let mut injected = false;
        let mut password = if config.get_bool("DEFAULT", "inject_user_password") {
            service.get_admin_password()?
        } else {
            None
        };
        if password.as_deref().map(|p| !p.is_empty()).unwrap_or(false) {
            injected = true;
            log::warn!(
                "Using admin_pass metadata user password. Consider changing it as soon as possible"
            );
        } else {
            password = shared_get(shared_data, SHARED_DATA_PASSWORD, None);
        }
        Ok((password, injected))
    }

    fn set_metadata_password(
        &self,
        password: &str,
        service: &dyn MetadataService,
    ) -> Result<bool> {
        if service.is_password_set()? {
            log::debug!(
                "User's password already set in the instance metadata and it cannot be updated in the instance metadata"
            );
            return Ok(true);
        }
        let user_pwd_encryption_key = service.get_user_pwd_encryption_key()?;
        if let Some(key) = user_pwd_encryption_key.filter(|k| !k.is_empty()) {
            let enc_password_b64 = Self::encrypt_password(&key, password)?;
            service.post_password(&enc_password_b64)
        } else {
            log::info!("No SSH public key available for password encryption");
            Ok(true)
        }
    }

    fn change_logon_behaviour(
        config: &Config,
        osutils: &dyn OsUtils,
        username: &str,
        password_injected: bool,
    ) -> Result<()> {
        let behaviour = config
            .get_str("DEFAULT", "first_logon_behaviour")
            .unwrap_or_else(|| constant::CLEAR_TEXT_INJECTED_ONLY.to_string());
        if behaviour == constant::NEVER_CHANGE {
            return Ok(());
        }
        let clear_text = behaviour == constant::CLEAR_TEXT_INJECTED_ONLY;
        let always = behaviour == constant::ALWAYS_CHANGE;
        if always || (clear_text && password_injected) {
            osutils.change_password_next_logon(username)?;
        }
        Ok(())
    }

    fn set_password(
        &self,
        service: &dyn MetadataService,
        osutils: &dyn OsUtils,
        user_name: &str,
        config: &Config,
        shared_data: &SharedData,
    ) -> Result<Option<String>> {
        if service.can_update_password() && !service.is_password_changed()? {
            log::info!("Updating password is not required.");
            return Ok(None);
        }
        let (password, injected) = self.get_password(service, shared_data, config)?;
        let password = match password.filter(|p| !p.is_empty()) {
            Some(password) => password,
            None => {
                log::debug!("Generating a random user password");
                let length = config.get_int("DEFAULT", "user_password_length") as usize;
                osutils.generate_random_password(length)?
            }
        };
        osutils.set_user_password(user_name, &password, false)?;
        Self::change_logon_behaviour(config, osutils, user_name, injected)?;
        Ok(Some(password))
    }
}

impl Plugin for SetUserPasswordPlugin {
    fn name(&self) -> &'static str {
        "SetUserPasswordPlugin"
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        let configured_username = ctx
            .config
            .get_str("DEFAULT", "username")
            .unwrap_or_else(|| "Admin".to_string());
        let user_name = shared_get(
            ctx.shared_data,
            SHARED_DATA_USERNAME,
            Some(&configured_username),
        )
        .unwrap_or_default();

        let osutils = ctx.osutils;
        let config = ctx.config;
        if osutils.user_exists(&user_name)? {
            let password = self.set_password(service, osutils, &user_name, config, ctx.shared_data)?;
            if let Some(password) = password {
                log::info!("Password succesfully updated for user {user_name}");
                ctx.shared_data
                    .insert(SHARED_DATA_PASSWORD.to_string(), Some(password.clone()));
                if !service.can_post_password() {
                    log::info!(
                        "Cannot set the password in the metadata as it is not supported by this service"
                    );
                } else {
                    self.set_metadata_password(&password, service)?;
                }
            }
        }

        if service.can_update_password() {
            Ok(PluginResult::new(PLUGIN_EXECUTE_ON_NEXT_BOOT, false))
        } else {
            Ok(PluginResult::new(PLUGIN_EXECUTION_DONE, false))
        }
    }
}
