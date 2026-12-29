mod common;

use std::collections::HashMap;

use cloudbaseinit::conf::factory::get_options_by_group;
use cloudbaseinit::conf::{CliAction, Config, ConfigValue, OptType};
use cloudbaseinit::constant;

#[test]
fn test_default_global_options() {
    let config = Config::new();
    assert!(config.get_bool("DEFAULT", "allow_reboot"));
    assert!(config.get_bool("DEFAULT", "stop_service_on_exit"));
    assert!(!config.get_bool("DEFAULT", "check_latest_version"));
    assert_eq!(config.get_int("DEFAULT", "retry_count"), 5);
    assert_eq!(config.get_float("DEFAULT", "retry_count_interval"), 4.0);
    assert_eq!(config.get_str("DEFAULT", "mtools_path"), None);
    assert_eq!(
        config.get_str("DEFAULT", "bsdtar_path"),
        Some("bsdtar.exe".to_string())
    );
    assert!(config.get_bool("DEFAULT", "netbios_host_name_compatibility"));
    assert_eq!(config.get_str("DEFAULT", "logging_serial_port_settings"), None);
    assert!(!config.get_bool("DEFAULT", "activate_windows"));
    assert!(!config.get_bool("DEFAULT", "set_kms_product_key"));
    assert!(!config.get_bool("DEFAULT", "set_avma_product_key"));
    assert_eq!(config.get_str("DEFAULT", "kms_host"), None);
    assert!(config.get_bool("DEFAULT", "log_licensing_info"));
    assert!(config.get_bool("DEFAULT", "winrm_enable_basic_auth"));
    assert!(!config.get_bool("DEFAULT", "winrm_configure_http_listener"));
    assert!(config.get_bool("DEFAULT", "winrm_configure_https_listener"));
    assert_eq!(config.get_list("DEFAULT", "volumes_to_extend"), None);
    assert_eq!(config.get_str("DEFAULT", "san_policy"), None);
    assert_eq!(config.get_str("DEFAULT", "local_scripts_path"), None);
    assert!(config.get_bool("DEFAULT", "mtu_use_dhcp_config"));
    assert_eq!(config.get_str("DEFAULT", "username"), Some("Admin".to_string()));
    assert_eq!(
        config.get_list("DEFAULT", "groups"),
        Some(vec!["Administrators".to_string()])
    );
    assert!(!config.get_bool("DEFAULT", "rename_admin_user"));
    assert_eq!(
        config.get_str("DEFAULT", "heat_config_dir"),
        Some("C:\\cfn".to_string())
    );
    assert!(config.get_bool("DEFAULT", "ntp_enable_service"));
    assert!(!config.get_bool("DEFAULT", "ntp_use_dhcp_config"));
    assert!(!config.get_bool("DEFAULT", "real_time_clock_utc"));
    assert!(config.get_bool("DEFAULT", "inject_user_password"));
    assert_eq!(
        config.get_str("DEFAULT", "first_logon_behaviour"),
        Some(constant::CLEAR_TEXT_INJECTED_ONLY.to_string())
    );
    assert_eq!(config.get_list("DEFAULT", "cloud_config_plugins"), Some(vec![]));
    assert!(config.get_bool("DEFAULT", "rdp_set_keepalive"));
    assert_eq!(config.get_str("DEFAULT", "bcd_boot_status_policy"), None);
    assert!(!config.get_bool("DEFAULT", "bcd_enable_auto_recovery"));
    assert!(config.get_bool("DEFAULT", "set_unique_boot_disk_id"));
    assert_eq!(config.get_int("DEFAULT", "display_idle_timeout"), 0);
    assert_eq!(config.get_list("DEFAULT", "page_file_volume_labels"), Some(vec![]));
    assert_eq!(
        config.get_list("DEFAULT", "page_file_volume_mount_points"),
        Some(vec![])
    );
    assert!(!config.get_bool("DEFAULT", "trim_enabled"));
    assert!(config.get_bool("DEFAULT", "process_userdata"));
    assert_eq!(config.get_str("DEFAULT", "userdata_save_path"), None);
    assert_eq!(config.get_opt_bool("DEFAULT", "enable_automatic_updates"), None);
    assert!(!config.get_bool("DEFAULT", "metadata_report_provisioning_started"));
    assert!(!config.get_bool("DEFAULT", "metadata_report_provisioning_completed"));
    assert_eq!(config.get_str("DEFAULT", "ephemeral_disk_volume_label"), None);
    assert_eq!(config.get_str("DEFAULT", "ephemeral_disk_volume_mount_point"), None);
    assert_eq!(
        config.get_str("DEFAULT", "ephemeral_disk_data_loss_warning_path"),
        None
    );
    assert_eq!(config.get_int("DEFAULT", "user_password_length"), 20);
    assert!(config.get_bool("DEFAULT", "reset_service_password"));
}

