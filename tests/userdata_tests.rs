mod common;

use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use base64::Engine;
use cloudbaseinit::exception::CloudbaseError;
use cloudbaseinit::plugins::common::base::{
    Plugin, PluginContext, PluginResult, SharedData, PLUGIN_EXECUTE_ON_NEXT_BOOT,
    PLUGIN_EXECUTION_DONE,
};
use cloudbaseinit::plugins::common::execcmd::{
    ec2_find_sections, get_plugin_return_value, split_sections, UserDataCommand, NO_REBOOT,
    RET_END, RET_START,
};
use cloudbaseinit::plugins::common::fileexecutils;
use cloudbaseinit::plugins::common::userdata::UserDataPlugin;
use cloudbaseinit::plugins::common::userdataplugins::base::UserDataPlugin as UserDataMimePlugin;
use cloudbaseinit::plugins::common::userdataplugins::cloudconfig::{
    CloudConfigPlugin, CloudConfigPluginExecutor,
};
use cloudbaseinit::plugins::common::userdataplugins::cloudconfigplugins::base::CloudConfigPlugin as CloudConfigSection;
use cloudbaseinit::plugins::common::userdataplugins::cloudconfigplugins::groups::GroupsPlugin;
use cloudbaseinit::plugins::common::userdataplugins::cloudconfigplugins::runcmd::RunCmdPlugin;
use cloudbaseinit::plugins::common::userdataplugins::cloudconfigplugins::set_hostname::SetHostnamePlugin;
use cloudbaseinit::plugins::common::userdataplugins::cloudconfigplugins::set_ntp::SetNtpPlugin;
use cloudbaseinit::plugins::common::userdataplugins::cloudconfigplugins::set_timezone::SetTimezonePlugin;
use cloudbaseinit::plugins::common::userdataplugins::cloudconfigplugins::users::UsersPlugin;
use cloudbaseinit::plugins::common::userdataplugins::cloudconfigplugins::write_files::{
    convert_permissions, decode_steps, process_content, write_file, WriteFilesPlugin,
    BASE64_MIME, DEFAULT_PERMISSIONS, GZIP_MIME,
};
use cloudbaseinit::plugins::common::userdataplugins::factory as ud_factory;
use cloudbaseinit::plugins::common::userdatautils;
use common::{make_config, MockOsUtils, MockService};
use serde_json::json;

fn arc_config() -> Arc<cloudbaseinit::conf::Config> {
    Arc::new(make_config())
}

fn gzip_bytes(data: &[u8]) -> Vec<u8> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

// ---------------------------------------------------------------------------
// UserDataPlugin basics
// ---------------------------------------------------------------------------

#[test]
fn test_user_data_headers() {
    assert_eq!(UserDataPlugin::get_headers(b"fake-user-data").unwrap(), "fake-user-data");
    assert_eq!(
        UserDataPlugin::get_headers(b"Content-Type: multipart/mixed\nboundary=x\n\nbody").unwrap(),
        "Content-Type: multipart/mixed\nboundary=x"
    );
    assert!(matches!(
        UserDataPlugin::get_headers(b""),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("No header could be found")
    ));
    assert!(UserDataPlugin::get_headers(&[0xff, 0xfe]).is_err());
}

#[test]
fn test_user_data_write_userdata_and_save_path() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut shared = SharedData::new();
    let ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("nested/deeper/ud.bin");
    UserDataPlugin::write_userdata(&ctx, b"userdata-bytes", &target).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"userdata-bytes");
    // Overwriting an existing file works (ownership hook + unlink).
    UserDataPlugin::write_userdata(&ctx, b"new-bytes", &target).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"new-bytes");

    // Parent path that exists but is a file raises an error.
    let file_as_dir = dir.path().join("plainfile");
    std::fs::write(&file_as_dir, b"x").unwrap();
    let bad_target = file_as_dir.join("ud.bin");
    assert!(matches!(
        UserDataPlugin::write_userdata(&ctx, b"x", &bad_target),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("exists but it is not a directory")
    ));
    // Deeper path below a file fails with an OS/IO error.
    let deeper = file_as_dir.join("child/ud.bin");
    assert!(UserDataPlugin::write_userdata(&ctx, b"x", &deeper).is_err());

    // Save path helper resolves relative paths to absolute.
    let abs = UserDataPlugin::get_user_data_save_path("relative/file.txt");
    assert!(abs.is_absolute());
    assert!(abs.ends_with("relative/file.txt"));
    let already_abs = UserDataPlugin::get_user_data_save_path("/tmp/absolute.txt");
    assert_eq!(already_abs, Path::new("/tmp/absolute.txt"));
}

#[test]
fn test_user_data_execute_empty_and_error_paths() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut shared = SharedData::new();
    let plugin = UserDataPlugin::new();
    assert_eq!(plugin.name(), "UserDataPlugin");

    // No service -> error.
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    assert!(plugin.execute(&mut ctx).is_err());

    // NotExistingMetadata user data -> done.
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.user_data_error = true;
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(plugin.execute(&mut ctx).unwrap(), PluginResult::execution_done());

    // Missing user data -> done.
    svc.user_data_error = false;
    svc.user_data = None;
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(plugin.execute(&mut ctx).unwrap(), PluginResult::execution_done());

    // Empty user data -> done.
    svc.user_data = Some(Vec::new());
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(plugin.execute(&mut ctx).unwrap(), PluginResult::execution_done());

    // Invalid UTF-8 non-multipart data fails in _get_headers.
    svc.user_data = Some(vec![0xff, 0xfe, 0x00]);
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert!(plugin.execute(&mut ctx).is_err());
}

