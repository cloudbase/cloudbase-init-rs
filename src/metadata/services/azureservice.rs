//! Mirrors `cloudbaseinit.metadata.services.azureservice`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::{
    HttpBase, MetadataService, ServerCertificateInfo, ServiceCore, VmAgentProvisioningData,
    WinrmListenerConfig,
};
use crate::metadata::services::http::{
    build_full_url, execute_http, map_http_error, merge_headers, HttpClient, HttpRequestError,
};
use crate::osutils::base::OsUtils;
use crate::utils::dhcp;
use crate::utils::encoding;
use crate::utils::xml::{escape_xml_attr, escape_xml_text, XmlElement};

pub const WIRESERVER_DHCP_OPTION: u8 = 245;
pub const WIRE_SERVER_VERSION: &str = "2015-04-05";
pub const WIRE_SERVER_FALLBACK_IP: &str = "168.63.129.16";

pub const GOAL_STATE_STARTED: &str = "Started";

pub const HEALTH_STATE_READY: &str = "Ready";
pub const HEALTH_STATE_NOT_READY: &str = "NotReady";
pub const HEALTH_SUBSTATE_PROVISIONING: &str = "Provisioning";
pub const HEALTH_SUBSTATE_PROVISIONING_FAILED: &str = "ProvisioningFailed";

pub const ROLE_PROPERTY_CERT_THUMB: &str = "CertificateThumbprint";

pub const OVF_ENV_DRIVE_TAG: &str = "E6DA6616-8EC4-48E0-BE93-58CE6ACE3CFB.tag";
pub const OVF_ENV_FILENAME: &str = "ovf-env.xml";
pub const CUSTOM_DATA_FILENAME: &str = "CustomData.bin";
pub const DATALOSS_WARNING_PATH: &str = "$$\\OEM\\DATALOSS_WARNING_README.txt";

pub const DEFAULT_KMS_HOST: &str = "kms.core.windows.net";
pub const XML_DECLARATION: &str = "<?xml version='1.0' encoding='utf-8'?>\n";

#[derive(Debug, Clone)]
pub enum WireResponse {
    Xml(XmlElement),
    Bytes(Vec<u8>),
}

impl WireResponse {
    fn into_xml(self) -> Result<XmlElement> {
        match self {
            WireResponse::Xml(x) => Ok(x),
            WireResponse::Bytes(_) => Err(CloudbaseError::Xml(
                "expected an XML wire server response".to_string(),
            )),
        }
    }
}

pub struct AzureService {
    core: ServiceCore,
    base: HttpBase,
    base_url: Mutex<Option<String>>,
    goal_state: Mutex<Option<XmlElement>>,
    config_set_drive_path: Mutex<Option<String>>,
    ovf_env: Mutex<Option<XmlElement>>,
    headers: Mutex<Vec<(String, String)>>,
    wire_server_endpoint_override: Mutex<Option<String>>,
}

fn join_relative(base_path: &str, name: &str) -> std::path::PathBuf {
    let rel = name.replace('\\', "/");
    Path::new(base_path).join(rel)
}

