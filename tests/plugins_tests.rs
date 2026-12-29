mod common;

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine;
use cloudbaseinit::constant;
use cloudbaseinit::exception::CloudbaseError;
use cloudbaseinit::models::network::{
    Bond, DnsNameserver, Link, NameServerService, Network, NetworkDetails, NetworkDetailsV2, Route,
    LINK_TYPE_BOND, LINK_TYPE_PHYSICAL, LINK_TYPE_VLAN,
};
use cloudbaseinit::osutils::base::{
    PageFile, SERVICE_START_MODE_AUTOMATIC, SERVICE_START_MODE_MANUAL, SERVICE_STATUS_RUNNING,
    SERVICE_STATUS_STOPPED,
};
use cloudbaseinit::plugins::common::base::{
    shared_get, Plugin, PluginContext, PluginResult, SharedData, PLUGIN_EXECUTE_ON_NEXT_BOOT,
    PLUGIN_EXECUTION_DONE, PLUGIN_STAGE_MAIN, PLUGIN_STAGE_PRE_METADATA_DISCOVERY,
    PLUGIN_STAGE_PRE_NETWORKING,
};
use cloudbaseinit::plugins::common::constants::{SHARED_DATA_PASSWORD, SHARED_DATA_USERNAME};
use cloudbaseinit::plugins::common::ephemeraldisk::EphemeralDiskPlugin;
use cloudbaseinit::plugins::common::localscripts::LocalScriptsPlugin;
use cloudbaseinit::plugins::common::mtu::MTUPlugin;
use cloudbaseinit::plugins::common::networkconfig::{preprocess_nics, NetworkConfigPlugin};
use cloudbaseinit::plugins::common::ntpclient::{unpack_ntp_hosts, NTPClientPlugin as CommonNtp};
use cloudbaseinit::plugins::common::sethostname::SetHostNamePlugin;
use cloudbaseinit::plugins::common::setuserpassword::SetUserPasswordPlugin;
use cloudbaseinit::plugins::common::sshpublickeys::SetUserSSHPublicKeysPlugin;
use cloudbaseinit::plugins::common::trim::TrimConfigPlugin;
use cloudbaseinit::plugins::factory::{create_plugin, known_plugin_classes, load_plugins, OLD_PLUGINS};
use cloudbaseinit::plugins::windows::azureguestagent::AzureGuestAgentPlugin;
use cloudbaseinit::plugins::windows::certificates::ServerCertificatesPlugin;
use cloudbaseinit::plugins::windows::createuser::CreateUserPlugin;
use cloudbaseinit::plugins::windows::extendvolumes::ExtendVolumesPlugin;
use cloudbaseinit::plugins::windows::licensing::WindowsLicensingPlugin;
use cloudbaseinit::plugins::windows::ntpclient::NTPClientPlugin as WindowsNtp;
use cloudbaseinit::plugins::windows::pagefiles::PageFilesPlugin;
use cloudbaseinit::plugins::windows::rdp::{RDPPostCertificateThumbprintPlugin, RDPSettingsPlugin};
use cloudbaseinit::plugins::windows::sanpolicy::SANPolicyPlugin;
use cloudbaseinit::plugins::windows::updates::WindowsAutoUpdatesPlugin;
use cloudbaseinit::plugins::windows::winrmcertificateauth::ConfigWinRMCertificateAuthPlugin;
use cloudbaseinit::plugins::windows::winrmlistener::ConfigWinRMListenerPlugin;
use common::{make_config, MockOsUtils, MockService};
use rsa::traits::PublicKeyParts;
use serde_json::json;

fn arc_config() -> Arc<cloudbaseinit::conf::Config> {
    Arc::new(make_config())
}

fn arc_config_with(config: cloudbaseinit::conf::Config) -> Arc<cloudbaseinit::conf::Config> {
    Arc::new(config)
}

// ---------------------------------------------------------------------------
// Plugin factory
// ---------------------------------------------------------------------------

#[test]
fn test_factory_default_plugins_by_stage() {
    let config = make_config();
    let all = load_plugins(&config, None);
    let names: Vec<&str> = all.iter().map(|p| p.name()).collect();
    assert_eq!(names.len(), 13);
    assert_eq!(names[0], "MTUPlugin");
    assert_eq!(names[1], "NTPClientPlugin");
    assert_eq!(names[2], "SetHostNamePlugin");
    assert_eq!(names[3], "CreateUserPlugin");
    assert_eq!(names.last(), Some(&"LocalScriptsPlugin"));

    let pre_network: Vec<&str> = load_plugins(&config, Some(PLUGIN_STAGE_PRE_NETWORKING))
        .iter()
        .map(|p| p.name())
        .collect();
    assert_eq!(pre_network, vec!["NTPClientPlugin"]);
    let pre_meta: Vec<&str> = load_plugins(&config, Some(PLUGIN_STAGE_PRE_METADATA_DISCOVERY))
        .iter()
        .map(|p| p.name())
        .collect();
    assert_eq!(pre_meta, vec!["MTUPlugin"]);
    let main: Vec<&str> = load_plugins(&config, Some(PLUGIN_STAGE_MAIN))
        .iter()
        .map(|p| p.name())
        .collect();
    assert_eq!(main.len(), 11);
    assert!(!main.contains(&"MTUPlugin"));
    assert!(!main.contains(&"NTPClientPlugin"));
    assert!(main.contains(&"SetHostNamePlugin"));
    assert!(load_plugins(&config, Some("")).len() == 13);
    assert!(load_plugins(&config, Some("NOPE")).is_empty());
}

#[test]
fn test_factory_old_plugin_names_and_unknown() {
    let mut config = make_config();
    config
        .set_override_list(
            "DEFAULT",
            "plugins",
            &[
                "cloudbaseinit.plugins.windows.mtu.MTUPlugin",
                "cloudbaseinit.plugins.windows.sethostname.SetHostNamePlugin",
                "cloudbaseinit.plugins.windows.networkconfig.NetworkConfigPlugin",
                "cloudbaseinit.plugins.windows.sshpublickeys.SetUserSSHPublicKeysPlugin",
                "cloudbaseinit.plugins.windows.userdata.UserDataPlugin",
                "cloudbaseinit.plugins.windows.setuserpassword.SetUserPasswordPlugin",
                "cloudbaseinit.plugins.windows.localscripts.LocalScriptsPlugin",
                "not.a.real.Plugin",
            ],
        )
        .unwrap();
    let plugins = load_plugins(&config, None);
    let names: Vec<&str> = plugins.iter().map(|p| p.name()).collect();
    assert_eq!(
        names,
        vec![
            "MTUPlugin",
            "SetHostNamePlugin",
            "NetworkConfigPlugin",
            "SetUserSSHPublicKeysPlugin",
            "UserDataPlugin",
            "SetUserPasswordPlugin",
            "LocalScriptsPlugin",
        ]
    );
    assert_eq!(OLD_PLUGINS.len(), 7);
    let pre_meta: Vec<&str> = load_plugins(&config, Some(PLUGIN_STAGE_PRE_METADATA_DISCOVERY))
        .iter()
        .map(|p| p.name())
        .collect();
    assert_eq!(pre_meta, vec!["MTUPlugin"]);
}