#[test]
fn test_user_data_execute_saves_and_process_flag() {
    let dir = tempfile::tempdir().unwrap();
    let save_path = dir.path().join("saved-userdata.bin");
    let mut config = make_config();
    config
        .set_override_str(
            "DEFAULT",
            "userdata_save_path",
            &save_path.to_string_lossy(),
        )
        .unwrap();
    config.set_override_bool("DEFAULT", "process_userdata", false).unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.user_data = Some(b"#!/bin/bash\necho hi\n".to_vec());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let plugin = UserDataPlugin::new();
    assert_eq!(plugin.execute(&mut ctx).unwrap(), PluginResult::execution_done());
    assert_eq!(std::fs::read(&save_path).unwrap(), b"#!/bin/bash\necho hi\n");
    // process_userdata=false -> script was not executed.
    assert!(os.executed_commands.lock().unwrap().is_empty());

    // With process_userdata=true the script is executed after saving.
    cfg.set_override_bool("DEFAULT", "process_userdata", true)
        .unwrap();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(plugin.execute(&mut ctx).unwrap(), PluginResult::execution_done());
    let commands = os.executed_commands.lock().unwrap().clone();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].0[0], "bash");
    assert!(!commands[0].1);
}

#[test]
fn test_user_data_non_multipart_pem_unsupported_and_script() {
    let cfg = arc_config();
    let plugin = UserDataPlugin::new();
    let mut shared = SharedData::new();

    // PEM certificate content is recognized and skipped.
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.user_data = Some(b"  -----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n".to_vec());
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(plugin.execute(&mut ctx).unwrap(), PluginResult::execution_done());
    assert!(os.executed_commands.lock().unwrap().is_empty());

    // Unsupported format -> no command, done.
    svc.user_data = Some(b"just some plain text".to_vec());
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(plugin.execute(&mut ctx).unwrap(), PluginResult::execution_done());
    assert!(os.executed_commands.lock().unwrap().is_empty());

    // Script return code in the reboot/next-boot range maps to plugin status.
    svc.user_data = Some(b"#!/bin/bash\nexit 0\n".to_vec());
    os.set_default_process_code(1003);
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = plugin.execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::new(PLUGIN_EXECUTE_ON_NEXT_BOOT, true));

    // Code 1002: next boot without reboot.
    os.set_default_process_code(1002);
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = plugin.execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::new(PLUGIN_EXECUTE_ON_NEXT_BOOT, false));

    // Code 1001: execution done with reboot.
    os.set_default_process_code(1001);
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = plugin.execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::new(PLUGIN_EXECUTION_DONE, true));
}

#[test]
fn test_userdata_utils_command_detection_by_content() {
    // rem cmd -> Shell
    let cmd = userdatautils::get_command_from_data(b"rem cmd\r\necho hi\r\n").unwrap();
    assert_eq!(cmd.args().len(), 1);
    assert!(cmd.args()[0].ends_with(".cmd"));
    // python shebang -> Python
    let py = userdatautils::get_command_from_data(b"#!/usr/bin/env python\nprint(1)\n").unwrap();
    let args = py.args();
    assert_eq!(args[0], "python");
    assert!(args[1].ends_with(".py"));
    // bash shebang -> Bash
    let sh = userdatautils::get_command_from_data(b"#!/bin/sh\necho hi\n").unwrap();
    assert_eq!(sh.args()[0], "bash");
    assert!(sh.args()[1].ends_with(".sh"));
    // powershell markers -> PowershellSysnative / Powershell
    let ps1 = userdatautils::get_command_from_data(b"#ps1\necho hi\n").unwrap();
    assert!(ps1.args()[0].ends_with(".ps1"));
    let ps1_sysnative = userdatautils::get_command_from_data(b"#ps1_sysnative\nx").unwrap();
    assert!(ps1_sysnative.args()[0].ends_with(".ps1"));
    let ps1_x86 = userdatautils::get_command_from_data(b"#ps1_x86\nx").unwrap();
    assert!(ps1_x86.args()[0].ends_with(".ps1"));
    // EC2Config tags -> Ec2Config (no temp args)
    assert!(userdatautils::get_command_from_data(b"<script>echo hi</script>").unwrap().args().is_empty());
    assert!(userdatautils::get_command_from_data(b"<powershell>Get-Date</powershell>").unwrap().args().is_empty());
    assert!(userdatautils::get_command_from_data(b"no recognizable header").is_none());
    assert!(userdatautils::get_command_from_data(b"").is_none());
    // Unknown file extension without content header -> None.
    let dir = tempfile::tempdir().unwrap();
    let txt = dir.path().join("plain.txt");
    std::fs::write(&txt, b"plain content").unwrap();
    assert!(userdatautils::get_command_from_path(&txt).is_none());
    // A known extension resolves by extension alone without checking that the
    // file exists (mirroring the Python implementation).
    let missing = userdatautils::get_command_from_path(&dir.path().join("missing.sh")).unwrap();
    assert_eq!(missing.args()[0], "bash");
    // Unknown extension but missing file -> None (read fails).
    assert!(userdatautils::get_command_from_path(&dir.path().join("missing.txt")).is_none());
}

