mod common;

use std::sync::{Arc, Mutex};

use cloudbaseinit::conf::Config;
use cloudbaseinit::exception::CloudbaseError;
use cloudbaseinit::init::InitManager;
use cloudbaseinit::metadata::factory::{create_service, get_metadata_service, known_service_classes};
use cloudbaseinit::metadata::services::http::MockHttpClient;
use cloudbaseinit::osutils::base::{OsUtils, LOGON32_LOGON_BATCH};
use cloudbaseinit::plugins::common::base::{
    Plugin, PluginContext, PluginResult, SharedData, PLUGIN_EXECUTE_ON_NEXT_BOOT,
    PLUGIN_EXECUTION_DONE, PLUGIN_STAGE_MAIN, PLUGIN_STAGE_PRE_NETWORKING,
};
use cloudbaseinit::plugins::common::constants::SHARED_DATA_USERNAME;
use common::{make_config, MockOsUtils, MockService};

fn arc_config() -> Arc<Config> {
    Arc::new(make_config())
}

// ---------------------------------------------------------------------------
// Metadata factory
// ---------------------------------------------------------------------------

#[test]
fn test_metadata_factory_creation_and_selection() {
    let known = known_service_classes();
    assert_eq!(known.len(), 14);
    let os = Arc::new(MockOsUtils::new());
    let http = Arc::new(MockHttpClient::new());
    for class_path in known {
        let cfg = arc_config();
        let service = create_service(class_path, cfg, http.clone(), os.clone())
            .unwrap_or_else(|e| panic!("{class_path}: {e}"));
        assert!(!service.get_name().is_empty());
    }
    let err = create_service(
        "bad.Service",
        arc_config(),
        http.clone(),
        os.clone(),
    )
    .err()
    .unwrap();
    assert!(matches!(err, CloudbaseError::CloudbaseInit(_)));

    // Selection picks the first service that loads. EC2 fails (404) and the
    // Empty service succeeds.
    let mut config = make_config();
    config
        .set_override_str("ec2", "metadata_base_url", "http://fail.example/")
        .unwrap();
    config
        .set_override_bool("ec2", "add_metadata_private_ip_route", false)
        .unwrap();
    config
        .set_override_list(
            "DEFAULT",
            "metadata_services",
            &[
                "cloudbaseinit.metadata.services.ec2service.EC2Service",
                "cloudbaseinit.metadata.services.base.EmptyMetadataService",
            ],
        )
        .unwrap();
    let service = get_metadata_service(Arc::new(config), http.clone(), os.clone()).unwrap();
    assert_eq!(service.get_name(), "EmptyMetadataService");

    // All failing -> MetadataNotFoundException.
    let mut config = make_config();
    config
        .set_override_str("ec2", "metadata_base_url", "http://fail.example/")
        .unwrap();
    config
        .set_override_bool("ec2", "add_metadata_private_ip_route", false)
        .unwrap();
    config
        .set_override_list(
            "DEFAULT",
            "metadata_services",
            &["cloudbaseinit.metadata.services.ec2service.EC2Service"],
        )
        .unwrap();
    assert!(matches!(
        get_metadata_service(Arc::new(config), http.clone(), os.clone()),
        Err(CloudbaseError::MetadataNotFound(msg)) if msg == "No available service found"
    ));

    // Unknown class propagates.
    let mut config = make_config();
    config
        .set_override_list("DEFAULT", "metadata_services", &["bad.Service"])
        .unwrap();
    assert!(matches!(
        get_metadata_service(Arc::new(config), http, os),
        Err(CloudbaseError::CloudbaseInit(_))
    ));
}

// ---------------------------------------------------------------------------
// InitManager helpers
// ---------------------------------------------------------------------------

struct TestPlugin {
    name: &'static str,
    stage: &'static str,
    requirements: (Option<&'static str>, Option<(u32, u32)>),
    result: PluginResult,
    fail: bool,
    calls: Mutex<u32>,
}

impl TestPlugin {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            stage: PLUGIN_STAGE_MAIN,
            requirements: (None, None),
            result: PluginResult::execution_done(),
            fail: false,
            calls: Mutex::new(0),
        }
    }

    fn calls(&self) -> u32 {
        *self.calls.lock().unwrap()
    }
}