#[test]
fn test_factory_known_classes_and_requirements() {
    let known = known_plugin_classes();
    assert_eq!(known.len(), 26);
    for class_path in known {
        let plugin = create_plugin(class_path).unwrap_or_else(|e| panic!("{class_path}: {e}"));
        assert!(!plugin.name().is_empty());
        assert!(
            plugin.execution_stage() == PLUGIN_STAGE_MAIN
                || plugin.execution_stage() == PLUGIN_STAGE_PRE_NETWORKING
                || plugin.execution_stage() == PLUGIN_STAGE_PRE_METADATA_DISCOVERY
        );
    }
    assert!(matches!(
        create_plugin("does.not.Exist"),
        Err(CloudbaseError::CloudbaseInit(_))
    ));

    let common_mtu = create_plugin("cloudbaseinit.plugins.common.mtu.MTUPlugin").unwrap();
    assert_eq!(common_mtu.get_os_requirements(), (None, None));
    assert_eq!(common_mtu.execution_stage(), PLUGIN_STAGE_PRE_METADATA_DISCOVERY);
    let trim = create_plugin("cloudbaseinit.plugins.common.trim.TrimConfigPlugin").unwrap();
    assert_eq!(trim.get_os_requirements(), (Some("win32"), Some((6, 1))));
    let eph = create_plugin("cloudbaseinit.plugins.common.ephemeraldisk.EphemeralDiskPlugin").unwrap();
    assert_eq!(eph.get_os_requirements(), (Some("win32"), Some((5, 2))));
    let win_ntp = create_plugin("cloudbaseinit.plugins.windows.ntpclient.NTPClientPlugin").unwrap();
    assert_eq!(win_ntp.execution_stage(), PLUGIN_STAGE_PRE_NETWORKING);
    assert_eq!(win_ntp.get_os_requirements(), (None, None));
    let boot = create_plugin("cloudbaseinit.plugins.windows.bootconfig.BootStatusPolicyPlugin").unwrap();
    assert_eq!(boot.get_os_requirements(), (Some("win32"), Some((6, 0))));
}

// ---------------------------------------------------------------------------
// Shared data helpers
// ---------------------------------------------------------------------------

#[test]
fn test_shared_get_semantics() {
    let mut shared: SharedData = HashMap::new();
    assert_eq!(shared_get(&shared, "k", Some("default")), Some("default".to_string()));
    assert_eq!(shared_get(&shared, "k", None), None);
    shared.insert("k".to_string(), Some("value".to_string()));
    assert_eq!(shared_get(&shared, "k", Some("default")), Some("value".to_string()));
    shared.insert("k".to_string(), None);
    // Explicitly stored None is preserved rather than using the default.
    assert_eq!(shared_get(&shared, "k", Some("default")), None);
}

// ---------------------------------------------------------------------------
// MTU / hostname / SSH keys / NTP / trim
// ---------------------------------------------------------------------------

#[test]
fn test_mtu_plugin_no_dhcp_hosts() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let svc = MockService::new(cfg.clone(), os.clone());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = MTUPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execute_on_next_boot(false));
    assert_eq!(MTUPlugin::new().name(), "MTUPlugin");

    // Disabled option also succeeds.
    let mut config = make_config();
    config
        .set_override_bool("DEFAULT", "mtu_use_dhcp_config", false)
        .unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let result = MTUPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result.status, PLUGIN_EXECUTE_ON_NEXT_BOOT);
    assert!(!result.reboot_required);
}

#[test]
fn test_set_hostname_plugin() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let svc = MockService::new(cfg.clone(), os.clone());
    let mut shared = SharedData::new();
    {
        let mut ctx = PluginContext {
            config: &cfg,
            osutils: os.as_ref(),
            service: Some(&svc),
            shared_data: &mut shared,
        };
        // Missing hostname -> done, no call.
        let result = SetHostNamePlugin::new().execute(&mut ctx).unwrap();
        assert_eq!(result, PluginResult::execution_done());
        assert!(os.calls().is_empty());
    }
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.host_name = Some("cb-test-name.example.com".to_string());
    // Disable Netbios truncation so the full first label is applied.
    let mut config = make_config();
    config
        .set_override_bool("DEFAULT", "netbios_host_name_compatibility", false)
        .unwrap();
    let cfg = Arc::new(config);
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = SetHostNamePlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result.status, PLUGIN_EXECUTION_DONE);
    assert!(result.reboot_required);
    assert_eq!(os.calls(), vec!["set_host_name:cb-test-name".to_string()]);
}

#[test]
fn test_ssh_public_keys_plugin() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let home = tempfile::tempdir().unwrap();
    os.set_home("clouduser", &home.path().to_string_lossy());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    let mut shared = SharedData::new();

    // No keys -> done and no home lookup needed.
    {
        let mut ctx = PluginContext {
            config: &cfg,
            osutils: os.as_ref(),
            service: Some(&svc),
            shared_data: &mut shared,
        };
        assert_eq!(
            SetUserSSHPublicKeysPlugin::new().execute(&mut ctx).unwrap(),
            PluginResult::execution_done()
        );
    }

    svc.public_keys = vec!["ssh-rsa KEY1".into(), "ssh-rsa KEY2".into()];
    svc.admin_username = Some("clouduser".into());
    {
        let mut ctx = PluginContext {
            config: &cfg,
            osutils: os.as_ref(),
            service: Some(&svc),
            shared_data: &mut shared,
        };
        let result = SetUserSSHPublicKeysPlugin::new().execute(&mut ctx).unwrap();
        assert_eq!(result, PluginResult::execution_done());
    }
    let auth_keys = home.path().join(".ssh").join("authorized_keys");
    assert_eq!(
        std::fs::read_to_string(&auth_keys).unwrap(),
        "ssh-rsa KEY1\nssh-rsa KEY2\n"
    );

    // Missing user home raises CloudbaseInitException.
    svc.admin_username = Some("nouser".into());
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert!(matches!(
        SetUserSSHPublicKeysPlugin::new().execute(&mut ctx),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg == "User profile not found!"
    ));
    // Username falls back to config username when metadata has none.
    let mut config = make_config();
    config.set_override_str("DEFAULT", "username", "cfguser").unwrap();
    let cfg = Arc::new(config);
    let os2 = Arc::new(MockOsUtils::new());
    let home2 = tempfile::tempdir().unwrap();
    os2.set_home("cfguser", &home2.path().to_string_lossy());
    let mut svc2 = MockService::new(cfg.clone(), os2.clone());
    svc2.public_keys = vec!["ssh-rsa CFG".into()];
    let mut shared2 = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os2.as_ref(),
        service: Some(&svc2),
        shared_data: &mut shared2,
    };
    SetUserSSHPublicKeysPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(
        std::fs::read_to_string(home2.path().join(".ssh/authorized_keys")).unwrap(),
        "ssh-rsa CFG\n"
    );
    assert_eq!(SetUserSSHPublicKeysPlugin::new().name(), "SetUserSSHPublicKeysPlugin");
}