#[test]
fn test_userdata_utils_command_detection_by_path_and_execution() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        ("job.sh", b"#!/bin/sh\nexit 0\n".as_slice(), "bash"),
        ("job.py", b"print(1)\n".as_slice(), "python"),
    ];
    for (name, content, expected_program) in cases {
        let path = dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        let os = Arc::new(MockOsUtils::new());
        let command = userdatautils::get_command_from_path(&path).unwrap();
        let args = command.args();
        assert_eq!(args[0], expected_program);
        assert_eq!(args[1], path.to_string_lossy());
        command.execute(os.as_ref()).unwrap();
        let executed = os.executed_commands.lock().unwrap().clone();
        assert_eq!(executed[0].0, vec![expected_program.to_string(), path.to_string_lossy().to_string()]);
        assert!(!executed[0].1);
    }

    // .cmd/.exe run through shell=True directly on the path.
    for name in ["job.cmd", "job.exe"] {
        let path = dir.path().join(name);
        std::fs::write(&path, b"rem cmd\necho\n").unwrap();
        let os = Arc::new(MockOsUtils::new());
        let command = userdatautils::get_command_from_path(&path).unwrap();
        assert_eq!(command.args(), vec![path.to_string_lossy().to_string()]);
        command.execute(os.as_ref()).unwrap();
        let executed = os.executed_commands.lock().unwrap().clone();
        assert!(executed[0].1);
    }

    // .ps1 runs via execute_powershell_script with sysnative=true.
    let ps1_path = dir.path().join("job.ps1");
    std::fs::write(&ps1_path, b"Write-Host hi").unwrap();
    let os = Arc::new(MockOsUtils::new());
    let command = userdatautils::get_command_from_path(&ps1_path).unwrap();
    command.execute(os.as_ref()).unwrap();
    assert_eq!(
        os.powershell_calls.lock().unwrap().clone(),
        vec![(ps1_path.to_string_lossy().to_string(), true)]
    );

    // .txt with #ps1_x86 header uses from_data (Powershell, sysnative=false).
    let txt = dir.path().join("job.txt");
    std::fs::write(&txt, b"#ps1_x86\nWrite-Host hi\n").unwrap();
    let os = Arc::new(MockOsUtils::new());
    let command = userdatautils::get_command_from_path(&txt).unwrap();
    command.execute(os.as_ref()).unwrap();
    let calls = os.powershell_calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.ends_with(".ps1"));
    assert!(!calls[0].1);
    drop(command);
    assert!(!Path::new(&calls[0].0).exists());
}

#[test]
fn test_fileexecutils_and_script_execution_codes() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("job.sh");
    std::fs::write(&script, b"#!/bin/sh\nexit 0\n").unwrap();
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.set_default_process_code(7);
    let mut shared = SharedData::new();
    let ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    assert_eq!(fileexecutils::exec_file(&ctx, &script), 7);
    let unknown = dir.path().join("job.txt");
    std::fs::write(&unknown, b"nothing").unwrap();
    assert_eq!(fileexecutils::exec_file(&ctx, &unknown), 0);

    let mut ret = 0;
    {
        // execute_user_data_script with a bash header.
        let mut ctx2 = PluginContext {
            config: &cfg,
            osutils: os.as_ref(),
            service: None,
            shared_data: &mut shared,
        };
        ret = userdatautils::execute_user_data_script(&mut ctx2, b"#!/bin/bash\nexit 7\n");
    }
    assert_eq!(ret, 7);
    let mut shared2 = SharedData::new();
    let mut ctx3 = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared2,
    };
    assert_eq!(userdatautils::execute_user_data_script(&mut ctx3, b"plain text"), 0);
}

// ---------------------------------------------------------------------------
// execcmd
// ---------------------------------------------------------------------------

#[test]
fn test_plugin_return_value_mapping() {
    assert_eq!(get_plugin_return_value(None), PluginResult::new(1, false));
    assert_eq!(get_plugin_return_value(Some(0)), PluginResult::new(1, false));
    assert_eq!(get_plugin_return_value(Some(RET_START as i64)), PluginResult::new(1, true));
    assert_eq!(get_plugin_return_value(Some((RET_START + 1) as i64)), PluginResult::new(2, false));
    assert_eq!(get_plugin_return_value(Some(RET_END as i64)), PluginResult::new(2, true));
    assert_eq!(get_plugin_return_value(Some(1004)), PluginResult::new(1, false));
    assert_eq!(get_plugin_return_value(Some(999)), PluginResult::new(1, false));
    assert_eq!(NO_REBOOT, 0);
    assert_eq!(RET_START, 1001);
    assert_eq!(RET_END, 1003);
}

#[test]
fn test_execcmd_ec2_sections_and_execution() {
    let data = b"<script>\n  echo first  \n</script><script>echo second</script><powershell>Get-Date</powershell>";
    let sections = ec2_find_sections(data);
    assert_eq!(sections.len(), 3);
    assert_eq!(sections[0], (b"echo first".to_vec(), 1));
    assert_eq!(sections[1], (b"echo second".to_vec(), 1));
    assert_eq!(sections[2], (b"Get-Date".to_vec(), 2));
    assert_eq!(split_sections(data).len(), 3);

    // Execute EC2Config commands through the mock OS utils.
    let os = Arc::new(MockOsUtils::new());
    os.set_default_process_code(5);
    let command = UserDataCommand::ec2_config_from_data(b"<script>echo a</script><powershell>Get-Date</powershell>");
    let (out, err, code) = command.execute(os.as_ref()).unwrap();
    assert_eq!(out, b"\n");
    assert_eq!(err, b"\n");
    assert_eq!(code, 10);
    let executed = os.executed_commands.lock().unwrap().clone();
    assert_eq!(executed.len(), 1);
    assert!(executed[0].1); // Shell from_data executes via shell=True
    let ps = os.powershell_calls.lock().unwrap().clone();
    assert_eq!(ps.len(), 1);
    assert!(ps[0].0.ends_with(".ps1"));
    assert!(ps[0].1);
    // Temporary files are removed once the command is dropped.
    drop(command);
    assert!(!Path::new(&executed[0].0[0]).exists());
    assert!(!Path::new(&ps[0].0).exists());

    // Empty EC2 data yields no sections and zero totals.
    let empty = UserDataCommand::ec2_config_from_data(b"<script>   </script>");
    let (out, err, code) = empty.execute(os.as_ref()).unwrap();
    assert_eq!((out.len(), err.len(), code), (0, 0, 0));
}