impl Plugin for TestPlugin {
    fn name(&self) -> &'static str {
        self.name
    }

    fn execution_stage(&self) -> &'static str {
        self.stage
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        self.requirements
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> cloudbaseinit::exception::Result<PluginResult> {
        *self.calls.lock().unwrap() += 1;
        ctx.shared_data
            .insert("last_plugin".to_string(), Some(self.name.to_string()));
        if self.fail {
            return Err(CloudbaseError::CloudbaseInit(format!("{} failed", self.name)));
        }
        Ok(self.result)
    }
}

fn manager_with(config: Arc<Config>, os: Arc<MockOsUtils>) -> InitManager {
    InitManager::new(config, os, Arc::new(MockHttpClient::new()))
}

#[test]
fn test_plugins_section_names() {
    assert_eq!(InitManager::get_plugins_section(None), "Plugins");
    assert_eq!(InitManager::get_plugins_section(Some("")), "Plugins");
    assert_eq!(InitManager::get_plugins_section(Some("100")), "100/Plugins");
    assert_eq!(
        InitManager::get_plugins_section(Some("instance-id")),
        "instance-id/Plugins"
    );
}

#[test]
fn test_plugin_status_get_set() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let manager = manager_with(cfg, os.clone());

    manager
        .set_plugin_status(os.as_ref(), None, "MyPlugin", PLUGIN_EXECUTION_DONE)
        .unwrap();
    assert_eq!(
        os.get_config_value("MyPlugin", Some("Plugins")).unwrap(),
        Some("1".to_string())
    );
    assert_eq!(
        manager
            .get_plugin_status(os.as_ref(), None, "MyPlugin")
            .unwrap(),
        Some(1)
    );

    manager
        .set_plugin_status(os.as_ref(), Some("iid-1"), "MyPlugin", PLUGIN_EXECUTE_ON_NEXT_BOOT)
        .unwrap();
    assert_eq!(
        os.get_config_value("MyPlugin", Some("iid-1/Plugins")).unwrap(),
        Some("2".to_string())
    );
    assert_eq!(
        manager
            .get_plugin_status(os.as_ref(), Some("iid-1"), "MyPlugin")
            .unwrap(),
        Some(2)
    );
    // Unset section/name -> None; non-numeric data -> None.
    assert_eq!(
        manager
            .get_plugin_status(os.as_ref(), Some("other"), "MyPlugin")
            .unwrap(),
        None
    );
    os.set_config_value("Bad", "not-a-number", Some("Plugins")).unwrap();
    assert_eq!(
        manager.get_plugin_status(os.as_ref(), None, "Bad").unwrap(),
        None
    );
}

#[test]
fn test_exec_plugin_status_persistence_and_errors() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let manager = manager_with(cfg, os.clone());
    let mut shared = SharedData::new();

    // First execution with an instance id persists DONE status.
    let plugin = TestPlugin::new("DonePlugin");
    let (success, reboot) = manager.exec_plugin(
        os.as_ref(),
        None,
        &plugin,
        Some("iid"),
        &mut shared,
    );
    assert!(success && !reboot);
    assert_eq!(plugin.calls(), 1);
    assert_eq!(shared.get("last_plugin").cloned(), Some(Some("DonePlugin".into())));
    assert_eq!(
        os.get_config_value("DonePlugin", Some("iid/Plugins")).unwrap(),
        Some("1".to_string())
    );

    // Second execution is skipped because the status is DONE.
    let (success, reboot) = manager.exec_plugin(
        os.as_ref(),
        None,
        &plugin,
        Some("iid"),
        &mut shared,
    );
    assert!(success && !reboot);
    assert_eq!(plugin.calls(), 1);

    // Without instance id the plugin runs every time and no status is stored.
    let plugin2 = TestPlugin::new("Stateless");
    manager.exec_plugin(os.as_ref(), None, &plugin2, None, &mut shared);
    manager.exec_plugin(os.as_ref(), None, &plugin2, None, &mut shared);
    assert_eq!(plugin2.calls(), 2);
    assert_eq!(
        os.get_config_value("Stateless", Some("Plugins")).unwrap(),
        None
    );

    // EXECUTE_ON_NEXT_BOOT status persists and runs again on the next boot.
    let mut next_boot = TestPlugin::new("NextBoot");
    next_boot.result = PluginResult::execute_on_next_boot(true);
    let (success, reboot) = manager.exec_plugin(
        os.as_ref(),
        None,
        &next_boot,
        Some("iid2"),
        &mut shared,
    );
    assert!(success && reboot);
    assert_eq!(
        os.get_config_value("NextBoot", Some("iid2/Plugins")).unwrap(),
        Some("2".to_string())
    );
    let (success, reboot) = manager.exec_plugin(
        os.as_ref(),
        None,
        &next_boot,
        Some("iid2"),
        &mut shared,
    );
    assert!(success && reboot);
    assert_eq!(next_boot.calls(), 2);

    // Failing plugin: returns (false, false) and does not store a status.
    let mut failing = TestPlugin::new("Failing");
    failing.fail = true;
    let (success, reboot) = manager.exec_plugin(
        os.as_ref(),
        None,
        &failing,
        Some("iid3"),
        &mut shared,
    );
    assert!(!success && !reboot);
    assert_eq!(
        os.get_config_value("Failing", Some("iid3/Plugins")).unwrap(),
        None
    );
}

