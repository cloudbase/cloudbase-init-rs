//! Mirrors `cloudbaseinit.metadata.services.maasservice`.

use std::net::Ipv6Addr;
use std::sync::Arc;

use regex::Regex;
use serde_json::Value;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::{HttpBase, MetadataService, ServiceCore};
use crate::metadata::services::http::{
    build_full_url, execute_http, HttpClient, HttpRequestError,
};
use crate::models::network::{
    Bond, Link, NameServerService, Network, NetworkDetailsV2, Route, AVAILABLE_BOND_LB_ALGORITHMS,
    AVAILABLE_BOND_TYPES, BOND_LACP_RATE_FAST, BOND_LACP_RATE_SLOW, LINK_TYPE_BOND,
    LINK_TYPE_PHYSICAL, LINK_TYPE_VLAN,
};
use crate::osutils::base::OsUtils;
use crate::utils::x509constants;

pub const METADATA_2012_03_01: &str = "2012-03-01";

pub const MAAS_CONFIG_TYPE_PHYSICAL: &str = "physical";
pub const MAAS_CONFIG_TYPE_BOND: &str = "bond";
pub const MAAS_CONFIG_TYPE_VLAN: &str = "vlan";
pub const MAAS_CONGIG_TYPE_NAMESERVER: &str = "nameserver";

pub const MAAS_BOND_LACP_RATE_SLOW: &str = "slow";
pub const MAAS_BOND_LACP_RATE_FAST: &str = "fast";

pub const MAAS_SUBNET_TYPE_STATIC: &str = "static";
pub const MAAS_SUBNET_TYPE_MANUAL: &str = "manual";

fn percent_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn opt_display(value: Option<&str>) -> String {
    value.unwrap_or("None").to_string()
}

fn parse_string_array(value: Option<&Value>) -> Option<Vec<String>> {
    value.and_then(Value::as_array).map(|items| {
        items
            .iter()
            .filter_map(|v| v.as_str().map(ToString::to_string))
            .collect()
    })
}

fn valid_ipv6(address: &str) -> bool {
    address.parse::<Ipv6Addr>().is_ok()
}

pub struct MaaSHttpService {
    core: ServiceCore,
    base: HttpBase,
    metadata_version: &'static str,
}

