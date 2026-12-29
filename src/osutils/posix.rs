//! POSIX utilities mirroring `cloudbaseinit.osutils.posix.PosixUtils`.
//!
//! The Python class only overrides `reboot`; the remaining methods raise
//! `NotImplementedError` through the base class.  The Rust port provides a few
//! pragmatic implementations (configuration state, process execution, script
//! headers, host name) so that the service and its common plugins can run on
//! Linux while keeping unsupported operations explicit.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::exception::{CloudbaseError, Result};
use crate::osutils::base::OsUtils;

#[derive(Debug, Default)]
pub struct PosixUtils {
    config_values: Mutex<HashMap<(Option<String>, String), String>>,
}

impl PosixUtils {
    pub fn new() -> Self {
        Self::default()
    }
}

impl OsUtils for PosixUtils {
    fn reboot(&self) -> Result<()> {
        // Mirrors `os.system('reboot')`: failures are not turned into
        // exceptions by the Python implementation.
        let _ = std::process::Command::new("reboot").status();
        Ok(())
    }

    fn create_user(&self, username: &str, _password: &str) -> Result<()> {
        let status = std::process::Command::new("useradd")
            .arg("-m")
            .arg(username)
            .status()
            .map_err(|err| CloudbaseError::Os(err.to_string()))?;
        if status.success() {
            Ok(())
        } else {
            Err(CloudbaseError::Os(format!("useradd failed for {username}")))
        }
    }