#[test]
fn test_check_plugin_os_requirements() {
    let os = Arc::new(MockOsUtils::new());
    let mut plugin = TestPlugin::new("P");

    plugin.requirements = (Some("win32"), Some((5, 2)));
    assert!(!InitManager::check_plugin_os_requirements(os.as_ref(), &plugin));
    os.set_platform("win32");
    os.set_os_version(10, 0, 0);
    assert!(InitManager::check_plugin_os_requirements(os.as_ref(), &plugin));
    // 6.0 still satisfies a (5, 2) requirement; a (6, 1) requirement does not.
    os.set_os_version(6, 0, 0);
    assert!(InitManager::check_plugin_os_requirements(os.as_ref(), &plugin));
    plugin.requirements = (Some("win32"), Some((6, 1)));
    assert!(!InitManager::check_plugin_os_requirements(os.as_ref(), &plugin));

    plugin.requirements = (Some("win32"), None);
    os.set_os_version(10, 0, 0);
    assert!(InitManager::check_plugin_os_requirements(os.as_ref(), &plugin));

    plugin.requirements = (Some("linux"), None);
    os.set_platform("linux");
    assert!(InitManager::check_plugin_os_requirements(os.as_ref(), &plugin));

    plugin.requirements = (None, Some((6, 1)));
    os.set_platform("linux");
    os.set_os_version(10, 0, 0);
    assert!(InitManager::check_plugin_os_requirements(os.as_ref(), &plugin));
    os.set_os_version(5, 2, 0);
    assert!(!InitManager::check_plugin_os_requirements(os.as_ref(), &plugin));

    plugin.requirements = (None, None);
    assert!(InitManager::check_plugin_os_requirements(os.as_ref(), &plugin));
}

#[test]
fn test_handle_plugins_stage_default_stages() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let manager = manager_with(cfg, os.clone());

    // PRE_NETWORKING runs the Windows NTP plugin (no OS requirements).
    let (success, reboot) =
        manager.handle_plugins_stage(os.as_ref(), None, None, PLUGIN_STAGE_PRE_NETWORKING);
    assert!(success);
    assert!(!reboot);
    assert!(os.calls().contains(&"start_service:w32time".to_string()));

    // PRE_METADATA_DISCOVERY runs MTU only; empty DHCP hosts -> no reboot.
    let os2 = Arc::new(MockOsUtils::new());
    let manager2 = manager_with(arc_config(), os2.clone());
    let (success, reboot) = manager2.handle_plugins_stage(
        os2.as_ref(),
        None,
        None,
        "PRE_METADATA_DISCOVERY",
    );
    assert!(success);
    assert!(!reboot);
    assert!(os2.calls().is_empty());

    // Unknown stage -> no plugins -> success true reboot false.
    let (success, reboot) = manager2.handle_plugins_stage(os2.as_ref(), None, None, "OTHER");
    assert!(success);
    assert!(!reboot);
}

fn config_with_plugins(plugins: &[&str], allow_reboot: bool) -> Arc<Config> {
    let mut config = make_config();
    config.set_override_list("DEFAULT", "plugins", plugins).unwrap();
    config
        .set_override_bool("DEFAULT", "allow_reboot", allow_reboot)
        .unwrap();
    Arc::new(config)
}