#[test]
fn test_ntp_client_plugin() {
    assert_eq!(
        unpack_ntp_hosts(&[8, 8, 8, 8, 1, 1, 1, 1]).unwrap(),
        vec!["8.8.8.8".to_string(), "1.1.1.1".to_string()]
    );
    assert_eq!(unpack_ntp_hosts(&[]).unwrap(), Vec::<String>::new());
    assert!(unpack_ntp_hosts(&[1, 2, 3]).is_err());

    // RTC mismatch triggers set and reboot.
    let cfg = arc_config();
    cfg.set_override_bool("DEFAULT", "real_time_clock_utc", true).unwrap();
    let os = Arc::new(MockOsUtils::new());
    *os.rtc_utc.lock().unwrap() = false;
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let plugin = CommonNtp::new();
    assert_eq!(plugin.name(), "NTPClientPlugin");
    assert_eq!(plugin.execution_stage(), PLUGIN_STAGE_PRE_NETWORKING);
    let result = plugin.execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::new(PLUGIN_EXECUTION_DONE, true));
    assert_eq!(os.calls(), vec!["set_rtc_utc:true".to_string()]);
    assert!(*os.rtc_utc.lock().unwrap());

    // Now RTC matches -> no reboot.
    let result = plugin.execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::new(PLUGIN_EXECUTION_DONE, false));

    // NTP over DHCP with no hosts -> next boot, preserving reboot flag.
    let mut config = make_config();
    config.set_override_bool("DEFAULT", "ntp_use_dhcp_config", true).unwrap();
    config.set_override_bool("DEFAULT", "real_time_clock_utc", true).unwrap();
    let cfg = Arc::new(config);
    let os2 = Arc::new(MockOsUtils::new());
    *os2.rtc_utc.lock().unwrap() = false;
    let mut shared2 = SharedData::new();
    let mut ctx2 = PluginContext {
        config: &cfg,
        osutils: os2.as_ref(),
        service: None,
        shared_data: &mut shared2,
    };
    let result = plugin.execute(&mut ctx2).unwrap();
    assert_eq!(result.status, PLUGIN_EXECUTE_ON_NEXT_BOOT);
    assert!(result.reboot_required);
}

#[test]
fn test_trim_plugin() {
    let cfg = arc_config();
    cfg.set_override_bool("DEFAULT", "trim_enabled", true).unwrap();
    let os = Arc::new(MockOsUtils::new());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let result = TrimConfigPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    assert_eq!(*os.trim_enabled.lock().unwrap(), Some(true));
    assert_eq!(
        TrimConfigPlugin::new().get_os_requirements(),
        (Some("win32"), Some((6, 1)))
    );
}

// ---------------------------------------------------------------------------
// CreateUser / SetUserPassword
// ---------------------------------------------------------------------------

#[test]
fn test_create_user_plugin_new_existing_and_rename() {
    // New user.
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.set_password("TmpPass123");
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.admin_username = Some("myuser".into());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = CreateUserPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    assert_eq!(
        shared.get(SHARED_DATA_USERNAME).cloned(),
        Some(Some("myuser".to_string()))
    );
    assert_eq!(
        shared.get(SHARED_DATA_PASSWORD).cloned(),
        Some(Some("TmpPass123".to_string()))
    );
    let calls = os.calls();
    assert!(calls.contains(&"create_user:myuser".to_string()));
    assert!(calls.contains(&"add_user_to_group:myuser:Administrators".to_string()));
    // Logon session created in post_create_user.
    assert_eq!(os.logon_sessions.lock().unwrap().len(), 1);
    assert_eq!(os.closed_tokens.lock().unwrap().len(), 1);

    // Existing user: only password is reset, shared password not stored.
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.set_password("TmpPass123");
    os.add_user("Admin");
    let svc = MockService::new(cfg.clone(), os.clone());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    CreateUserPlugin::new().execute(&mut ctx).unwrap();
    assert!(os.calls().contains(&"set_user_password:Admin:TmpPass123:false".to_string()));
    assert!(!shared.contains_key(SHARED_DATA_PASSWORD));
    assert_eq!(
        shared.get(SHARED_DATA_USERNAME).cloned(),
        Some(Some("Admin".to_string()))
    );

    // Rename builtin admin user.
    let mut config = make_config();
    config.set_override_bool("DEFAULT", "rename_admin_user", true).unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    os.set_password("TmpPass123");
    os.add_user("Administrator");
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.admin_username = Some("RenamedAdmin".into());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    CreateUserPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(
        os.rename_calls.lock().unwrap().clone(),
        vec![("Administrator".to_string(), "RenamedAdmin".to_string())]
    );
    assert!(os
        .calls()
        .contains(&"set_user_password:RenamedAdmin:TmpPass123:false".to_string()));
    assert!(!shared.contains_key(SHARED_DATA_PASSWORD));

    // Rename when the name already matches: skip renaming.
    let mut config = make_config();
    config.set_override_bool("DEFAULT", "rename_admin_user", true).unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    os.add_user("Administrator");
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.admin_username = Some("administrator".into());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    CreateUserPlugin::new().execute(&mut ctx).unwrap();
    assert!(os.rename_calls.lock().unwrap().is_empty());
    assert!(!os.calls().iter().any(|c| c.starts_with("set_user_password")));

    // Rename with no builtin admin user -> error.
    let mut config = make_config();
    config.set_override_bool("DEFAULT", "rename_admin_user", true).unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    let svc = MockService::new(cfg.clone(), os.clone());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert!(CreateUserPlugin::new().execute(&mut ctx).is_err());
}

#[test]
fn test_create_user_group_failure_is_logged() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.fail_groups.lock().unwrap().insert("BrokenGroup".to_string());
    let mut config = make_config();
    config
        .set_override_list("DEFAULT", "groups", &["BrokenGroup", "GoodGroup"])
        .unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    os.fail_groups.lock().unwrap().insert("BrokenGroup".to_string());
    os.set_password("pw");
    let svc = MockService::new(cfg.clone(), os.clone());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = CreateUserPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    let calls = os.calls();
    assert!(calls.contains(&"add_user_to_group:Admin:BrokenGroup".to_string()));
    assert!(calls.contains(&"add_user_to_group:Admin:GoodGroup".to_string()));
}

fn make_rsa_keypair() -> (rsa::RsaPrivateKey, String) {
    let mut rng = rand::rngs::OsRng;
    let private = rsa::RsaPrivateKey::new(&mut rng, 1024).unwrap();
    let public = rsa::RsaPublicKey::from(&private);
    let ssh_mpint = |value: &rsa::BigUint| {
        let bytes = value.to_bytes_be();
        let needs_zero = !bytes.is_empty() && (bytes[0] & 0x80) != 0;
        let mut out = Vec::new();
        let len = bytes.len() + if needs_zero { 1 } else { 0 };
        out.extend_from_slice(&(len as u32).to_be_bytes());
        if needs_zero {
            out.push(0);
        }
        out.extend_from_slice(&bytes);
        out
    };
    let ssh_string = |data: &[u8]| {
        let mut out = Vec::new();
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(data);
        out
    };
    let mut blob = Vec::new();
    blob.extend_from_slice(&ssh_string(b"ssh-rsa"));
    blob.extend_from_slice(&ssh_mpint(public.e()));
    blob.extend_from_slice(&ssh_mpint(public.n()));
    let key = format!(
        "ssh-rsa {} test@example",
        base64::engine::general_purpose::STANDARD.encode(blob)
    );
    (private, key)
}

