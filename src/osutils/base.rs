//! Operating-system abstraction mirrored from `cloudbaseinit.osutils.base`.
//!
//! The Python implementation is a class with methods that raise
//! `NotImplementedError` and two concrete subclasses (`WindowsUtils` and
//! `PosixUtils`).  The Rust port uses a trait with default method bodies; this
//! keeps the same surface while allowing tests to provide small mock
//! implementations that only override what they need.

use std::process::Command;

use rand::RngCore;

use crate::exception::{CloudbaseError, Result};

/// (stdout, stderr, exit_code)
pub type ProcessOutput = (Vec<u8>, Vec<u8>, i32);

/// (volume path, initial size, maximum size)
pub type PageFile = (String, i64, i64);

pub const PROTOCOL_TCP: &str = "TCP";
pub const PROTOCOL_UDP: &str = "UDP";

pub const SERVICE_STATUS_STOPPED: &str = "Stopped";
pub const SERVICE_STATUS_START_PENDING: &str = "Start Pending";
pub const SERVICE_STATUS_STOP_PENDING: &str = "Stop Pending";
pub const SERVICE_STATUS_RUNNING: &str = "Running";
pub const SERVICE_STATUS_CONTINUE_PENDING: &str = "Continue Pending";
pub const SERVICE_STATUS_PAUSE_PENDING: &str = "Pause Pending";
pub const SERVICE_STATUS_PAUSED: &str = "Paused";
pub const SERVICE_STATUS_UNKNOWN: &str = "Unknown";

pub const SERVICE_START_MODE_AUTOMATIC: &str = "Automatic";
pub const SERVICE_START_MODE_MANUAL: &str = "Manual";
pub const SERVICE_START_MODE_DISABLED: &str = "Disabled";

pub const LOGON32_LOGON_INTERACTIVE: i32 = 2;
pub const LOGON32_LOGON_BATCH: i32 = 4;
pub const LOGON32_LOGON_SERVICE: i32 = 5;

/// Generate the base password exactly like `BaseOSUtils.generate_random_password`:
/// base64-encode 256 random bytes, strip `/` and `+`, truncate to `length`.
pub fn generate_random_password_from<R: RngCore + ?Sized>(rng: &mut R, length: usize) -> String {
    use base64::Engine;
    let mut bytes = [0u8; 256];
    rng.fill_bytes(&mut bytes);
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    encoded
        .replace('/', "")
        .replace('+', "")
        .chars()
        .take(length)
        .collect()
}

