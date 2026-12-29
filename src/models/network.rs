//! Network models mirrored from `cloudbaseinit.models.network`.
//!
//! The Python implementation uses `collections.namedtuple`.  The Rust port
//! uses plain structs with the same field names and the same constant values so
//! that metadata parsing and network configuration remain compatible.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const LINK_TYPE_PHYSICAL: &str = "physical";
pub const LINK_TYPE_BOND: &str = "bond";
pub const LINK_TYPE_VLAN: &str = "vlan";

// Based on: https://www.kernel.org/doc/Documentation/networking/bonding.txt
pub const BOND_TYPE_8023AD: &str = "802.3ad";
pub const BOND_TYPE_BALANCE_RR: &str = "balance-rr";
pub const BOND_TYPE_ACTIVE_BACKUP: &str = "active-backup";
pub const BOND_TYPE_BALANCE_XOR: &str = "balance-xor";
pub const BOND_TYPE_BROADCAST: &str = "broadcast";
pub const BOND_TYPE_BALANCE_TLB: &str = "balance-tlb";
pub const BOND_TYPE_BALANCE_ALB: &str = "balance-alb";

pub const AVAILABLE_BOND_TYPES: &[&str] = &[
    BOND_TYPE_8023AD,
    BOND_TYPE_BALANCE_RR,
    BOND_TYPE_ACTIVE_BACKUP,
    BOND_TYPE_BALANCE_XOR,
    BOND_TYPE_BROADCAST,
    BOND_TYPE_BALANCE_TLB,
    BOND_TYPE_BALANCE_ALB,
];

pub const BOND_LB_ALGO_L2: &str = "layer2";
pub const BOND_LB_ALGO_L2_L3: &str = "layer2+3";
pub const BOND_LB_ALGO_L3_L4: &str = "layer3+4";
pub const BOND_LB_ENCAP_L2_L3: &str = "encap2+3";
pub const BOND_LB_ENCAP_L3_L4: &str = "encap3+4";

pub const AVAILABLE_BOND_LB_ALGORITHMS: &[&str] = &[
    BOND_LB_ALGO_L2,
    BOND_LB_ALGO_L2_L3,
    BOND_LB_ALGO_L3_L4,
    BOND_LB_ENCAP_L2_L3,
    BOND_LB_ENCAP_L3_L4,
];

pub const BOND_LACP_RATE_SLOW: &str = "slow";
pub const BOND_LACP_RATE_FAST: &str = "fast";

pub const AVAILABLE_BOND_LACP_RATES: &[&str] = &[BOND_LACP_RATE_SLOW, BOND_LACP_RATE_FAST];

/// Mirrors the `NetworkDetails` namedtuple.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NetworkDetails {
    pub name: Option<String>,
    pub mac: Option<String>,
    pub address: Option<String>,
    pub address6: Option<String>,
    pub netmask: Option<String>,
    pub netmask6: Option<String>,
    pub broadcast: Option<String>,
    pub gateway: Option<String>,
    pub gateway6: Option<String>,
    pub dnsnameservers: Option<Vec<String>>,
}

impl NetworkDetails {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        name: Option<String>,
        mac: Option<String>,
        address: Option<String>,
        address6: Option<String>,
        netmask: Option<String>,
        netmask6: Option<String>,
        broadcast: Option<String>,
        gateway: Option<String>,
        gateway6: Option<String>,
        dnsnameservers: Option<Vec<String>>,
    ) -> Self {
        Self {
            name,
            mac,
            address,
            address6,
            netmask,
            netmask6,
            broadcast,
            gateway,
            gateway6,
            dnsnameservers,
        }
    }
}

/// Mirrors the `NetworkDetailsV2` namedtuple.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NetworkDetailsV2 {
    pub links: Vec<Link>,
    pub networks: Vec<Network>,
    pub services: Vec<NameServerService>,
}

/// Mirrors the `Link` namedtuple.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub id: Option<String>,
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub r#type: String,
    pub enabled: Option<bool>,
    pub mac_address: Option<String>,
    pub mtu: Option<u32>,
    pub bond: Option<Bond>,
    pub vlan_link: Option<String>,
    pub vlan_id: Option<u32>,
}

impl Default for Link {
    fn default() -> Self {
        Self {
            id: None,
            name: None,
            r#type: LINK_TYPE_PHYSICAL.to_string(),
            enabled: None,
            mac_address: None,
            mtu: None,
            bond: None,
            vlan_link: None,
            vlan_id: None,
        }
    }
}

/// Mirrors the `Bond` namedtuple.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bond {
    pub members: Option<Vec<String>>,
    #[serde(rename = "type")]
    pub r#type: String,
    pub lb_algorithm: Option<String>,
    pub lacp_rate: Option<String>,
}

impl Bond {
    pub fn new<M, S>(members: Option<M>, bond_type: S) -> Self
    where
        M: IntoIterator,
        M::Item: Into<String>,
        S: Into<String>,
    {
        Self {
            members: members.map(|m| m.into_iter().map(Into::into).collect()),
            r#type: bond_type.into(),
            lb_algorithm: None,
            lacp_rate: None,
        }
    }
}

/// DNS nameserver entry attached to a [`Network`].
///
/// The Python namedtuple is untyped: parsers store either plain address
/// strings or, in `network_details_v1_to_v2`, a `NameServerService` instance.
/// The enum preserves both representations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DnsNameserver {
    Address(String),
    Service(NameServerService),
}

impl From<&str> for DnsNameserver {
    fn from(value: &str) -> Self {
        DnsNameserver::Address(value.to_string())
    }
}

impl From<String> for DnsNameserver {
    fn from(value: String) -> Self {
        DnsNameserver::Address(value)
    }
}

impl From<NameServerService> for DnsNameserver {
    fn from(value: NameServerService) -> Self {
        DnsNameserver::Service(value)
    }
}

impl DnsNameserver {
    /// Return the plain address string(s) represented by this entry.
    pub fn addresses(&self) -> Vec<String> {
        match self {
            DnsNameserver::Address(address) => vec![address.clone()],
            DnsNameserver::Service(service) => service.addresses.clone(),
        }
    }
}

/// Mirrors the `Network` namedtuple.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Network {
    pub link: String,
    pub address_cidr: String,
    pub dns_nameservers: Option<Vec<DnsNameserver>>,
    pub routes: Vec<Route>,
}

/// Mirrors the `Route` namedtuple.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Route {
    pub network_cidr: String,
    pub gateway: Option<String>,
}

impl Route {
    pub fn new<C, G>(network_cidr: C, gateway: Option<G>) -> Self
    where
        C: Into<String>,
        G: Into<String>,
    {
        Self {
            network_cidr: network_cidr.into(),
            gateway: gateway.map(Into::into),
        }
    }
}

/// Mirrors the `NameServerService` namedtuple.
///
/// In the Python code `search` is either a string (nocloud v2), a list (MAAS)
/// or `None` (OpenStack).  A JSON value keeps those representations intact.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NameServerService {
    pub addresses: Vec<String>,
    pub search: Option<Value>,
}

impl NameServerService {
    pub fn new(addresses: Vec<String>, search: Option<Value>) -> Self {
        Self { addresses, search }
    }
}