#[test]
fn test_set_user_password_metadata_and_random_flows() {
    // Injected metadata password with metadata posting.
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.add_user("Admin");
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.admin_password = Some("MetaPass".into());
    svc.can_post_password = true;
    svc.post_password_result = true;
    let (private_key, pub_key) = make_rsa_keypair();
    svc.public_keys = vec![pub_key];
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("Admin".to_string()));
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let plugin = SetUserPasswordPlugin::new();
    assert_eq!(plugin.name(), "SetUserPasswordPlugin");
    let result = plugin.execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    assert!(os.calls().contains(&"set_user_password:Admin:MetaPass:false".to_string()));
    // Default first_logon_behaviour is clear_text_injected_only with injected
    // password -> forced change at next logon.
    assert_eq!(
        os.next_logon_users.lock().unwrap().clone(),
        vec!["Admin".to_string()]
    );
    assert_eq!(
        shared.get(SHARED_DATA_PASSWORD).cloned(),
        Some(Some("MetaPass".to_string()))
    );
    let posted = svc.posted_passwords.lock().unwrap().clone();
    assert_eq!(posted.len(), 1);
    let ciphertext = base64::engine::general_purpose::STANDARD
        .decode(std::str::from_utf8(&posted[0]).unwrap())
        .unwrap();
    let decrypted = private_key
        .decrypt(rsa::Pkcs1v15Encrypt, &ciphertext)
        .unwrap();
    assert_eq!(decrypted, b"MetaPass");

    // Random password path when nothing is injected.
    let mut config = make_config();
    config.set_override_bool("DEFAULT", "inject_user_password", false).unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    os.add_user("Admin");
    os.set_password("RandomPass");
    let svc = MockService::new(cfg.clone(), os.clone());
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("Admin".to_string()));
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    plugin.execute(&mut ctx).unwrap();
    assert!(os.calls().contains(&"set_user_password:Admin:RandomPass:false".to_string()));
    // Not injected, so no next-logon change.
    assert!(os.next_logon_users.lock().unwrap().is_empty());
    assert_eq!(
        shared.get(SHARED_DATA_PASSWORD).cloned(),
        Some(Some("RandomPass".to_string()))
    );

    // inject_user_password=false uses shared password and always/never logon
    // behaviour options.
    let mut config = make_config();
    config.set_override_bool("DEFAULT", "inject_user_password", false).unwrap();
    config
        .set_override_str("DEFAULT", "first_logon_behaviour", constant::ALWAYS_CHANGE)
        .unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    os.add_user("bob");
    os.set_password("should-not-be-used");
    let svc = MockService::new(cfg.clone(), os.clone());
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("bob".to_string()));
    shared.insert(SHARED_DATA_PASSWORD.to_string(), Some("SharedPass".to_string()));
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    plugin.execute(&mut ctx).unwrap();
    assert!(os.calls().contains(&"set_user_password:bob:SharedPass:false".to_string()));
    // ALWAYS forces logon change regardless of injection.
    assert_eq!(os.next_logon_users.lock().unwrap().clone(), vec!["bob".to_string()]);

    // never change behaviour.
    let mut config = make_config();
    config.set_override_bool("DEFAULT", "inject_user_password", true).unwrap();
    config
        .set_override_str("DEFAULT", "first_logon_behaviour", constant::NEVER_CHANGE)
        .unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    os.add_user("bob");
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.admin_password = Some("Meta".into());
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("bob".to_string()));
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    plugin.execute(&mut ctx).unwrap();
    assert!(os.next_logon_users.lock().unwrap().is_empty());
    assert!(!svc.can_post_password);
    assert!(svc.posted_passwords.lock().unwrap().is_empty());
}

#[test]
fn test_set_user_password_update_flows_and_missing_user() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.add_user("Admin");
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.admin_password = Some("MetaPass".into());
    svc.can_update_password = true;
    svc.password_changed = false;
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("Admin".to_string()));
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = SetUserPasswordPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::new(PLUGIN_EXECUTE_ON_NEXT_BOOT, false));
    // Password update not required when is_password_changed is false.
    assert!(!os.calls().iter().any(|c| c.starts_with("set_user_password")));

    // password_changed=true triggers update and still requests next boot.
    svc.password_changed = true;
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("Admin".to_string()));
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = SetUserPasswordPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result.status, PLUGIN_EXECUTE_ON_NEXT_BOOT);
    assert!(os.calls().contains(&"set_user_password:Admin:MetaPass:false".to_string()));

    // Missing user: no password set, still next boot for update-capable service.
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.can_update_password = true;
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("ghost".to_string()));
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = SetUserPasswordPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result.status, PLUGIN_EXECUTE_ON_NEXT_BOOT);
    assert!(os.calls().is_empty());

    // Password already set in metadata -> do not post again.
    let os = Arc::new(MockOsUtils::new());
    os.add_user("Admin");
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.admin_password = Some("MetaPass".into());
    svc.can_post_password = true;
    svc.password_is_set = true;
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("Admin".to_string()));
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    SetUserPasswordPlugin::new().execute(&mut ctx).unwrap();
    assert!(svc.posted_passwords.lock().unwrap().is_empty());

    // can_post_password with no public key -> no post attempted, still succeeds.
    let os = Arc::new(MockOsUtils::new());
    os.add_user("Admin");
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.admin_password = Some("MetaPass".into());
    svc.can_post_password = true;
    svc.post_password_result = false;
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("Admin".to_string()));
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    SetUserPasswordPlugin::new().execute(&mut ctx).unwrap();
    assert!(svc.posted_passwords.lock().unwrap().is_empty());
    // And a failing post_password propagates its error.
    let (_priv, pub_key) = make_rsa_keypair();
    svc.public_keys = vec![pub_key];
    svc.post_password_result = false; // Ok(false) -> no error
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("Admin".to_string()));
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    SetUserPasswordPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(svc.posted_passwords.lock().unwrap().len(), 1);

    // Username falls back to config when shared data is missing.
    let mut config = make_config();
    config.set_override_str("DEFAULT", "username", "Admin").unwrap();
    config.set_override_bool("DEFAULT", "inject_user_password", false).unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    os.add_user("Admin");
    os.set_password("FallbackPw");
    let svc = MockService::new(cfg.clone(), os.clone());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    SetUserPasswordPlugin::new().execute(&mut ctx).unwrap();
    assert!(os.calls().contains(&"set_user_password:Admin:FallbackPw:false".to_string()));
}

// ---------------------------------------------------------------------------
// LocalScripts
// ---------------------------------------------------------------------------

#[test]
fn test_local_scripts_plugin() {
    let dir = tempfile::tempdir().unwrap();
    let script1 = dir.path().join("01-first.sh");
    let script2 = dir.path().join("02-second.sh");
    let ignored_dir = dir.path().join("subdir");
    std::fs::create_dir_all(&ignored_dir).unwrap();
    std::fs::write(&script1, "#cloud-config\n").unwrap();
    std::fs::write(&script2, "#!/bin/sh\necho 2\n").unwrap();
    std::fs::write(dir.path().join("03-unknown.txt"), "plain text").unwrap();

    let mut config = make_config();
    config
        .set_override_str("DEFAULT", "local_scripts_path", &dir.path().to_string_lossy())
        .unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    // First script executes through bash; make it return 1003 (reboot +
    // next boot) so execution stops before the second script.
    let key = format!("bash {}", script1.to_string_lossy());
    os.add_process_output(&key, b"out", b"err", 1003);
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let plugin = LocalScriptsPlugin::new();
    let result = plugin.execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::new(PLUGIN_EXECUTE_ON_NEXT_BOOT, true));
    let executed = os.executed_commands.lock().unwrap().clone();
    assert_eq!(executed.len(), 1);
    assert_eq!(executed[0].0, vec!["bash".to_string(), script1.to_string_lossy().to_string()]);
    assert!(!executed[0].1);

    // Unknown files are ignored; scripts that return 0 leave status done.
    let os = Arc::new(MockOsUtils::new());
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let result = plugin.execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    let executed = os.executed_commands.lock().unwrap().clone();
    assert_eq!(executed.len(), 2);

    // No configured path -> done.
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    assert_eq!(plugin.execute(&mut ctx).unwrap(), PluginResult::execution_done());
    assert!(os.executed_commands.lock().unwrap().is_empty());
    assert_eq!(LocalScriptsPlugin::get_files_in_dir(dir.path()).unwrap().len(), 3);
}

// ---------------------------------------------------------------------------
// NetworkConfig
// ---------------------------------------------------------------------------

