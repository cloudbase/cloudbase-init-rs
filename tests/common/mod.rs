//! Shared test helpers: an in-memory `OsUtils` mock and common fixtures.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use cloudbaseinit::conf::Config;
use cloudbaseinit::exception::{CloudbaseError, Result};
use cloudbaseinit::metadata::services::base::{
    MetadataService, ServerCertificateInfo, ServiceCore, VmAgentProvisioningData,
    WinrmListenerConfig,
};
use cloudbaseinit::metadata::services::http::{HttpClient, MockHttpClient};
use cloudbaseinit::models::network::{NetworkDetails, NetworkDetailsV2};
use cloudbaseinit::osutils::base::{
    OsUtils, PageFile, ProcessOutput, LOGON32_LOGON_BATCH, SERVICE_START_MODE_AUTOMATIC,
    SERVICE_START_MODE_MANUAL, SERVICE_STATUS_RUNNING, SERVICE_STATUS_STOPPED,
};
use cloudbaseinit::utils::hostname as hostname_utils;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticConfigCall {
    pub name: String,
    pub address: String,
    pub prefix: String,
    pub gateway: Option<String>,
    pub dns: Vec<String>,
}

pub struct MockOsUtils {
    pub platform: Mutex<String>,
    pub os_version: Mutex<(u32, u32, u32)>,
    pub config_values: Mutex<HashMap<(Option<String>, String), String>>,
    pub calls: Mutex<Vec<String>>,
    pub users: Mutex<HashSet<String>>,
    pub groups: Mutex<HashSet<String>>,
    pub user_homes: Mutex<HashMap<String, String>>,
    pub password_override: Mutex<Option<String>>,
    pub max_password_length: Mutex<usize>,
    pub fail_groups: Mutex<HashSet<String>>,
    pub adapters: Mutex<Vec<(String, String)>>,
    pub adapter_names_by_mac: Mutex<HashMap<String, String>>,
    pub dhcp_hosts: Mutex<Vec<(String, String, String)>>,
    pub static_config_calls: Mutex<Vec<StaticConfigCall>>,
    pub static_config_reboot: Mutex<bool>,
    pub rename_calls: Mutex<Vec<(String, String)>>,
    pub enable_adapter_calls: Mutex<Vec<(String, bool)>>,
    pub mtu_calls: Mutex<Vec<(String, u32)>>,
    pub team_calls: Mutex<Vec<String>>,
    pub process_outputs: Mutex<HashMap<String, ProcessOutput>>,
    pub default_process_code: Mutex<i32>,
    pub executed_commands: Mutex<Vec<(Vec<String>, bool)>>,
    pub powershell_calls: Mutex<Vec<(String, bool)>>,
    pub logical_drives: Mutex<Vec<String>>,
    pub cdrom_drives: Mutex<Vec<String>>,
    pub physical_disks: Mutex<Vec<String>>,
    pub volumes: Mutex<Vec<String>>,
    pub volume_labels: Mutex<HashMap<String, String>>,
    pub mount_points: Mutex<HashMap<String, Vec<String>>>,
    pub page_files: Mutex<Vec<PageFile>>,
    pub rtc_utc: Mutex<bool>,
    pub ntp_hosts: Mutex<Vec<String>>,
    pub timezone: Mutex<Option<String>>,
    pub next_logon_users: Mutex<Vec<String>>,
    pub trim_enabled: Mutex<Option<bool>>,
    pub logon_sessions: Mutex<Vec<(String, String, Option<String>, Option<i32>)>>,
    pub closed_tokens: Mutex<Vec<usize>>,
    pub reset_credentials: Mutex<Option<(String, String, String)>>,
    pub current_user: Mutex<(String, String)>,
    pub executed_as_user: Mutex<Vec<(usize, Vec<String>)>>,
    pub reboot_calls: Mutex<u32>,
    pub terminate_calls: Mutex<u32>,
    pub wait_boot_calls: Mutex<u32>,
    pub service_status: Mutex<HashMap<String, String>>,
    pub service_start_mode: Mutex<HashMap<String, String>>,
    pub existing_services: Mutex<HashSet<String>>,
    pub items_not_found_mounts: Mutex<HashSet<String>>,
    pub next_token: Mutex<usize>,
    pub custom_bools: Mutex<HashMap<String, bool>>,
}