#[test]
fn test_default_metadata_services_and_plugins() {
    let config = Config::new();
    let services = config.get_list_or_empty("DEFAULT", "metadata_services");
    assert_eq!(
        services,
        vec![
            "cloudbaseinit.metadata.services.httpservice.HttpService",
            "cloudbaseinit.metadata.services.configdrive.ConfigDriveService",
            "cloudbaseinit.metadata.services.ec2service.EC2Service",
            "cloudbaseinit.metadata.services.maasservice.MaaSHttpService",
            "cloudbaseinit.metadata.services.cloudstack.CloudStack",
            "cloudbaseinit.metadata.services.opennebulaservice.OpenNebulaService",
        ]
    );
    let plugins = config.get_list_or_empty("DEFAULT", "plugins");
    assert_eq!(plugins.len(), 13);
    assert_eq!(plugins[0], "cloudbaseinit.plugins.common.mtu.MTUPlugin");
    assert_eq!(
        plugins[12],
        "cloudbaseinit.plugins.common.localscripts.LocalScriptsPlugin"
    );
    let userdata_plugins = config.get_list_or_empty("DEFAULT", "user_data_plugins");
    assert_eq!(userdata_plugins.len(), 6);
    assert_eq!(
        userdata_plugins[0],
        "cloudbaseinit.plugins.common.userdataplugins.parthandler.PartHandlerPlugin"
    );
}

#[test]
fn test_group_defaults() {
    let config = Config::new();
    assert_eq!(
        config.get_str("azure", "transport_cert_store_name"),
        Some("Windows Azure Environment".to_string())
    );
    assert!(config.get_bool("config_drive", "raw_hdd"));
    assert!(config.get_bool("config_drive", "cdrom"));
    assert!(config.get_bool("config_drive", "vfat"));
    assert_eq!(
        config.get_list("config_drive", "types"),
        Some(vec!["iso".to_string(), "vfat".to_string()])
    );
    assert_eq!(
        config.get_list("config_drive", "locations"),
        Some(vec![
            "cdrom".to_string(),
            "hdd".to_string(),
            "partition".to_string()
        ])
    );
    assert_eq!(
        config.get_str("cloudstack", "metadata_base_url"),
        Some("http://10.1.1.1/".to_string())
    );
    assert_eq!(config.get_int("cloudstack", "password_server_port"), 8080);
    assert!(!config.get_bool("cloudstack", "https_allow_insecure"));
    assert_eq!(config.get_str("cloudstack", "https_ca_bundle"), None);
    assert!(!config.get_bool("cloudstack", "add_metadata_private_ip_route"));
    assert_eq!(
        config.get_str("ec2", "metadata_base_url"),
        Some("http://169.254.169.254/".to_string())
    );
    assert!(config.get_bool("ec2", "add_metadata_private_ip_route"));
    assert!(!config.get_bool("ec2", "https_allow_insecure"));
    assert_eq!(
        config.get_str("gce", "metadata_base_url"),
        Some("http://metadata.google.internal/computeMetadata/v1/".to_string())
    );
    assert_eq!(config.get_str("gce", "https_ca_bundle"), None);
    assert_eq!(config.get_str("maas", "metadata_base_url"), None);
    assert_eq!(config.get_str("maas", "oauth_consumer_key"), Some(String::new()));
    assert_eq!(config.get_str("maas", "oauth_consumer_secret"), Some(String::new()));
    assert_eq!(config.get_str("maas", "oauth_token_key"), Some(String::new()));
    assert_eq!(config.get_str("maas", "oauth_token_secret"), Some(String::new()));
    assert_eq!(config.get_str("nocloud", "metadata_file"), Some("meta-data".to_string()));
    assert_eq!(config.get_str("nocloud", "userdata_file"), Some("user-data".to_string()));
    assert_eq!(config.get_str("nocloud", "network_file"), Some("network-config".to_string()));
    assert_eq!(
        config.get_str("openstack", "metadata_base_url"),
        Some("http://169.254.169.254/".to_string())
    );
    assert!(config.get_bool("openstack", "add_metadata_private_ip_route"));
    assert_eq!(
        config.get_str("oraclecloud", "metadata_base_url"),
        Some("http://169.254.169.254/".to_string())
    );
    assert!(config.get_bool("oraclecloud", "add_metadata_private_ip_route"));
    assert_eq!(config.get_str("ovf", "config_file_name"), Some("ovf-env.xml".to_string()));
    assert_eq!(config.get_str("ovf", "drive_label"), Some("OVF ENV".to_string()));
    assert_eq!(config.get_str("ovf", "ns"), Some("oe".to_string()));
    assert_eq!(
        config.get_str("packet", "metadata_base_url"),
        Some("https://metadata.packet.net/".to_string())
    );
    assert!(!config.get_bool("packet", "https_allow_insecure"));
    assert_eq!(
        config.get_str("vmwareguestinfo", "vmware_rpctool_path"),
        Some("%ProgramFiles%/VMware/VMware Tools/rpctool.exe".to_string())
    );
}

