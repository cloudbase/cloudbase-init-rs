//! Mirrors `cloudbaseinit.plugins.windows.createuser`.

use crate::exception::Result;
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::plugins::common::createuser::{execute_create_user, CreateUserHooks};

#[derive(Debug, Default, Clone, Copy)]
pub struct CreateUserPlugin;

impl CreateUserPlugin {
    pub fn new() -> Self {
        Self
    }

    fn create_user_logon(user_name: &str, password: &str, ctx: &PluginContext<'_>) {
        let result: Result<()> = (|| {
            let token = ctx
                .osutils
                .create_user_logon_session(user_name, password, None, None)?;
            ctx.osutils.close_user_logon_session(token)?;
            Ok(())
        })();
        if let Err(err) = result {
            log::error!("Cannot create a user logon session for user: \"{user_name}\": {err}");
        }
    }
}

impl CreateUserHooks for CreateUserPlugin {
    fn create_user(
        &self,
        username: &str,
        password: &str,
        ctx: &PluginContext<'_>,
    ) -> Result<()> {
        ctx.osutils.create_user(username, password)
    }

    fn post_create_user(
        &self,
        user_name: &str,
        password: &str,
        ctx: &PluginContext<'_>,
    ) -> Result<()> {
        Self::create_user_logon(user_name, password, ctx);
        Ok(())
    }
}

impl Plugin for CreateUserPlugin {
    fn name(&self) -> &'static str {
        "CreateUserPlugin"
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        execute_create_user(ctx, self)
    }
}