fn net_v2_fixture() -> NetworkDetailsV2 {
    let physical = Link {
        id: Some("eth0".into()),
        name: Some("eth0".into()),
        r#type: LINK_TYPE_PHYSICAL.into(),
        enabled: Some(true),
        mac_address: Some("aa:bb:cc:dd:ee:01".into()),
        mtu: Some(1500),
        bond: None,
        vlan_link: None,
        vlan_id: None,
    };
    let bond = Link {
        id: Some("bond0".into()),
        name: Some("bond0".into()),
        r#type: LINK_TYPE_BOND.into(),
        enabled: Some(true),
        mac_address: Some("aa:bb:cc:dd:ee:02".into()),
        mtu: Some(9000),
        bond: Some(Bond {
            members: Some(vec!["e0".into(), "e1".into()]),
            r#type: "active-backup".into(),
            lb_algorithm: Some("layer2".into()),
            lacp_rate: Some("fast".into()),
        }),
        vlan_link: None,
        vlan_id: None,
    };
    let vlan = Link {
        id: Some("vlan0".into()),
        name: Some("vlan0".into()),
        r#type: LINK_TYPE_VLAN.into(),
        enabled: Some(false),
        mac_address: Some("aa:bb:cc:dd:ee:03".into()),
        mtu: None,
        bond: None,
        vlan_link: Some("bond0".into()),
        vlan_id: Some(100),
    };
    NetworkDetailsV2 {
        links: vec![physical, bond, vlan],
        networks: vec![
            Network {
                link: "eth0".into(),
                address_cidr: "10.0.0.5/24".into(),
                dns_nameservers: None,
                routes: vec![Route::new("0.0.0.0/0", Some("10.0.0.1"))],
            },
            Network {
                link: "eth0".into(),
                address_cidr: "2001:db8::5/64".into(),
                dns_nameservers: None,
                routes: vec![Route::new("::/0", Some("2001:db8::1"))],
            },
            Network {
                link: "vlan0".into(),
                address_cidr: "192.168.5.5/24".into(),
                dns_nameservers: Some(vec![DnsNameserver::Address("1.1.1.1".into())]),
                routes: vec![],
            },
        ],
        services: vec![NameServerService::new(
            vec!["8.8.8.8".into(), "2001:4860:4860::8888".into()],
            None,
        )],
    }
}

#[test]
fn test_network_config_plugin_v2() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.add_adapter("old-eth0", "aa:bb:cc:dd:ee:01");
    *os.static_config_reboot.lock().unwrap() = true;
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.network_details_v2 = Some(net_v2_fixture());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = NetworkConfigPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::new(PLUGIN_EXECUTION_DONE, true));

    // Physical link renamed to link.name and MTU applied; enabled.
    assert_eq!(
        os.rename_calls.lock().unwrap().clone(),
        vec![("old-eth0".to_string(), "eth0".to_string())]
    );
    let mtu_calls = os.mtu_calls.lock().unwrap().clone();
    assert!(mtu_calls.contains(&("eth0".to_string(), 1500)));
    assert!(mtu_calls.contains(&("bond0".to_string(), 9000)));
    let enabled = os.enable_adapter_calls.lock().unwrap().clone();
    assert!(enabled.contains(&("eth0".to_string(), true)));
    assert!(enabled.contains(&("bond0".to_string(), true)));
    assert!(enabled.contains(&("vlan0".to_string(), false)));

    let teams = os.team_calls.lock().unwrap().clone();
    assert_eq!(teams.len(), 2);
    assert_eq!(
        teams[0],
        "create_team:bond_bond0:active-backup:Some(\"layer2\"):[\"e0\", \"e1\"]:Some(\"aa:bb:cc:dd:ee:02\"):Some(\"bond0\"):None:Some(\"fast\")"
    );
    assert_eq!(teams[1], "add_team_nic:bond_bond0:vlan0:100");

    let calls = os.static_config_calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].name, "eth0");
    assert_eq!(calls[0].address, "10.0.0.5");
    assert_eq!(calls[0].prefix, "24");
    assert_eq!(calls[0].gateway.as_deref(), Some("10.0.0.1"));
    assert_eq!(calls[0].dns, vec!["8.8.8.8".to_string()]);
    assert_eq!(calls[1].address, "2001:db8::5");
    assert_eq!(calls[1].prefix, "64");
    assert_eq!(calls[1].gateway.as_deref(), Some("2001:db8::1"));
    assert_eq!(calls[1].dns, vec!["2001:4860:4860::8888".to_string()]);
    assert_eq!(calls[2].name, "vlan0");
    assert_eq!(calls[2].gateway, None);
    assert_eq!(calls[2].dns, vec!["1.1.1.1".to_string()]);
}

#[test]
fn test_preprocess_nics_rules() {
    // Adapters sorted by name; missing MAC matched by name then by index.
    let adapters = vec![
        ("eth1".to_string(), "mac-eth1".to_string()),
        ("eth0".to_string(), "mac-eth0".to_string()),
    ];
    let nic_by_name = NetworkDetails {
        name: Some("eth1".into()),
        mac: None,
        address: Some("10.0.1.5".into()),
        address6: None,
        netmask: Some("255.255.255.0".into()),
        netmask6: None,
        broadcast: None,
        gateway: None,
        gateway6: None,
        dnsnameservers: None,
    };
    let nic_by_index = NetworkDetails {
        name: Some("eth1".into()),
        mac: None,
        address: Some("10.0.1.6".into()),
        address6: None,
        netmask: Some("255.255.255.0".into()),
        netmask6: None,
        broadcast: None,
        gateway: None,
        gateway6: None,
        dnsnameservers: None,
    };
    let refined = preprocess_nics(&[nic_by_name, nic_by_index.clone()], &adapters).unwrap();
    assert_eq!(refined.len(), 2);
    assert_eq!(refined[0].mac.as_deref(), Some("mac-eth1"));
    assert_eq!(refined[1].mac.as_deref(), Some("mac-eth1"));

    // Matching by order: name eth0 not present as adapter name "mgmt0/1".
    let adapters2 = vec![
        ("mgmt0".to_string(), "mac0".to_string()),
        ("mgmt1".to_string(), "mac1".to_string()),
    ];
    let nic_order = NetworkDetails {
        name: Some("eth1".into()),
        mac: None,
        address: Some("10.0.0.5".into()),
        address6: None,
        netmask: Some("255.255.255.0".into()),
        netmask6: None,
        broadcast: None,
        gateway: None,
        gateway6: None,
        dnsnameservers: None,
    };
    let refined = preprocess_nics(&[nic_order.clone()], &adapters2).unwrap();
    assert_eq!(refined[0].mac.as_deref(), Some("mac1"));
    // Index out of range and no name match -> mac stays None.
    let nic_out_of_range = NetworkDetails {
        name: Some("eth9".into()),
        ..nic_order
    };
    let refined = preprocess_nics(&[nic_out_of_range], &adapters2).unwrap();
    assert_eq!(refined[0].mac, None);

    // V6-only NIC with a present MAC keeps original v4 fields (None) but is
    // accepted; address/netmask truncation is only applied when mac missing.
    let nic_v6 = NetworkDetails {
        name: Some("eth0".into()),
        mac: Some("mac0".into()),
        address: None,
        address6: Some("::ffff:c0a8:7a65".into()),
        netmask: None,
        netmask6: Some("96".into()),
        broadcast: None,
        gateway: None,
        gateway6: None,
        dnsnameservers: None,
    };
    let refined = preprocess_nics(&[nic_v6.clone()], &adapters2).unwrap();
    assert_eq!(refined[0], nic_v6);
    let mut nic_v6_no_mac = nic_v6.clone();
    nic_v6_no_mac.mac = None;
    let refined = preprocess_nics(&[nic_v6_no_mac], &adapters2).unwrap();
    assert_eq!(refined[0].mac.as_deref(), Some("mac0"));
    assert_eq!(refined[0].address.as_deref(), Some("192.168.122.101"));
    assert_eq!(refined[0].netmask.as_deref(), Some("255.255.255.0"));

    // Incomplete NICs are dropped.
    let incomplete = NetworkDetails {
        name: Some("eth0".into()),
        mac: Some("mac0".into()),
        address: Some("10.0.0.5".into()),
        address6: None,
        netmask: None,
        netmask6: None,
        broadcast: None,
        gateway: None,
        gateway6: None,
        dnsnameservers: None,
    };
    assert!(preprocess_nics(&[incomplete], &adapters2).unwrap().is_empty());

    // Missing both name and MAC is dropped.
    let nameless = NetworkDetails {
        name: None,
        mac: None,
        address: Some("10.0.0.5".into()),
        netmask: Some("255.255.255.0".into()),
        ..NetworkDetails::default()
    };
    assert!(preprocess_nics(&[nameless], &adapters2).unwrap().is_empty());

    // Empty adapters -> error.
    assert!(matches!(
        preprocess_nics(&[nic_by_index], &[]),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg == "no network adapters available"
    ));
}