#[test]
fn test_options_by_group_and_aliases() {
    let config = Config::new();
    let groups = get_options_by_group();
    let names: Vec<&str> = groups.iter().map(|(g, _)| g.as_str()).collect();
    assert!(names.contains(&"DEFAULT"));
    assert!(names.contains(&"azure"));
    assert!(names.contains(&"config_drive"));
    assert!(names.contains(&"cloudstack"));
    assert!(names.contains(&"ec2"));
    assert!(names.contains(&"gce"));
    assert!(names.contains(&"maas"));
    assert!(names.contains(&"nocloud"));
    assert!(names.contains(&"openstack"));
    assert!(names.contains(&"oraclecloud"));
    assert!(names.contains(&"ovf"));
    assert!(names.contains(&"packet"));
    assert!(names.contains(&"vmwareguestinfo"));
    assert_eq!(groups.len(), 13);
    assert!(config.registry().defs.len() > 100);

    // Deprecated option name/group aliases resolve to the new locations.
    assert_eq!(
        config.registry().resolve("DEFAULT", "ec2_metadata_base_url"),
        Some(("ec2".to_string(), "metadata_base_url".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "config_drive_cdrom"),
        Some(("config_drive".to_string(), "cdrom".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "config_drive_raw_hhd"),
        Some(("config_drive".to_string(), "raw_hdd".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "config_drive_vfat"),
        Some(("config_drive".to_string(), "vfat".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "config_drive_types"),
        Some(("config_drive".to_string(), "types".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "config_drive_locations"),
        Some(("config_drive".to_string(), "locations".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "cloudstack_metadata_ip"),
        Some(("cloudstack".to_string(), "metadata_base_url".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "maas_metadata_url"),
        Some(("maas".to_string(), "metadata_base_url".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "maas_oauth_consumer_key"),
        Some(("maas".to_string(), "oauth_consumer_key".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "maas_oauth_consumer_secret"),
        Some(("maas".to_string(), "oauth_consumer_secret".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "maas_oauth_token_key"),
        Some(("maas".to_string(), "oauth_token_key".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "maas_oauth_token_secret"),
        Some(("maas".to_string(), "oauth_token_secret".to_string()))
    );
    assert_eq!(
        config.registry().def_by_key("DEFAULT", "config_drive_raw_hhd").map(|d| d.name),
        Some("raw_hdd")
    );
    assert_eq!(
        config.registry().def_by_key("DEFAULT", "san_policy").map(|d| d.opt_type),
        Some(OptType::Str)
    );
}

#[test]
fn test_ini_parsing_basic_and_groups() {
    let config = Config::new();
    config
        .apply_ini_str(
            r#"
[DEFAULT]
username = cloud-user
groups = Administrators, sudo
retry_count = 9
retry_count_interval = 0.25
allow_reboot = no
mtu_use_dhcp_config = off
enable_automatic_updates = true
local_scripts_path = C:\scripts

[ec2]
metadata_base_url = https://ec2.example/
add_metadata_private_ip_route = false
https_ca_bundle = /etc/ssl/ca.pem

[packet]
https_allow_insecure = yes

[config_drive]
types = vfat
locations = hdd, partition
"#,
            "test.ini",
        )
        .unwrap();

    assert_eq!(config.get_str("DEFAULT", "username"), Some("cloud-user".into()));
    assert_eq!(
        config.get_list("DEFAULT", "groups"),
        Some(vec!["Administrators".to_string(), "sudo".to_string()])
    );
    assert_eq!(config.get_int("DEFAULT", "retry_count"), 9);
    assert_eq!(config.get_float("DEFAULT", "retry_count_interval"), 0.25);
    assert!(!config.get_bool("DEFAULT", "allow_reboot"));
    assert!(!config.get_bool("DEFAULT", "mtu_use_dhcp_config"));
    assert_eq!(config.get_opt_bool("DEFAULT", "enable_automatic_updates"), Some(true));
    assert_eq!(config.get_str("DEFAULT", "local_scripts_path"), Some("C:\\scripts".into()));
    assert_eq!(
        config.get_str("ec2", "metadata_base_url"),
        Some("https://ec2.example/".into())
    );
    assert!(!config.get_bool("ec2", "add_metadata_private_ip_route"));
    assert_eq!(config.get_str("ec2", "https_ca_bundle"), Some("/etc/ssl/ca.pem".into()));
    assert!(config.get_bool("packet", "https_allow_insecure"));
    assert_eq!(config.get_list("config_drive", "types"), Some(vec!["vfat".into()]));
    assert_eq!(
        config.get_list("config_drive", "locations"),
        Some(vec!["hdd".to_string(), "partition".to_string()])
    );
}

#[test]
fn test_ini_comments_colons_and_continuations() {
    let config = Config::new();
    config
        .apply_ini_str(
            "# comment\n; another comment\n\n[DEFAULT]\nusername: alice\nplugins = one,\n  two,\n  three\n",
            "test.ini",
        )
        .unwrap();
    assert_eq!(config.get_str("DEFAULT", "username"), Some("alice".into()));
    assert_eq!(
        config.get_list_or_empty("DEFAULT", "plugins"),
        vec!["one", "two", "three"]
    );

    // A later duplicate key overrides an earlier one.
    let config = Config::new();
    config
        .apply_ini_str("[DEFAULT]\nusername = first\nusername = second\n", "dup.ini")
        .unwrap();
    assert_eq!(config.get_str("DEFAULT", "username"), Some("second".into()));

    // Option names in files are case-insensitive (configparser lowercases).
    let mixed = Config::new();
    mixed
        .apply_ini_str(
            "[DEFAULT]\nAllow_Reboot = false\n[ec2]\nMetadata_Base_Url = http://x/\n",
            "mixed.ini",
        )
        .unwrap();
    assert!(!mixed.get_bool("DEFAULT", "allow_reboot"));
    assert_eq!(
        mixed.get_str("ec2", "metadata_base_url"),
        Some("http://x/".into())
    );
}

#[test]
fn test_deprecated_ini_options() {
    let config = Config::new();
    config
        .apply_ini_str(
            r#"
[DEFAULT]
ec2_metadata_base_url = http://old-ec2/
ec2_add_metadata_private_ip_route = no
config_drive_cdrom = false
config_drive_raw_hhd = false
config_drive_vfat = false
config_drive_types = vfat
config_drive_locations = partition
cloudstack_metadata_ip = http://cs.example/
maas_metadata_url = http://maas.example/
maas_oauth_consumer_key = ck
maas_oauth_consumer_secret = cs
maas_oauth_token_key = tk
maas_oauth_token_secret = ts
"#,
            "legacy.ini",
        )
        .unwrap();

    assert_eq!(
        config.get_str("ec2", "metadata_base_url"),
        Some("http://old-ec2/".into())
    );
    assert!(!config.get_bool("ec2", "add_metadata_private_ip_route"));
    assert!(!config.get_bool("config_drive", "cdrom"));
    assert!(!config.get_bool("config_drive", "raw_hdd"));
    assert!(!config.get_bool("config_drive", "vfat"));
    assert_eq!(config.get_list("config_drive", "types"), Some(vec!["vfat".into()]));
    assert_eq!(
        config.get_list("config_drive", "locations"),
        Some(vec!["partition".into()])
    );
    assert_eq!(
        config.get_str("cloudstack", "metadata_base_url"),
        Some("http://cs.example/".into())
    );
    assert_eq!(
        config.get_str("maas", "metadata_base_url"),
        Some("http://maas.example/".into())
    );
    assert_eq!(config.get_str("maas", "oauth_consumer_key"), Some("ck".into()));
    assert_eq!(config.get_str("maas", "oauth_consumer_secret"), Some("cs".into()));
    assert_eq!(config.get_str("maas", "oauth_token_key"), Some("tk".into()));
    assert_eq!(config.get_str("maas", "oauth_token_secret"), Some("ts".into()));
}

#[test]
fn test_ini_validation_errors() {
    let config = Config::new();
    assert!(config
        .apply_ini_str("[DEFAULT]\nunknown_option = 1\n", "x.ini")
        .is_err());
    assert!(config
        .apply_ini_str("[unknown_group]\nfoo = 1\n", "x.ini")
        .is_err());
    assert!(config
        .apply_ini_str("[DEFAULT]\nallow_reboot = maybe\n", "x.ini")
        .is_err());
    assert!(config
        .apply_ini_str("[DEFAULT]\nretry_count = abc\n", "x.ini")
        .is_err());
    assert!(config
        .apply_ini_str("[DEFAULT]\nretry_count_interval = xyz\n", "x.ini")
        .is_err());
    assert!(config
        .apply_ini_str("[DEFAULT]\nsan_policy = Invalid\n", "x.ini")
        .is_err());
    assert!(config
        .apply_ini_str("[DEFAULT]\nfirst_logon_behaviour = sometimes\n", "x.ini")
        .is_err());
    assert!(config.apply_ini_str("[DEFAULT]\nbadline\n", "x.ini").is_err());
    assert!(config
        .apply_ini_str("[DEFAULT]\n  orphan_continuation\n", "x.ini")
        .is_err());
}

#[test]
fn test_cli_options_and_negation() {
    let config = Config::new();
    let args: Vec<String> = [
        "--ec2.metadata-base-url",
        "http://cli-ec2/",
        "--noallow-reboot",
        "--retry-count=7",
        "--groups",
        "g1,g2",
        "--plugins",
        "p1",
        "--plugins",
        "p2",
        "--packet.https_allow_insecure=true",
        "--noreset_service_password",
        "--config_drive.types=iso,partition",
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    assert_eq!(config.parse_cli(&args).unwrap(), CliAction::Run);
    assert_eq!(
        config.get_str("ec2", "metadata_base_url"),
        Some("http://cli-ec2/".into())
    );
    assert!(!config.get_bool("DEFAULT", "allow_reboot"));
    assert_eq!(config.get_int("DEFAULT", "retry_count"), 7);
    assert_eq!(
        config.get_list("DEFAULT", "groups"),
        Some(vec!["g1".to_string(), "g2".to_string()])
    );
    assert_eq!(
        config.get_list("DEFAULT", "plugins"),
        Some(vec!["p1".to_string(), "p2".to_string()])
    );
    assert!(config.get_bool("packet", "https_allow_insecure"));
    assert!(!config.get_bool("DEFAULT", "reset_service_password"));
    assert_eq!(
        config.get_list("config_drive", "types"),
        Some(vec!["iso".to_string(), "partition".to_string()])
    );
}

#[test]
fn test_cli_boolean_explicit_and_legacy_plugin_alias() {
    let config = Config::new();
    config
        .parse_cli(&[
            "--allow_reboot=false".to_string(),
            "--window".to_string(),
        ])
        .err()
        .expect("unknown positional option must fail");

    let config = Config::new();
    let args = vec![
        "--allow_reboot=false".to_string(),
        "--noallow_reboot".to_string(),
        "--debug".to_string(),
    ];
    assert_eq!(config.parse_cli(&args).unwrap(), CliAction::Run);
    assert!(!config.get_bool("DEFAULT", "allow_reboot"));
    assert!(config.get_bool("DEFAULT", "debug"));
}

#[test]
fn test_cli_actions() {
    let config = Config::new();
    assert_eq!(config.parse_cli(&["--help".to_string()]).unwrap(), CliAction::Help);
    assert_eq!(
        config.parse_cli(&["--version".to_string()]).unwrap(),
        CliAction::Version
    );
    assert_eq!(
        config.parse_cli(&["--generate-config".to_string()]).unwrap(),
        CliAction::GenerateConfig(None)
    );
    assert_eq!(
        config
            .parse_cli(&["--generate-config".to_string(), "out.conf".to_string()])
            .unwrap(),
        CliAction::GenerateConfig(Some("out.conf".to_string()))
    );
    assert_eq!(
        config
            .parse_cli(&["--generate-config=/tmp/x.conf".to_string()])
            .unwrap(),
        CliAction::GenerateConfig(Some("/tmp/x.conf".to_string()))
    );
    assert_eq!(config.parse_cli(&["-h".to_string()]).unwrap(), CliAction::Help);
}

#[test]
fn test_cli_errors() {
    let config = Config::new();
    assert!(config.parse_cli(&["--unknown-option".to_string()]).is_err());
    assert!(config.parse_cli(&["--retry-count".to_string()]).is_err());
    assert!(config.parse_cli(&["--retry-count=abc".to_string()]).is_err());
    assert!(config.parse_cli(&["--config-file".to_string()]).is_err());
    assert!(config.parse_cli(&["--config-dir".to_string()]).is_err());
    assert!(config.parse_cli(&["positional".to_string()]).is_err());
    assert!(config.parse_cli(&["-x".to_string()]).is_err());
    assert!(config.parse_cli(&["--san_policy=bogus".to_string()]).is_err());
}

#[test]
fn test_config_files_and_cli_override_order() {
    let dir = tempfile::tempdir().unwrap();
    let file1 = dir.path().join("10-base.conf");
    let file2 = dir.path().join("20-extra.conf");
    std::fs::write(
        &file1,
        "[DEFAULT]\nusername = from-file\nretry_count = 11\n[ec2]\nmetadata_base_url = http://file/\n",
    )
    .unwrap();
    std::fs::write(&file2, "[DEFAULT]\nretry_count = 12\n").unwrap();
    std::fs::write(dir.path().join("ignored.txt"), "[DEFAULT]\nusername = bad\n").unwrap();

    let config = Config::new();
    let args = vec![
        "--retry-count=3".to_string(),
        "--config-dir".to_string(),
        dir.path().to_string_lossy().to_string(),
    ];
    assert_eq!(config.parse_cli(&args).unwrap(), CliAction::Run);
    assert_eq!(
        config.get_str("DEFAULT", "username"),
        Some("from-file".into())
    );
    // Directory files are applied in sorted order; CLI overrides them.
    assert_eq!(config.get_int("DEFAULT", "retry_count"), 3);
    assert_eq!(
        config.get_str("ec2", "metadata_base_url"),
        Some("http://file/".into())
    );

    let config = Config::new();
    let args = vec![
        "--config-file".to_string(),
        file1.to_string_lossy().to_string(),
    ];
    config.parse_cli(&args).unwrap();
    assert_eq!(config.get_int("DEFAULT", "retry_count"), 11);

    let missing = vec![
        "--config-file".to_string(),
        dir.path().join("missing.conf").to_string_lossy().to_string(),
    ];
    assert!(Config::new().parse_cli(&missing).is_err());
}

#[test]
fn test_overrides_and_clear() {
    let config = Config::new();
    config
        .apply_ini_str("[DEFAULT]\nusername = loaded\n", "x.ini")
        .unwrap();
    config.set_override_str("DEFAULT", "username", "override").unwrap();
    assert_eq!(config.get_str("DEFAULT", "username"), Some("override".into()));
    config.clear_override("DEFAULT", "username");
    assert_eq!(config.get_str("DEFAULT", "username"), Some("loaded".into()));
    config.clear_override("DEFAULT", "username");
    assert_eq!(config.get_str("DEFAULT", "username"), Some("loaded".into()));

    config.set_override_bool("DEFAULT", "allow_reboot", false).unwrap();
    assert!(!config.get_bool("DEFAULT", "allow_reboot"));
    config.set_override_int("DEFAULT", "retry_count", 42).unwrap();
    assert_eq!(config.get_int("DEFAULT", "retry_count"), 42);
    config
        .set_override_float("DEFAULT", "retry_count_interval", 0.5)
        .unwrap();
    assert_eq!(config.get_float("DEFAULT", "retry_count_interval"), 0.5);
    config
        .set_override_list("DEFAULT", "groups", &["g1", "g2"])
        .unwrap();
    assert_eq!(
        config.get_list("DEFAULT", "groups"),
        Some(vec!["g1".to_string(), "g2".to_string()])
    );

    // Alias override applies to the canonical key.
    config
        .set_override_str("DEFAULT", "ec2_add_metadata_private_ip_route", "false")
        .unwrap();
    assert!(!config.get_bool("ec2", "add_metadata_private_ip_route"));

    // Type mismatch and unknown options fail.
    assert!(config
        .set_override("DEFAULT", "retry_count", ConfigValue::Bool(Some(true)))
        .is_err());
    assert!(config
        .set_override_bool("DEFAULT", "no_such_option", true)
        .is_err());
    assert!(config
        .set_override_str("DEFAULT", "san_policy", "invalid")
        .is_err());
    config.clear_all_overrides();
    assert_eq!(config.get_int("DEFAULT", "retry_count"), 5);
}

#[test]
fn test_missing_getters_are_safe() {
    let config = Config::new();
    assert_eq!(config.get_value("DEFAULT", "nope"), None);
    assert_eq!(config.get_bool("DEFAULT", "nope"), false);
    assert_eq!(config.get_int("DEFAULT", "nope"), 0);
    assert_eq!(config.get_float("DEFAULT", "nope"), 0.0);
    assert_eq!(config.get_str("DEFAULT", "nope"), None);
    assert_eq!(config.get_list("DEFAULT", "nope"), None);
    assert_eq!(config.get_list_or_empty("DEFAULT", "nope"), Vec::<String>::new());
    assert_eq!(config.opt_type("DEFAULT", "nope"), None);
    assert_eq!(config.opt_type("DEFAULT", "retry_count"), Some(OptType::Int));
    // Wrong typed getter falls back to a safe default.
    assert_eq!(config.get_int("DEFAULT", "username"), 0);
    assert_eq!(config.get_str("DEFAULT", "retry_count"), None);
    assert_eq!(config.get_bool("DEFAULT", "username"), false);
    assert_eq!(config.get_opt_bool("DEFAULT", "allow_reboot"), Some(true));
}

#[test]
fn test_generated_sample_config_roundtrips_to_defaults() {
    let config = Config::new();
    let sample = config.generate_sample_config();
    assert!(sample.contains("[DEFAULT]"));
    for group in [
        "azure",
        "config_drive",
        "cloudstack",
        "ec2",
        "gce",
        "maas",
        "nocloud",
        "openstack",
        "oraclecloud",
        "ovf",
        "packet",
        "vmwareguestinfo",
    ] {
        assert!(sample.contains(&format!("[{group}]")), "missing group {group}");
    }
    assert!(sample.contains("#allow_reboot = true"));
    assert!(sample.contains("#mtools_path = <None>"));
    assert!(sample.contains("# (boolean value)"));
    assert!(sample.contains("# Possible values:"));

    // Uncomment every concrete (non-None) option line and parse the result.
    let mut uncommented = String::new();
    let re = regex_lite_option_line();
    for line in sample.lines() {
        if let Some(name) = option_line_name(line) {
            let value = &line[1 + name.len() + 3..];
            if value == "<None>" {
                continue;
            }
            uncommented.push_str(line.trim_start_matches('#'));
            uncommented.push('\n');
        } else {
            uncommented.push_str(line);
            uncommented.push('\n');
        }
    }
    let _ = re;
    let loaded = Config::new();
    loaded.apply_ini_str(&uncommented, "sample.conf").unwrap();

    let defs = &config.registry().defs;
    let mut checked = 0usize;
    for def in defs {
        if def.default.is_none() {
            continue;
        }
        let expected = def.default.clone();
        let actual = loaded.get_value(def.group, def.name);
        // INI values are trimmed on read (like configparser), so string
        // defaults with trailing whitespace compare equal after trimming.
        let matches = actual.as_ref() == Some(&expected)
            || match (&actual, &expected) {
                (Some(ConfigValue::Str(Some(a))), ConfigValue::Str(Some(e))) => {
                    a == e.trim_end()
                }
                _ => false,
            };
        assert!(
            matches,
            "roundtrip mismatch for {}.{} (sample value {})",
            def.group,
            def.name,
            def.default.sample_string()
        );
        checked += 1;
    }
    assert!(checked > 50);
}

fn regex_lite_option_line() -> () {}

/// Return the option name if `line` is a generated `#name = value` line.
fn option_line_name(line: &str) -> Option<&str> {
    let rest = line.strip_prefix('#')?;
    let (name, _) = rest.split_once(" = ")?;
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return None;
    }
    Some(name)
}

#[test]
fn test_oslo_log_options_hyphen_and_underscore_compat() {
    let config = Config::new();
    config
        .apply_ini_str(
            "[DEFAULT]\nlog-file = /tmp/cb.log\nlog-dir = /var/log\nuse-syslog = yes\nlog-rotate-interval = 7\n",
            "oslo.ini",
        )
        .unwrap();
    assert_eq!(config.get_str("DEFAULT", "log_file"), Some("/tmp/cb.log".into()));
    assert_eq!(config.get_str("DEFAULT", "log_dir"), Some("/var/log".into()));
    assert!(config.get_bool("DEFAULT", "use_syslog"));
    assert_eq!(config.get_int("DEFAULT", "log_rotate_interval"), 7);
    assert_eq!(
        config.get_list("DEFAULT", "default_log_levels").unwrap().len(),
        20
    );

    // Deprecated names are accepted and mapped to the canonical options.
    let deprecated = Config::new();
    deprecated
        .apply_ini_str("[DEFAULT]\nlogfile = /tmp/old.log\nlogdir = /old/dir\n", "old.ini")
        .unwrap();
    assert_eq!(deprecated.get_str("DEFAULT", "log_file"), Some("/tmp/old.log".into()));
    assert_eq!(deprecated.get_str("DEFAULT", "log_dir"), Some("/old/dir".into()));

    // CLI accepts both hyphen and underscore spellings.
    let config = Config::new();
    config
        .parse_cli(&[
            "--log-file=/tmp/cli.log".to_string(),
            "--log_dir".to_string(),
            "/var/log/cb".to_string(),
            "--use-json".to_string(),
            "--rate-limit-interval".to_string(),
            "3".to_string(),
        ])
        .unwrap();
    assert_eq!(config.get_str("DEFAULT", "log_file"), Some("/tmp/cli.log".into()));
    assert_eq!(config.get_str("DEFAULT", "log_dir"), Some("/var/log/cb".into()));
    assert!(config.get_bool("DEFAULT", "use_json"));
    assert_eq!(config.get_int("DEFAULT", "rate_limit_interval"), 3);

    // Deprecated names logfile/logdir still resolve.
    assert_eq!(
        config.registry().resolve("DEFAULT", "logfile"),
        Some(("DEFAULT".to_string(), "log_file".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "logdir"),
        Some(("DEFAULT".to_string(), "log_dir".to_string()))
    );
    assert_eq!(
        config.registry().resolve("DEFAULT", "log-config"),
        Some(("DEFAULT".to_string(), "log_config_append".to_string()))
    );
    assert_eq!(config.get_str("DEFAULT", "log_date_format"), Some("%Y-%m-%d %H:%M:%S".into()));
    assert_eq!(config.get_str("DEFAULT", "log_rotation_type"), Some("none".into()));
    assert_eq!(config.get_int("DEFAULT", "max_logfile_count"), 30);
    assert!(!config.get_bool("DEFAULT", "fatal_deprecations"));
    assert!(!config.get_bool("DEFAULT", "use_stderr"));
    assert_eq!(
        config.get_str("DEFAULT", "instance_format"),
        Some("[instance: %(uuid)s] ".into())
    );
    assert_eq!(
        config.get_str("DEFAULT", "rate_limit_except_level"),
        Some("CRITICAL".into())
    );
}

#[test]
fn test_config_value_helpers() {
    assert_eq!(ConfigValue::Bool(Some(true)).sample_string(), "true");
    assert_eq!(ConfigValue::Bool(Some(false)).sample_string(), "false");
    assert_eq!(ConfigValue::Bool(None).sample_string(), "false");
    assert_eq!(ConfigValue::Int(Some(-3)).sample_string(), "-3");
    assert_eq!(ConfigValue::Int(None).sample_string(), "");
    assert_eq!(ConfigValue::Float(Some(4.0)).sample_string(), "4.0");
    assert_eq!(ConfigValue::Float(Some(1.25)).sample_string(), "1.25");
    assert_eq!(ConfigValue::Float(None).sample_string(), "");
    assert_eq!(
        ConfigValue::Str(Some("abc".into())).sample_string(),
        "abc"
    );
    assert_eq!(ConfigValue::Str(None).sample_string(), "");
    assert_eq!(
        ConfigValue::List(Some(vec!["a".into(), "b".into()])).sample_string(),
        "a,b"
    );
    assert_eq!(ConfigValue::List(None).sample_string(), "");
    assert!(ConfigValue::Bool(None).is_none());
    assert!(!ConfigValue::Bool(Some(false)).is_none());
    assert_eq!(ConfigValue::List(None).opt_type(), OptType::List);
    assert_eq!(ConfigValue::Float(Some(1.0)).opt_type(), OptType::Float);
    assert_eq!(ConfigValue::Str(None).opt_type(), OptType::Str);
    assert_eq!(ConfigValue::Int(None).opt_type(), OptType::Int);
}

#[test]
fn test_make_config_helper_sets_retry_interval() {
    let config = common::make_config();
    assert_eq!(config.get_float("DEFAULT", "retry_count_interval"), 0.0);
    // Mutating one config does not leak into another (no global state).
    let other = Config::new();
    assert_eq!(other.get_float("DEFAULT", "retry_count_interval"), 4.0);
}

#[test]
fn test_loaded_values_map_multiple_sections() {
    let config = Config::new();
    let mut values: HashMap<(&str, &str), Option<ConfigValue>> = HashMap::new();
    values.insert(("azure", "transport_cert_store_name"), None);
    config
        .apply_ini_str(
            "[azure]\ntransport_cert_store_name = My Store\n[ovf]\nns = ovfns\n",
            "x.ini",
        )
        .unwrap();
    assert_eq!(
        config.get_str("azure", "transport_cert_store_name"),
        Some("My Store".into())
    );
    assert_eq!(config.get_str("ovf", "ns"), Some("ovfns".into()));
}