impl AzureService {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let core = ServiceCore::new("AzureService", config, http, osutils, true);
        let base = HttpBase::new(None, false, None);
        Self {
            core,
            base,
            base_url: Mutex::new(None),
            goal_state: Mutex::new(None),
            config_set_drive_path: Mutex::new(None),
            ovf_env: Mutex::new(None),
            headers: Mutex::new(vec![(
                "x-ms-guest-agent-name".to_string(),
                "cloudbase-init".to_string(),
            )]),
            wire_server_endpoint_override: Mutex::new(None),
        }
    }

    /// Test hook replacing DHCP endpoint discovery.
    pub fn set_wire_server_endpoint_for_tests(&self, endpoint: Option<&str>) {
        if let Ok(mut guard) = self.wire_server_endpoint_override.lock() {
            *guard = endpoint.map(ToString::to_string);
        }
    }

    fn base_url(&self) -> Option<String> {
        self.base_url.lock().ok().and_then(|g| g.clone())
    }

    fn set_base_url(&self, url: Option<String>) {
        if let Ok(mut guard) = self.base_url.lock() {
            *guard = url;
        }
    }

    /// Resolve the WireServer endpoint from a DHCP options provider.
    ///
    /// Mirrors `_get_wire_server_endpoint_address` with parameterized retry
    /// timing so tests can exercise failure paths without sleeping.
    pub fn resolve_wire_server_endpoint<F>(
        mut fetch_options: F,
        max_retries: u32,
        poll_time: Duration,
    ) -> Result<String>
    where
        F: FnMut() -> Option<HashMap<u8, Vec<u8>>>,
    {
        let mut retries = max_retries;
        loop {
            let result: Result<String> = (|| {
                let options = fetch_options().unwrap_or_default();
                let endpoint = options.get(&WIRESERVER_DHCP_OPTION).ok_or_else(|| {
                    CloudbaseError::MetadataNotFound(
                        "Cannot find Azure WireServer endpoint address".to_string(),
                    )
                })?;
                if endpoint.len() != 4 {
                    return Err(CloudbaseError::MetadataNotFound(
                        "Cannot find Azure WireServer endpoint address".to_string(),
                    ));
                }
                Ok(format!(
                    "{}.{}.{}.{}",
                    endpoint[0], endpoint[1], endpoint[2], endpoint[3]
                ))
            })();
            match result {
                Ok(endpoint) => return Ok(endpoint),
                Err(err) => {
                    log::debug!("{err}");
                    if retries == 0 {
                        return Err(err);
                    }
                    if !poll_time.is_zero() {
                        std::thread::sleep(poll_time);
                    }
                    retries -= 1;
                }
            }
        }
    }

    fn get_wire_server_endpoint_address(&self) -> Result<String> {
        if let Ok(guard) = self.wire_server_endpoint_override.lock() {
            if let Some(endpoint) = guard.as_ref() {
                return Ok(endpoint.clone());
            }
        }
        let osutils = self.core.osutils.clone();
        Self::resolve_wire_server_endpoint(
            move || dhcp::get_dhcp_options(osutils.as_ref(), None, &[]),
            75,
            Duration::from_secs(2),
        )
    }

    fn check_version_header(&self) -> Result<()> {
        let has_version = self
            .headers
            .lock()
            .map(|h| h.iter().any(|(k, _)| k.eq_ignore_ascii_case("x-ms-version")))
            .unwrap_or(false);
        if !has_version {
            let versions = self.get_versions()?;
            let supported = versions
                .child("Supported")
                .map(|s| {
                    s.children_named("Version")
                        .iter()
                        .map(|v| v.text.trim().to_string())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if !supported.iter().any(|v| v == WIRE_SERVER_VERSION) {
                return Err(CloudbaseError::MetadataNotFound(format!(
                    "Unsupported Azure WireServer version: {WIRE_SERVER_VERSION}"
                )));
            }
            if let Ok(mut headers) = self.headers.lock() {
                headers.push(("x-ms-version".to_string(), WIRE_SERVER_VERSION.to_string()));
            }
        }
        Ok(())
    }

    fn get_versions(&self) -> Result<XmlElement> {
        self.wire_server_request("?comp=Versions", None, None, true)?
            .into_xml()
    }

    fn wire_server_request(
        &self,
        path: &str,
        data_xml: Option<&[u8]>,
        headers: Option<&[(String, String)]>,
        parse_xml: bool,
    ) -> Result<WireResponse> {
        if self.base_url().filter(|u| !u.is_empty()).is_none() {
            return Err(CloudbaseError::CloudbaseInit(
                "Azure WireServer base url not set".to_string(),
            ));
        }
        let mut all_headers = self.headers.lock().map(|h| h.clone()).unwrap_or_default();
        if data_xml.is_some() {
            all_headers = merge_headers(
                &all_headers,
                &[(
                    "Content-Type".to_string(),
                    "text/xml; charset=utf-8".to_string(),
                )],
            );
        }
        if let Some(extra) = headers {
            all_headers = merge_headers(&all_headers, extra);
        }

        let data = self.core.exec_with_retry(|| {
            self.http_request(path, data_xml, Some(&all_headers), None)
                .map_err(|err| map_http_error(err, false))
        })?;

        if parse_xml {
            let text = encoding::get_as_string(Some(&data)).ok_or_else(|| {
                CloudbaseError::CloudbaseInit("wire server response could not be decoded".into())
            })?;
            Ok(WireResponse::Xml(XmlElement::parse(&text)?))
        } else {
            Ok(WireResponse::Bytes(data))
        }
    }

    pub fn get_health_report_xml(
        &self,
        state: &str,
        sub_status: Option<&str>,
        description: Option<&str>,
    ) -> Result<Vec<u8>> {
        let incarnation = self.get_incarnation()?;
        let container_id = self.get_container_id()?;
        let role_instance_id = self.get_role_instance_id()?;

        let mut xml = String::from(XML_DECLARATION);
        xml.push_str("<Health><GoalStateIncarnation>");
        xml.push_str(&escape_xml_text(&incarnation));
        xml.push_str("</GoalStateIncarnation><Container><ContainerId>");
        xml.push_str(&escape_xml_text(&container_id));
        xml.push_str("</ContainerId><RoleInstanceList><Role><InstanceId>");
        xml.push_str(&escape_xml_text(&role_instance_id));
        xml.push_str("</InstanceId><Health><State>");
        xml.push_str(&escape_xml_text(state));
        xml.push_str("</State>");
        if let Some(sub_status) = sub_status {
            xml.push_str("<Details><SubStatus>");
            xml.push_str(&escape_xml_text(sub_status));
            xml.push_str("</SubStatus>");
            match description {
                Some(description) => {
                    xml.push_str("<Description>");
                    xml.push_str(&escape_xml_text(description));
                    xml.push_str("</Description>");
                }
                None => xml.push_str("<Description />"),
            }
            xml.push_str("</Details>");
        }
        xml.push_str("</Health></Role></RoleInstanceList></Container></Health>");
        Ok(xml.into_bytes())
    }

    pub fn get_role_properties_xml(&self, properties: &[(String, String)]) -> Result<Vec<u8>> {
        let container_id = self.get_container_id()?;
        let role_instance_id = self.get_role_instance_id()?;
        let mut xml = String::from(XML_DECLARATION);
        xml.push_str("<RoleProperties><Container><ContainerId>");
        xml.push_str(&escape_xml_text(&container_id));
        xml.push_str("</ContainerId><RoleInstances><RoleInstance><Id>");
        xml.push_str(&escape_xml_text(&role_instance_id));
        xml.push_str("</Id><Properties>");
        for (name, value) in properties {
            xml.push_str("<Property name=\"");
            xml.push_str(&escape_xml_attr(name));
            xml.push_str("\" value=\"");
            xml.push_str(&escape_xml_attr(value));
            xml.push_str("\" />");
        }
        xml.push_str("</Properties></RoleInstance></RoleInstances></Container></RoleProperties>");
        Ok(xml.into_bytes())
    }

    fn get_goal_state(&self, force_update: bool) -> Result<XmlElement> {
        let needs_fetch = force_update
            || self
                .goal_state
                .lock()
                .map(|g| g.is_none())
                .unwrap_or(true);
        if needs_fetch {
            let response = self
                .wire_server_request("machine?comp=goalstate", None, None, true)?
                .into_xml()?;
            let goal_state = if response.name.eq_ignore_ascii_case("GoalState") {
                response
            } else {
                response
                    .child("GoalState")
                    .cloned()
                    .ok_or_else(|| CloudbaseError::Xml("GoalState element missing".into()))?
            };
            if let Ok(mut guard) = self.goal_state.lock() {
                *guard = Some(goal_state);
            }
        }
        let goal_state = self
            .goal_state
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .ok_or_else(|| CloudbaseError::Xml("GoalState missing".into()))?;
        let expected_state = goal_state
            .child("Machine")
            .and_then(|m| m.child_text("ExpectedState"))
            .unwrap_or_default();
        if expected_state != GOAL_STATE_STARTED {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "Invalid machine expected state: {expected_state}"
            )));
        }
        Ok(goal_state)
    }

    fn get_incarnation(&self) -> Result<String> {
        let goal_state = self.get_goal_state(false)?;
        goal_state
            .child_text("Incarnation")
            .ok_or_else(|| CloudbaseError::Xml("Incarnation missing".into()))
    }

    fn get_container_id(&self) -> Result<String> {
        let goal_state = self.get_goal_state(false)?;
        goal_state
            .child("Container")
            .and_then(|c| c.child_text("ContainerId"))
            .ok_or_else(|| CloudbaseError::Xml("ContainerId missing".into()))
    }

    fn get_role_instance_config(&self) -> Result<XmlElement> {
        let goal_state = self.get_goal_state(false)?;
        let role_instance = goal_state
            .child("Container")
            .and_then(|c| c.child("RoleInstanceList"))
            .and_then(|l| l.child("RoleInstance"))
            .ok_or_else(|| CloudbaseError::Xml("RoleInstance missing".into()))?;
        role_instance
            .child("Configuration")
            .cloned()
            .ok_or_else(|| CloudbaseError::Xml("Configuration missing".into()))
    }

    fn get_role_instance_id(&self) -> Result<String> {
        let goal_state = self.get_goal_state(false)?;
        goal_state
            .child("Container")
            .and_then(|c| c.child("RoleInstanceList"))
            .and_then(|l| l.child("RoleInstance"))
            .and_then(|r| r.child_text("InstanceId"))
            .ok_or_else(|| CloudbaseError::Xml("Role InstanceId missing".into()))
    }

    fn post_health_status(
        &self,
        state: &str,
        sub_status: Option<&str>,
        description: Option<&str>,
    ) -> Result<()> {
        let health_report_xml = self.get_health_report_xml(state, sub_status, description)?;
        log::debug!("Health data: {}", String::from_utf8_lossy(&health_report_xml));
        self.wire_server_request(
            "machine?comp=health",
            Some(&health_report_xml),
            None,
            false,
        )?;
        Ok(())
    }

    fn post_role_properties(&self, properties: &[(String, String)]) -> Result<()> {
        let role_properties_xml = self.get_role_properties_xml(properties)?;
        log::debug!(
            "Role properties data: {}",
            String::from_utf8_lossy(&role_properties_xml)
        );
        self.wire_server_request(
            "machine?comp=roleProperties",
            Some(&role_properties_xml),
            None,
            false,
        )?;
        Ok(())
    }

    #[allow(dead_code)]
    fn config_url_from_config(&self, field: &str) -> Result<String> {
        let config = self.get_role_instance_config()?;
        config.child_text(field).ok_or_else(|| {
            CloudbaseError::Xml(format!("{field} not found in role configuration"))
        })
    }

    #[allow(dead_code)]
    fn get_hosting_environment(&self) -> Result<WireResponse> {
        let url = self.config_url_from_config("HostingEnvironmentConfig")?;
        self.wire_server_request(&url, None, None, true)
    }

    #[allow(dead_code)]
    fn get_shared_config(&self) -> Result<WireResponse> {
        let url = self.config_url_from_config("SharedConfig")?;
        self.wire_server_request(&url, None, None, true)
    }

    #[allow(dead_code)]
    fn get_extensions_config(&self) -> Result<WireResponse> {
        let url = self.config_url_from_config("ExtensionsConfig")?;
        self.wire_server_request(&url, None, None, true)
    }

    #[allow(dead_code)]
    fn get_full_config(&self) -> Result<WireResponse> {
        let url = self.config_url_from_config("FullConfig")?;
        self.wire_server_request(&url, None, None, true)
    }

    /// Retrieve certificates stored for this role.  Requires Windows CryptoAPI
    /// for PKCS#7 decoding; when no certificates are configured an empty list
    /// is returned on all platforms.
    pub fn get_server_certs(&self) -> Result<Option<Vec<ServerCertificateInfo>>> {
        let config = self.get_role_instance_config()?;
        if config.child("Certificates").is_none() {
            return Ok(Some(Vec::new()));
        }
        Err(CloudbaseError::UnsupportedPlatform(
            "Azure server certificate retrieval requires Windows CryptoAPI".to_string(),
        ))
    }

    fn get_config_set_drive_path(&self) -> Result<String> {
        if let Ok(guard) = self.config_set_drive_path.lock() {
            if let Some(path) = guard.as_ref() {
                return Ok(path.clone());
            }
        }
        let base_paths = self.core.osutils.get_logical_drives()?;
        let mut found: Option<String> = None;
        for base_path in base_paths {
            let tag_path = Path::new(&base_path).join(OVF_ENV_DRIVE_TAG);
            if tag_path.exists() {
                found = Some(base_path);
            }
        }
        match found {
            Some(path) => {
                if let Ok(mut guard) = self.config_set_drive_path.lock() {
                    *guard = Some(path.clone());
                }
                Ok(path)
            }
            None => Err(CloudbaseError::ItemNotFound(format!(
                "No drive containing file {OVF_ENV_DRIVE_TAG} could be found"
            ))),
        }
    }

    fn get_ovf_env_path(&self) -> Result<String> {
        let base_path = self.get_config_set_drive_path()?;
        let ovf_env_path = Path::new(&base_path).join(OVF_ENV_FILENAME);
        if !ovf_env_path.exists() {
            return Err(CloudbaseError::ItemNotFound(format!(
                "ovf-env path does not exist: {}",
                ovf_env_path.display()
            )));
        }
        log::debug!("ovs-env path: {}", ovf_env_path.display());
        Ok(ovf_env_path.to_string_lossy().to_string())
    }

    pub fn get_ovf_env(&self) -> Result<XmlElement> {
        if let Ok(guard) = self.ovf_env.lock() {
            if let Some(env) = guard.as_ref() {
                return Ok(env.clone());
            }
        }
        let path = self.get_ovf_env_path()?;
        let xml = std::fs::read_to_string(&path)?;
        let env = XmlElement::parse(&xml)?;
        if let Ok(mut guard) = self.ovf_env.lock() {
            *guard = Some(env.clone());
        }
        Ok(env)
    }

    fn win_prov_conf_set(&self) -> Result<XmlElement> {
        let ovf_env = self.get_ovf_env()?;
        let environment = ovf_env
            .child_or_self("Environment")
            .ok_or_else(|| CloudbaseError::Xml("Environment element missing".into()))?;
        let prov_section = environment
            .child("wa_ProvisioningSection")
            .ok_or_else(|| CloudbaseError::Xml("wa_ProvisioningSection missing".into()))?;
        prov_section
            .child("WindowsProvisioningConfigurationSet")
            .cloned()
            .ok_or_else(|| {
                CloudbaseError::Xml("WindowsProvisioningConfigurationSet missing".into())
            })
    }

    fn platform_settings(&self) -> Result<XmlElement> {
        let ovf_env = self.get_ovf_env()?;
        let environment = ovf_env
            .child_or_self("Environment")
            .ok_or_else(|| CloudbaseError::Xml("Environment element missing".into()))?;
        let plat_sett_section = environment
            .child("wa_PlatformSettingsSection")
            .ok_or_else(|| CloudbaseError::Xml("wa_PlatformSettingsSection missing".into()))?;
        plat_sett_section
            .child("PlatformSettings")
            .cloned()
            .ok_or_else(|| CloudbaseError::Xml("PlatformSettings missing".into()))
    }

    fn check_ovf_env_custom_data(&self) -> Result<bool> {
        let win_prov_conf_set = self.win_prov_conf_set()?;
        Ok(win_prov_conf_set.child("CustomData").is_some())
    }
}