#[test]
fn test_handle_plugins_stage_reboot_break_and_overwrite() {
    // SetHostName requests reboot with allow_reboot=true -> stops before
    // SetUserPassword (which would need a user).
    let cfg = config_with_plugins(
        &[
            "cloudbaseinit.plugins.common.sethostname.SetHostNamePlugin",
            "cloudbaseinit.plugins.common.setuserpassword.SetUserPasswordPlugin",
        ],
        true,
    );
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.host_name = Some("reboot-host".into());
    let manager = manager_with(cfg.clone(), os.clone());
    let (success, reboot) =
        manager.handle_plugins_stage(os.as_ref(), Some(&svc), None, PLUGIN_STAGE_MAIN);
    assert!(success);
    assert!(reboot);
    assert!(os.calls().contains(&"set_host_name:reboot-host".to_string()));
    assert!(!os.calls().iter().any(|c| c.starts_with("set_user_password")));

    // allow_reboot=false: continues to the next plugin, whose reboot flag
    // overwrites the previous one (Python semantics).
    let cfg = config_with_plugins(
        &[
            "cloudbaseinit.plugins.common.sethostname.SetHostNamePlugin",
            "cloudbaseinit.plugins.common.setuserpassword.SetUserPasswordPlugin",
        ],
        false,
    );
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.host_name = Some("reboot-host".into());
    let manager = manager_with(cfg.clone(), os.clone());
    let (success, reboot) =
        manager.handle_plugins_stage(os.as_ref(), Some(&svc), None, PLUGIN_STAGE_MAIN);
    assert!(success);
    assert!(!reboot);
    assert!(os.calls().contains(&"set_host_name:reboot-host".to_string()));

    // Plugin exceptions mark the stage as failed but do not stop others.
    let cfg = config_with_plugins(
        &[
            "cloudbaseinit.plugins.common.userdata.UserDataPlugin",
            "cloudbaseinit.plugins.common.sethostname.SetHostNamePlugin",
        ],
        false,
    );
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.user_data = Some(vec![0xff, 0xfe]); // invalid UTF-8 -> plugin error
    svc.host_name = Some("after-failure".into());
    let manager = manager_with(cfg.clone(), os.clone());
    let (success, reboot) =
        manager.handle_plugins_stage(os.as_ref(), Some(&svc), None, PLUGIN_STAGE_MAIN);
    assert!(!success);
    assert!(reboot);
    assert!(os.calls().contains(&"set_host_name:after-failure".to_string()));

    // OS requirement filtering: TrimConfigPlugin is skipped on Linux, runs on
    // a Windows mock.
    let cfg = config_with_plugins(
        &[
            "cloudbaseinit.plugins.common.trim.TrimConfigPlugin",
            "cloudbaseinit.plugins.common.sethostname.SetHostNamePlugin",
        ],
        true,
    );
    let os = Arc::new(MockOsUtils::new());
    let svc = MockService::new(cfg.clone(), os.clone());
    let manager = manager_with(cfg.clone(), os.clone());
    let (success, _) =
        manager.handle_plugins_stage(os.as_ref(), Some(&svc), None, PLUGIN_STAGE_MAIN);
    assert!(success);
    assert_eq!(*os.trim_enabled.lock().unwrap(), None);

    let os_win = Arc::new(MockOsUtils::new());
    os_win.set_platform("win32");
    os_win.set_os_version(10, 0, 0);
    let svc_win = MockService::new(cfg.clone(), os_win.clone());
    let manager_win = manager_with(cfg.clone(), os_win.clone());
    let (success, _) = manager_win.handle_plugins_stage(
        os_win.as_ref(),
        Some(&svc_win),
        None,
        PLUGIN_STAGE_MAIN,
    );
    assert!(success);
    assert_eq!(*os_win.trim_enabled.lock().unwrap(), Some(false));
}

#[test]
fn test_handle_plugins_stage_persists_instance_status() {
    let cfg = config_with_plugins(
        &[
            "cloudbaseinit.plugins.common.sethostname.SetHostNamePlugin",
            "cloudbaseinit.plugins.common.localscripts.LocalScriptsPlugin",
        ],
        true,
    );
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.host_name = Some("persist-host".into());
    let manager = manager_with(cfg.clone(), os.clone());
    let (success, reboot) = manager.handle_plugins_stage(
        os.as_ref(),
        Some(&svc),
        Some("iid-99"),
        PLUGIN_STAGE_MAIN,
    );
    assert!(success);
    assert!(reboot); // SetHostName reboot=true, breaks before LocalScripts.
    // SetHostName executed and stored DONE; LocalScripts never executed.
    assert_eq!(
        os.get_config_value("SetHostNamePlugin", Some("iid-99/Plugins")).unwrap(),
        Some("1".to_string())
    );
    assert_eq!(
        os.get_config_value("LocalScriptsPlugin", Some("iid-99/Plugins")).unwrap(),
        None
    );
    // Second stage run skips SetHostName (already done) and runs LocalScripts.
    let (success, reboot) = manager.handle_plugins_stage(
        os.as_ref(),
        Some(&svc),
        Some("iid-99"),
        PLUGIN_STAGE_MAIN,
    );
    assert!(success);
    assert!(!reboot);
    assert_eq!(
        os.get_config_value("LocalScriptsPlugin", Some("iid-99/Plugins")).unwrap(),
        Some("1".to_string())
    );
}