// ---------------------------------------------------------------------------
// CloudConfig plugin / executor
// ---------------------------------------------------------------------------

#[test]
fn test_cloud_config_plugin_yaml_errors() {
    let cfg = make_config();
    assert!(matches!(
        CloudConfigPluginExecutor::from_yaml(b"a: [unclosed\n  b: : c", &cfg),
        Err(CloudbaseError::CloudConfig(msg)) if msg == "Invalid yaml stream provided."
    ));
    assert!(matches!(
        CloudConfigPluginExecutor::from_yaml(b"", &cfg),
        Err(CloudbaseError::CloudConfig(msg)) if msg == "Empty yaml stream provided."
    ));
    assert!(matches!(
        CloudConfigPluginExecutor::from_yaml(b"null", &cfg),
        Err(CloudbaseError::CloudConfig(msg)) if msg == "Empty yaml stream provided."
    ));
    assert!(matches!(
        CloudConfigPluginExecutor::from_yaml(b"- a\n- b", &cfg),
        Err(CloudbaseError::CloudConfig(_))
    ));
    let executor = CloudConfigPluginExecutor::from_yaml(b"{}", &cfg);
    assert!(executor.is_err()); // empty mapping is falsy like empty YAML

    // UserDataPlugin catches YAML errors and returns done.
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.user_data = Some(b"#cloud-config\na: [broken".to_vec());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(
        UserDataPlugin::new().execute(&mut ctx).unwrap(),
        PluginResult::execution_done()
    );
}

#[test]
fn test_cloud_config_executor_ordering_and_filtering() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("ordered.txt");
    let yaml = format!(
        "timezone: Europe/Bucharest\nntp:\n  servers: [\"pool.ntp.org\"]\nwrite_files:\n- path: {}\n  content: hello-order\nunknown_section: [1]\n",
        target.display()
    );

    let mut config = make_config();
    config
        .set_override_list(
            "DEFAULT",
            "cloud_config_plugins",
            &["write_files", "ntp", "timezone"],
        )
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
    let executor = CloudConfigPluginExecutor::from_yaml(yaml.as_bytes(), &cfg).unwrap();
    assert_eq!(executor.execute(&mut ctx), NO_REBOOT);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "hello-order");
    assert_eq!(os.timezone.lock().unwrap().as_deref(), Some("Europe/Bucharest"));
    assert_eq!(os.ntp_hosts.lock().unwrap().clone(), vec!["pool.ntp.org".to_string()]);

    // Disabled plugins via cloud_config_plugins list are skipped.
    let target2 = dir.path().join("disabled.txt");
    let yaml2 = format!(
        "write_files:\n- path: {}\n  content: nope\nntp:\n  servers: [\"x\"]\ntimezone: UTC\n",
        target2.display()
    );
    let mut config = make_config();
    config
        .set_override_list("DEFAULT", "cloud_config_plugins", &["timezone"])
        .unwrap();
    let cfg = Arc::new(config);
    let os = Arc::new(MockOsUtils::new());
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let executor = CloudConfigPluginExecutor::from_yaml(yaml2.as_bytes(), &cfg).unwrap();
    assert_eq!(executor.execute(&mut ctx), NO_REBOOT);
    assert!(!target2.exists());
    assert!(os.ntp_hosts.lock().unwrap().is_empty());
    assert_eq!(os.timezone.lock().unwrap().as_deref(), Some("UTC"));
}

#[test]
fn test_cloud_config_reboot_and_error_continuation() {
    // A plugin requesting reboot makes the executor return RET_END (1003).
    let yaml = "set_hostname: cb-reboot-host\ntimezone: UTC\n";
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let executor = CloudConfigPluginExecutor::from_yaml(yaml.as_bytes(), &cfg).unwrap();
    assert_eq!(executor.execute(&mut ctx), RET_END);
    assert!(os.calls().contains(&"set_host_name:cb-reboot-host".to_string()));
    assert_eq!(os.timezone.lock().unwrap().as_deref(), Some("UTC"));

    // Invalid value for one plugin logs and continues with the next one.
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("after-error.txt");
    let yaml = format!(
        "set_timezone: 123\nwrite_files:\n- path: {}\n  content: still-written\ntimezone: UTC\n",
        target.display()
    );
    let os = Arc::new(MockOsUtils::new());
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let executor = CloudConfigPluginExecutor::from_yaml(yaml.as_bytes(), &cfg).unwrap();
    assert_eq!(executor.execute(&mut ctx), NO_REBOOT);
    assert_eq!(os.timezone.lock().unwrap().as_deref(), Some("UTC"));
}

#[test]
fn test_userdata_cloud_config_execution_and_template() {
    // Non-multipart #cloud-config that requests reboot.
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.user_data = Some(b"#cloud-config\nset_hostname: cb-u-host\n".to_vec());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = UserDataPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::new(PLUGIN_EXECUTE_ON_NEXT_BOOT, true));
    assert!(os.calls().contains(&"set_host_name:cb-u-host".to_string()));

    // Jinja template rendering using instance data.
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("jinja.txt");
    let template = format!(
        "## template:jinja\n#cloud-config\nwrite_files:\n- path: {}\n  content: \"{{{{ v1.local_hostname }}}}\"\n",
        target.display()
    );
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.host_name = Some("jinja-host".into());
    svc.instance_id = Some("jinja-iid".into());
    svc.user_data = Some(template.into_bytes());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = UserDataPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "jinja-host");
}

