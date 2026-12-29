//! Mirrors `cloudbaseinit.plugins.common.createuser`.

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::{PluginContext, PluginResult};
use crate::plugins::common::constants::{SHARED_DATA_PASSWORD, SHARED_DATA_USERNAME};

/// Platform specific user creation hooks (implemented by the Windows plugin).
pub trait CreateUserHooks {
    fn create_user(
        &self,
        username: &str,
        password: &str,
        ctx: &PluginContext<'_>,
    ) -> Result<()>;

    fn post_create_user(
        &self,
        user_name: &str,
        password: &str,
        ctx: &PluginContext<'_>,
    ) -> Result<()>;
}

/// Generate the temporary random password used before SetUserPasswordPlugin.
pub fn get_password(ctx: &PluginContext<'_>) -> Result<String> {
    let length = ctx.config.get_int("DEFAULT", "user_password_length") as usize;
    ctx.osutils.generate_random_password(length)
}

/// Shared execution logic mirroring `BaseCreateUserPlugin.execute`.
pub fn execute_create_user(
    ctx: &mut PluginContext<'_>,
    hooks: &dyn CreateUserHooks,
) -> Result<PluginResult> {
    let service = ctx.require_service()?;
    let configured_user = ctx
        .config
        .get_str("DEFAULT", "username")
        .unwrap_or_else(|| "Admin".to_string());
    let user_name = service
        .get_admin_username()?
        .filter(|u| !u.is_empty())
        .unwrap_or(configured_user);
    ctx.shared_data
        .insert(SHARED_DATA_USERNAME.to_string(), Some(user_name.clone()));

    let password = get_password(ctx)?;

    if ctx.config.get_bool("DEFAULT", "rename_admin_user") {
        let admin_user_name = ctx
            .osutils
            .enum_users()?
            .into_iter()
            .find(|u| ctx.osutils.is_builtin_admin(u).unwrap_or(false))
            .ok_or_else(|| {
                CloudbaseError::CloudbaseInit("No builtin admin user found".to_string())
            })?;
        if admin_user_name.to_lowercase() != user_name.to_lowercase() {
            log::info!(
                "Renaming builtin admin user \"{admin_user_name}\" to {user_name} and setting password"
            );
            ctx.osutils.rename_user(&admin_user_name, &user_name)?;
            ctx.osutils.set_user_password(&user_name, &password, false)?;
        } else {
            log::info!(
                "\"{user_name}\" is already the name of the builtin admin user, skipping renaming"
            );
        }
    } else if ctx.osutils.user_exists(&user_name)? {
        log::info!("Setting password for existing user \"{user_name}\"");
        ctx.osutils.set_user_password(&user_name, &password, false)?;
    } else {
        log::info!("Creating user \"{user_name}\" and setting password");
        hooks.create_user(&user_name, &password, ctx)?;
        ctx.shared_data
            .insert(SHARED_DATA_PASSWORD.to_string(), Some(password.clone()));
    }

    hooks.post_create_user(&user_name, &password, ctx)?;

    for group_name in ctx.config.get_list_or_empty("DEFAULT", "groups") {
        if let Err(err) = ctx
            .osutils
            .add_user_to_local_group(&user_name, &group_name)
        {
            log::error!("Cannot add user to group \"{group_name}\": {err}");
        }
    }

    Ok(PluginResult::execution_done())
}