impl MaaSHttpService {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let base_url = config.get_str("maas", "metadata_base_url");
        let insecure = config.get_bool("maas", "https_allow_insecure");
        let ca_bundle = config.get_str("maas", "https_ca_bundle");
        let core = ServiceCore::new("MaaSHttpService", config, http, osutils, true);
        let base = HttpBase::new(base_url.as_deref(), insecure, ca_bundle.as_deref());
        Self {
            core,
            base,
            metadata_version: METADATA_2012_03_01,
        }
    }

    /// Build OAuth1 PLAINTEXT authorization headers.
    pub fn get_oauth_headers(&self, url: &str) -> Vec<(String, String)> {
        let _ = url;
        log::debug!("Getting authorization headers for {url}.");
        let cfg = &self.core.config;
        let consumer_key = cfg.get_str("maas", "oauth_consumer_key").unwrap_or_default();
        let consumer_secret = cfg.get_str("maas", "oauth_consumer_secret").unwrap_or_default();
        let token_key = cfg.get_str("maas", "oauth_token_key").unwrap_or_default();
        let token_secret = cfg.get_str("maas", "oauth_token_secret").unwrap_or_default();

        let signature = percent_encode(&format!("{consumer_secret}&{token_secret}"));
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let nonce = format!("{:016x}", rand::random::<u64>());

        let header = format!(
            "OAuth realm=\"\", oauth_consumer_key=\"{}\", oauth_token=\"{}\", \
             oauth_signature_method=\"PLAINTEXT\", oauth_signature=\"{}\", \
             oauth_timestamp=\"{}\", oauth_nonce=\"{}\", oauth_version=\"1.0\"",
            percent_encode(&consumer_key),
            percent_encode(&token_key),
            signature,
            timestamp,
            nonce,
        );
        vec![("Authorization".to_string(), header)]
    }

    pub fn metadata_version(&self) -> &'static str {
        self.metadata_version
    }

    /// Mirrors `_get_network_data`: only Windows reads the curtin network
    /// file.
    fn get_network_data(&self) -> Result<Option<Value>> {
        if !cfg!(windows) {
            return Ok(None);
        }
        let system_drive = std::env::var("systemdrive").or_else(|_| std::env::var("SystemDrive"));
        let Ok(system_drive) = system_drive else {
            return Ok(None);
        };
        let mut path = std::path::Path::new(&system_drive).join("curtin").join("network.json");
        if !path.is_file() {
            path = std::path::Path::new(&system_drive).join("network.json");
            if !path.is_file() {
                return Ok(None);
            }
        }
        let data = std::fs::read(&path)?;
        let text = String::from_utf8(data)
            .map_err(|err| CloudbaseError::CloudbaseInit(format!("invalid network JSON: {err}")))?;
        Ok(Some(serde_json::from_str(&text)?))
    }

    pub fn is_link_enabled(subnets: &[Value]) -> bool {
        !subnets.iter().any(|s| {
            s.get("type").and_then(Value::as_str) == Some(MAAS_SUBNET_TYPE_MANUAL)
        })
    }

    pub fn parse_config_link(config: &Value) -> Result<(Link, Vec<Network>)> {
        let link_id = config.get("id").and_then(Value::as_str).map(ToString::to_string);
        let name = config.get("name").and_then(Value::as_str).map(ToString::to_string);
        let mac = config
            .get("mac_address")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let mtu = config.get("mtu").and_then(Value::as_u64).map(|m| m as u32);
        let maas_link_type = config.get("type").and_then(Value::as_str);
        let empty = Vec::new();
        let subnets = config.get("subnets").and_then(Value::as_array).unwrap_or(&empty);
        let params = config.get("params");

        let mut bond = None;
        let mut vlan_id = None;
        let mut vlan_link = None;
        let link_enabled;
        let link_type;

        match maas_link_type {
            Some(MAAS_CONFIG_TYPE_PHYSICAL) => {
                link_type = LINK_TYPE_PHYSICAL.to_string();
                link_enabled = Self::is_link_enabled(subnets);
            }
            Some(MAAS_CONFIG_TYPE_BOND) => {
                link_type = LINK_TYPE_BOND.to_string();
                let bond_interfaces = parse_string_array(config.get("bond_interfaces"));
                let bond_mode = params
                    .and_then(|p| p.get("bond-mode"))
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let bond_xmit_hash_policy = params
                    .and_then(|p| p.get("bond-xmit-hash-policy"))
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let maas_bond_lacp_rate = params
                    .and_then(|p| p.get("bond-lacp-rate"))
                    .and_then(Value::as_str)
                    .map(ToString::to_string);

                if !bond_mode
                    .as_deref()
                    .map(|m| AVAILABLE_BOND_TYPES.contains(&m))
                    .unwrap_or(false)
                {
                    return Err(CloudbaseError::CloudbaseInit(format!(
                        "Unsupported bond mode: {}",
                        opt_display(bond_mode.as_deref())
                    )));
                }
                if let Some(policy) = bond_xmit_hash_policy.as_deref() {
                    if !AVAILABLE_BOND_LB_ALGORITHMS.contains(&policy) {
                        return Err(CloudbaseError::CloudbaseInit(format!(
                            "Unsupported bond hash policy: {policy}"
                        )));
                    }
                }
                let lacp_rate = match maas_bond_lacp_rate.as_deref() {
                    Some(MAAS_BOND_LACP_RATE_SLOW) => Some(BOND_LACP_RATE_SLOW.to_string()),
                    Some(MAAS_BOND_LACP_RATE_FAST) => Some(BOND_LACP_RATE_FAST.to_string()),
                    _ => None,
                };
                bond = Some(Bond {
                    members: bond_interfaces,
                    r#type: bond_mode.unwrap_or_default(),
                    lb_algorithm: bond_xmit_hash_policy,
                    lacp_rate,
                });
                link_enabled = true;
            }
            Some(MAAS_CONFIG_TYPE_VLAN) => {
                link_type = LINK_TYPE_VLAN.to_string();
                vlan_link = config
                    .get("vlan_link")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                vlan_id = config
                    .get("vlan_id")
                    .and_then(Value::as_u64)
                    .map(|v| v as u32);
                link_enabled = true;
            }
            other => {
                return Err(CloudbaseError::CloudbaseInit(format!(
                    "Unsupported MAAS link type: {}",
                    opt_display(other)
                )))
            }
        }

        let link = Link {
            id: link_id.clone(),
            name,
            r#type: link_type,
            enabled: Some(link_enabled),
            mac_address: mac,
            mtu,
            bond,
            vlan_link,
            vlan_id,
        };

        let mut networks = Vec::new();
        for subnet in subnets {
            if subnet.get("type").and_then(Value::as_str) != Some(MAAS_SUBNET_TYPE_STATIC) {
                continue;
            }
            let address_cidr = subnet
                .get("address")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let gateway = subnet
                .get("gateway")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let dns_nameservers =
                parse_string_array(subnet.get("dns_nameservers")).map(|items| {
                    items.into_iter().map(Into::into).collect::<Vec<_>>()
                });
            let routes = match gateway {
                Some(gateway) => {
                    let default_cidr = if valid_ipv6(&gateway) {
                        "::/0"
                    } else {
                        "0.0.0.0/0"
                    };
                    vec![Route {
                        network_cidr: default_cidr.to_string(),
                        gateway: Some(gateway),
                    }]
                }
                None => Vec::new(),
            };
            networks.push(Network {
                link: link_id.clone().unwrap_or_default(),
                address_cidr,
                dns_nameservers,
                routes,
            });
        }

        Ok((link, networks))
    }

    pub fn parse_config_nameserver(config: &Value) -> NameServerService {
        let addresses = parse_string_array(config.get("address")).unwrap_or_default();
        let search = Some(
            config
                .get("search")
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new())),
        );
        NameServerService { addresses, search }
    }

    pub fn parse_config_item(
        config: &Value,
    ) -> Result<(Option<Link>, Vec<Network>, Option<NameServerService>)> {
        let config_type = config.get("type").and_then(Value::as_str);
        match config_type {
            Some(MAAS_CONGIG_TYPE_NAMESERVER) => {
                Ok((None, Vec::new(), Some(Self::parse_config_nameserver(config))))
            }
            Some(MAAS_CONFIG_TYPE_PHYSICAL)
            | Some(MAAS_CONFIG_TYPE_BOND)
            | Some(MAAS_CONFIG_TYPE_VLAN) => {
                let (link, networks) = Self::parse_config_link(config)?;
                Ok((Some(link), networks, None))
            }
            other => Err(CloudbaseError::CloudbaseInit(format!(
                "Unsupported item type: {}",
                opt_display(other)
            ))),
        }
    }

    pub fn enable_bond_physical_links(links: &mut [Link]) {
        let bond_members: Vec<Vec<String>> = links
            .iter()
            .filter(|l| l.r#type == LINK_TYPE_BOND)
            .filter_map(|l| l.bond.as_ref().and_then(|b| b.members.clone()))
            .collect();
        for link in links.iter_mut() {
            if link.r#type == LINK_TYPE_PHYSICAL && link.enabled != Some(true) {
                if let Some(id) = &link.id {
                    if bond_members.iter().any(|members| members.contains(id)) {
                        link.enabled = Some(true);
                    }
                }
            }
        }
    }

    /// Pure network-data parsing shared by the Windows file loader and tests.
    pub fn parse_network_data(network_data: &Value) -> Result<Option<NetworkDetailsV2>> {
        if network_data.is_null() {
            return Ok(None);
        }
        if !is_truthy(network_data) {
            return Ok(None);
        }
        let version = network_data.get("version");
        if version.and_then(Value::as_i64) != Some(1) {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "Unsupported MAAS network metadata version: {}",
                version
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "None".to_string())
            )));
        }

        let mut links = Vec::new();
        let mut networks = Vec::new();
        let mut services = Vec::new();

        if let Some(Value::Array(config)) = network_data.get("config") {
            for config_item in config {
                let (link, link_networks, service) = Self::parse_config_item(config_item)?;
                if let Some(link) = link {
                    links.push(link);
                }
                networks.extend(link_networks);
                if let Some(service) = service {
                    services.push(service);
                }
            }
        }

        Self::enable_bond_physical_links(&mut links);
        Ok(Some(NetworkDetailsV2 {
            links,
            networks,
            services,
        }))
    }
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