#[test]
fn test_network_config_plugin_v1_flows() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.add_adapter("eth1", "mac1");
    os.add_adapter("eth0", "mac0");
    let mut svc = MockService::new(cfg.clone(), os.clone());
    let nic0 = NetworkDetails {
        name: Some("eth0".into()),
        mac: Some("mac0".into()),
        address: Some("10.0.0.5".into()),
        address6: Some("::ffff:c0a8:7a65".into()),
        netmask: Some("255.255.255.0".into()),
        netmask6: Some("96".into()),
        broadcast: None,
        gateway: Some("10.0.0.1".into()),
        gateway6: Some("::ffff:c0a8:7a01".into()),
        dnsnameservers: Some(vec!["8.8.8.8".into()]),
    };
    let nic1 = NetworkDetails {
        name: Some("eth1".into()),
        mac: None,
        address: Some("10.1.0.5".into()),
        address6: None,
        netmask: Some("255.255.0.0".into()),
        netmask6: None,
        broadcast: None,
        gateway: Some("10.1.0.1".into()),
        gateway6: None,
        dnsnameservers: None,
    };
    svc.network_details = Some(vec![nic0.clone(), nic1.clone()]);
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = NetworkConfigPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    let calls = os.static_config_calls.lock().unwrap().clone();
    // eth0 gets v4 + v6 config, eth1 gets v4 only.
    assert_eq!(calls.len(), 3);
    let eth0_v4 = calls.iter().find(|c| c.name == "eth0" && c.address == "10.0.0.5").unwrap();
    assert_eq!(eth0_v4.prefix, "255.255.255.0");
    assert_eq!(eth0_v4.gateway.as_deref(), Some("10.0.0.1"));
    assert_eq!(eth0_v4.dns, vec!["8.8.8.8".to_string()]);
    let eth0_v6 = calls.iter().find(|c| c.name == "eth0" && c.address.starts_with("::ffff")).unwrap();
    assert_eq!(eth0_v6.prefix, "96");
    assert_eq!(eth0_v6.gateway.as_deref(), Some("::ffff:c0a8:7a01"));
    assert!(eth0_v6.dns.is_empty());
    // eth1 inferred MAC from its name and got configured.
    assert!(calls.iter().any(|c| c.name == "eth1" && c.address == "10.1.0.5" && c.dns.is_empty()));

    // Missing details for an adapter: still configures the others and
    // reports no reboot.
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.network_details = Some(vec![nic0.clone()]);
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = NetworkConfigPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execution_done());

    // No valid details: nothing configured, still execution done.
    let os = Arc::new(MockOsUtils::new());
    os.add_adapter("eth0", "mac0");
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.network_details = Some(vec![NetworkDetails::default()]);
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = NetworkConfigPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    assert!(os.static_config_calls.lock().unwrap().is_empty());

    // V2 takes precedence over V1 (an empty V2 result is still used).
    let os2 = Arc::new(MockOsUtils::new());
    let mut svc2 = MockService::new(cfg.clone(), os2.clone());
    svc2.network_details = Some(vec![nic1.clone()]);
    svc2.network_details_v2 = Some(NetworkDetailsV2::default());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os2.as_ref(),
        service: Some(&svc2),
        shared_data: &mut shared,
    };
    let result = NetworkConfigPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    assert!(os2.static_config_calls.lock().unwrap().is_empty());

    // Errors propagate (no adapters).
    let mut svc3 = MockService::new(cfg.clone(), Arc::new(MockOsUtils::new()));
    svc3.network_details = Some(vec![nic1]);
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: svc3.osutils.as_ref(),
        service: Some(&svc3),
        shared_data: &mut shared,
    };
    assert!(NetworkConfigPlugin::new().execute(&mut ctx).is_err());
}

#[test]
fn test_network_config_v2_empty_and_bad_cidr() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.network_details_v2 = Some(NetworkDetailsV2::default());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(
        NetworkConfigPlugin::new().execute(&mut ctx).unwrap(),
        PluginResult::execution_done()
    );

    // Network with invalid CIDR -> error.
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.network_details_v2 = Some(NetworkDetailsV2 {
        links: vec![],
        networks: vec![Network {
            link: "eth0".into(),
            address_cidr: "10.0.0.5".into(),
            dns_nameservers: None,
            routes: vec![],
        }],
        services: vec![],
    });
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert!(NetworkConfigPlugin::new().execute(&mut ctx).is_err());
}

// ---------------------------------------------------------------------------
// Ephemeral disk
// ---------------------------------------------------------------------------

#[test]
fn test_ephemeral_disk_plugin() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    // No warning content in metadata -> done without touching disk.
    assert_eq!(
        EphemeralDiskPlugin::new().execute(&mut ctx).unwrap(),
        PluginResult::execution_done()
    );
    assert_eq!(
        EphemeralDiskPlugin::new().get_os_requirements(),
        (Some("win32"), Some((5, 2)))
    );

    // Mount point volume writes the data loss warning file.
    let volume = tempfile::tempdir().unwrap();
    let mount_point = "/mnt/ephemeral";
    os.mount_points
        .lock()
        .unwrap()
        .insert(mount_point.to_string(), vec![volume.path().to_string_lossy().to_string()]);
    let mut config = make_config();
    config
        .set_override_str("DEFAULT", "ephemeral_disk_volume_mount_point", mount_point)
        .unwrap();
    config
        .set_override_str(
            "DEFAULT",
            "ephemeral_disk_data_loss_warning_path",
            "DATALOSS_WARNING_README.txt",
        )
        .unwrap();
    let cfg = Arc::new(config);
    svc.ephemeral_warning = Some(b"lost data warning".to_vec());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(
        EphemeralDiskPlugin::new().execute(&mut ctx).unwrap(),
        PluginResult::execution_done()
    );
    assert_eq!(
        std::fs::read(volume.path().join("DATALOSS_WARNING_README.txt")).unwrap(),
        b"lost data warning"
    );

    // ItemNotFound mount point falls back to label; matching is case
    // insensitive.
    let volume2 = tempfile::tempdir().unwrap();
    let mut config = make_config();
    config
        .set_override_str("DEFAULT", "ephemeral_disk_volume_mount_point", "/missing")
        .unwrap();
    config
        .set_override_str("DEFAULT", "ephemeral_disk_volume_label", "Temporary Storage")
        .unwrap();
    config
        .set_override_str("DEFAULT", "ephemeral_disk_data_loss_warning_path", "warn.txt")
        .unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    os.items_not_found_mounts.lock().unwrap().insert("/missing".to_string());
    os.logical_drives.lock().unwrap().push("/drive1".into());
    os.logical_drives.lock().unwrap().push(volume2.path().to_string_lossy().to_string());
    os.set_volume_label("/drive1", "other");
    os.set_volume_label(&volume2.path().to_string_lossy(), "temporary storage");
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.ephemeral_warning = Some(b"warning2".to_vec());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(
        EphemeralDiskPlugin::new().execute(&mut ctx).unwrap(),
        PluginResult::execution_done()
    );
    assert_eq!(std::fs::read(volume2.path().join("warn.txt")).unwrap(), b"warning2");

    // Volume not found -> done; missing warning path config -> no file write.
    let mut config = make_config();
    config
        .set_override_str("DEFAULT", "ephemeral_disk_volume_mount_point", "/none")
        .unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.ephemeral_warning = Some(b"warning".to_vec());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(
        EphemeralDiskPlugin::new().execute(&mut ctx).unwrap(),
        PluginResult::execution_done()
    );
}