#[test]
fn test_cloud_config_plugins_directly() {
    // set_ntp
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let plugin = SetNtpPlugin::new();
    assert!(!plugin.process(&mut ctx, &json!({"servers": ["a"], "pools": ["b"], "enabled": true})).unwrap());
    assert_eq!(os.ntp_hosts.lock().unwrap().clone(), vec!["a".to_string(), "b".to_string()]);
    assert!(!plugin.process(&mut ctx, &json!({"servers": ["c"], "enabled": false})).unwrap());
    assert!(!plugin.process(&mut ctx, &json!({"servers": [], "pools": []})).unwrap());
    assert_eq!(os.ntp_hosts.lock().unwrap().clone(), vec!["a".to_string(), "b".to_string()]);
    assert!(plugin.process(&mut ctx, &json!("bad")).is_err());

    // set_timezone
    let tz = SetTimezonePlugin::new();
    assert!(!tz.process(&mut ctx, &json!("Europe/Paris")).unwrap());
    assert_eq!(os.timezone.lock().unwrap().as_deref(), Some("Europe/Paris"));
    assert!(tz.process(&mut ctx, &json!(123)).is_err());

    // set_hostname
    let host = SetHostnamePlugin::new();
    assert!(host.process(&mut ctx, &json!("new-host")).unwrap());
    assert!(os.calls().contains(&"set_host_name:new-host".to_string()));
    assert!(host.process(&mut ctx, &json!(null)).is_err());

    // runcmd
    let cmd = RunCmdPlugin::new();
    let commands: Vec<Value> = vec![json!("echo one"), json!(["echo", "two"]), json!([1, true])];
    assert_eq!(
        RunCmdPlugin::unify_scripts(&commands, "#!/bin/bash").unwrap(),
        "#!/bin/bash\necho one\necho two\n1 True\n"
    );
    assert!(RunCmdPlugin::unify_scripts(&[json!({"bad": 1})], "#!/bin/bash").is_err());
    os.set_default_process_code(1003);
    assert!(cmd.process(&mut ctx, &json!(["echo hi"])).unwrap());
    os.set_default_process_code(0);
    assert!(!cmd.process(&mut ctx, &json!(["echo hi"])).unwrap());
    assert!(!cmd.process(&mut ctx, &json!([])).unwrap());
    assert!(!cmd.process(&mut ctx, &Value::Null).unwrap());
    assert!(!cmd.process(&mut ctx, &json!("not a list")).unwrap());
    assert!(!cmd.process(&mut ctx, &json!([{"bad": 1}])).unwrap());
}

use serde_json::Value;

// ---------------------------------------------------------------------------
// write_files
// ---------------------------------------------------------------------------

#[test]
fn test_write_files_helpers() {
    assert_eq!(decode_steps(Some("gz")), vec![GZIP_MIME]);
    assert_eq!(decode_steps(Some("gzip")), vec![GZIP_MIME]);
    assert_eq!(decode_steps(Some("b64")), vec![BASE64_MIME]);
    assert_eq!(decode_steps(Some("base64")), vec![BASE64_MIME]);
    assert_eq!(decode_steps(Some("gz+b64")), vec![BASE64_MIME, GZIP_MIME]);
    assert_eq!(decode_steps(Some("gzip+b64")), vec![BASE64_MIME, GZIP_MIME]);
    assert_eq!(decode_steps(Some("gz+base64")), vec![BASE64_MIME, GZIP_MIME]);
    assert_eq!(decode_steps(Some("gzip+base64")), vec![BASE64_MIME, GZIP_MIME]);
    assert_eq!(decode_steps(Some("GZIP+BASE64")), vec![BASE64_MIME, GZIP_MIME]);
    assert!(decode_steps(Some("fake")).is_empty());
    assert!(decode_steps(Some("")).is_empty());
    assert!(decode_steps(None).is_empty());

    for value in [json!(0o644), json!("0644"), json!("0o644"), json!(420), json!(420.1)] {
        assert_eq!(convert_permissions(Some(&value)), 420, "value {value}");
    }
    assert_eq!(convert_permissions(None), DEFAULT_PERMISSIONS);
    assert_eq!(convert_permissions(Some(&json!("invalid"))), DEFAULT_PERMISSIONS);
    assert_eq!(convert_permissions(Some(&json!({"a": 1}))), DEFAULT_PERMISSIONS);

    assert_eq!(
        process_content(&json!("NDI="), Some("b64")).unwrap(),
        b"42"
    );
    assert_eq!(
        process_content(&json!("hello"), None).unwrap(),
        b"hello"
    );
    assert_eq!(
        process_content(&json!("hello"), Some("weird")).unwrap(),
        b"hello"
    );
    let gz = gzip_bytes(b"unzipped text");
    let gz_b64 = base64::engine::general_purpose::STANDARD.encode(&gz);
    assert_eq!(
        process_content(&json!(gz_b64), Some("gz+base64")).unwrap(),
        b"unzipped text"
    );
    let gz_plain = String::from_utf8_lossy(&gz).to_string();
    // Invalid gzip/base64 input logs but keeps the prior value.
    assert_eq!(
        process_content(&json!("!!!notbase64"), Some("b64")).unwrap(),
        b"!!!notbase64"
    );
    assert_eq!(
        process_content(&json!(gz_plain), Some("gz")).unwrap(),
        gz_plain.as_bytes()
    );
    assert!(process_content(&json!(123), None).is_err());

    // Low-level write_file: nested dirs, permissions, append.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested/dir/file.bin");
    assert!(write_file(&path, b"abc", 0o466, false).unwrap());
    assert_eq!(std::fs::read(&path).unwrap(), b"abc");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o466);
    }
    assert!(write_file(&path, b"def", 0o644, true).unwrap());
    assert_eq!(std::fs::read(&path).unwrap(), b"abcdef");
    // A path whose parent is a file returns false after logging.
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, b"x").unwrap();
    assert!(!write_file(&blocker.join("child/file"), b"x", 0o644, false).unwrap());
}