impl MetadataService for AzureService {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn http_base(&self) -> Option<&HttpBase> {
        Some(&self.base)
    }

    fn http_request(
        &self,
        url: &str,
        data: Option<&[u8]>,
        headers: Option<&[(String, String)]>,
        method: Option<&str>,
    ) -> std::result::Result<Vec<u8>, HttpRequestError> {
        let base_url = self.base_url();
        let full_url = build_full_url(base_url.as_deref(), url)?;
        execute_http(
            &self.core,
            base_url.as_deref(),
            &self.base.verify(),
            &full_url,
            data,
            headers.unwrap_or(&[]),
            method,
        )
    }

    fn load(&self) -> bool {
        self.core.reset_cache();
        let endpoint = match self.get_wire_server_endpoint_address() {
            Ok(endpoint) => endpoint,
            Err(_) => {
                log::debug!(
                    "Azure WireServer endpoint not found. Using default endpoint {WIRE_SERVER_FALLBACK_IP}."
                );
                WIRE_SERVER_FALLBACK_IP.to_string()
            }
        };
        self.set_base_url(Some(format!("http://{endpoint}")));

        let result: Result<()> = (|| {
            self.check_version_header()?;
            self.get_ovf_env()?;
            Ok(())
        })();
        match result {
            Ok(()) => true,
            Err(err) => {
                log::error!("Failed to load Azure metadata: {err}");
                false
            }
        }
    }

