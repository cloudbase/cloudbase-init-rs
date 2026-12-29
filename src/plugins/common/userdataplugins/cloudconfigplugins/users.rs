//! Mirrors `...cloudconfigplugins.users`.

use std::io::Write;
use std::path::Path;

use chrono::{NaiveDate, Utc};
use serde_json::Value;

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::userdataplugins::cloudconfigplugins::base::CloudConfigPlugin;

#[derive(Debug, Default, Clone, Copy)]
pub struct UsersPlugin;

fn is_truthy(value: Option<&Value>) -> bool {
    match value {
        None => false,
        Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(ToString::to_string))
            .collect(),
        Some(Value::String(s)) => s.split(", ").map(ToString::to_string).collect(),
        _ => Vec::new(),
    }
}

impl UsersPlugin {
    pub fn new() -> Self {
        Self
    }

    /// Returns all the group names that the user should be added to.
    pub fn get_groups(data: &Value) -> Vec<String> {
        let mut user_groups = Vec::new();
        user_groups.extend(string_array(data.get("groups")));
        user_groups.extend(string_array(data.get("primary_group")));
        user_groups
    }

    fn get_password(data: &Value, ctx: &PluginContext<'_>) -> Result<String> {
        let password = data
            .get("passwd")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .map(ToString::to_string);
        let max_size = ctx.osutils.get_maximum_password_length()?;
        if let Some(password) = &password {
            if password.chars().count() > max_size {
                return Err(CloudbaseError::CloudbaseInit(format!(
                    "Password has more than {max_size} characters"
                )));
            }
            return Ok(password.clone());
        }
        let length = ctx.config.get_int("DEFAULT", "user_password_length") as usize;
        ctx.osutils.generate_random_password(length)
    }

    /// Parse `expiredate` (YYYY-MM-DD) into seconds since the Unix epoch.
    pub fn get_expire_interval(data: &Value) -> Result<Option<i64>> {
        let Some(expiredate) = data.get("expiredate").and_then(Value::as_str) else {
            return Ok(None);
        };
        let parts: Vec<&str> = expiredate.split('-').collect();
        if parts.len() != 3 {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "invalid expiredate: {expiredate}"
            )));
        }
        let year: i32 = parts[0]
            .parse()
            .map_err(|_| CloudbaseError::CloudbaseInit(format!("invalid expiredate: {expiredate}")))?;
        let month: u32 = parts[1]
            .parse()
            .map_err(|_| CloudbaseError::CloudbaseInit(format!("invalid expiredate: {expiredate}")))?;
        let day: u32 = parts[2]
            .parse()
            .map_err(|_| CloudbaseError::CloudbaseInit(format!("invalid expiredate: {expiredate}")))?;
        let date = NaiveDate::from_ymd_opt(year, month, day)
            .ok_or_else(|| CloudbaseError::CloudbaseInit(format!("invalid expiredate: {expiredate}")))?;
        let epoch = NaiveDate::from_ymd_opt(1970, 1, 1).expect("epoch");
        let _ = Utc;
        Ok(Some((date - epoch).num_seconds()))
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

    fn set_ssh_public_keys(
        user_name: &str,
        public_keys: &[String],
        ctx: &PluginContext<'_>,
    ) -> Result<()> {
        let user_home = ctx
            .osutils
            .get_user_home(user_name)?
            .ok_or_else(|| CloudbaseError::CloudbaseInit("User profile not found!".to_string()))?;
        let user_ssh_dir = Path::new(&user_home).join(".ssh");
        if !user_ssh_dir.exists() {
            std::fs::create_dir_all(&user_ssh_dir)?;
        }
        let authorized_keys_path = user_ssh_dir.join("authorized_keys");
        log::info!(
            "Writing SSH public keys in: {}",
            authorized_keys_path.display()
        );
        let mut file = std::fs::File::create(&authorized_keys_path)?;
        for public_key in public_keys {
            writeln!(file, "{public_key}")?;
        }
        Ok(())
    }

    fn create_user(&self, item: &Value, ctx: &mut PluginContext<'_>) -> Result<()> {
        let user_name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let password = Self::get_password(item, ctx)?;
        let user_full_name = item
            .get("gecos")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let user_expire_interval = Self::get_expire_interval(item)?;
        let user_disabled = is_truthy(item.get("inactive"));

        let public_keys: Vec<String> = match item.get("ssh_authorized_keys") {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(|v| v.as_str().map(ToString::to_string))
                .collect(),
            Some(Value::String(s)) => vec![s.clone()],
            _ => Vec::new(),
        };
        let should_create_home =
            !public_keys.is_empty() || !is_truthy(item.get("no_create_home"));
        if user_disabled && should_create_home {
            return Err(CloudbaseError::CloudbaseInit(
                "The user is required to be enabled if public_keys or create_home are set"
                    .to_string(),
            ));
        }

        let groups = Self::get_groups(item);

        if ctx.osutils.user_exists(&user_name)? {
            log::warn!("User '{user_name}' already exists ");
            ctx.osutils.set_user_password(&user_name, &password, false)?;
        } else {
            ctx.osutils.create_user(&user_name, &password)?;
        }

        ctx.osutils.set_user_info(
            &user_name,
            user_full_name.as_deref(),
            user_disabled,
            user_expire_interval,
        )?;

        for group in groups {
            if let Err(err) = ctx.osutils.add_user_to_local_group(&user_name, &group) {
                log::error!(
                    "Cannot add user \"{user_name}\" to group \"{group}\": {err}"
                );
            }
        }

        if !user_disabled && should_create_home {
            Self::create_user_logon(&user_name, &password, ctx);
        }

        if !public_keys.is_empty() {
            Self::set_ssh_public_keys(&user_name, &public_keys, ctx)?;
        }
        Ok(())
    }
}

impl CloudConfigPlugin for UsersPlugin {
    fn process(&self, ctx: &mut PluginContext<'_>, data: &Value) -> Result<bool> {
        if !data.is_array() && !data.is_object() {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "Can't process the type of data {data}"
            )));
        }
        let items: Vec<Value> = match data {
            Value::Array(items) => items.clone(),
            Value::Object(map) => map.keys().cloned().map(Value::String).collect(),
            _ => Vec::new(),
        };
        for item in items {
            let Some(obj) = item.as_object() else {
                continue;
            };
            if !obj.contains_key("name") {
                log::warn!("Missing name key from user information {item}");
                continue;
            }
            let user_name = obj
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if user_name.is_empty() {
                log::warn!("Username cannot be empty");
                continue;
            }
            if let Err(ex) = self.create_user(&item, ctx) {
                log::warn!(
                    "An error occurred during user '{user_name}' creation: '{ex}'"
                );
            }
        }
        Ok(false)
    }
}
