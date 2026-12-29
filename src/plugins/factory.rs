//! Mirrors `cloudbaseinit.plugins.factory`.

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::Plugin;
use crate::plugins::common::ephemeraldisk::EphemeralDiskPlugin;
use crate::plugins::common::localscripts::LocalScriptsPlugin;
use crate::plugins::common::mtu::MTUPlugin;
use crate::plugins::common::networkconfig::NetworkConfigPlugin;
use crate::plugins::common::ntpclient::NTPClientPlugin as CommonNTPClientPlugin;
use crate::plugins::common::sethostname::SetHostNamePlugin;
use crate::plugins::common::setuserpassword::SetUserPasswordPlugin;
use crate::plugins::common::sshpublickeys::SetUserSSHPublicKeysPlugin;
use crate::plugins::common::trim::TrimConfigPlugin;
use crate::plugins::common::userdata::UserDataPlugin;
use crate::plugins::windows::azureguestagent::AzureGuestAgentPlugin;
use crate::plugins::windows::bootconfig::{BCDConfigPlugin, BootStatusPolicyPlugin};
use crate::plugins::windows::certificates::ServerCertificatesPlugin;
use crate::plugins::windows::createuser::CreateUserPlugin;
use crate::plugins::windows::displayidletimeout::DisplayIdleTimeoutConfigPlugin;
use crate::plugins::windows::extendvolumes::ExtendVolumesPlugin;
use crate::plugins::windows::licensing::WindowsLicensingPlugin;
use crate::plugins::windows::ntpclient::NTPClientPlugin;
use crate::plugins::windows::pagefiles::PageFilesPlugin;
use crate::plugins::windows::rdp::{RDPPostCertificateThumbprintPlugin, RDPSettingsPlugin};
use crate::plugins::windows::sanpolicy::SANPolicyPlugin;
use crate::plugins::windows::updates::WindowsAutoUpdatesPlugin;
use crate::plugins::windows::winrmcertificateauth::ConfigWinRMCertificateAuthPlugin;
use crate::plugins::windows::winrmlistener::ConfigWinRMListenerPlugin;

/// Old plugin names that were moved from `plugins.windows` to
/// `plugins.common`.
pub const OLD_PLUGINS: &[(&str, &str)] = &[
    (
        "cloudbaseinit.plugins.windows.mtu.MTUPlugin",
        "cloudbaseinit.plugins.common.mtu.MTUPlugin",
    ),
    (
        "cloudbaseinit.plugins.windows.sethostname.SetHostNamePlugin",
        "cloudbaseinit.plugins.common.sethostname.SetHostNamePlugin",
    ),
    (
        "cloudbaseinit.plugins.windows.networkconfig.NetworkConfigPlugin",
        "cloudbaseinit.plugins.common.networkconfig.NetworkConfigPlugin",
    ),
    (
        "cloudbaseinit.plugins.windows.sshpublickeys.SetUserSSHPublicKeysPlugin",
        "cloudbaseinit.plugins.common.sshpublickeys.SetUserSSHPublicKeysPlugin",
    ),
    (
        "cloudbaseinit.plugins.windows.userdata.UserDataPlugin",
        "cloudbaseinit.plugins.common.userdata.UserDataPlugin",
    ),
    (
        "cloudbaseinit.plugins.windows.setuserpassword.SetUserPasswordPlugin",
        "cloudbaseinit.plugins.common.setuserpassword.SetUserPasswordPlugin",
    ),
    (
        "cloudbaseinit.plugins.windows.localscripts.LocalScriptsPlugin",
        "cloudbaseinit.plugins.common.localscripts.LocalScriptsPlugin",
    ),
];