#[test]
fn test_write_files_plugin_process() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let plugin = WriteFilesPlugin::new();
    let dir = tempfile::tempdir().unwrap();
    let p1 = dir.path().join("one.bin");
    let p2 = dir.path().join("two.txt");

    // List of files.
    let data = json!([
        {"path": p1.to_string_lossy(), "content": "NDI=", "encoding": "b64", "permissions": "0o466"},
        {"path": p2.to_string_lossy(), "content": "plain text"},
        {"path": dir.path().join("missing-content").to_string_lossy()},
        "not-a-dict"
    ]);
    assert!(!plugin.process(&mut ctx, &data).unwrap());
    assert_eq!(std::fs::read(&p1).unwrap(), b"42");
    assert_eq!(std::fs::read_to_string(&p2).unwrap(), "plain text");
    assert!(!dir.path().join("missing-content").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&p2).unwrap().permissions().mode() & 0o777, 0o644);
    }

    // Single dictionary with append.
    let append = json!({
        "path": p2.to_string_lossy(),
        "content": " more",
        "append": true
    });
    assert!(!plugin.process(&mut ctx, &append).unwrap());
    assert_eq!(std::fs::read_to_string(&p2).unwrap(), "plain text more");

    // Non list/dict inputs error.
    assert!(plugin.process(&mut ctx, &json!("string")).is_err());
    assert!(plugin.process(&mut ctx, &json!(5)).is_err());
    // Invalid content type errors from process_content.
    let bad = json!({"path": p1.to_string_lossy(), "content": 42});
    assert!(plugin.process(&mut ctx, &bad).is_err());
}

// ---------------------------------------------------------------------------
// groups / users plugins
// ---------------------------------------------------------------------------