// ---------------------------------------------------------------------------
// Configure host end-to-end
// ---------------------------------------------------------------------------

fn configure_config(plugins: &[&str], allow_reboot: bool, stop_on_exit: bool) -> Arc<Config> {
    let mut config = make_config();
    config
        .set_override_list(
            "DEFAULT",
            "metadata_services",
            &["cloudbaseinit.metadata.services.base.EmptyMetadataService"],
        )
        .unwrap();
    config.set_override_list("DEFAULT", "plugins", plugins).unwrap();
    config
        .set_override_bool("DEFAULT", "allow_reboot", allow_reboot)
        .unwrap();
    config
        .set_override_bool("DEFAULT", "stop_service_on_exit", stop_on_exit)
        .unwrap();
    config
        .set_override_bool("DEFAULT", "check_latest_version", false)
        .unwrap();
    Arc::new(config)
}

#[test]
fn test_configure_host_success_and_terminate() {
    let cfg = configure_config(
        &["cloudbaseinit.plugins.common.sethostname.SetHostNamePlugin"],
        true,
        true,
    );
    let os = Arc::new(MockOsUtils::new());
    let manager = manager_with(cfg, os.clone());
    manager.configure_host().unwrap();
    assert_eq!(*os.wait_boot_calls.lock().unwrap(), 1);
    assert_eq!(*os.reboot_calls.lock().unwrap(), 0);
    assert_eq!(*os.terminate_calls.lock().unwrap(), 1);

    // stop_service_on_exit=false avoids terminate.
    let cfg = configure_config(
        &["cloudbaseinit.plugins.common.sethostname.SetHostNamePlugin"],
        true,
        false,
    );
    let os = Arc::new(MockOsUtils::new());
    let manager = manager_with(cfg, os.clone());
    manager.configure_host().unwrap();
    assert_eq!(*os.terminate_calls.lock().unwrap(), 0);
    assert_eq!(*os.reboot_calls.lock().unwrap(), 0);
}

#[test]
fn test_configure_host_reboot_paths() {
    // LocalScripts returning 1001 requests a reboot.
    let script_dir = tempfile::tempdir().unwrap();
    std::fs::write(script_dir.path().join("01.sh"), "#!/bin/sh\nexit 0\n").unwrap();
    let mut config = configure_config(
        &["cloudbaseinit.plugins.common.localscripts.LocalScriptsPlugin"],
        true,
        true,
    );
    // Need to mutate through Arc<Config>; overrides are interior-mutable.
    config
        .set_override_str(
            "DEFAULT",
            "local_scripts_path",
            &script_dir.path().to_string_lossy(),
        )
        .unwrap();
    let os = Arc::new(MockOsUtils::new());
    os.set_default_process_code(1001);
    let manager = manager_with(config.clone(), os.clone());
    manager.configure_host().unwrap();
    assert_eq!(*os.reboot_calls.lock().unwrap(), 1);
    // Reboot path does not stop the service.
    assert_eq!(*os.terminate_calls.lock().unwrap(), 0);

    // allow_reboot=false does not reboot; instead it finishes and terminates.
    let mut config = configure_config(
        &["cloudbaseinit.plugins.common.localscripts.LocalScriptsPlugin"],
        false,
        true,
    );
    config
        .set_override_str(
            "DEFAULT",
            "local_scripts_path",
            &script_dir.path().to_string_lossy(),
        )
        .unwrap();
    let os = Arc::new(MockOsUtils::new());
    os.set_default_process_code(1001);
    let manager = manager_with(config, os.clone());
    manager.configure_host().unwrap();
    assert_eq!(*os.reboot_calls.lock().unwrap(), 0);
    assert_eq!(*os.terminate_calls.lock().unwrap(), 1);
}