    fn provisioning_started(&self) -> Result<()> {
        self.post_health_status(
            HEALTH_STATE_NOT_READY,
            Some(HEALTH_SUBSTATE_PROVISIONING),
            Some("Cloudbase-Init is preparing your computer for first use..."),
        )
    }

    fn provisioning_completed(&self) -> Result<()> {
        self.post_health_status(HEALTH_STATE_READY, None, None)
    }

    fn provisioning_failed(&self) -> Result<()> {
        self.post_health_status(
            HEALTH_STATE_NOT_READY,
            Some(HEALTH_SUBSTATE_PROVISIONING_FAILED),
            Some("Provisioning failed"),
        )
    }

    fn can_post_rdp_cert_thumbprint(&self) -> bool {
        true
    }

    fn post_rdp_cert_thumbprint(&self, thumbprint: &str) -> Result<()> {
        self.post_role_properties(&[(
            ROLE_PROPERTY_CERT_THUMB.to_string(),
            thumbprint.to_string(),
        )])
    }

    fn get_server_certs(&self) -> Result<Option<Vec<ServerCertificateInfo>>> {
        self.get_server_certs()
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        Ok(Some(self.get_role_instance_id()?))
    }

    fn get_admin_username(&self) -> Result<Option<String>> {
        Ok(self.win_prov_conf_set()?.child_text("AdminUsername"))
    }

