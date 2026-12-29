//! Mirrors `...cloudconfigplugins.groups`.

use serde_json::Value;

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::userdataplugins::cloudconfigplugins::base::CloudConfigPlugin;

#[derive(Debug, Default, Clone, Copy)]
pub struct GroupsPlugin;

impl GroupsPlugin {
    pub fn new() -> Self {
        Self
    }

    fn configure_group(
        ctx: &mut PluginContext<'_>,
        group_name: &str,
        group_users: &[String],
    ) -> Result<()> {
        let result: Result<()> = (|| {
            if !ctx.osutils.group_exists(group_name)? {
                ctx.osutils.create_group(group_name, None)?;
            } else {
                log::warn!("Group '{group_name}' already exists");
            }
            for group_user in group_users {
                ctx.osutils
                    .add_user_to_local_group(group_user, group_name)?;
            }
            Ok(())
        })();
        result.map_err(|exc| {
            CloudbaseError::CloudbaseInit(format!(
                "Group '{group_name}' could not be configured. Exception code: {exc}"
            ))
        })
    }
}

impl CloudConfigPlugin for GroupsPlugin {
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
            let group_name: Option<String>;
            let mut group_users: Vec<String> = Vec::new();

            match &item {
                Value::String(s) => group_name = Some(s.clone()),
                Value::Object(map) => {
                    if let Some((first_key, first_value)) = map.iter().next() {
                        group_name = Some(first_key.clone());
                        if let Value::Array(users) = first_value {
                            group_users = users
                                .iter()
                                .filter_map(|u| u.as_str().map(ToString::to_string))
                                .collect();
                        } else if let Some(single) = first_value.as_str() {
                            // Python iterates over strings character by character;
                            // treat a plain string as a single user entry, which
                            // is the useful interpretation for configs.
                            group_users.push(single.to_string());
                        }
                    } else {
                        log::error!("Group details could not be parsed");
                        return Err(CloudbaseError::CloudbaseInit(
                            "Group details could not be parsed".into(),
                        ));
                    }
                }
                other => {
                    return Err(CloudbaseError::CloudbaseInit(format!(
                        "Unrecognized type '{}' in group definition",
                        match other {
                            Value::Null => "NoneType",
                            Value::Bool(_) => "bool",
                            Value::Number(_) => "int",
                            _ => "unknown",
                        }
                    )))
                }
            }

            let Some(group_name) = group_name.filter(|n| !n.is_empty()) else {
                log::warn!("Group name cannot be empty");
                continue;
            };
            Self::configure_group(ctx, &group_name, &group_users)?;
        }
        Ok(false)
    }
}