    fn user_exists(&self, username: &str) -> Result<bool> {
        let status = std::process::Command::new("id")
            .arg("-u")
            .arg(username)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|err| CloudbaseError::Os(err.to_string()))?;
        Ok(status.success())
    }

    fn set_user_password(
        &self,
        username: &str,
        password: &str,
        _password_expires: bool,
    ) -> Result<()> {
        use std::io::Write;
        let mut child = std::process::Command::new("chpasswd")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .map_err(|err| CloudbaseError::Os(err.to_string()))?;
        if let Some(stdin) = child.stdin.as_mut() {
            writeln!(stdin, "{username}:{password}")
                .map_err(|err| CloudbaseError::Os(err.to_string()))?;
        }
        let status = child
            .wait()
            .map_err(|err| CloudbaseError::Os(err.to_string()))?;
        if status.success() {
            Ok(())
        } else {
            Err(CloudbaseError::Os("chpasswd failed".into()))
        }
    }

    fn group_exists(&self, group: &str) -> Result<bool> {
        let status = std::process::Command::new("getent")
            .arg("group")
            .arg(group)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|err| CloudbaseError::Os(err.to_string()))?;
        Ok(status.success())
    }

    fn create_group(&self, group: &str, _description: Option<&str>) -> Result<()> {
        let status = std::process::Command::new("groupadd")
            .arg(group)
            .status()
            .map_err(|err| CloudbaseError::Os(err.to_string()))?;
        if status.success() {
            Ok(())
        } else {
            Err(CloudbaseError::Os(format!("groupadd failed for {group}")))
        }
    }

    fn add_user_to_local_group(&self, username: &str, groupname: &str) -> Result<()> {
        let status = std::process::Command::new("usermod")
            .arg("-aG")
            .arg(groupname)
            .arg(username)
            .status()
            .map_err(|err| CloudbaseError::Os(err.to_string()))?;
        if status.success() {
            Ok(())
        } else {
            Err(CloudbaseError::Os(format!(
                "usermod failed for {username} / {groupname}"
            )))
        }
    }

    fn get_user_home(&self, username: &str) -> Result<Option<String>> {
        let output = std::process::Command::new("getent")
            .arg("passwd")
            .arg(username)
            .output()
            .map_err(|err| CloudbaseError::Os(err.to_string()))?;
        if !output.status.success() {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&output.stdout);
        Ok(text
            .trim()
            .split(':')
            .nth(5)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string))
    }

    fn set_host_name(&self, new_host_name: &str) -> Result<bool> {
        if let Err(err) = std::fs::write("/etc/hostname", format!("{new_host_name}\n")) {
            return Err(CloudbaseError::Os(err.to_string()));
        }
        let _ = std::process::Command::new("hostname")
            .arg(new_host_name)
            .status();
        Ok(true)
    }

    fn set_config_value(&self, name: &str, value: &str, section: Option<&str>) -> Result<()> {
        let mut values = self
            .config_values
            .lock()
            .map_err(|_| CloudbaseError::Os("config lock poisoned".into()))?;
        values.insert((section.map(ToString::to_string), name.to_string()), value.to_string());
        Ok(())
    }

    fn get_config_value(&self, name: &str, section: Option<&str>) -> Result<Option<String>> {
        let values = self
            .config_values
            .lock()
            .map_err(|_| CloudbaseError::Os("config lock poisoned".into()))?;
        Ok(values
            .get(&(section.map(ToString::to_string), name.to_string()))
            .cloned())
    }

    fn get_current_user(&self) -> Result<(String, String)> {
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .unwrap_or_default();
        Ok((String::new(), user))
    }

    fn get_default_script_exec_header(&self) -> Result<String> {
        Ok("#!/bin/bash".to_string())
    }

    fn generate_random_password(&self, length: usize) -> Result<String> {
        if length < 3 {
            return Err(CloudbaseError::CloudbaseInit(
                "Password can not have less than 3 characters!".into(),
            ));
        }
        let mut rng = rand::rngs::OsRng;
        Ok(crate::osutils::base::generate_random_password_from(
            &mut rng, length,
        ))
    }

    fn get_dhcp_hosts_in_use(&self) -> Result<Vec<(String, String, String)>> {
        // Linux cloud images normally use DHCP; parsing `ip`/`dhclient` state
        // is platform specific.  Returning an empty list mirrors the graceful
        // behaviour callers expect when no DHCP hosts are available.
        Ok(Vec::new())
    }

    fn get_maximum_password_length(&self) -> Result<usize> {
        Ok(20)
    }

    fn set_path_admin_acls(&self, _path: &str) -> Result<()> {
        // POSIX ownership is managed with chown/chmod by the caller when
        // needed; there is no ACL equivalent of the Windows admin ACL helper.
        Ok(())
    }

    fn take_path_ownership(&self, _path: &str, _username: Option<&str>) -> Result<()> {
        Ok(())
    }

    fn is_real_time_clock_utc(&self) -> Result<bool> {
        // /etc/adjtime's third line records UTC or LOCAL.
        match std::fs::read_to_string("/etc/adjtime") {
            Ok(content) => {
                let line = content.lines().nth(2).unwrap_or("").trim();
                Ok(line.eq_ignore_ascii_case("UTC"))
            }
            Err(_) => Ok(false),
        }
    }

    fn set_real_time_clock_utc(&self, utc: bool) -> Result<()> {
        let value = if utc { "UTC" } else { "LOCAL" };
        match std::fs::read_to_string("/etc/adjtime") {
            Ok(content) => {
                let mut lines: Vec<String> = content.lines().map(ToString::to_string).collect();
                if lines.len() >= 3 {
                    lines[2] = value.to_string();
                    let updated = format!("{}\n", lines.join("\n"));
                    std::fs::write("/etc/adjtime", updated)
                        .map_err(|err| CloudbaseError::Os(err.to_string()))?;
                }
                Ok(())
            }
            Err(_) => Ok(()),
        }
    }

    fn get_network_adapters(&self) -> Result<Vec<(String, String)>> {
        // Read interface names and MAC addresses from sysfs.
        let mut adapters = Vec::new();
        if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let mac_path = entry.path().join("address");
                if let Ok(mac) = std::fs::read_to_string(&mac_path) {
                    let mac = mac.trim().to_string();
                    if !mac.is_empty() {
                        adapters.push((name, mac));
                    }
                }
            }
        }
        adapters.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(adapters)
    }
}