    fn get_admin_password(&self) -> Result<Option<String>> {
        Ok(self.win_prov_conf_set()?.child_text("AdminPassword"))
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        Ok(self.win_prov_conf_set()?.child_text("ComputerName"))
    }

    fn get_enable_automatic_updates(&self) -> Result<Option<bool>> {
        let win_prov_conf_set = self.win_prov_conf_set()?;
        match win_prov_conf_set.child_text("EnableAutomaticUpdates") {
            Some(value) => Ok(Some(value.to_lowercase() == "true")),
            None => Ok(Some(false)),
        }
    }

    fn get_winrm_listeners_configuration(&self) -> Result<Option<Vec<WinrmListenerConfig>>> {
        let mut listeners_config = Vec::new();
        let win_prov_conf_set = self.win_prov_conf_set()?;
        if let Some(winrm) = win_prov_conf_set.child("WinRM") {
            if let Some(listeners) = winrm.child("Listeners") {
                for listener in listeners.children_named("Listener") {
                    let protocol = listener
                        .child_text("Protocol")
                        .unwrap_or_default();
                    let mut config = WinrmListenerConfig {
                        protocol,
                        certificate_thumbprint: None,
                    };
                    if let Some(thumbprint) = listener.child_text("CertificateThumbprint") {
                        config.certificate_thumbprint = Some(thumbprint);
                    }
                    listeners_config.push(config);
                }
            }
        }
        Ok(Some(listeners_config))
    }

