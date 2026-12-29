//! End-to-end smoke test running the compiled binary against a NoCloud config
//! drive directory prepared in a temporary folder.

use std::process::Command;

#[test]
fn test_binary_nocloud_cloud_config_write_files() {
    let drive = tempfile::tempdir().unwrap();
    let drive_path = drive.path().to_path_buf();
    let out_dir = tempfile::tempdir().unwrap();
    let target = out_dir.path().join("from-userdata.txt");

    std::fs::write(
        drive_path.join("meta-data"),
        "instance-id: e2e-iid\nlocal-hostname: e2e-host\n",
    )
    .unwrap();
    std::fs::write(
        drive_path.join("user-data"),
        format!(
            "#cloud-config\nwrite_files:\n- path: {}\n  content: e2e-content\n",
            target.display()
        ),
    )
    .unwrap();
    std::fs::write(drive_path.join("network-config"), "version: 2\nethernets: {}\n").unwrap();

    let config_path = out_dir.path().join("cloudbase-init.conf");
    std::fs::write(
        &config_path,
        "[DEFAULT]\n\
         metadata_services = cloudbaseinit.metadata.services.nocloudservice.NoCloudConfigDriveService\n\
         plugins = cloudbaseinit.plugins.common.userdata.UserDataPlugin\n\
         stop_service_on_exit = false\n\
         allow_reboot = false\n\
         check_latest_version = false\n\
         metadata_report_provisioning_started = false\n\
         metadata_report_provisioning_completed = false\n\
         debug = true\n",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_cloudbase-init"))
        .arg("--config-file")
        .arg(&config_path)
        .env("CLOUDBASE_INIT_CONFIG_DRIVE_ROOT", &drive_path)
        .output()
        .expect("run cloudbase-init binary");

    assert!(
        output.status.success(),
        "binary failed: status={:?}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "e2e-content");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Metadata service loaded: 'NoCloudConfigDriveService'"), "{stderr}");
    assert!(stderr.contains("Plugins execution done"), "{stderr}");
    // The config drive cleanup removed the temporary copy, not the source.
    assert!(drive_path.join("meta-data").exists());
}

#[test]
fn test_binary_cli_help_version_and_bad_args() {
    let bin = env!("CARGO_BIN_EXE_cloudbase-init");
    let help = Command::new(bin).arg("--help").output().unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--config-file"));

    let version = Command::new(bin).arg("--version").output().unwrap();
    assert!(version.status.success());
    assert_eq!(String::from_utf8_lossy(&version.stdout).trim(), "cloudbase-init 1.1.10");

    let bad = Command::new(bin).arg("--not-a-real-option").output().unwrap();
    assert!(!bad.status.success());
    assert_eq!(bad.status.code(), Some(2));
}