// ---------------------------------------------------------------------------
// Windows plugins (pure logic and mock-driven control flow)
// ---------------------------------------------------------------------------

#[test]
fn test_windows_pure_helpers() {
    assert_eq!(SANPolicyPlugin::map_san_policy("OnlineAll").unwrap(), 1);
    assert_eq!(SANPolicyPlugin::map_san_policy("OfflineAll").unwrap(), 2);
    assert_eq!(SANPolicyPlugin::map_san_policy("OfflineShared").unwrap(), 3);
    assert!(SANPolicyPlugin::map_san_policy("bogus").is_err());

    assert!(ServerCertificatesPlugin::use_machine_keyset("LocalMachine").unwrap());
    assert!(!ServerCertificatesPlugin::use_machine_keyset("CurrentUser").unwrap());
    assert!(matches!(
        ServerCertificatesPlugin::use_machine_keyset("Elsewhere"),
        Err(CloudbaseError::ItemNotFound(_))
    ));

    // ExtendVolumes volume parsing.
    let config = make_config();
    let os = Arc::new(MockOsUtils::new());
    let mut ctx = PluginContext {
        config: &config,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut SharedData::new(),
    };
    assert_eq!(ExtendVolumesPlugin::get_volumes_to_extend(&ctx).unwrap(), None);
    config.set_override_list("DEFAULT", "volumes_to_extend", &["1", "2"]).unwrap();
    assert_eq!(
        ExtendVolumesPlugin::get_volumes_to_extend(&ctx).unwrap(),
        Some(vec![1, 2])
    );
    config.set_override_list("DEFAULT", "volumes_to_extend", &["x"]).unwrap();
    assert!(ExtendVolumesPlugin::get_volumes_to_extend(&ctx).is_err());
}

#[test]
fn test_windows_winrm_credentials() {
    let config = make_config();
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(Arc::new(make_config()), os.clone());

    // Shared data credentials are used and password cleared afterwards.
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("user1".into()));
    shared.insert(SHARED_DATA_PASSWORD.to_string(), Some("pass1".into()));
    let (user, password) =
        ConfigWinRMCertificateAuthPlugin::get_credentials(&svc, &mut shared, &config).unwrap();
    assert_eq!(user, "user1");
    assert_eq!(password, "pass1");
    assert_eq!(shared.get(SHARED_DATA_PASSWORD), Some(&None));

    // Config username fallback and metadata password fallback.
    let mut config2 = make_config();
    config2.set_override_str("DEFAULT", "username", "cfguser").unwrap();
    svc.admin_password = Some("meta-pass".into());
    let mut shared = SharedData::new();
    let (user, password) =
        ConfigWinRMCertificateAuthPlugin::get_credentials(&svc, &mut shared, &config2).unwrap();
    assert_eq!(user, "cfguser");
    assert_eq!(password, "meta-pass");

    // Missing username -> error.
    let mut config3 = make_config();
    config3.set_override_str("DEFAULT", "username", "").unwrap();
    let mut shared = SharedData::new();
    assert!(matches!(
        ConfigWinRMCertificateAuthPlugin::get_credentials(&svc, &mut shared, &config3),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("username has not been set")
    ));

    // Missing password -> error.
    let mut svc2 = MockService::new(Arc::new(make_config()), os);
    svc2.admin_password = None;
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("u".into()));
    assert!(matches!(
        ConfigWinRMCertificateAuthPlugin::get_credentials(&svc2, &mut shared, &config),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("password has not been set")
    ));
    // Empty shared password also falls back / errors.
    let mut shared = SharedData::new();
    shared.insert(SHARED_DATA_USERNAME.to_string(), Some("u".into()));
    shared.insert(SHARED_DATA_PASSWORD.to_string(), Some("".into()));
    assert!(ConfigWinRMCertificateAuthPlugin::get_credentials(&svc2, &mut shared, &config).is_err());
}