/// OS utilities contract.  Every method has a default implementation so that
/// mocks and platform implementations only need to override the operations
/// they support.
pub trait OsUtils: Send + Sync {
    fn platform(&self) -> &'static str {
        if cfg!(windows) {
            "win32"
        } else if cfg!(target_os = "macos") {
            "darwin"
        } else {
            "linux"
        }
    }

    fn reboot(&self) -> Result<()> {
        Err(CloudbaseError::NotImplemented("reboot".into()))
    }

    fn user_exists(&self, _username: &str) -> Result<bool> {
        Err(CloudbaseError::NotImplemented("user_exists".into()))
    }

    fn generate_random_password(&self, length: usize) -> Result<String> {
        let mut rng = rand::rngs::OsRng;
        Ok(generate_random_password_from(&mut rng, length))
    }

    fn execute_process(
        &self,
        args: &[String],
        shell: bool,
        _decode_output: bool,
    ) -> Result<ProcessOutput> {
        if args.is_empty() {
            return Err(CloudbaseError::CloudbaseInit(
                "execute_process requires at least one argument".into(),
            ));
        }
        let mut command;
        if shell {
            if cfg!(windows) {
                command = Command::new("cmd");
                command.arg("/C");
                command.arg(args.join(" "));
            } else {
                command = Command::new("/bin/sh");
                command.arg("-c");
                command.arg(args.join(" "));
            }
        } else {
            command = Command::new(&args[0]);
            command.args(&args[1..]);
        }
        let output = command
            .output()
            .map_err(|err| CloudbaseError::Os(err.to_string()))?;
        let code = output
            .status
            .code()
            .unwrap_or_else(|| if output.status.success() { 0 } else { -1 });
        Ok((output.stdout, output.stderr, code))
    }

    fn sanitize_shell_input(&self, _value: &str) -> Result<String> {
        Err(CloudbaseError::NotImplemented("sanitize_shell_input".into()))
    }

    fn create_user(&self, _username: &str, _password: &str) -> Result<()> {
        Err(CloudbaseError::NotImplemented("create_user".into()))
    }

    fn create_user_with_expiry(
        &self,
        username: &str,
        password: &str,
        _password_expires: bool,
    ) -> Result<()> {
        self.create_user(username, password)
    }

    fn rename_user(&self, _username: &str, _new_username: &str) -> Result<()> {
        Err(CloudbaseError::NotImplemented("rename_user".into()))
    }

    fn set_user_info(
        &self,
        _username: &str,
        _full_name: Option<&str>,
        _disabled: bool,
        _expire_interval: Option<i64>,
    ) -> Result<()> {
        Err(CloudbaseError::NotImplemented("set_user_info".into()))
    }

    fn enum_users(&self) -> Result<Vec<String>> {
        Err(CloudbaseError::NotImplemented("enum_users".into()))
    }

    fn is_builtin_admin(&self, _username: &str) -> Result<bool> {
        Err(CloudbaseError::NotImplemented("is_builtin_admin".into()))
    }

    fn set_user_password(
        &self,
        _username: &str,
        _password: &str,
        _password_expires: bool,
    ) -> Result<()> {
        Err(CloudbaseError::NotImplemented("set_user_password".into()))
    }

    fn add_user_to_local_group(&self, _username: &str, _groupname: &str) -> Result<()> {
        Err(CloudbaseError::NotImplemented(
            "add_user_to_local_group".into(),
        ))
    }

    fn group_exists(&self, _group: &str) -> Result<bool> {
        Err(CloudbaseError::NotImplemented("group_exists".into()))
    }

    fn create_group(&self, _group: &str, _description: Option<&str>) -> Result<()> {
        Err(CloudbaseError::NotImplemented("create_group".into()))
    }

    fn set_host_name(&self, _new_host_name: &str) -> Result<bool> {
        Err(CloudbaseError::NotImplemented("set_host_name".into()))
    }

    fn get_user_home(&self, _username: &str) -> Result<Option<String>> {
        Err(CloudbaseError::NotImplemented("get_user_home".into()))
    }

    /// Returns (adapter name, MAC address) pairs.
    fn get_network_adapters(&self) -> Result<Vec<(String, String)>> {
        Err(CloudbaseError::NotImplemented("get_network_adapters".into()))
    }

    /// Returns (adapter name, MAC address, DHCP server host) tuples.
    fn get_dhcp_hosts_in_use(&self) -> Result<Vec<(String, String, String)>> {
        Err(CloudbaseError::NotImplemented(
            "get_dhcp_hosts_in_use".into(),
        ))
    }

    fn set_ntp_client_config(&self, _ntp_hosts: &[String]) -> Result<()> {
        Err(CloudbaseError::NotImplemented("set_ntp_client_config".into()))
    }

    fn get_network_adapter_name_by_mac_address(&self, _mac_address: &str) -> Result<String> {
        Err(CloudbaseError::NotImplemented(
            "get_network_adapter_name_by_mac_address".into(),
        ))
    }

    fn get_mac_address_by_local_ip(&self, _ip_addr: &str) -> Result<String> {
        Err(CloudbaseError::NotImplemented(
            "get_mac_address_by_local_ip".into(),
        ))
    }

    fn set_network_adapter_mtu(&self, _name: &str, _mtu: u32) -> Result<()> {
        Err(CloudbaseError::NotImplemented(
            "set_network_adapter_mtu".into(),
        ))
    }

    fn rename_network_adapter(&self, _old_name: &str, _new_name: &str) -> Result<()> {
        Err(CloudbaseError::NotImplemented(
            "rename_network_adapter".into(),
        ))
    }

    fn enable_network_adapter(&self, _name: &str, _enabled: bool) -> Result<()> {
        Err(CloudbaseError::NotImplemented(
            "enable_network_adapter".into(),
        ))
    }

    fn set_static_network_config(
        &self,
        _name: &str,
        _address: &str,
        _prefix_len_or_netmask: &str,
        _gateway: Option<&str>,
        _dnsnameservers: &[String],
    ) -> Result<bool> {
        Err(CloudbaseError::NotImplemented(
            "set_static_network_config".into(),
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn create_network_team(
        &self,
        _team_name: &str,
        _mode: &str,
        _load_balancing_algorithm: Option<&str>,
        _members: &[String],
        _mac_address: Option<&str>,
        _primary_nic_name: Option<&str>,
        _primary_nic_vlan_id: Option<u32>,
        _lacp_timer: Option<&str>,
    ) -> Result<()> {
        Err(CloudbaseError::NotImplemented("create_network_team".into()))
    }

    fn add_network_team_nic(&self, _team_name: &str, _nic_name: &str, _vlan_id: u32) -> Result<()> {
        Err(CloudbaseError::NotImplemented("add_network_team_nic".into()))
    }

    fn set_config_value(&self, _name: &str, _value: &str, _section: Option<&str>) -> Result<()> {
        Err(CloudbaseError::NotImplemented("set_config_value".into()))
    }

    fn get_config_value(&self, _name: &str, _section: Option<&str>) -> Result<Option<String>> {
        Err(CloudbaseError::NotImplemented("get_config_value".into()))
    }

    fn wait_for_boot_completion(&self) -> Result<()> {
        Ok(())
    }

    /// Reset the service user's password.  Returns (domain, user, password)
    /// or None when no reset is needed.
    fn reset_service_password(&self) -> Result<Option<(String, String, String)>> {
        Ok(None)
    }

    fn terminate(&self) -> Result<()> {
        Ok(())
    }

    fn get_default_gateway(&self) -> Result<(Option<u32>, Option<String>)> {
        Err(CloudbaseError::NotImplemented("get_default_gateway".into()))
    }

    fn check_static_route_exists(&self, _destination: &str) -> Result<bool> {
        Err(CloudbaseError::NotImplemented(
            "check_static_route_exists".into(),
        ))
    }

    fn add_static_route(
        &self,
        _destination: &str,
        _mask: &str,
        _next_hop: &str,
        _interface_index: u32,
        _metric: i32,
    ) -> Result<()> {
        Err(CloudbaseError::NotImplemented("add_static_route".into()))
    }

    fn get_os_version(&self) -> Result<(u32, u32, u32)> {
        Err(CloudbaseError::NotImplemented("get_os_version".into()))
    }

    fn check_os_version(&self, _major: u32, _minor: u32, _build: u32) -> Result<bool> {
        Err(CloudbaseError::NotImplemented("check_os_version".into()))
    }

    fn get_volume_label(&self, _drive: &str) -> Result<Option<String>> {
        Err(CloudbaseError::NotImplemented("get_volume_label".into()))
    }

    fn get_volume_path_names_by_mount_point(&self, _mount_point: &str) -> Result<Vec<String>> {
        Err(CloudbaseError::NotImplemented(
            "get_volume_path_names_by_mount_point".into(),
        ))
    }

    fn get_logical_drives(&self) -> Result<Vec<String>> {
        Err(CloudbaseError::NotImplemented("get_logical_drives".into()))
    }

    fn get_cdrom_drives(&self) -> Result<Vec<String>> {
        Err(CloudbaseError::NotImplemented("get_cdrom_drives".into()))
    }

    fn get_physical_disks(&self) -> Result<Vec<String>> {
        Err(CloudbaseError::NotImplemented("get_physical_disks".into()))
    }

    fn get_volumes(&self) -> Result<Vec<String>> {
        Err(CloudbaseError::NotImplemented("get_volumes".into()))
    }

    fn firewall_create_rule(
        &self,
        _name: &str,
        _port: u32,
        _protocol: &str,
        _allow: bool,
    ) -> Result<()> {
        Err(CloudbaseError::NotImplemented("firewall_create_rule".into()))
    }

    fn firewall_remove_rule(
        &self,
        _name: &str,
        _port: u32,
        _protocol: &str,
        _allow: bool,
    ) -> Result<()> {
        Err(CloudbaseError::NotImplemented("firewall_remove_rule".into()))
    }

    fn get_maximum_password_length(&self) -> Result<usize> {
        Err(CloudbaseError::NotImplemented(
            "get_maximum_password_length".into(),
        ))
    }

    fn set_timezone(&self, _timezone: &str) -> Result<()> {
        Err(CloudbaseError::NotImplemented("set_timezone".into()))
    }

    fn change_password_next_logon(&self, _username: &str) -> Result<()> {
        Err(CloudbaseError::NotImplemented(
            "change_password_next_logon".into(),
        ))
    }

    fn set_service_credentials(
        &self,
        _service_name: &str,
        _username: &str,
        _password: &str,
    ) -> Result<()> {
        Err(CloudbaseError::NotImplemented(
            "set_service_credentials".into(),
        ))
    }

    fn create_service(
        &self,
        _service_name: &str,
        _display_name: &str,
        _path: &str,
        _start_mode: &str,
        _username: Option<&str>,
        _password: Option<&str>,
    ) -> Result<()> {
        Err(CloudbaseError::NotImplemented("create_service".into()))
    }

    fn delete_service(&self, _service_name: &str) -> Result<()> {
        Err(CloudbaseError::NotImplemented("delete_service".into()))
    }

    fn get_service_status(&self, _service_name: &str) -> Result<String> {
        Err(CloudbaseError::NotImplemented("get_service_status".into()))
    }

    fn check_service_exists(&self, _service_name: &str) -> Result<bool> {
        Err(CloudbaseError::NotImplemented("check_service_exists".into()))
    }

    fn get_service_start_mode(&self, _service_name: &str) -> Result<String> {
        Err(CloudbaseError::NotImplemented(
            "get_service_start_mode".into(),
        ))
    }

    fn set_service_start_mode(&self, _service_name: &str, _start_mode: &str) -> Result<()> {
        Err(CloudbaseError::NotImplemented(
            "set_service_start_mode".into(),
        ))
    }

    fn start_service(&self, _service_name: &str) -> Result<()> {
        Err(CloudbaseError::NotImplemented("start_service".into()))
    }

    fn stop_service(&self, _service_name: &str, _wait: bool) -> Result<()> {
        Err(CloudbaseError::NotImplemented("stop_service".into()))
    }

    fn get_service_username(&self, _service_name: &str) -> Result<String> {
        Err(CloudbaseError::NotImplemented("get_service_username".into()))
    }

    /// Returns (domain, username).
    fn get_current_user(&self) -> Result<(String, String)> {
        Err(CloudbaseError::NotImplemented("get_current_user".into()))
    }

    fn is_real_time_clock_utc(&self) -> Result<bool> {
        Err(CloudbaseError::NotImplemented(
            "is_real_time_clock_utc".into(),
        ))
    }

    fn set_real_time_clock_utc(&self, _utc: bool) -> Result<()> {
        Err(CloudbaseError::NotImplemented(
            "set_real_time_clock_utc".into(),
        ))
    }

    fn enable_trim(&self, _enable: bool) -> Result<()> {
        Err(CloudbaseError::NotImplemented("enable_trim".into()))
    }

    fn get_file_version(&self, _path: &str) -> Result<(u32, u32, u32, u32)> {
        Err(CloudbaseError::NotImplemented("get_file_version".into()))
    }

    fn set_path_admin_acls(&self, _path: &str) -> Result<()> {
        Err(CloudbaseError::NotImplemented("set_path_admin_acls".into()))
    }

    fn take_path_ownership(&self, _path: &str, _username: Option<&str>) -> Result<()> {
        Err(CloudbaseError::NotImplemented("take_path_ownership".into()))
    }

    fn get_default_script_exec_header(&self) -> Result<String> {
        Err(CloudbaseError::NotImplemented(
            "get_default_script_exec_header".into(),
        ))
    }

    fn get_page_files(&self) -> Result<Vec<PageFile>> {
        Err(CloudbaseError::NotImplemented("get_page_files".into()))
    }

    fn set_page_files(&self, _page_files: &[PageFile]) -> Result<()> {
        Err(CloudbaseError::NotImplemented("set_page_files".into()))
    }

    fn is_nano_server(&self) -> Result<bool> {
        Ok(false)
    }

    fn create_user_logon_session(
        &self,
        _username: &str,
        _password: &str,
        _domain: Option<&str>,
        _logon_type: Option<i32>,
    ) -> Result<usize> {
        Err(CloudbaseError::NotImplemented(
            "create_user_logon_session".into(),
        ))
    }

    fn close_user_logon_session(&self, _token: usize) -> Result<()> {
        Ok(())
    }

    fn execute_process_as_user(&self, _token: usize, _args: &[String]) -> Result<i32> {
        Err(CloudbaseError::NotImplemented(
            "execute_process_as_user".into(),
        ))
    }

    fn execute_powershell_script(&self, _script_path: &str, _sysnative: bool) -> Result<ProcessOutput> {
        Err(CloudbaseError::NotImplemented(
            "execute_powershell_script".into(),
        ))
    }

    fn execute_system32_process(
        &self,
        args: &[String],
        shell: bool,
        decode_output: bool,
    ) -> Result<ProcessOutput> {
        self.execute_process(args, shell, decode_output)
    }

    fn check_dotnet_is_installed(&self, _version: &str) -> Result<bool> {
        Err(CloudbaseError::NotImplemented(
            "check_dotnet_is_installed".into(),
        ))
    }

    fn is_wow64(&self) -> Result<bool> {
        Ok(false)
    }

    fn get_sysnative_dir(&self) -> Result<String> {
        Err(CloudbaseError::NotImplemented("get_sysnative_dir".into()))
    }
}