#[test]
fn test_configure_host_default_plugins_and_no_metadata() {
    // Default plugin list with the empty metadata service exercises the
    // overall orchestration (plugins failing on Linux are logged and do not
    // abort configure_host).
    let config = Arc::new(make_config());
    let os = Arc::new(MockOsUtils::new());
    let manager = manager_with(config, os.clone());
    // Avoid the actual default metadata services (HTTP/DHCP probes) by
    // overriding to the Empty service only.
    manager
        .config
        .set_override_list(
            "DEFAULT",
            "metadata_services",
            &["cloudbaseinit.metadata.services.base.EmptyMetadataService"],
        )
        .unwrap();
    manager
        .config
        .set_override_bool("DEFAULT", "stop_service_on_exit", false)
        .unwrap();
    manager.configure_host().unwrap();
    assert_eq!(*os.wait_boot_calls.lock().unwrap(), 1);
    assert_eq!(*os.reboot_calls.lock().unwrap(), 0);
    // Plugins that require metadata raise NotExistingMetadata from the Empty
    // service, are logged as failures, and do not abort host configuration.

    // No metadata service found -> continues and completes.
    let config = Arc::new(make_config());
    config
        .set_override_list(
            "DEFAULT",
            "metadata_services",
            &["cloudbaseinit.metadata.services.ec2service.EC2Service"],
        )
        .unwrap();
    config
        .set_override_str("ec2", "metadata_base_url", "http://unreachable.example/")
        .unwrap();
    config
        .set_override_bool("ec2", "add_metadata_private_ip_route", false)
        .unwrap();
    config
        .set_override_list("DEFAULT", "plugins", &["cloudbaseinit.plugins.common.mtu.MTUPlugin"])
        .unwrap();
    config
        .set_override_bool("DEFAULT", "stop_service_on_exit", false)
        .unwrap();
    let os = Arc::new(MockOsUtils::new());
    let http = Arc::new(MockHttpClient::new());
    let manager = InitManager::new(config, os.clone(), http);
    manager.configure_host().unwrap();
    // No plugins matched the empty-stage list except MTU in PRE_METADATA; the
    // metadata discovery failed but configure_host still succeeds.
    assert_eq!(*os.wait_boot_calls.lock().unwrap(), 1);
    assert_eq!(*os.terminate_calls.lock().unwrap(), 0);

    // Unknown metadata service class propagates an error.
    let config = Arc::new(make_config());
    config
        .set_override_list("DEFAULT", "metadata_services", &["bad.Service"])
        .unwrap();
    config
        .set_override_list("DEFAULT", "plugins", &[] as &[&str])
        .unwrap();
    let os = Arc::new(MockOsUtils::new());
    let manager = InitManager::new(config, os, Arc::new(MockHttpClient::new()));
    assert!(matches!(
        manager.configure_host(),
        Err(CloudbaseError::CloudbaseInit(_))
    ));
}

