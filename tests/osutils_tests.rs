mod common;

use std::sync::Arc;

use cloudbaseinit::conf::Config;
use cloudbaseinit::exception::CloudbaseError;
use cloudbaseinit::metadata::services::base::MetadataService;
use cloudbaseinit::osutils::base::{generate_random_password_from, OsUtils};
use cloudbaseinit::osutils::factory::get_os_utils;
use cloudbaseinit::osutils::posix::PosixUtils;
use cloudbaseinit::utils::log as logging;
use common::MockOsUtils;

struct MinimalOsUtils;
impl OsUtils for MinimalOsUtils {}

#[test]
fn test_base_osutils_defaults() {
    let os = MinimalOsUtils;
    assert!(matches!(os.reboot(), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.user_exists("x"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.create_user("x", "y"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(
        os.create_user_with_expiry("x", "y", true),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(os.rename_user("x", "y"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(
        os.set_user_info("x", None, false, None),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(os.enum_users(), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.is_builtin_admin("x"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.set_user_password("x", "y", false), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.add_user_to_local_group("x", "g"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.group_exists("g"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.create_group("g", None), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.set_host_name("h"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.get_user_home("x"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.get_network_adapters(), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(
        os.get_dhcp_hosts_in_use(),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.set_ntp_client_config(&[]),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.get_network_adapter_name_by_mac_address("m"),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.get_mac_address_by_local_ip("ip"),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.set_network_adapter_mtu("n", 1500),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.rename_network_adapter("a", "b"),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.enable_network_adapter("n", true),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.set_static_network_config("n", "10.0.0.2", "24", None, &[]),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.create_network_team("t", "m", None, &[], None, None, None, None),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.add_network_team_nic("t", "n", 1),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.set_config_value("n", "v", None),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.get_config_value("n", None),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(os.wait_for_boot_completion().is_ok());
    assert_eq!(os.reset_service_password().unwrap(), None);
    assert!(os.terminate().is_ok());
    assert!(matches!(os.get_default_gateway(), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(
        os.check_static_route_exists("d"),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.add_static_route("d", "m", "g", 1, 10),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(os.get_os_version(), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.check_os_version(6, 0, 0), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.get_volume_label("d"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(
        os.get_volume_path_names_by_mount_point("m"),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(os.get_logical_drives(), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.get_cdrom_drives(), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.get_physical_disks(), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.get_volumes(), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(
        os.firewall_create_rule("r", 80, "TCP", true),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.firewall_remove_rule("r", 80, "TCP", true),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.get_maximum_password_length(),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(os.set_timezone("UTC"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(
        os.change_password_next_logon("u"),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.set_service_credentials("s", "u", "p"),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.create_service("s", "d", "p", "Automatic", None, None),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(os.delete_service("s"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.get_service_status("s"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.check_service_exists("s"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(
        os.get_service_start_mode("s"),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.set_service_start_mode("s", "Automatic"),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(os.start_service("s"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.stop_service("s", true), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.get_service_username("s"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.get_current_user(), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(
        os.is_real_time_clock_utc(),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.set_real_time_clock_utc(true),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(os.enable_trim(true), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.get_file_version("p"), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(
        os.set_path_admin_acls("p"),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.take_path_ownership("p", None),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.get_default_script_exec_header(),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(os.get_page_files(), Err(CloudbaseError::NotImplemented(_))));
    assert!(matches!(os.set_page_files(&[]), Err(CloudbaseError::NotImplemented(_))));
    assert!(!os.is_nano_server().unwrap());
    assert!(matches!(
        os.create_user_logon_session("u", "p", None, None),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(os.close_user_logon_session(1).is_ok());
    assert!(matches!(
        os.execute_process_as_user(1, &[]),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.execute_powershell_script("p", true),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(matches!(
        os.check_dotnet_is_installed("4.0"),
        Err(CloudbaseError::NotImplemented(_))
    ));
    assert!(!os.is_wow64().unwrap());
    assert!(matches!(os.get_sysnative_dir(), Err(CloudbaseError::NotImplemented(_))));

    // Base execute_process runs commands and reports exit codes.
    let (out, err, code) = os
        .execute_process(&["/bin/echo".to_string(), "hi".to_string()], false, false)
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out), "hi\n");
    assert!(err.is_empty());
    assert_eq!(code, 0);
    let (_out, _err, code) = os
        .execute_process(&["exit".to_string(), "3".to_string()], true, false)
        .unwrap();
    assert_eq!(code, 3);
    let (out, _err, code) = os
        .execute_process(&["/bin/sh".to_string(), "-c".to_string(), "echo out; echo err >&2; exit 4".to_string()], false, false)
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out), "out\n");
    assert_eq!(code, 4);
    assert!(os.execute_process(&[], false, false).is_err());
    assert!(os
        .execute_process(&["/definitely/not/a/command".to_string()], false, false)
        .is_err());
    // execute_system32_process delegates to execute_process.
    let (out, _, code) = os
        .execute_system32_process(&["/bin/echo".to_string(), "s32".to_string()], false, false)
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out), "s32\n");
    assert_eq!(code, 0);
    // Default random password generation.
    let pwd = os.generate_random_password(20).unwrap();
    assert_eq!(pwd.len(), 20);
    assert!(!pwd.contains('/') && !pwd.contains('+'));
    assert!(pwd.chars().all(|c| c.is_ascii_alphanumeric() || c == '='));
}

#[test]
fn test_generate_random_password_from() {
    use rand::SeedableRng;
    let mut rng = rand::rngs::StdRng::seed_from_u64(42);
    let pwd = generate_random_password_from(&mut rng, 12);
    assert_eq!(pwd.len(), 12);
    assert!(pwd.chars().all(|c| c.is_ascii_alphanumeric() || c == '='));
    // Deterministic with the same seed.
    let mut rng2 = rand::rngs::StdRng::seed_from_u64(42);
    assert_eq!(generate_random_password_from(&mut rng2, 12), pwd);
    // Requesting more characters than the encoded string yields the full
    // stripped base64 string (like Python slicing).
    let mut rng3 = rand::rngs::StdRng::seed_from_u64(1);
    let long = generate_random_password_from(&mut rng3, 1000);
    assert!(long.len() <= 344);
    assert!(!long.contains('/') && !long.contains('+'));
    let mut rng4 = rand::rngs::StdRng::seed_from_u64(1);
    assert_eq!(generate_random_password_from(&mut rng4, 0), "");
}

#[test]
fn test_posix_utils() {
    let os = PosixUtils::new();
    assert_eq!(os.platform(), if cfg!(target_os = "macos") { "darwin" } else { "linux" });
    assert_eq!(os.get_default_script_exec_header().unwrap(), "#!/bin/bash");
    assert_eq!(os.get_maximum_password_length().unwrap(), 20);
    assert!(os.set_path_admin_acls("/tmp").is_ok());
    assert!(os.take_path_ownership("/tmp", None).is_ok());
    assert!(os.get_dhcp_hosts_in_use().unwrap().is_empty());
    assert!(os.wait_for_boot_completion().is_ok());
    assert!(os.terminate().is_ok());
    assert_eq!(os.reset_service_password().unwrap(), None);
    assert!(os.is_real_time_clock_utc().is_ok());
    assert!(os.set_real_time_clock_utc(false).is_ok());

    // Passwords enforce minimum length 3.
    assert!(os.generate_random_password(2).is_err());
    let pwd = os.generate_random_password(10).unwrap();
    assert_eq!(pwd.len(), 10);

    // Config value storage.
    assert_eq!(os.get_config_value("missing", None).unwrap(), None);
    os.set_config_value("key", "value", Some("sec")).unwrap();
    assert_eq!(
        os.get_config_value("key", Some("sec")).unwrap(),
        Some("value".to_string())
    );
    os.set_config_value("key", "default", None).unwrap();
    assert_eq!(
        os.get_config_value("key", None).unwrap(),
        Some("default".to_string())
    );

    // Process execution.
    let (out, _err, code) = os
        .execute_process(&["echo".to_string(), "posix".to_string()], true, false)
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out), "posix\n");
    assert_eq!(code, 0);

    // Network adapters read from sysfs (return at least loopback on Linux).
    let adapters = os.get_network_adapters().unwrap();
    for (name, mac) in &adapters {
        assert!(!name.is_empty());
        assert!(!mac.is_empty());
    }

    // Current user tuple (shape only; environment dependent).
    let (domain, user) = os.get_current_user().unwrap();
    assert!(domain.is_empty());
    let _ = user;

    // Actual user/group commands may not be available in the sandbox; only
    // verify that calls return a Result without panicking.
    let _ = os.user_exists("root");
    let _ = os.group_exists("root");
    let _ = os.get_user_home("root");
}

#[test]
fn test_osutils_factory_returns_platform_impl() {
    let os = get_os_utils();
    if cfg!(windows) {
        assert_eq!(os.platform(), "win32");
    } else if cfg!(target_os = "macos") {
        assert_eq!(os.platform(), "darwin");
    } else {
        assert_eq!(os.platform(), "linux");
    }
    assert!(os.generate_random_password(8).unwrap().len() == 8);
}

#[test]
fn test_logging_setup_and_release() {
    let dir = tempfile::tempdir().unwrap();
    let log_file = dir.path().join("cb.log");
    let config = Config::new();
    config.set_override_bool("DEFAULT", "debug", true).unwrap();
    config
        .set_override_str("DEFAULT", "log_file", &log_file.to_string_lossy())
        .unwrap();
    logging::setup(&config);
    log::info!("hello logging");
    logging::release_logging_handlers("cloudbaseinit");
    assert!(log_file.exists());
    // Calling setup twice is safe.
    logging::setup(&config);
}

#[test]
fn test_mock_service_defaults_and_metadata_trait() {
    // Exercise MockService itself to make sure helper behaviour matches what
    // the plugin tests expect (also covers a few trait defaults).
    let cfg = Arc::new(common::make_config());
    let os = Arc::new(MockOsUtils::new());
    let svc = common::MockService::new(cfg, os);
    assert!(svc.load());
    assert_eq!(svc.get_raw_data("x").unwrap(), Vec::<u8>::new());
    assert_eq!(svc.get_instance_id().unwrap(), None);
    assert_eq!(svc.get_host_name().unwrap(), None);
    assert_eq!(svc.get_user_data().unwrap(), None);
    assert_eq!(svc.get_public_keys().unwrap(), Vec::<String>::new());
    assert_eq!(svc.get_admin_username().unwrap(), None);
    assert_eq!(svc.get_admin_password().unwrap(), None);
    assert!(!svc.can_post_password());
    assert!(!svc.is_password_set().unwrap());
    assert!(svc.post_password(b"x").unwrap());
    assert_eq!(svc.posted_passwords.lock().unwrap().len(), 1);
    assert!(!svc.can_update_password());
    assert!(!svc.is_password_changed().unwrap());
    assert!(svc.get_ephemeral_disk_data_loss_warning().is_err());
    assert_eq!(svc.get_client_auth_certs().unwrap(), None);
    assert!(!svc.can_post_rdp_cert_thumbprint());
    assert_eq!(svc.get_instance_data().unwrap()["v1"]["instance-id"], serde_json::Value::Null);
}
