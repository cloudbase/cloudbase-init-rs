//! Mirrors
//! `cloudbaseinit.plugins.common.userdataplugins.cloudconfigplugins.factory`.

use std::collections::HashMap;

use crate::plugins::common::userdataplugins::cloudconfigplugins::base::CloudConfigPlugin;
use crate::plugins::common::userdataplugins::cloudconfigplugins::groups::GroupsPlugin;
use crate::plugins::common::userdataplugins::cloudconfigplugins::runcmd::RunCmdPlugin;
use crate::plugins::common::userdataplugins::cloudconfigplugins::set_hostname::SetHostnamePlugin;
use crate::plugins::common::userdataplugins::cloudconfigplugins::set_ntp::SetNtpPlugin;
use crate::plugins::common::userdataplugins::cloudconfigplugins::set_timezone::SetTimezonePlugin;
use crate::plugins::common::userdataplugins::cloudconfigplugins::users::UsersPlugin;
use crate::plugins::common::userdataplugins::cloudconfigplugins::write_files::WriteFilesPlugin;

/// Ordered mapping of cloud-config section names to plugin class paths.
pub const PLUGINS: &[(&str, &str)] = &[
    (
        "write_files",
        "cloudbaseinit.plugins.common.userdataplugins.cloudconfigplugins.write_files.WriteFilesPlugin",
    ),
    (
        "set_timezone",
        "cloudbaseinit.plugins.common.userdataplugins.cloudconfigplugins.set_timezone.SetTimezonePlugin",
    ),
    (
        "timezone",
        "cloudbaseinit.plugins.common.userdataplugins.cloudconfigplugins.set_timezone.SetTimezonePlugin",
    ),
    (
        "set_hostname",
        "cloudbaseinit.plugins.common.userdataplugins.cloudconfigplugins.set_hostname.SetHostnamePlugin",
    ),
    (
        "hostname",
        "cloudbaseinit.plugins.common.userdataplugins.cloudconfigplugins.set_hostname.SetHostnamePlugin",
    ),
    (
        "ntp",
        "cloudbaseinit.plugins.common.userdataplugins.cloudconfigplugins.set_ntp.SetNtpPlugin",
    ),
    (
        "groups",
        "cloudbaseinit.plugins.common.userdataplugins.cloudconfigplugins.groups.GroupsPlugin",
    ),
    (
        "users",
        "cloudbaseinit.plugins.common.userdataplugins.cloudconfigplugins.users.UsersPlugin",
    ),
    (
        "runcmd",
        "cloudbaseinit.plugins.common.userdataplugins.cloudconfigplugins.runcmd.RunCmdPlugin",
    ),
];

pub fn plugin_names() -> Vec<&'static str> {
    PLUGINS.iter().map(|(name, _)| *name).collect()
}

/// Instantiate all cloud-config plugins, keyed by section name.
pub fn load_plugins() -> HashMap<&'static str, Box<dyn CloudConfigPlugin>> {
    let mut plugins: HashMap<&'static str, Box<dyn CloudConfigPlugin>> = HashMap::new();
    for (section, _class_path) in PLUGINS {
        let plugin: Box<dyn CloudConfigPlugin> = match *section {
            "write_files" => Box::new(WriteFilesPlugin),
            "set_timezone" | "timezone" => Box::new(SetTimezonePlugin),
            "set_hostname" | "hostname" => Box::new(SetHostnamePlugin),
            "ntp" => Box::new(SetNtpPlugin),
            "groups" => Box::new(GroupsPlugin),
            "users" => Box::new(UsersPlugin),
            "runcmd" => Box::new(RunCmdPlugin),
            _ => continue,
        };
        plugins.insert(section, plugin);
    }
    plugins
}