#[test]
fn test_groups_plugin() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let plugin = GroupsPlugin::new();
    let data = json!([
        "plain-group",
        {"group-with-users": ["u1", "u2"]},
        {"empty-group": []},
        {"single-string-user": "bob"},
        "",
        42
    ]);
    // Item 42 is invalid -> raises after processing earlier groups.
    let err = plugin.process(&mut ctx, &data).unwrap_err();
    assert!(matches!(err, CloudbaseError::CloudbaseInit(msg) if msg.contains("Unrecognized type")));
    assert!(os.groups.lock().unwrap().contains("plain-group"));
    assert!(os.groups.lock().unwrap().contains("group-with-users"));
    assert!(os.groups.lock().unwrap().contains("empty-group"));
    assert!(os.groups.lock().unwrap().contains("single-string-user"));
    let calls = os.calls();
    assert!(calls.contains(&"add_user_to_group:u1:group-with-users".to_string()));
    assert!(calls.contains(&"add_user_to_group:u2:group-with-users".to_string()));
    assert!(calls.contains(&"add_user_to_group:bob:single-string-user".to_string()));

    // Existing group is kept and users still added.
    let data = json!([{"plain-group": ["u3"]}]);
    assert!(!plugin.process(&mut ctx, &data).unwrap());
    assert!(os.calls().contains(&"add_user_to_group:u3:plain-group".to_string()));

    // Dict input treats keys as group names.
    let os2 = Arc::new(MockOsUtils::new());
    let mut ctx2 = PluginContext {
        config: &cfg,
        osutils: os2.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    assert!(!plugin.process(&mut ctx2, &json!({"dict-group": ["u"]})).unwrap());
    assert!(os2.groups.lock().unwrap().contains("dict-group"));

    // Failures inside group configuration are wrapped in CloudbaseInitException.
    let os3 = Arc::new(MockOsUtils::new());
    os3.fail_groups.lock().unwrap().insert("bad-group".to_string());
    let mut ctx3 = PluginContext {
        config: &cfg,
        osutils: os3.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    assert!(matches!(
        plugin.process(&mut ctx3, &json!([{"bad-group": ["u"]}])),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Group 'bad-group' could not be configured")
    ));
    // Non list/dict input fails.
    assert!(plugin.process(&mut ctx3, &json!("bad")).is_err());
    assert!(plugin.process(&mut ctx3, &json!(1)).is_err());
}

#[test]
fn test_users_plugin_helpers_and_create() {
    let item = json!({
        "groups": "g1, g2",
        "primary_group": ["pg1", "pg2"]
    });
    assert_eq!(UsersPlugin::get_groups(&item), vec!["g1", "g2", "pg1", "pg2"]);
    assert_eq!(UsersPlugin::get_groups(&json!({"groups": ["g1"]})), vec!["g1"]);
    assert_eq!(UsersPlugin::get_groups(&json!({})), Vec::<String>::new());
    assert_eq!(
        UsersPlugin::get_expire_interval(&json!({"expiredate": "2020-01-01"})).unwrap(),
        Some(1577836800)
    );
    assert_eq!(UsersPlugin::get_expire_interval(&json!({})).unwrap(), None);
    assert_eq!(UsersPlugin::get_expire_interval(&json!({"expiredate": 123})).unwrap(), None);
    assert!(UsersPlugin::get_expire_interval(&json!({"expiredate": "not-a-date"})).is_err());
    assert!(UsersPlugin::get_expire_interval(&json!({"expiredate": "2020-13-01"})).is_err());

    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let home = tempfile::tempdir().unwrap();
    os.set_home("alice", &home.path().to_string_lossy());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let plugin = UsersPlugin::new();
    let data = json!([
        {
            "name": "alice",
            "passwd": "secret123",
            "gecos": "Alice Full",
            "expiredate": "2020-01-01",
            "groups": ["g1"],
            "primary_group": "g2",
            "ssh_authorized_keys": ["ssh-rsa ALICE"]
        },
        {"name": "bob", "inactive": true, "no_create_home": true, "primary_group": "pg"},
        {"name": "badpass", "passwd": "012345678901234567890123456789"},
        {"name": "disabledhome", "inactive": true},
        {"gecos": "no name"},
        {"name": ""},
        "not-a-dict"
    ]);
    assert!(!plugin.process(&mut ctx, &data).unwrap());
    assert!(os.users.lock().unwrap().contains("alice"));
    let calls = os.calls();
    assert!(calls.contains(&"create_user:alice".to_string()));
    assert!(calls.contains(&"set_user_info:alice:Some(\"Alice Full\"):false:Some(1577836800)".to_string()));
    assert!(calls.contains(&"add_user_to_group:alice:g1".to_string()));
    assert!(calls.contains(&"add_user_to_group:alice:g2".to_string()));
    assert_eq!(
        std::fs::read_to_string(home.path().join(".ssh/authorized_keys")).unwrap(),
        "ssh-rsa ALICE\n"
    );
    assert_eq!(os.logon_sessions.lock().unwrap().len(), 1);
    // Bob: inactive with no_create_home -> allowed, no logon session.
    assert!(calls.contains(&"create_user:bob".to_string()));
    assert!(calls.contains(&"set_user_info:bob:None:true:None".to_string()));
    // badpass: password > max length (20) -> user not created.
    assert!(!os.users.lock().unwrap().contains("badpass"));
    // disabledhome: inactive without no_create_home -> error, not created.
    assert!(!os.users.lock().unwrap().contains("disabledhome"));
    // Only alice created a logon session.
    assert_eq!(os.logon_sessions.lock().unwrap().len(), 1);

    // Existing user: password reset instead of creation.
    let os2 = Arc::new(MockOsUtils::new());
    os2.add_user("existing");
    let mut ctx2 = PluginContext {
        config: &cfg,
        osutils: os2.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    assert!(!plugin.process(&mut ctx2, &json!([{"name": "existing", "passwd": "pw", "no_create_home": true}])).unwrap());
    assert!(os2.calls().contains(&"set_user_password:existing:pw:false".to_string()));
    assert!(!os2.calls().contains(&"create_user:existing".to_string()));

    // Missing home for public keys -> error logged, process still false.
    let os3 = Arc::new(MockOsUtils::new());
    let mut ctx3 = PluginContext {
        config: &cfg,
        osutils: os3.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    assert!(!plugin.process(&mut ctx3, &json!([{"name": "nohome", "passwd": "pw", "ssh_authorized_keys": ["k"]}])).unwrap());
    assert!(os3.users.lock().unwrap().contains("nohome"));
    // Non list/dict -> error.
    assert!(plugin.process(&mut ctx3, &json!("bad")).is_err());
    assert!(plugin.process(&mut ctx3, &json!(true)).is_err());

    // Dict data: keys are non-dict items and skipped.
    assert!(!plugin.process(&mut ctx3, &json!({"name": {"nested": true}})).unwrap());
}

// ---------------------------------------------------------------------------
// MIME multipart processing through UserDataPlugin
// ---------------------------------------------------------------------------

fn multipart_payload(script_body: &str, cloud_config: Option<&str>, extra_part: Option<&str>) -> Vec<u8> {
    let encoded = base64::engine::general_purpose::STANDARD.encode(script_body.as_bytes());
    let mut raw = String::from(
        "Content-Type: multipart/mixed; boundary=\"BOUND\"\r\nMIME-Version: 1.0\r\n\r\n",
    );
    raw.push_str("--BOUND\r\n");
    raw.push_str("Content-Type: text/x-shellscript\r\n");
    raw.push_str("Content-Disposition: attachment; filename=\"cb-ua-script-test.sh\"\r\n");
    raw.push_str("Content-Transfer-Encoding: base64\r\n\r\n");
    raw.push_str(&encoded);
    raw.push_str("\r\n");
    if let Some(cc) = cloud_config {
        raw.push_str("--BOUND\r\n");
        raw.push_str("Content-Type: text/cloud-config\r\n\r\n");
        raw.push_str(cc);
        raw.push_str("\r\n");
    }
    if let Some(extra) = extra_part {
        raw.push_str("--BOUND\r\n");
        raw.push_str(extra);
        raw.push_str("\r\n");
    }
    raw.push_str("--BOUND--\r\n");
    raw.into_bytes()
}

#[test]
fn test_userdata_multipart_executes_parts() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("multipart.txt");
    let cloud_config = format!(
        "write_files:\n- path: {}\n  content: multi-content\n",
        target.display()
    );
    let payload = multipart_payload("#!/bin/sh\necho hi\n", Some(&cloud_config), None);
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.user_data = Some(payload);
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = UserDataPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::execution_done());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "multi-content");
    let commands = os.executed_commands.lock().unwrap().clone();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].0[0], "bash");
    assert!(commands[0].0[1].ends_with("cb-ua-script-test.sh"));
    // ShellScriptPlugin removes its temporary file in a finally equivalent.
    assert!(!Path::new(&commands[0].0[1]).exists());
}