impl Default for MockOsUtils {
    fn default() -> Self {
        Self::new()
    }
}

impl MockOsUtils {
    pub fn new() -> Self {
        Self {
            platform: Mutex::new("linux".to_string()),
            os_version: Mutex::new((10, 0, 0)),
            config_values: Mutex::new(HashMap::new()),
            calls: Mutex::new(Vec::new()),
            users: Mutex::new(HashSet::new()),
            groups: Mutex::new(HashSet::new()),
            user_homes: Mutex::new(HashMap::new()),
            password_override: Mutex::new(None),
            max_password_length: Mutex::new(20),
            fail_groups: Mutex::new(HashSet::new()),
            adapters: Mutex::new(Vec::new()),
            adapter_names_by_mac: Mutex::new(HashMap::new()),
            dhcp_hosts: Mutex::new(Vec::new()),
            static_config_calls: Mutex::new(Vec::new()),
            static_config_reboot: Mutex::new(false),
            rename_calls: Mutex::new(Vec::new()),
            enable_adapter_calls: Mutex::new(Vec::new()),
            mtu_calls: Mutex::new(Vec::new()),
            team_calls: Mutex::new(Vec::new()),
            process_outputs: Mutex::new(HashMap::new()),
            default_process_code: Mutex::new(0),
            executed_commands: Mutex::new(Vec::new()),
            powershell_calls: Mutex::new(Vec::new()),
            logical_drives: Mutex::new(Vec::new()),
            cdrom_drives: Mutex::new(Vec::new()),
            physical_disks: Mutex::new(Vec::new()),
            volumes: Mutex::new(Vec::new()),
            volume_labels: Mutex::new(HashMap::new()),
            mount_points: Mutex::new(HashMap::new()),
            page_files: Mutex::new(Vec::new()),
            rtc_utc: Mutex::new(false),
            ntp_hosts: Mutex::new(Vec::new()),
            timezone: Mutex::new(None),
            next_logon_users: Mutex::new(Vec::new()),
            trim_enabled: Mutex::new(None),
            logon_sessions: Mutex::new(Vec::new()),
            closed_tokens: Mutex::new(Vec::new()),
            reset_credentials: Mutex::new(None),
            current_user: Mutex::new((String::new(), String::new())),
            executed_as_user: Mutex::new(Vec::new()),
            reboot_calls: Mutex::new(0),
            terminate_calls: Mutex::new(0),
            wait_boot_calls: Mutex::new(0),
            service_status: Mutex::new(HashMap::new()),
            service_start_mode: Mutex::new(HashMap::new()),
            existing_services: Mutex::new(HashSet::new()),
            items_not_found_mounts: Mutex::new(HashSet::new()),
            next_token: Mutex::new(1),
            custom_bools: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_platform(&self, platform: &str) {
        *self.platform.lock().unwrap() = platform.to_string();
    }

    pub fn set_os_version(&self, major: u32, minor: u32, build: u32) {
        *self.os_version.lock().unwrap() = (major, minor, build);
    }

    pub fn add_user(&self, name: &str) {
        self.users.lock().unwrap().insert(name.to_string());
    }

    pub fn set_home(&self, user: &str, home: &str) {
        self.user_homes
            .lock()
            .unwrap()
            .insert(user.to_string(), home.to_string());
    }

    pub fn set_password(&self, password: &str) {
        *self.password_override.lock().unwrap() = Some(password.to_string());
    }

    pub fn add_adapter(&self, name: &str, mac: &str) {
        self.adapters
            .lock()
            .unwrap()
            .push((name.to_string(), mac.to_string()));
        self.adapter_names_by_mac
            .lock()
            .unwrap()
            .insert(mac.to_string(), name.to_string());
    }

    pub fn add_process_output(&self, command: &str, out: &[u8], err: &[u8], code: i32) {
        self.process_outputs.lock().unwrap().insert(
            command.to_string(),
            (out.to_vec(), err.to_vec(), code),
        );
    }

    pub fn record_call(&self, call: &str) {
        self.calls.lock().unwrap().push(call.to_string());
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    pub fn set_default_process_code(&self, code: i32) {
        *self.default_process_code.lock().unwrap() = code;
    }

    pub fn set_volume_label(&self, drive: &str, label: &str) {
        self.volume_labels
            .lock()
            .unwrap()
            .insert(drive.to_string(), label.to_string());
    }
}

impl OsUtils for MockOsUtils {
    fn platform(&self) -> &'static str {
        // Trait returns &'static str; map known test platforms to statics.
        match self.platform.lock().unwrap().as_str() {
            "win32" => "win32",
            "darwin" => "darwin",
            "freebsd" => "freebsd",
            _ => "linux",
        }
    }

    fn reboot(&self) -> Result<()> {
        *self.reboot_calls.lock().unwrap() += 1;
        Ok(())
    }

    fn user_exists(&self, username: &str) -> Result<bool> {
        Ok(self.users.lock().unwrap().contains(username))
    }

    fn generate_random_password(&self, length: usize) -> Result<String> {
        if let Some(password) = self.password_override.lock().unwrap().clone() {
            return Ok(password);
        }
        Ok(format!("Passw0rd!{}", "x".repeat(length.saturating_sub(9))))
    }

    fn execute_process(
        &self,
        args: &[String],
        shell: bool,
        _decode_output: bool,
    ) -> Result<ProcessOutput> {
        self.executed_commands
            .lock()
            .unwrap()
            .push((args.to_vec(), shell));
        let key = args.join(" ");
        if let Some(output) = self.process_outputs.lock().unwrap().get(&key).cloned() {
            return Ok(output);
        }
        Ok((Vec::new(), Vec::new(), *self.default_process_code.lock().unwrap()))
    }

    fn create_user(&self, username: &str, _password: &str) -> Result<()> {
        self.record_call(&format!("create_user:{username}"));
        self.users.lock().unwrap().insert(username.to_string());
        Ok(())
    }

    fn rename_user(&self, username: &str, new_username: &str) -> Result<()> {
        self.rename_calls
            .lock()
            .unwrap()
            .push((username.to_string(), new_username.to_string()));
        Ok(())
    }

    fn set_user_info(
        &self,
        username: &str,
        full_name: Option<&str>,
        disabled: bool,
        expire_interval: Option<i64>,
    ) -> Result<()> {
        self.record_call(&format!(
            "set_user_info:{username}:{full_name:?}:{disabled}:{expire_interval:?}"
        ));
        Ok(())
    }

    fn enum_users(&self) -> Result<Vec<String>> {
        let mut users: Vec<String> = self.users.lock().unwrap().iter().cloned().collect();
        users.sort();
        Ok(users)
    }

    fn is_builtin_admin(&self, username: &str) -> Result<bool> {
        Ok(username.eq_ignore_ascii_case("Administrator"))
    }

    fn set_user_password(
        &self,
        username: &str,
        password: &str,
        password_expires: bool,
    ) -> Result<()> {
        self.record_call(&format!(
            "set_user_password:{username}:{password}:{password_expires}"
        ));
        Ok(())
    }

    fn add_user_to_local_group(&self, username: &str, groupname: &str) -> Result<()> {
        self.record_call(&format!("add_user_to_group:{username}:{groupname}"));
        if self.fail_groups.lock().unwrap().contains(groupname) {
            return Err(CloudbaseError::Os(format!("cannot add to {groupname}")));
        }
        Ok(())
    }

    fn group_exists(&self, group: &str) -> Result<bool> {
        Ok(self.groups.lock().unwrap().contains(group))
    }

    fn create_group(&self, group: &str, _description: Option<&str>) -> Result<()> {
        self.record_call(&format!("create_group:{group}"));
        self.groups.lock().unwrap().insert(group.to_string());
        Ok(())
    }

    fn set_host_name(&self, new_host_name: &str) -> Result<bool> {
        self.record_call(&format!("set_host_name:{new_host_name}"));
        Ok(true)
    }

    fn get_user_home(&self, username: &str) -> Result<Option<String>> {
        Ok(self.user_homes.lock().unwrap().get(username).cloned())
    }

    fn get_network_adapters(&self) -> Result<Vec<(String, String)>> {
        Ok(self.adapters.lock().unwrap().clone())
    }

    fn get_dhcp_hosts_in_use(&self) -> Result<Vec<(String, String, String)>> {
        Ok(self.dhcp_hosts.lock().unwrap().clone())
    }

    fn set_ntp_client_config(&self, ntp_hosts: &[String]) -> Result<()> {
        *self.ntp_hosts.lock().unwrap() = ntp_hosts.to_vec();
        Ok(())
    }

    fn get_network_adapter_name_by_mac_address(&self, mac_address: &str) -> Result<String> {
        Ok(self
            .adapter_names_by_mac
            .lock()
            .unwrap()
            .get(mac_address)
            .cloned()
            .unwrap_or_else(|| mac_address.to_string()))
    }

    fn get_mac_address_by_local_ip(&self, _ip_addr: &str) -> Result<String> {
        Ok("54:ee:75:19:f4:61".to_string())
    }

    fn set_network_adapter_mtu(&self, name: &str, mtu: u32) -> Result<()> {
        self.mtu_calls
            .lock()
            .unwrap()
            .push((name.to_string(), mtu));
        Ok(())
    }

    fn rename_network_adapter(&self, old_name: &str, new_name: &str) -> Result<()> {
        self.rename_calls
            .lock()
            .unwrap()
            .push((old_name.to_string(), new_name.to_string()));
        Ok(())
    }

    fn enable_network_adapter(&self, name: &str, enabled: bool) -> Result<()> {
        self.enable_adapter_calls
            .lock()
            .unwrap()
            .push((name.to_string(), enabled));
        Ok(())
    }

    fn set_static_network_config(
        &self,
        name: &str,
        address: &str,
        prefix_len_or_netmask: &str,
        gateway: Option<&str>,
        dnsnameservers: &[String],
    ) -> Result<bool> {
        self.static_config_calls.lock().unwrap().push(StaticConfigCall {
            name: name.to_string(),
            address: address.to_string(),
            prefix: prefix_len_or_netmask.to_string(),
            gateway: gateway.map(ToString::to_string),
            dns: dnsnameservers.to_vec(),
        });
        Ok(*self.static_config_reboot.lock().unwrap())
    }

    fn create_network_team(
        &self,
        team_name: &str,
        mode: &str,
        load_balancing_algorithm: Option<&str>,
        members: &[String],
        mac_address: Option<&str>,
        primary_nic_name: Option<&str>,
        primary_nic_vlan_id: Option<u32>,
        lacp_timer: Option<&str>,
    ) -> Result<()> {
        self.team_calls.lock().unwrap().push(format!(
            "create_team:{team_name}:{mode}:{load_balancing_algorithm:?}:{members:?}:{mac_address:?}:{primary_nic_name:?}:{primary_nic_vlan_id:?}:{lacp_timer:?}"
        ));
        Ok(())
    }

    fn add_network_team_nic(&self, team_name: &str, nic_name: &str, vlan_id: u32) -> Result<()> {
        self.team_calls
            .lock()
            .unwrap()
            .push(format!("add_team_nic:{team_name}:{nic_name}:{vlan_id}"));
        Ok(())
    }

    fn set_config_value(&self, name: &str, value: &str, section: Option<&str>) -> Result<()> {
        self.config_values
            .lock()
            .unwrap()
            .insert((section.map(ToString::to_string), name.to_string()), value.to_string());
        Ok(())
    }

    fn get_config_value(&self, name: &str, section: Option<&str>) -> Result<Option<String>> {
        Ok(self
            .config_values
            .lock()
            .unwrap()
            .get(&(section.map(ToString::to_string), name.to_string()))
            .cloned())
    }

    fn wait_for_boot_completion(&self) -> Result<()> {
        *self.wait_boot_calls.lock().unwrap() += 1;
        Ok(())
    }

    fn reset_service_password(&self) -> Result<Option<(String, String, String)>> {
        Ok(self.reset_credentials.lock().unwrap().clone())
    }

    fn terminate(&self) -> Result<()> {
        *self.terminate_calls.lock().unwrap() += 1;
        Ok(())
    }

    fn get_os_version(&self) -> Result<(u32, u32, u32)> {
        Ok(*self.os_version.lock().unwrap())
    }

    fn check_os_version(&self, major: u32, minor: u32, build: u32) -> Result<bool> {
        let current = *self.os_version.lock().unwrap();
        Ok(current >= (major, minor, build))
    }

    fn get_volume_label(&self, drive: &str) -> Result<Option<String>> {
        Ok(self.volume_labels.lock().unwrap().get(drive).cloned())
    }

    fn get_volume_path_names_by_mount_point(&self, mount_point: &str) -> Result<Vec<String>> {
        if self
            .items_not_found_mounts
            .lock()
            .unwrap()
            .contains(mount_point)
        {
            return Err(CloudbaseError::ItemNotFound(mount_point.to_string()));
        }
        Ok(self
            .mount_points
            .lock()
            .unwrap()
            .get(mount_point)
            .cloned()
            .unwrap_or_default())
    }

    fn get_logical_drives(&self) -> Result<Vec<String>> {
        Ok(self.logical_drives.lock().unwrap().clone())
    }

    fn get_cdrom_drives(&self) -> Result<Vec<String>> {
        Ok(self.cdrom_drives.lock().unwrap().clone())
    }

    fn get_physical_disks(&self) -> Result<Vec<String>> {
        Ok(self.physical_disks.lock().unwrap().clone())
    }

    fn get_volumes(&self) -> Result<Vec<String>> {
        Ok(self.volumes.lock().unwrap().clone())
    }

    fn get_maximum_password_length(&self) -> Result<usize> {
        Ok(*self.max_password_length.lock().unwrap())
    }

    fn set_timezone(&self, timezone: &str) -> Result<()> {
        *self.timezone.lock().unwrap() = Some(timezone.to_string());
        Ok(())
    }

    fn change_password_next_logon(&self, username: &str) -> Result<()> {
        self.next_logon_users
            .lock()
            .unwrap()
            .push(username.to_string());
        Ok(())
    }

    fn get_service_status(&self, service_name: &str) -> Result<String> {
        Ok(self
            .service_status
            .lock()
            .unwrap()
            .get(service_name)
            .cloned()
            .unwrap_or_else(|| SERVICE_STATUS_STOPPED.to_string()))
    }

    fn check_service_exists(&self, service_name: &str) -> Result<bool> {
        Ok(self.existing_services.lock().unwrap().contains(service_name))
    }

    fn get_service_start_mode(&self, service_name: &str) -> Result<String> {
        Ok(self
            .service_start_mode
            .lock()
            .unwrap()
            .get(service_name)
            .cloned()
            .unwrap_or_else(|| SERVICE_START_MODE_MANUAL.to_string()))
    }

    fn set_service_start_mode(&self, service_name: &str, start_mode: &str) -> Result<()> {
        self.service_start_mode
            .lock()
            .unwrap()
            .insert(service_name.to_string(), start_mode.to_string());
        self.record_call(&format!("set_service_start_mode:{service_name}:{start_mode}"));
        Ok(())
    }

    fn start_service(&self, service_name: &str) -> Result<()> {
        self.service_status
            .lock()
            .unwrap()
            .insert(service_name.to_string(), SERVICE_STATUS_RUNNING.to_string());
        self.record_call(&format!("start_service:{service_name}"));
        Ok(())
    }

    fn stop_service(&self, service_name: &str, _wait: bool) -> Result<()> {
        self.service_status
            .lock()
            .unwrap()
            .insert(service_name.to_string(), SERVICE_STATUS_STOPPED.to_string());
        self.record_call(&format!("stop_service:{service_name}"));
        Ok(())
    }

    fn delete_service(&self, service_name: &str) -> Result<()> {
        self.existing_services.lock().unwrap().remove(service_name);
        self.record_call(&format!("delete_service:{service_name}"));
        Ok(())
    }

    fn get_current_user(&self) -> Result<(String, String)> {
        Ok(self.current_user.lock().unwrap().clone())
    }

    fn is_real_time_clock_utc(&self) -> Result<bool> {
        Ok(*self.rtc_utc.lock().unwrap())
    }

    fn set_real_time_clock_utc(&self, utc: bool) -> Result<()> {
        *self.rtc_utc.lock().unwrap() = utc;
        self.record_call(&format!("set_rtc_utc:{utc}"));
        Ok(())
    }

    fn enable_trim(&self, enable: bool) -> Result<()> {
        *self.trim_enabled.lock().unwrap() = Some(enable);
        Ok(())
    }

    fn set_path_admin_acls(&self, _path: &str) -> Result<()> {
        Ok(())
    }

    fn take_path_ownership(&self, _path: &str, _username: Option<&str>) -> Result<()> {
        Ok(())
    }

    fn get_default_script_exec_header(&self) -> Result<String> {
        Ok("#!/bin/bash".to_string())
    }

    fn get_page_files(&self) -> Result<Vec<PageFile>> {
        Ok(self.page_files.lock().unwrap().clone())
    }

    fn set_page_files(&self, page_files: &[PageFile]) -> Result<()> {
        *self.page_files.lock().unwrap() = page_files.to_vec();
        Ok(())
    }

    fn create_user_logon_session(
        &self,
        username: &str,
        password: &str,
        domain: Option<&str>,
        logon_type: Option<i32>,
    ) -> Result<usize> {
        self.logon_sessions.lock().unwrap().push((
            username.to_string(),
            password.to_string(),
            domain.map(ToString::to_string),
            logon_type,
        ));
        let mut token = self.next_token.lock().unwrap();
        let value = *token;
        *token += 1;
        Ok(value)
    }

    fn close_user_logon_session(&self, token: usize) -> Result<()> {
        self.closed_tokens.lock().unwrap().push(token);
        Ok(())
    }

    fn execute_process_as_user(&self, token: usize, args: &[String]) -> Result<i32> {
        self.executed_as_user
            .lock()
            .unwrap()
            .push((token, args.to_vec()));
        Ok(7)
    }

    fn execute_powershell_script(
        &self,
        script_path: &str,
        sysnative: bool,
    ) -> Result<ProcessOutput> {
        self.powershell_calls
            .lock()
            .unwrap()
            .push((script_path.to_string(), sysnative));
        let key = format!("powershell:{script_path}:{sysnative}");
        if let Some(output) = self.process_outputs.lock().unwrap().get(&key).cloned() {
            return Ok(output);
        }
        Ok((Vec::new(), Vec::new(), *self.default_process_code.lock().unwrap()))
    }

    fn is_nano_server(&self) -> Result<bool> {
        Ok(*self.custom_bools.lock().unwrap().get("nano").unwrap_or(&false))
    }
}

/// Build a `Config` with a couple of convenient defaults for tests.
pub fn make_config() -> Config {
    let config = Config::new();
    let _ = config.set_override_float("DEFAULT", "retry_count_interval", 0.0);
    config
}

/// Snapshot of the local hostname (used by hostname tests).
pub fn current_hostname() -> String {
    hostname_utils::current_hostname()
}

pub const LOGON32_BATCH: i32 = LOGON32_LOGON_BATCH;
pub const START_AUTOMATIC: &str = SERVICE_START_MODE_AUTOMATIC;

/// Configurable in-memory metadata service used by plugin tests.
pub struct MockService {
    pub core: ServiceCore,
    pub http: std::sync::Arc<MockHttpClient>,
    pub osutils: std::sync::Arc<MockOsUtils>,
    pub host_name: Option<String>,
    pub instance_id: Option<String>,
    pub public_keys: Vec<String>,
    pub admin_username: Option<String>,
    pub admin_password: Option<String>,
    pub user_data: Option<Vec<u8>>,
    pub user_data_error: bool,
    pub network_details: Option<Vec<NetworkDetails>>,
    pub network_details_v2: Option<NetworkDetailsV2>,
    pub can_post_password: bool,
    pub password_is_set: bool,
    pub post_password_result: bool,
    pub posted_passwords: Mutex<Vec<Vec<u8>>>,
    pub can_update_password: bool,
    pub password_changed: bool,
    pub ephemeral_warning: Option<Vec<u8>>,
    pub client_auth_certs: Option<Vec<String>>,
    pub can_post_rdp: bool,
    pub posted_rdp: Mutex<Vec<String>>,
    pub provisioning_events: Mutex<Vec<String>>,
    pub enable_automatic_updates: Option<bool>,
    pub kms_host: Option<String>,
    pub use_avma: Option<bool>,
    pub winrm_listeners: Option<Vec<WinrmListenerConfig>>,
    pub server_certs: Option<Vec<ServerCertificateInfo>>,
    pub vm_agent_data: Option<VmAgentProvisioningData>,
    pub cleanup_calls: std::sync::atomic::AtomicU32,
    pub load_result: bool,
}

impl MockService {
    pub fn new(config: std::sync::Arc<Config>, osutils: std::sync::Arc<MockOsUtils>) -> Self {
        let http = std::sync::Arc::new(MockHttpClient::new());
        let http_dyn: std::sync::Arc<dyn HttpClient> = http.clone();
        let os_dyn: std::sync::Arc<dyn OsUtils> = osutils.clone();
        Self {
            core: ServiceCore::new("MockService", config, http_dyn, os_dyn, false),
            http,
            osutils,
            host_name: None,
            instance_id: None,
            public_keys: Vec::new(),
            admin_username: None,
            admin_password: None,
            user_data: None,
            user_data_error: false,
            network_details: None,
            network_details_v2: None,
            can_post_password: false,
            password_is_set: false,
            post_password_result: true,
            posted_passwords: Mutex::new(Vec::new()),
            can_update_password: false,
            password_changed: false,
            ephemeral_warning: None,
            client_auth_certs: None,
            can_post_rdp: false,
            posted_rdp: Mutex::new(Vec::new()),
            provisioning_events: Mutex::new(Vec::new()),
            enable_automatic_updates: None,
            kms_host: None,
            use_avma: None,
            winrm_listeners: None,
            server_certs: None,
            vm_agent_data: None,
            cleanup_calls: std::sync::atomic::AtomicU32::new(0),
            load_result: true,
        }
    }
}

impl MetadataService for MockService {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn load(&self) -> bool {
        self.load_result
    }

    fn get_raw_data(&self, _path: &str) -> Result<Vec<u8>> {
        Ok(Vec::new())
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        Ok(self.instance_id.clone())
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        Ok(self.host_name.clone())
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        if self.user_data_error {
            return Err(CloudbaseError::NotExistingMetadata);
        }
        Ok(self.user_data.clone())
    }

    fn get_decoded_user_data(&self) -> Result<Option<Vec<u8>>> {
        if self.user_data_error {
            return Err(CloudbaseError::NotExistingMetadata);
        }
        Ok(self.user_data.clone())
    }

    fn get_public_keys(&self) -> Result<Vec<String>> {
        Ok(self.public_keys.clone())
    }

    fn get_network_details(&self) -> Result<Option<Vec<NetworkDetails>>> {
        Ok(self.network_details.clone())
    }

    fn get_network_details_v2(&self) -> Result<Option<NetworkDetailsV2>> {
        Ok(self.network_details_v2.clone())
    }

    fn get_admin_username(&self) -> Result<Option<String>> {
        Ok(self.admin_username.clone())
    }

    fn get_admin_password(&self) -> Result<Option<String>> {
        Ok(self.admin_password.clone())
    }

    fn can_post_password(&self) -> bool {
        self.can_post_password
    }

    fn is_password_set(&self) -> Result<bool> {
        Ok(self.password_is_set)
    }

    fn post_password(&self, enc_password_b64: &[u8]) -> Result<bool> {
        self.posted_passwords
            .lock()
            .unwrap()
            .push(enc_password_b64.to_vec());
        Ok(self.post_password_result)
    }

    fn can_update_password(&self) -> bool {
        self.can_update_password
    }

    fn is_password_changed(&self) -> Result<bool> {
        Ok(self.password_changed)
    }

    fn get_ephemeral_disk_data_loss_warning(&self) -> Result<Vec<u8>> {
        match &self.ephemeral_warning {
            Some(data) => Ok(data.clone()),
            None => Err(CloudbaseError::NotExistingMetadata),
        }
    }

    fn get_client_auth_certs(&self) -> Result<Option<Vec<String>>> {
        Ok(self.client_auth_certs.clone())
    }

    fn can_post_rdp_cert_thumbprint(&self) -> bool {
        self.can_post_rdp
    }

    fn post_rdp_cert_thumbprint(&self, thumbprint: &str) -> Result<()> {
        self.posted_rdp.lock().unwrap().push(thumbprint.to_string());
        Ok(())
    }

    fn get_enable_automatic_updates(&self) -> Result<Option<bool>> {
        Ok(self.enable_automatic_updates)
    }

    fn get_kms_host(&self) -> Result<Option<String>> {
        Ok(self.kms_host.clone())
    }

    fn get_use_avma_licensing(&self) -> Result<Option<bool>> {
        Ok(self.use_avma)
    }

    fn get_winrm_listeners_configuration(&self) -> Result<Option<Vec<WinrmListenerConfig>>> {
        Ok(self.winrm_listeners.clone())
    }

    fn get_server_certs(&self) -> Result<Option<Vec<ServerCertificateInfo>>> {
        Ok(self.server_certs.clone())
    }

    fn get_vm_agent_package_provisioning_data(&self) -> Result<Option<VmAgentProvisioningData>> {
        Ok(self.vm_agent_data.clone())
    }

    fn provisioning_started(&self) -> Result<()> {
        self.provisioning_events.lock().unwrap().push("started".into());
        Ok(())
    }

    fn provisioning_completed(&self) -> Result<()> {
        self.provisioning_events.lock().unwrap().push("completed".into());
        Ok(())
    }

    fn provisioning_failed(&self) -> Result<()> {
        self.provisioning_events.lock().unwrap().push("failed".into());
        Ok(())
    }

    fn cleanup(&self) {
        self.cleanup_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn get_datasource_instance_meta_data(&self) -> Option<Value> {
        None
    }
}

/// Config drive manager that copies a prepared directory into its target path.
pub struct CopyDriveManager {
    pub base: cloudbaseinit::metadata::services::osconfigdrive::base::BaseConfigDriveManager,
    pub source: std::path::PathBuf,
    pub found: bool,
}

impl CopyDriveManager {
    pub fn new(source: std::path::PathBuf, found: bool) -> Self {
        Self {
            base: cloudbaseinit::metadata::services::osconfigdrive::base::BaseConfigDriveManager::new(),
            source,
            found,
        }
    }
}

impl cloudbaseinit::metadata::services::osconfigdrive::base::ConfigDriveManager for CopyDriveManager {
    fn get_config_drive_files(
        &self,
        _drive_label: &str,
        _metadata_file: &str,
        _searched_types: &[String],
        _searched_locations: &[String],
    ) -> bool {
        if self.found {
            let _ = cloudbaseinit::metadata::services::osconfigdrive::base::replace_dir_contents(
                &self.source,
                &self.base.target_path,
            );
        }
        self.found
    }

    fn target_path(&self) -> &std::path::Path {
        &self.base.target_path
    }
}
