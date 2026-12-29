//! Mirrors `cloudbaseinit.metadata.services.cloudstack`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::{HttpBase, MetadataService, ServiceCore};
use crate::metadata::services::http::{
    build_full_url, execute_http, HttpClient, HttpRequestError,
};
use crate::metadata::services::posix_join_norm;
use crate::osutils::base::OsUtils;
use crate::utils::network;

pub const BAD_REQUEST: &str = "bad_request";
pub const SAVED_PASSWORD: &str = "saved_password";
pub const TIMEOUT: u64 = 10;

pub struct CloudStack {
    core: ServiceCore,
    base: HttpBase,
    base_url: Mutex<Option<String>>,
    metadata_host: Mutex<Option<String>>,
}

impl CloudStack {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let insecure = config.get_bool("cloudstack", "https_allow_insecure");
        let ca_bundle = config.get_str("cloudstack", "https_ca_bundle");
        let core = ServiceCore::new("CloudStack", config, http, osutils, false);
        let base = HttpBase::new(None, insecure, ca_bundle.as_deref());
        Self {
            core,
            base,
            base_url: Mutex::new(None),
            metadata_host: Mutex::new(None),
        }
    }

    /// Get the relative path for the received resource.
    pub fn get_path(resource: &str, version: &str) -> String {
        posix_join_norm(&[version, "meta-data", resource])
    }

    fn set_base_url(&self, url: Option<String>) {
        if let Ok(mut guard) = self.base_url.lock() {
            *guard = url;
        }
    }

    fn metadata_base_url(&self) -> Option<String> {
        self.core.config.get_str("cloudstack", "metadata_base_url")
    }

    fn metadata_host(&self) -> Option<String> {
        self.metadata_host.lock().ok().and_then(|g| g.clone())
    }

    /// Test if the CloudStack API is responding properly.
    fn test_api(&self, metadata_url: &str) -> bool {
        self.set_base_url(Some(metadata_url.to_string()));
        match self.get_raw_data(&Self::get_path("service-offering", "latest")) {
            Ok(response) => {
                log::debug!("Available services: {}", String::from_utf8_lossy(&response));
            }
            Err(CloudbaseError::HttpStatus { status, .. }) => {
                log::debug!("Error response code: {status}");
                return false;
            }
            Err(CloudbaseError::NotExistingMetadata) => {
                log::debug!("Invalid service response.");
                return false;
            }
            Err(err) => {
                log::debug!("Something went wrong.");
                log::debug!("{err}");
                return false;
            }
        }

        let host = match url::Url::parse(metadata_url) {
            Ok(parsed) => parsed.host_str().map(ToString::to_string),
            Err(_) => {
                let without_scheme = metadata_url
                    .split_once("://")
                    .map(|(_, rest)| rest)
                    .unwrap_or(metadata_url);
                let authority = without_scheme.split('/').next().unwrap_or("");
                Some(authority.split(':').next().unwrap_or("").to_string())
            }
        };
        if let Ok(mut guard) = self.metadata_host.lock() {
            *guard = host;
        }
        true
    }

    fn password_port(&self) -> u16 {
        self.core.config.get_int("cloudstack", "password_server_port") as u16
    }

    fn password_client(
        &self,
        body: Option<&[u8]>,
        headers: Option<&[(String, String)]>,
        decode: bool,
    ) -> Result<Vec<u8>> {
        let host = self
            .metadata_host()
            .ok_or_else(|| CloudbaseError::Service("metadata host is not set".to_string()))?;
        let port = self.password_port();
        let timeout = Duration::from_secs(TIMEOUT);
        let address = format!("{host}:{port}");
        let mut stream = TcpStream::connect(&address)
            .map_err(|err| CloudbaseError::Os(format!("connection failed: {err}")))?;
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));

        let mut request = format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
        if let Some(headers) = headers {
            for (name, value) in headers {
                request.push_str(&format!("{name}: {value}\r\n"));
            }
        }
        if let Some(body) = body {
            request.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        request.push_str("\r\n");
        let mut request_bytes = request.into_bytes();
        if let Some(body) = body {
            request_bytes.extend_from_slice(body);
        }
        stream
            .write_all(&request_bytes)
            .map_err(|err| CloudbaseError::Os(format!("request failed: {err}")))?;
        let _ = stream.flush();

        let mut response = Vec::new();
        stream
            .read_to_end(&mut response)
            .map_err(|err| CloudbaseError::Os(format!("read failed: {err}")))?;

        let header_end = response
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|pos| pos + 4)
            .unwrap_or(response.len());
        let header_text = String::from_utf8_lossy(&response[..header_end]);
        let status_line = header_text.lines().next().unwrap_or("");
        let mut status_parts = status_line.splitn(3, ' ');
        let _http_version = status_parts.next().unwrap_or("");
        let status: u16 = status_parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let reason = status_parts.next().unwrap_or("").to_string();
        let content = response[header_end..].to_vec();

        if status != 200 {
            let message = if decode {
                String::from_utf8_lossy(&content).to_string()
            } else {
                format!("{:?}", content)
            };
            return Err(CloudbaseError::CloudbaseInit(format!(
                "{status} {reason} - {message:?}"
            )));
        }

        if decode {
            match crate::utils::encoding::get_as_string(Some(&content)) {
                Some(text) => Ok(text.into_bytes()),
                None => Err(CloudbaseError::CloudbaseInit(
                    "response could not be decoded".into(),
                )),
            }
        } else {
            Ok(content)
        }
    }

    fn get_password(&self) -> Result<Option<String>> {
        log::debug!("Try to get password from the Password Server.");
        let headers = vec![("DomU_Request".to_string(), "send_my_password".to_string())];
        let mut password = None;
        let retry_count = self.core.config.get_int("DEFAULT", "retry_count");

        for _ in 0..retry_count.max(0) {
            let content = match self.password_client(None, Some(&headers), true) {
                Ok(data) => String::from_utf8_lossy(&data).trim().to_string(),
                Err(err) => {
                    log::debug!("Getting password failed: {err}");
                    continue;
                }
            };

            if content.is_empty() {
                log::warn!(
                    "The Password Server did not have any password for the current instance."
                );
                continue;
            }
            if content == BAD_REQUEST {
                log::error!("The Password Server did not recognize the request.");
                break;
            }
            if content == SAVED_PASSWORD {
                log::warn!(
                    "The password was already taken from the Password Server for the current instance."
                );
                break;
            }
            log::info!("The password server returned a valid password for the current instance.");
            password = Some(content);
            break;
        }
        Ok(password)
    }

    fn delete_password(&self) -> Result<()> {
        log::debug!("Remove the password for this instance from the Password Server.");
        let headers = vec![("DomU_Request".to_string(), "saved_password".to_string())];
        let retry_count = self.core.config.get_int("DEFAULT", "retry_count");
        let mut removed = false;
        for _ in 0..retry_count.max(0) {
            let content = match self.password_client(None, Some(&headers), true) {
                Ok(data) => String::from_utf8_lossy(&data).trim().to_string(),
                Err(err) => {
                    log::debug!("Removing password failed: {err}");
                    continue;
                }
            };
            if content != BAD_REQUEST {
                log::info!("The password was removed from the Password Server.");
                removed = true;
                break;
            }
        }
        if !removed {
            log::error!("Failed to remove the password from the Password Server.");
        }
        Ok(())
    }
}