/// Instantiate a plugin by its Python class path.
pub fn create_plugin(class_path: &str) -> Result<Box<dyn Plugin>> {
    let plugin: Box<dyn Plugin> = match class_path {
        "cloudbaseinit.plugins.common.mtu.MTUPlugin" => Box::new(MTUPlugin::new()),
        "cloudbaseinit.plugins.common.sethostname.SetHostNamePlugin" => {
            Box::new(SetHostNamePlugin::new())
        }
        "cloudbaseinit.plugins.common.sshpublickeys.SetUserSSHPublicKeysPlugin" => {
            Box::new(SetUserSSHPublicKeysPlugin::new())
        }
        "cloudbaseinit.plugins.common.networkconfig.NetworkConfigPlugin" => {
            Box::new(NetworkConfigPlugin::new())
        }
        "cloudbaseinit.plugins.common.ntpclient.NTPClientPlugin" => {
            Box::new(CommonNTPClientPlugin::new())
        }
        "cloudbaseinit.plugins.common.setuserpassword.SetUserPasswordPlugin" => {
            Box::new(SetUserPasswordPlugin::new())
        }
        "cloudbaseinit.plugins.common.localscripts.LocalScriptsPlugin" => {
            Box::new(LocalScriptsPlugin::new())
        }
        "cloudbaseinit.plugins.common.userdata.UserDataPlugin" => {
            Box::new(UserDataPlugin::new())
        }
        "cloudbaseinit.plugins.common.ephemeraldisk.EphemeralDiskPlugin" => {
            Box::new(EphemeralDiskPlugin::new())
        }
        "cloudbaseinit.plugins.common.trim.TrimConfigPlugin" => {
            Box::new(TrimConfigPlugin::new())
        }
        "cloudbaseinit.plugins.windows.ntpclient.NTPClientPlugin" => {
            Box::new(NTPClientPlugin::new())
        }
        "cloudbaseinit.plugins.windows.createuser.CreateUserPlugin" => {
            Box::new(CreateUserPlugin::new())
        }
        "cloudbaseinit.plugins.windows.licensing.WindowsLicensingPlugin" => {
            Box::new(WindowsLicensingPlugin::new())
        }
        "cloudbaseinit.plugins.windows.extendvolumes.ExtendVolumesPlugin" => {
            Box::new(ExtendVolumesPlugin::new())
        }
        "cloudbaseinit.plugins.windows.winrmlistener.ConfigWinRMListenerPlugin" => {
            Box::new(ConfigWinRMListenerPlugin::new())
        }
        "cloudbaseinit.plugins.windows.winrmcertificateauth.ConfigWinRMCertificateAuthPlugin" => {
            Box::new(ConfigWinRMCertificateAuthPlugin::new())
        }
        "cloudbaseinit.plugins.windows.azureguestagent.AzureGuestAgentPlugin" => {
            Box::new(AzureGuestAgentPlugin::new())
        }
        "cloudbaseinit.plugins.windows.bootconfig.BootStatusPolicyPlugin" => {
            Box::new(BootStatusPolicyPlugin::new())
        }
        "cloudbaseinit.plugins.windows.bootconfig.BCDConfigPlugin" => {
            Box::new(BCDConfigPlugin::new())
        }
        "cloudbaseinit.plugins.windows.certificates.ServerCertificatesPlugin" => {
            Box::new(ServerCertificatesPlugin::new())
        }
        "cloudbaseinit.plugins.windows.displayidletimeout.DisplayIdleTimeoutConfigPlugin" => {
            Box::new(DisplayIdleTimeoutConfigPlugin::new())
        }
        "cloudbaseinit.plugins.windows.pagefiles.PageFilesPlugin" => {
            Box::new(PageFilesPlugin::new())
        }
        "cloudbaseinit.plugins.windows.rdp.RDPSettingsPlugin" => Box::new(RDPSettingsPlugin::new()),
        "cloudbaseinit.plugins.windows.rdp.RDPPostCertificateThumbprintPlugin" => {
            Box::new(RDPPostCertificateThumbprintPlugin::new())
        }
        "cloudbaseinit.plugins.windows.sanpolicy.SANPolicyPlugin" => {
            Box::new(SANPolicyPlugin::new())
        }
        "cloudbaseinit.plugins.windows.updates.WindowsAutoUpdatesPlugin" => {
            Box::new(WindowsAutoUpdatesPlugin::new())
        }
        other => {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "Could not import plugin module '{other}'"
            )))
        }
    };
    Ok(plugin)
}