#[test]
fn test_userdata_multipart_reboot_stops_processing() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("should-not-exist.txt");
    let cloud_config = format!(
        "write_files:\n- path: {}\n  content: never\n",
        target.display()
    );
    let payload = multipart_payload("#!/bin/sh\nexit 1003\n", Some(&cloud_config), None);
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.set_default_process_code(1003);
    let mut svc = MockService::new(cfg.clone(), os.clone());
    svc.user_data = Some(payload);
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    let result = UserDataPlugin::new().execute(&mut ctx).unwrap();
    assert_eq!(result, PluginResult::new(PLUGIN_EXECUTE_ON_NEXT_BOOT, true));
    assert!(!target.exists());
    assert_eq!(os.executed_commands.lock().unwrap().len(), 1);
}

#[test]
fn test_userdata_multipart_error_and_unknown_parts() {
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut svc = MockService::new(cfg.clone(), os.clone());
    let extra = "Content-Type: application/x-unknown\r\n\r\nignored body";
    let payload = multipart_payload("#!/bin/sh\nexit 0\n", None, Some(extra));
    svc.user_data = Some(payload);
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut shared,
    };
    assert_eq!(
        UserDataPlugin::new().execute(&mut ctx).unwrap(),
        PluginResult::execution_done()
    );

    // Shellscript part with no filename: exception is caught per part.
    let raw = concat!(
        "Content-Type: multipart/mixed; boundary=\"B\"\r\n\r\n",
        "--B\r\nContent-Type: text/x-shellscript\r\n\r\n",
        "#!/bin/sh\r\n",
        "--B\r\nContent-Type: text/cloud-boothook\r\n\r\n",
        "boothook content\r\n",
        "--B--\r\n"
    )
    .to_string();
    let os2 = Arc::new(MockOsUtils::new());
    let mut svc2 = MockService::new(cfg.clone(), os2.clone());
    svc2.user_data = Some(raw.into_bytes());
    let mut shared2 = SharedData::new();
    let mut ctx2 = PluginContext {
        config: &cfg,
        osutils: os2.as_ref(),
        service: Some(&svc2),
        shared_data: &mut shared2,
    };
    assert_eq!(
        UserDataPlugin::new().execute(&mut ctx2).unwrap(),
        PluginResult::execution_done()
    );
    assert!(os2.executed_commands.lock().unwrap().is_empty());

    // Part handler content is written to temp and ignored without error.
    let handler_name = format!("cb-handler-test-{}.py", std::process::id());
    let handler_raw = format!(
        "Content-Type: multipart/mixed; boundary=\"B\"\r\n\r\n--B\r\nContent-Type: text/part-handler\r\nContent-Disposition: attachment; filename=\"{}\"\r\n\r\nprint('hi')\r\n--B--\r\n",
        handler_name
    );
    let os3 = Arc::new(MockOsUtils::new());
    let mut svc3 = MockService::new(cfg.clone(), os3);
    svc3.user_data = Some(handler_raw.into_bytes());
    let mut shared3 = SharedData::new();
    let mut ctx3 = PluginContext {
        config: &cfg,
        osutils: svc3.osutils.as_ref(),
        service: Some(&svc3),
        shared_data: &mut shared3,
    };
    assert_eq!(
        UserDataPlugin::new().execute(&mut ctx3).unwrap(),
        PluginResult::execution_done()
    );
    let handler_path = std::env::temp_dir().join(&handler_name);
    assert!(handler_path.exists());
    let _ = std::fs::remove_file(&handler_path);

    // CloudBootHook plugin directly.
    let mime_part = cloudbaseinit::plugins::common::mime::MimePart::parse_message(
        "Content-Type: text/cloud-boothook\n\nhello",
    );
    let mut shared4 = SharedData::new();
    let mut ctx4 = PluginContext {
        config: &cfg,
        osutils: svc3.osutils.as_ref(),
        service: None,
        shared_data: &mut shared4,
    };
    let boothook = cloudbaseinit::plugins::common::userdataplugins::cloudboothook::CloudBootHookPlugin::new();
    assert_eq!(boothook.process(&mut ctx4, &mime_part).unwrap(), None);

    // Unknown userdata plugin class errors from factory.
    let mut config = make_config();
    config
        .set_override_list("DEFAULT", "user_data_plugins", &["bad.Class"])
        .unwrap();
    assert!(ud_factory::load_plugins(&config).is_err());
    let default_map = ud_factory::load_plugins(&make_config()).unwrap();
    assert_eq!(default_map.len(), 6);
    assert!(default_map.contains_key("text/cloud-config"));
    assert!(default_map.contains_key("text/x-shellscript"));
    assert!(default_map.contains_key("multipart/mixed"));
    assert!(default_map.contains_key("text/part-handler"));
    assert!(default_map.contains_key("text/cloud-boothook"));
    assert!(default_map.contains_key("text/x-cfninitdata"));
}

#[test]
fn test_userdata_cloud_config_plugin_trait_methods() {
    // Exercise the CloudConfigPlugin struct through the UserDataPlugin trait
    // methods directly.
    let plugin = CloudConfigPlugin::new();
    assert_eq!(plugin.get_mime_type(), "text/cloud-config");
    let cfg = arc_config();
    let os = Arc::new(MockOsUtils::new());
    let mut shared = SharedData::new();
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut shared,
    };
    let part = cloudbaseinit::plugins::common::mime::MimePart::parse_message(
        "Content-Type: text/cloud-config\n\ntimezone: UTC\n",
    );
    let ret = plugin.process(&mut ctx, &part).unwrap();
    assert_eq!(ret, Some(0));
    assert_eq!(os.timezone.lock().unwrap().as_deref(), Some("UTC"));
    let direct = UserDataMimePlugin::process_non_multipart(&plugin, &mut ctx, b"timezone: UTC\n").unwrap();
    assert_eq!(direct, Some(0));
}
