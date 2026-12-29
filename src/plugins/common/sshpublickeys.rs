//! Mirrors `cloudbaseinit.plugins.common.sshpublickeys`.

use std::io::Write;
use std::path::Path;

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};

#[derive(Debug, Default, Clone, Copy)]
pub struct SetUserSSHPublicKeysPlugin;

impl SetUserSSHPublicKeysPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for SetUserSSHPublicKeysPlugin {
    fn name(&self) -> &'static str {
        "SetUserSSHPublicKeysPlugin"
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        let public_keys = service.get_public_keys()?;
        if public_keys.is_empty() {
            log::debug!("Public keys not found in metadata");
            return Ok(PluginResult::execution_done());
        }

        let username = service
            .get_admin_username()?
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| {
                ctx.config
                    .get_str("DEFAULT", "username")
                    .unwrap_or_default()
            });

        let user_home = ctx
            .osutils
            .get_user_home(&username)?
            .ok_or_else(|| CloudbaseError::CloudbaseInit("User profile not found!".to_string()))?;
        log::debug!("User home: {user_home}");

        let user_ssh_dir = Path::new(&user_home).join(".ssh");
        if !user_ssh_dir.exists() {
            std::fs::create_dir_all(&user_ssh_dir)?;
        }
        let authorized_keys_path = user_ssh_dir.join("authorized_keys");
        log::info!("Writing SSH public keys in: {}", authorized_keys_path.display());
        let mut file = std::fs::File::create(&authorized_keys_path)?;
        for public_key in public_keys {
            writeln!(file, "{public_key}")?;
        }
        Ok(PluginResult::execution_done())
    }
}
