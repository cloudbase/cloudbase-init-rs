//! Mirrors `cloudbaseinit.plugins.common.userdata`.

use std::path::Path;

use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::MetadataService;
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};
use crate::plugins::common::execcmd::get_plugin_return_value;
use crate::plugins::common::mime::MimePart;
use crate::plugins::common::userdataplugins::{
    base::UserDataPlugin as UserDataMimePlugin, factory as userdata_factory,
};
use crate::plugins::common::userdatautils;
use crate::utils::encoding;
use crate::utils::template_engine::factory::get_template_engine;
use crate::utils::x509constants::PEM_HEADER;

pub const PART_HANDLER_CONTENT_TYPE: &str = "text/part-handler";

#[derive(Debug, Default, Clone, Copy)]
pub struct UserDataPlugin;

impl UserDataPlugin {
    pub fn new() -> Self {
        Self
    }

    /// Path expansion helper used by the save-path option.
    pub fn get_user_data_save_path(configured: &str) -> std::path::PathBuf {
        let expanded = encoding::expand_vars(configured);
        std::path::absolute(Path::new(&expanded)).unwrap_or_else(|_| Path::new(&expanded).to_path_buf())
    }

    pub fn write_userdata(
        ctx: &PluginContext<'_>,
        user_data: &[u8],
        user_data_path: &Path,
    ) -> Result<()> {
        if let Some(dir_path) = user_data_path.parent() {
            if !dir_path.as_os_str().is_empty() {
                if !dir_path.exists() {
                    std::fs::create_dir_all(dir_path)?;
                } else if !dir_path.is_dir() {
                    return Err(CloudbaseError::CloudbaseInit(format!(
                        "Path \"{}\" exists but it is not a directory",
                        dir_path.display()
                    )));
                }
                ctx.osutils
                    .set_path_admin_acls(&dir_path.to_string_lossy())?;
            }
        }

        if user_data_path.exists() {
            ctx.osutils
                .take_path_ownership(&user_data_path.to_string_lossy(), None)?;
            std::fs::remove_file(user_data_path)?;
        }

        log::debug!("Writing userdata to: {}", user_data_path.display());
        std::fs::write(user_data_path, user_data)?;
        Ok(())
    }

    /// Returns the header of the given user data (first `\n\n` chunk).
    pub fn get_headers(user_data: &[u8]) -> Result<String> {
        match encoding::get_as_string(Some(user_data)) {
            Some(content) if !content.is_empty() => {
                Ok(content.split("\n\n").next().unwrap_or("").to_string())
            }
            _ => Err(CloudbaseError::CloudbaseInit(
                "No header could be found.The user data content is either invalid or empty."
                    .to_string(),
            )),
        }
    }

    /// Parse user data as a MIME message.
    pub fn parse_mime(user_data: &[u8]) -> MimePart {
        let user_data_str = encoding::get_as_string(Some(user_data)).unwrap_or_default();
        log::debug!("User data content:\n{user_data_str}");
        MimePart::parse_message(&user_data_str)
    }

    fn process_part(
        ctx: &mut PluginContext<'_>,
        part: &MimePart,
        plugins: &std::collections::HashMap<String, Box<dyn UserDataMimePlugin>>,
    ) -> PluginResult {
        let content_type = part.content_type().to_string();
        let Some(plugin) = plugins.get(&content_type) else {
            log::info!("Userdata plugin not found for content type: {content_type}");
            return get_plugin_return_value(None);
        };
        log::debug!("Executing userdata plugin: {}", plugin.get_mime_type());
        match plugin.process(ctx, part) {
            Ok(ret_val) => get_plugin_return_value(ret_val.map(|v| v as i64)),
            Err(ex) => {
                log::error!(
                    "Exception during multipart part handling: {content_type}, {:?}",
                    part.filename()
                );
                log::debug!("{ex}");
                get_plugin_return_value(None)
            }
        }
    }

    fn process_user_data(
        &self,
        ctx: &mut PluginContext<'_>,
        user_data: &[u8],
        service: &dyn MetadataService,
    ) -> Result<PluginResult> {
        let headers = Self::get_headers(user_data)?;
        if headers.contains("Content-Type: multipart") {
            log::debug!("Processing userdata");
            let plugins = userdata_factory::load_plugins(ctx.config)?;
            let root = Self::parse_mime(user_data);
            let mut plugin_status = PluginResult::execution_done();
            for part in root.walk() {
                plugin_status = Self::process_part(ctx, part, &plugins);
                if plugin_status.reboot_required {
                    break;
                }
            }
            // `end` part handler events are a no-op without Python handlers.
            Ok(plugin_status)
        } else {
            self.process_non_multi_part(ctx, user_data, service)
        }
    }

    fn process_non_multi_part(
        &self,
        ctx: &mut PluginContext<'_>,
        user_data: &[u8],
        service: &dyn MetadataService,
    ) -> Result<PluginResult> {
        let mut rendered: Option<Vec<u8>> = None;
        if let Some(template_engine) = get_template_engine(user_data) {
            let instance_data = service.get_instance_data()?;
            rendered = Some(template_engine.render(&instance_data, user_data)?);
        }
        let user_data = rendered.as_deref().unwrap_or(user_data);

        if user_data.starts_with(b"#cloud-config") {
            let plugins = userdata_factory::load_plugins(ctx.config)?;
            let Some(cloud_plugin) = plugins.get("text/cloud-config") else {
                return Err(CloudbaseError::CloudbaseInit(
                    "text/cloud-config userdata plugin is not enabled".to_string(),
                ));
            };
            let ret_val = cloud_plugin.process_non_multipart(ctx, user_data)?;
            Ok(get_plugin_return_value(ret_val.map(|v| v as i64)))
        } else {
            let trimmed = trim_ascii_start(user_data);
            if trimmed.starts_with(PEM_HEADER.as_bytes()) {
                log::debug!("Found X509 certificate in userdata");
                Ok(get_plugin_return_value(None))
            } else {
                let ret_val = userdatautils::execute_user_data_script(ctx, user_data);
                Ok(get_plugin_return_value(Some(ret_val as i64)))
            }
        }
    }
}

fn trim_ascii_start(data: &[u8]) -> &[u8] {
    let mut start = 0;
    while start < data.len() && data[start].is_ascii_whitespace() {
        start += 1;
    }
    &data[start..]
}

impl Plugin for UserDataPlugin {
    fn name(&self) -> &'static str {
        "UserDataPlugin"
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let service = ctx.require_service()?;
        let user_data = match service.get_decoded_user_data() {
            Ok(Some(data)) => data,
            Ok(None) => return Ok(PluginResult::execution_done()),
            Err(CloudbaseError::NotExistingMetadata) => {
                return Ok(PluginResult::execution_done())
            }
            Err(err) => return Err(err),
        };
        if user_data.is_empty() {
            return Ok(PluginResult::execution_done());
        }
        log::debug!("User data content length: {}", user_data.len());

        if let Some(save_path) = ctx.config.get_str("DEFAULT", "userdata_save_path") {
            let path = Self::get_user_data_save_path(&save_path);
            Self::write_userdata(ctx, &user_data, &path)?;
        }

        if ctx.config.get_bool("DEFAULT", "process_userdata") {
            self.process_user_data(ctx, &user_data, service)
        } else {
            Ok(PluginResult::execution_done())
        }
    }
}