/// Load plugins for a stage, resolving old names and skipping unknown imports.
pub fn load_plugins(config: &Config, stage: Option<&str>) -> Vec<Box<dyn Plugin>> {
    let mut plugins: Vec<Box<dyn Plugin>> = Vec::new();
    for original_path in config.get_list_or_empty("DEFAULT", "plugins") {
        let mut class_path = original_path.clone();
        if let Some((_, new_path)) = OLD_PLUGINS.iter().find(|(old, _)| *old == class_path) {
            log::warn!(
                "Old plugin module '{class_path:?}' was found. The new name is '{new_path:?}'. The old name will not be supported starting with cloudbaseinit 1.0"
            );
            class_path = (*new_path).to_string();
        }
        match create_plugin(&class_path) {
            Ok(plugin) => {
                let include = match stage {
                    None => true,
                    Some(s) if s.is_empty() => true,
                    Some(s) => plugin.execution_stage() == s,
                };
                if include {
                    plugins.push(plugin);
                }
            }
            Err(_) => {
                log::error!("Could not import plugin module {class_path:?}");
                continue;
            }
        }
    }
    plugins
}

/// Class paths supported by [`create_plugin`].
pub fn known_plugin_classes() -> &'static [&'static str] {
    &[
        "cloudbaseinit.plugins.common.mtu.MTUPlugin",
        "cloudbaseinit.plugins.common.sethostname.SetHostNamePlugin",
        "cloudbaseinit.plugins.common.sshpublickeys.SetUserSSHPublicKeysPlugin",
        "cloudbaseinit.plugins.common.networkconfig.NetworkConfigPlugin",
        "cloudbaseinit.plugins.common.ntpclient.NTPClientPlugin",
        "cloudbaseinit.plugins.common.setuserpassword.SetUserPasswordPlugin",
        "cloudbaseinit.plugins.common.localscripts.LocalScriptsPlugin",
        "cloudbaseinit.plugins.common.userdata.UserDataPlugin",
        "cloudbaseinit.plugins.common.ephemeraldisk.EphemeralDiskPlugin",
        "cloudbaseinit.plugins.common.trim.TrimConfigPlugin",
        "cloudbaseinit.plugins.windows.ntpclient.NTPClientPlugin",
        "cloudbaseinit.plugins.windows.createuser.CreateUserPlugin",
        "cloudbaseinit.plugins.windows.licensing.WindowsLicensingPlugin",
        "cloudbaseinit.plugins.windows.extendvolumes.ExtendVolumesPlugin",
        "cloudbaseinit.plugins.windows.winrmlistener.ConfigWinRMListenerPlugin",
        "cloudbaseinit.plugins.windows.winrmcertificateauth.ConfigWinRMCertificateAuthPlugin",
        "cloudbaseinit.plugins.windows.azureguestagent.AzureGuestAgentPlugin",
        "cloudbaseinit.plugins.windows.bootconfig.BootStatusPolicyPlugin",
        "cloudbaseinit.plugins.windows.bootconfig.BCDConfigPlugin",
        "cloudbaseinit.plugins.windows.certificates.ServerCertificatesPlugin",
        "cloudbaseinit.plugins.windows.displayidletimeout.DisplayIdleTimeoutConfigPlugin",
        "cloudbaseinit.plugins.windows.pagefiles.PageFilesPlugin",
        "cloudbaseinit.plugins.windows.rdp.RDPSettingsPlugin",
        "cloudbaseinit.plugins.windows.rdp.RDPPostCertificateThumbprintPlugin",
        "cloudbaseinit.plugins.windows.sanpolicy.SANPolicyPlugin",
        "cloudbaseinit.plugins.windows.updates.WindowsAutoUpdatesPlugin",
    ]
}