    fn get_vm_agent_package_provisioning_data(&self) -> Result<Option<VmAgentProvisioningData>> {
        let plat_sett = match self.platform_settings() {
            Ok(p) => p,
            Err(_) => return Ok(None),
        };
        let provision = plat_sett
            .child_text("ProvisionGuestAgent")
            .map(|v| v.to_lowercase() == "true")
            .unwrap_or(false);
        let package_name = plat_sett.child_text("GuestAgentPackageName");
        Ok(Some(VmAgentProvisioningData {
            provision,
            package_name,
        }))
    }

    fn get_kms_host(&self) -> Result<Option<String>> {
        let plat_sett = match self.platform_settings() {
            Ok(p) => p,
            Err(_) => return Ok(Some(DEFAULT_KMS_HOST.to_string())),
        };
        let host = plat_sett.child_text("KmsServerHostname");
        Ok(Some(match host {
            Some(h) if !h.is_empty() => h,
            _ => DEFAULT_KMS_HOST.to_string(),
        }))
    }

    fn get_use_avma_licensing(&self) -> Result<Option<bool>> {
        let plat_sett = match self.platform_settings() {
            Ok(p) => p,
            Err(_) => return Ok(Some(false)),
        };
        match plat_sett.child_text("UseAVMA") {
            Some(value) => Ok(Some(value.to_lowercase() == "true")),
            None => Ok(Some(false)),
        }
    }

    fn get_content(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let base_path = self.get_config_set_drive_path()?;
        let content_path = join_relative(&base_path, name);
        if !content_path.exists() {
            return Err(CloudbaseError::NotExistingMetadata);
        }
        std::fs::read(&content_path)
            .map(Some)
            .map_err(|err| CloudbaseError::Io(err.to_string()))
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        match self.get_content(CUSTOM_DATA_FILENAME) {
            Ok(content) => Ok(content),
            Err(CloudbaseError::NotExistingMetadata) => {
                if self.check_ovf_env_custom_data()? {
                    Err(CloudbaseError::ItemNotFound(
                        "Custom data configuration exists, but the custom data file is not present"
                            .to_string(),
                    ))
                } else {
                    Err(CloudbaseError::NotExistingMetadata)
                }
            }
            Err(err) => Err(err),
        }
    }

    fn get_decoded_user_data(&self) -> Result<Option<Vec<u8>>> {
        // Don't decode to retain compatibility.
        self.get_user_data()
    }

    fn get_ephemeral_disk_data_loss_warning(&self) -> Result<Vec<u8>> {
        Ok(self
            .get_content(DATALOSS_WARNING_PATH)?
            .unwrap_or_default())
    }
}