impl MetadataService for MaaSHttpService {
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
        let base = self.base.base_url.as_deref();
        let full_url = build_full_url(base, url)?;
        let mut all_headers = headers.map(|h| h.to_vec()).unwrap_or_default();
        all_headers.extend(self.get_oauth_headers(&full_url));
        execute_http(
            &self.core,
            base,
            &self.base.verify(),
            &full_url,
            data,
            &all_headers,
            method,
        )
    }

    fn load(&self) -> bool {
        self.core.reset_cache();
        let base_url = self.core.config.get_str("maas", "metadata_base_url");
        match base_url {
            None => {
                log::debug!("MaaS metadata url not set");
                false
            }
            Some(url) if url.is_empty() => {
                log::debug!("MaaS metadata url not set");
                false
            }
            Some(url) => {
                let path = format!("{}/meta-data/", self.metadata_version);
                match self.core.get_cache_bytes(self, &path) {
                    Ok(_) => true,
                    Err(err) => {
                        log::error!("Failed to load MAAS metadata: {err}");
                        log::debug!("Metadata not found at URL '{url}'");
                        false
                    }
                }
            }
        }
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        self.core
            .get_cache_string(self, &format!("{}/meta-data/local-hostname", self.metadata_version))
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        self.core
            .get_cache_string(self, &format!("{}/meta-data/instance-id", self.metadata_version))
    }

    fn get_public_keys(&self) -> Result<Vec<String>> {
        let data = self
            .core
            .get_cache_string(self, &format!("{}/meta-data/public-keys", self.metadata_version))?
            .unwrap_or_default();
        Ok(data.lines().map(ToString::to_string).collect())
    }

    fn get_client_auth_certs(&self) -> Result<Option<Vec<String>>> {
        let certs_data = self
            .core
            .get_cache_string(self, &format!("{}/meta-data/x509", self.metadata_version))?
            .unwrap_or_default();
        let pattern = format!(
            "{}[\\s\\S]+?{}",
            regex::escape(x509constants::PEM_HEADER),
            regex::escape(x509constants::PEM_FOOTER)
        );
        let regex = Regex::new(&pattern)
            .map_err(|err| CloudbaseError::CloudbaseInit(format!("regex error: {err}")))?;
        Ok(Some(
            regex
                .find_iter(&certs_data)
                .map(|m| m.as_str().to_string())
                .collect(),
        ))
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        Ok(Some(
            self.core
                .get_cache_bytes(self, &format!("{}/user-data", self.metadata_version))?,
        ))
    }

    fn get_network_details_v2(&self) -> Result<Option<NetworkDetailsV2>> {
        let Some(network_data) = self.get_network_data()? else {
            return Ok(None);
        };
        if !is_truthy(&network_data) {
            return Ok(None);
        }
        Self::parse_network_data(&network_data)
    }
}