#[test]
fn test_windows_plugin_control_flows() {
    // ServerCertificatesPlugin with no certs -> done.
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let svc = MockService::new(cfg.clone(), os.clone());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(
        ServerCertificatesPlugin::new().execute(&mut ctx).unwrap(),
        PluginResult::execution_done()
    );

    // WindowsAutoUpdatesPlugin: nothing configured -> done without calling
    // the unsupported update API.
    assert_eq!(
        WindowsAutoUpdatesPlugin::new().execute(&mut ctx).unwrap(),
        PluginResult::execution_done()
    );
    // Config-driven enable reaches the updates utility (unsupported here).
    let mut config = make_config();
    config.set_override_bool("DEFAULT", "enable_automatic_updates", true).unwrap();
    let cfg2 = Arc::new(config);
    let mut ctx2 = PluginContext {
        config: &cfg2,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut SharedData::new(),
    };
    assert!(matches!(
        WindowsAutoUpdatesPlugin::new().execute(&mut ctx2),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));

    // Licensing plugin without KMS/activation/logging reaches success; any
    // configured call reaches the unsupported manager.
    let mut config = make_config();
    config.set_override_bool("DEFAULT", "log_licensing_info", false).unwrap();
    let cfg3 = Arc::new(config);
    let mut ctx3 = PluginContext {
        config: &cfg3,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut SharedData::new(),
    };
    assert_eq!(
        WindowsLicensingPlugin::new().execute(&mut ctx3).unwrap(),
        PluginResult::execution_done()
    );
    let mut svc_kms = MockService::new(cfg.clone(), os.clone());
    svc_kms.kms_host = Some("kms.local:1688".into());
    let mut config = make_config();
    config.set_override_bool("DEFAULT", "log_licensing_info", false).unwrap();
    let cfg4 = Arc::new(config);
    let mut ctx4 = PluginContext {
        config: &cfg4,
        osutils: os.as_ref(),
        service: Some(&svc_kms),
        shared_data: &mut SharedData::new(),
    };
    assert!(WindowsLicensingPlugin::new().execute(&mut ctx4).is_err());

    // AzureGuestAgentPlugin paths.
    assert_eq!(
        AzureGuestAgentPlugin::new().execute(&mut ctx).unwrap(),
        PluginResult::execution_done()
    );
    let mut svc_agent = MockService::new(cfg.clone(), os.clone());
    svc_agent.vm_agent_data = Some(cloudbaseinit::metadata::services::base::VmAgentProvisioningData {
        provision: false,
        package_name: None,
    });
    let mut ctx_agent = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc_agent),
        shared_data: &mut SharedData::new(),
    };
    assert_eq!(
        AzureGuestAgentPlugin::new().execute(&mut ctx_agent).unwrap(),
        PluginResult::execution_done()
    );
    svc_agent.vm_agent_data = Some(cloudbaseinit::metadata::services::base::VmAgentProvisioningData {
        provision: true,
        package_name: None,
    });
    let mut ctx_agent = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc_agent),
        shared_data: &mut SharedData::new(),
    };
    assert!(matches!(
        AzureGuestAgentPlugin::new().execute(&mut ctx_agent),
        Err(CloudbaseError::ItemNotFound(_))
    ));

    // RDP thumbprint posting offline / online.
    assert_eq!(
        RDPPostCertificateThumbprintPlugin::new().execute(&mut ctx).unwrap(),
        PluginResult::execution_done()
    );
    let mut svc_rdp = MockService::new(cfg.clone(), os.clone());
    svc_rdp.can_post_rdp = true;
    let mut ctx_rdp = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc_rdp),
        shared_data: &mut SharedData::new(),
    };
    assert!(matches!(
        RDPPostCertificateThumbprintPlugin::new().execute(&mut ctx_rdp),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));

    // Windows NTP plugin verifies w32time via service control APIs.
    let os_ntp = Arc::new(MockOsUtils::new());
    os_ntp
        .service_start_mode
        .lock()
        .unwrap()
        .insert("w32time".to_string(), SERVICE_START_MODE_MANUAL.to_string());
    os_ntp
        .service_status
        .lock()
        .unwrap()
        .insert("w32time".to_string(), SERVICE_STATUS_STOPPED.to_string());
    let cfg_ntp = arc_config();
    cfg_ntp
        .set_override_bool("DEFAULT", "real_time_clock_utc", false)
        .unwrap();
    let mut shared_ntp = SharedData::new();
    let mut ctx_ntp = PluginContext {
        config: &cfg_ntp,
        osutils: os_ntp.as_ref(),
        service: None,
        shared_data: &mut shared_ntp,
    };
    let result = WindowsNtp::new().execute(&mut ctx_ntp).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    assert_eq!(
        os_ntp
            .service_start_mode
            .lock()
            .unwrap()
            .get("w32time")
            .map(String::as_str),
        Some(SERVICE_START_MODE_AUTOMATIC)
    );
    assert_eq!(
        os_ntp
            .service_status
            .lock()
            .unwrap()
            .get("w32time")
            .map(String::as_str),
        Some(SERVICE_STATUS_RUNNING)
    );
    let calls = os_ntp.calls();
    assert!(calls.contains(&"set_service_start_mode:w32time:Automatic".to_string()));
    assert!(calls.contains(&"start_service:w32time".to_string()));
    let commands = os_ntp.executed_commands.lock().unwrap().clone();
    assert!(commands.iter().any(|(args, _)| args[0] == "sc.exe" && args[1] == "triggerinfo"));

    // WinRM listener plugin when the WinRM service is unavailable.
    let os_wrm = Arc::new(MockOsUtils::new());
    let mut shared_wrm = SharedData::new();
    let mut ctx_wrm = PluginContext {
        config: &cfg,
        osutils: os_wrm.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared_wrm,
    };
    let result = ConfigWinRMListenerPlugin::new().execute(&mut ctx_wrm).unwrap();
    assert_eq!(result, PluginResult::execute_on_next_boot(false));

    // WinRM service exists, no listeners configured (metadata returns empty).
    let os_wrm = Arc::new(MockOsUtils::new());
    os_wrm.existing_services.lock().unwrap().insert("WinRM".to_string());
    let mut svc_empty_listeners = MockService::new(cfg.clone(), os_wrm.clone());
    svc_empty_listeners.winrm_listeners = Some(vec![]);
    let mut ctx_wrm = PluginContext {
        config: &cfg,
        osutils: os_wrm.as_ref(),
        service: Some(&svc_empty_listeners),
        shared_data: &mut shared_wrm,
    };
    let result = ConfigWinRMListenerPlugin::new().execute(&mut ctx_wrm).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    assert_eq!(
        os_wrm.service_start_mode.lock().unwrap().get("WinRM").map(String::as_str),
        Some(SERVICE_START_MODE_AUTOMATIC)
    );

    // WinRM certificate auth with no certs -> done after credential cleanup.
    let mut shared_cert = SharedData::new();
    shared_cert.insert(SHARED_DATA_USERNAME.to_string(), Some("u".into()));
    shared_cert.insert(SHARED_DATA_PASSWORD.to_string(), Some("p".into()));
    let mut ctx_cert = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared_cert,
    };
    let result = ConfigWinRMCertificateAuthPlugin::new().execute(&mut ctx_cert).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    assert_eq!(shared_cert.get(SHARED_DATA_PASSWORD), Some(&None));

    // RDP settings / display idle timeout / extend volumes / bootconfig all
    // reach unsupported Windows utilities on Linux with defaults.
    let mut ctx_rdp_settings = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    assert!(matches!(
        RDPSettingsPlugin::new().execute(&mut ctx_rdp_settings),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));
}

#[test]
fn test_pagefiles_plugin() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.logical_drives.lock().unwrap().push("/vol_a".into());
    os.logical_drives.lock().unwrap().push("/vol_b".into());
    os.set_volume_label("/vol_a", "Temporary Storage");
    os.set_volume_label("/vol_b", "Other");
    let mut config = make_config();
    config
        .set_override_list("DEFAULT", "page_file_volume_labels", &["temporary storage"])
        .unwrap();
    let cfg = Arc::new(config);
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let result = PageFilesPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execute_on_next_boot(true));
    let expected: Vec<PageFile> = vec![("/vol_a/pagefile.sys".to_string(), 0, 0)];
    assert_eq!(*os.page_files.lock().unwrap(), expected);

    // Second run finds no change -> no reboot.
    let result = PageFilesPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execute_on_next_boot(false));

    // Mount points add volumes and are deduplicated; missing mount point is
    // ignored.
    let mut config = make_config();
    config
        .set_override_list(
            "DEFAULT",
            "page_file_volume_mount_points",
            &["/mnt/pf", "/mnt/missing"],
        )
        .unwrap();
    config
        .set_override_list("DEFAULT", "page_file_volume_labels", &["Temporary Storage"])
        .unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    os.logical_drives.lock().unwrap().push("/vol_a".into());
    os.set_volume_label("/vol_a", "Temporary Storage");
    os.mount_points
        .lock()
        .unwrap()
        .insert("/mnt/pf".into(), vec!["/vol_a".into(), "/vol_c".into()]);
    os.items_not_found_mounts
        .lock()
        .unwrap()
        .insert("/mnt/missing".into());
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let result = PageFilesPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execute_on_next_boot(true));
    // Only the first path name returned for a mount point is used (mirroring
    // the Python `paths[0]`); the label match resolves to the same volume and
    // is deduplicated.
    assert_eq!(
        *os.page_files.lock().unwrap(),
        vec![("/vol_a/pagefile.sys".to_string(), 0, 0)]
    );

    // No matching volumes -> no configuration, no reboot.
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let result = PageFilesPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execute_on_next_boot(false));
    assert!(os.page_files.lock().unwrap().is_empty());
}