impl MetadataService for CloudStack {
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
        let base_url = self
            .base_url
            .lock()
            .ok()
            .and_then(|g| g.clone());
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
        let Some(metadata_url) = self.metadata_base_url() else {
            return false;
        };
        if self
            .core
            .config
            .get_bool("cloudstack", "add_metadata_private_ip_route")
        {
            network::check_metadata_ip_route(&metadata_url, self.core.osutils.as_ref());
        }

        if self.test_api(&metadata_url) {
            return true;
        }

        let dhcp_servers = match self.core.osutils.get_dhcp_hosts_in_use() {
            Ok(servers) => servers,
            Err(err) => {
                log::debug!("Failed to list DHCP servers: {err}");
                return false;
            }
        };
        if dhcp_servers.is_empty() {
            log::debug!("No DHCP server was found.");
            return false;
        }
        for (_name, _mac, ip_address) in dhcp_servers {
            log::debug!("Testing: {ip_address}");
            if self.test_api(&format!("http://{ip_address}/")) {
                return true;
            }
        }
        false
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        self.core
            .get_cache_string(self, &Self::get_path("instance-id", "latest"))
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        self.core
            .get_cache_string(self, &Self::get_path("local-hostname", "latest"))
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        Ok(Some(
            self.core
                .get_cache_bytes(self, &Self::get_path("../user-data", "latest"))?,
        ))
    }

    fn get_public_keys(&self) -> Result<Vec<String>> {
        let mut ssh_keys = Vec::new();
        let data = self
            .core
            .get_cache_string(self, &Self::get_path("public-keys", "latest"))?
            .unwrap_or_default();
        for ssh_key in data.lines() {
            let ssh_key = ssh_key.trim();
            if ssh_key.is_empty() {
                continue;
            }
            ssh_keys.push(ssh_key.to_string());
        }
        Ok(ssh_keys)
    }

    fn get_admin_password(&self) -> Result<Option<String>> {
        let password = self.get_password()?;
        if password.is_some() {
            self.delete_password()?;
        }
        Ok(password)
    }

    fn can_update_password(&self) -> bool {
        true
    }

    fn is_password_changed(&self) -> Result<bool> {
        Ok(self.get_password()?.is_some())
    }
}