#[test]
fn test_reset_service_password_and_respawn() {
    let os = Arc::new(MockOsUtils::new());
    // No credentials -> None.
    assert_eq!(
        InitManager::reset_service_password_and_respawn(os.as_ref(), &["cloudbase-init".to_string()])
            .unwrap(),
        None
    );

    // Different current user -> no respawn.
    *os.reset_credentials.lock().unwrap() =
        Some((".".into(), "svcuser".into(), "newpass".into()));
    *os.current_user.lock().unwrap() = (String::new(), "other".into());
    assert_eq!(
        InitManager::reset_service_password_and_respawn(os.as_ref(), &["cloudbase-init".to_string()])
            .unwrap(),
        None
    );
    assert!(os.logon_sessions.lock().unwrap().is_empty());

    // Same current user -> logon session created, process executed with
    // appended --noreset_service_password flag.
    *os.current_user.lock().unwrap() = (String::new(), "svcuser".into());
    let args = vec![
        "cloudbase-init".to_string(),
        "--config-file".to_string(),
        "x.conf".to_string(),
    ];
    let exit_code = InitManager::reset_service_password_and_respawn(os.as_ref(), &args).unwrap();
    assert_eq!(exit_code, Some(7));
    let sessions = os.logon_sessions.lock().unwrap().clone();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].0, "svcuser");
    assert_eq!(sessions[0].1, "newpass");
    assert_eq!(sessions[0].2.as_deref(), Some("."));
    assert_eq!(sessions[0].3, Some(LOGON32_LOGON_BATCH));
    let executed = os.executed_as_user.lock().unwrap().clone();
    assert_eq!(executed.len(), 1);
    assert_eq!(executed[0].0, 1);
    assert_eq!(
        executed[0].1,
        vec![
            "cloudbase-init".to_string(),
            "--config-file".to_string(),
            "x.conf".to_string(),
            "--noreset_service_password".to_string()
        ]
    );

    // Python script invoked as argv[0]: executable is injected first.
    let os2 = Arc::new(MockOsUtils::new());
    *os2.reset_credentials.lock().unwrap() =
        Some((".".into(), "svcuser".into(), "pw".into()));
    *os2.current_user.lock().unwrap() = (String::new(), "svcuser".into());
    let args = vec!["/opt/cloudbase-init.py".to_string(), "--debug".to_string()];
    let exit_code = InitManager::reset_service_password_and_respawn(os2.as_ref(), &args).unwrap();
    assert_eq!(exit_code, Some(7));
    let executed = os2.executed_as_user.lock().unwrap().clone();
    assert_eq!(executed[0].1.len(), 4);
    assert!(executed[0].1[0].len() > 0);
    assert_eq!(executed[0].1[1], "/opt/cloudbase-init.py");
    assert_eq!(executed[0].1[2], "--debug");
    assert_eq!(executed[0].1[3], "--noreset_service_password");
}

// ---------------------------------------------------------------------------
// Shell CLI
// ---------------------------------------------------------------------------

#[test]
fn test_shell_cli_non_run_actions() {
    assert_eq!(cloudbaseinit::shell::run_with_args(&["--help".to_string()], "cb"), 0);
    assert_eq!(cloudbaseinit::shell::run_with_args(&["--version".to_string()], "cb"), 0);
    assert_eq!(
        cloudbaseinit::shell::run_with_args(&["--unknown-flag".to_string()], "cb"),
        2
    );
    assert_eq!(
        cloudbaseinit::shell::run_with_args(
            &["--config-file".to_string(), "/does/not/exist.conf".to_string()],
            "cb"
        ),
        2
    );
    assert_eq!(
        cloudbaseinit::shell::run_with_args(&["positional".to_string()], "cb"),
        2
    );

    // Generate config file to a path.
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("nested/out.conf");
    let code = cloudbaseinit::shell::run_with_args(
        &[
            "--generate-config".to_string(),
            output.to_string_lossy().to_string(),
        ],
        "cb",
    );
    assert_eq!(code, 0);
    let sample = std::fs::read_to_string(&output).unwrap();
    assert!(sample.contains("[DEFAULT]"));
    assert!(sample.contains("#allow_reboot = true"));
    let config = Config::new();
    config.apply_ini_str(&sample, "generated.conf").unwrap();

    // Generate to stdout.
    assert_eq!(
        cloudbaseinit::shell::run_with_args(&["--generate-config".to_string()], "cb"),
        0
    );
    // --generate-config=path variant.
    let output2 = dir.path().join("inline.conf");
    assert_eq!(
        cloudbaseinit::shell::run_with_args(
            &[format!("--generate-config={}", output2.display())],
            "cb"
        ),
        0
    );
    assert!(output2.exists());
    assert_eq!(cloudbaseinit::shell::HELP_TEXT.contains("--config-file"), true);
    cloudbaseinit::shell::flush_stdout();
}

#[test]
fn test_version_helpers() {
    assert_eq!(cloudbaseinit::version::get_version(), "1.1.10");
    assert_eq!(
        cloudbaseinit::version::get_canonical_version(),
        cloudbaseinit::version::get_version()
    );
}

#[test]
fn test_constant_values() {
    assert_eq!(cloudbaseinit::constant::CD_TYPES, &["iso", "vfat"]);
    assert_eq!(
        cloudbaseinit::constant::CD_LOCATIONS,
        &["cdrom", "hdd", "partition"]
    );
    assert_eq!(cloudbaseinit::constant::SCRIPT_HEADER_CMD, "rem cmd");
    assert_eq!(cloudbaseinit::constant::CLEAR_TEXT_INJECTED_ONLY, "clear_text_injected_only");
    assert_eq!(cloudbaseinit::constant::LOGON_PASSWORD_CHANGE_OPTIONS.len(), 3);
}
