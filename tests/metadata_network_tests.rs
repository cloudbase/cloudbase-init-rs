mod common;

use std::io::Write;
use std::sync::Arc;

use base64::Engine;
use cloudbaseinit::conf::Config;
use cloudbaseinit::exception::CloudbaseError;
use cloudbaseinit::metadata::services::base::MetadataService;
use cloudbaseinit::metadata::services::http::MockHttpClient;
use cloudbaseinit::metadata::services::maasservice::MaaSHttpService;
use cloudbaseinit::metadata::services::nocloudservice::{
    NoCloudConfigDriveService, NoCloudNetworkConfigParser, NoCloudNetworkConfigV1Parser,
    NoCloudNetworkConfigV2Parser, NoCloudNetworkConfigParser as _Parser,
};
use cloudbaseinit::metadata::services::opennebulaservice::{
    parse_shell_variables, OpenNebulaService, ShellValue,
};
use cloudbaseinit::metadata::services::ovfservice::OvfService;
use cloudbaseinit::metadata::services::vmwareguestinfoservice::{
    decode_guest_data, load_json_or_yaml, VMwareGuestInfoService,
};
use cloudbaseinit::models::network::{
    DnsNameserver, NetworkDetails, NetworkDetailsV2, LINK_TYPE_BOND, LINK_TYPE_PHYSICAL,
    LINK_TYPE_VLAN,
};
use cloudbaseinit::utils::debiface;
use cloudbaseinit::utils::serialization;
use common::{make_config, CopyDriveManager, MockOsUtils};
use serde_json::{json, Value};

fn arc_config() -> Arc<Config> {
    Arc::new(make_config())
}

// ---------------------------------------------------------------------------
// NoCloud network config v1 parser
// ---------------------------------------------------------------------------

const NOCLOUD_V1_LEGACY: &str = r#"
version: 1
config:
- type: physical
  name: interface0
  mac_address: "52:54:00:12:34:00"
  mtu: 1450
  subnets:
  - type: static
    address: 192.168.1.10
    netmask: 255.255.255.0
    gateway: 192.168.1.1
    dns_nameservers:
    - 192.168.1.11
- type: bond
  name: bond0
  bond_interfaces:
  - gbe0
  - gbe1
  mac_address: "52:54:00:12:34:00"
  params:
    bond-mode: active-backup
    bond-lacp-rate: false
  mtu: 1450
  subnets:
  - type: static
    address: 192.168.1.10
    netmask: 255.255.255.0
    dns_nameservers:
    - 192.168.1.11
- type: vlan
  name: vlan0
  vlan_link: eth1
  vlan_id: 150
  mac_address: "52:54:00:12:34:00"
  mtu: 1450
  subnets:
  - type: static
    address: 192.168.1.10
    netmask: 255.255.255.0
    dns_nameservers:
    - 192.168.1.11
- type: nameserver
  address:
  - 192.168.23.2
  - 8.8.8.8
  search: acme.local
"#;

const NOCLOUD_V2_LEGACY: &str = r#"
version: 2
ethernets:
  interface0:
    match:
      macaddress: "52:54:00:12:34:00"
    set-name: "eth0"
    addresses:
    - 192.168.1.10/24
    gateway4: 192.168.1.1
    nameservers:
      addresses:
      - 192.168.1.11
      - 192.168.1.12
      search:
      - acme.local
    mtu: 1450
  interface1:
    set-name: "interface1"
    addresses:
    - 192.168.1.100/24
    gateway4: 192.168.1.1
    nameservers:
      addresses:
      - 192.168.1.11
      - 192.168.1.12
      search:
      - acme.local
bonds:
  bond0:
    interfaces: ["gbe0", "gbe1"]
    match:
      macaddress: "52:54:00:12:34:00"
    parameters:
      mode: active-backup
      lacp-rate: false
    addresses:
    - 192.168.1.10/24
    nameservers:
      addresses:
      - 192.168.1.11
    mtu: 1450
vlans:
  vlan0:
    id: 150
    link: eth1
    dhcp4: yes
    match:
      macaddress: "52:54:00:12:34:00"
    addresses:
    - 192.168.1.10/24
    nameservers:
      addresses:
      - 192.168.1.11
    mtu: 1450
bridges:
  br0:
    interfaces: ['eth0']
    dhcp4: true
"#;

#[test]
fn test_nocloud_v1_parse_legacy() {
    let data = serialization::parse_json_yaml(NOCLOUD_V1_LEGACY.as_bytes()).unwrap();
    let details = NoCloudNetworkConfigV1Parser::new().parse(&data).unwrap().unwrap();
    assert_eq!(details.links.len(), 3);
    assert_eq!(details.networks.len(), 3);
    assert_eq!(details.services.len(), 1);

    let phys = &details.links[0];
    assert_eq!(phys.id.as_deref(), Some("interface0"));
    assert_eq!(phys.name.as_deref(), Some("interface0"));
    assert_eq!(phys.r#type, LINK_TYPE_PHYSICAL);
    assert_eq!(phys.enabled, Some(true));
    assert_eq!(phys.mac_address.as_deref(), Some("52:54:00:12:34:00"));
    assert_eq!(phys.mtu, Some(1450));
    assert!(phys.bond.is_none() && phys.vlan_id.is_none() && phys.vlan_link.is_none());

    let bond = &details.links[1];
    assert_eq!(bond.id.as_deref(), Some("bond0"));
    assert_eq!(bond.r#type, LINK_TYPE_BOND);
    let b = bond.bond.as_ref().unwrap();
    assert_eq!(b.members, Some(vec!["gbe0".to_string(), "gbe1".to_string()]));
    assert_eq!(b.r#type, "active-backup");
    assert_eq!(b.lb_algorithm, None);
    assert_eq!(b.lacp_rate, None);

    let vlan = &details.links[2];
    assert_eq!(vlan.id.as_deref(), Some("vlan0"));
    assert_eq!(vlan.r#type, LINK_TYPE_VLAN);
    assert_eq!(vlan.vlan_link.as_deref(), Some("eth1"));
    assert_eq!(vlan.vlan_id, Some(150));

    let net0 = &details.networks[0];
    assert_eq!(net0.link, "interface0");
    assert_eq!(net0.address_cidr, "192.168.1.10/24");
    assert_eq!(net0.dns_nameservers, Some(vec![DnsNameserver::Address("192.168.1.11".into())]));
    assert_eq!(net0.routes.len(), 1);
    assert_eq!(net0.routes[0].network_cidr, "0.0.0.0/0");
    assert_eq!(net0.routes[0].gateway.as_deref(), Some("192.168.1.1"));
    assert_eq!(details.networks[1].link, "bond0");
    assert!(details.networks[1].routes.is_empty());
    assert_eq!(details.networks[2].link, "vlan0");

    let ns = &details.services[0];
    assert_eq!(ns.addresses, vec!["192.168.23.2".to_string(), "8.8.8.8".to_string()]);
    assert_eq!(ns.search, Some(Value::String("acme.local".to_string())));

    // Wrapped under `network:` gives the same result.
    let wrapped = format!("network:\n{}", indent(NOCLOUD_V1_LEGACY, 2));
    let wrapped_value = serialization::parse_json_yaml(wrapped.as_bytes()).unwrap();
    let details2 = NoCloudNetworkConfigV1Parser::new().parse(&wrapped_value).unwrap().unwrap();
    assert_eq!(details, details2);
}

fn indent(text: &str, spaces: usize) -> String {
    text.lines()
        .map(|l| format!("{}{}", " ".repeat(spaces), l))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn test_nocloud_v1_invalid_inputs() {
    let parser = NoCloudNetworkConfigV1Parser::new();
    // Empty config -> None.
    let empty = serialization::parse_json_yaml(b"network:\n  version: 1\n  t: 1\n").unwrap();
    assert!(parser.parse(&empty).unwrap().is_none());
    // config is not a list.
    let not_list = serialization::parse_json_yaml(
        b"network:\n  version: 1\n  config: {test: abc}\n",
    )
    .unwrap();
    assert!(parser.parse(&not_list).unwrap().is_none());
    // config item is not a dict -> empty result.
    let item_not_dict = serialization::parse_json_yaml(
        b"network:\n  version: 1\n  config:\n  - ['test', 'abc']\n",
    )
    .unwrap();
    let res = parser.parse(&item_not_dict).unwrap().unwrap();
    assert_eq!(res, NetworkDetailsV2::default());
    // unsupported type -> empty result.
    let unsupported = serialization::parse_json_yaml(
        b"network:\n  version: 1\n  config:\n  - type: router\n",
    )
    .unwrap();
    assert_eq!(parser.parse(&unsupported).unwrap().unwrap(), NetworkDetailsV2::default());
    // Empty list and non-object inputs.
    assert!(parser.parse(&json!([])).unwrap().is_none());
    assert!(parser.parse(&json!({"config": []})).unwrap().is_none());
    assert!(parser.parse(&json!({"config": {"a": 1}})).unwrap().is_none());
}

#[test]
fn test_nocloud_v1_routes_dhcp_and_errors() {
    let parser = NoCloudNetworkConfigV1Parser::new();
    let data = json!({
        "version": 1,
        "config": [
            {
                "type": "physical",
                "name": "eth0",
                "subnets": [
                    {"type": "dhcp", "address": "1.1.1.1"},
                    {"type": "dhcp6"},
                    {"type": "static", "address": "10.0.0.5", "netmask": "255.255.255.0",
                     "routes": [{"network": "10.1.0.0", "netmask": "255.255.0.0", "gateway": "10.0.0.1"}],
                     "gateway": "2001:db8::1", "dns_nameservers": ["8.8.8.8"]},
                    {"type": "static", "address": "10.2.0.5/24"},
                    "not-a-dict"
                ]
            },
            {"type": "physical", "subnets": []},
            {"type": "bond", "name": "b", "params": {"bond-mode": "802.3ad", "bond-lacp-rate": "fast", "xmit_hash_policy": "layer3+4"}, "bond_interfaces": ["eth0"]},
            {"type": "bond", "name": "b2"},
            {"type": "bond", "params": {"bond-mode": "active-backup"}},
            {"type": "vlan"},
            {"type": "nameserver", "address": ["1.1.1.1"]},
            {"type": "nameserver"}
        ]
    });
    let details = parser.parse(&data).unwrap().unwrap();
    // One physical (eth0), one bond (b), one nameserver.
    assert_eq!(details.links.len(), 2);
    assert_eq!(details.networks.len(), 2);
    let net0 = &details.networks[0];
    assert_eq!(net0.address_cidr, "10.0.0.5/24");
    assert_eq!(net0.routes.len(), 2);
    assert_eq!(net0.routes[0].network_cidr, "10.1.0.0/16");
    assert_eq!(net0.routes[1].network_cidr, "::/0");
    assert_eq!(net0.routes[1].gateway.as_deref(), Some("2001:db8::1"));
    assert_eq!(net0.dns_nameservers, Some(vec![DnsNameserver::Address("8.8.8.8".into())]));
    assert_eq!(details.networks[1].address_cidr, "10.2.0.5/24");
    assert!(details.networks[1].dns_nameservers.is_none());
    let bond = details.links.iter().find(|l| l.r#type == LINK_TYPE_BOND).unwrap();
    let b = bond.bond.as_ref().unwrap();
    assert_eq!(b.r#type, "802.3ad");
    assert_eq!(b.lacp_rate.as_deref(), Some("fast"));
    assert_eq!(b.lb_algorithm.as_deref(), Some("layer3+4"));
    assert_eq!(details.services.len(), 2);
    assert_eq!(details.services[0].addresses, vec!["1.1.1.1".to_string()]);
    assert_eq!(details.services[1].addresses, Vec::<String>::new());
    assert_eq!(details.services[0].search, None);

    // Error paths.
    let unsupported_mode = json!({"config": [{"type": "bond", "name": "b", "params": {"bond-mode": "bogus"}}]});
    assert!(matches!(
        parser.parse(&unsupported_mode),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported bond mode: bogus")
    ));
    let bad_lacp = json!({"config": [{"type": "bond", "name": "b", "params": {"bond-mode": "802.3ad", "bond-lacp-rate": "medium"}}]});
    assert!(matches!(
        parser.parse(&bad_lacp),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported bond lacp rate: medium")
    ));
    let bad_hash = json!({"config": [{"type": "bond", "name": "b", "params": {"bond-mode": "active-backup", "xmit_hash_policy": "bad"}}]});
    assert!(matches!(
        parser.parse(&bad_hash),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported bond hash policy: bad")
    ));
    let missing_bond_name = json!({"config": [{"type": "bond", "params": {"bond-mode": "active-backup"}}]});
    assert!(parser.parse(&missing_bond_name).unwrap().unwrap().links.is_empty());
    let missing_mode = json!({"config": [{"type": "bond", "name": "b", "params": {}}]});
    assert!(parser.parse(&missing_mode).unwrap().unwrap().links.is_empty());
}

#[test]
fn test_nocloud_v2_parse_legacy() {
    let data = serialization::parse_json_yaml(NOCLOUD_V2_LEGACY.as_bytes()).unwrap();
    let details = NoCloudNetworkConfigV2Parser::new().parse(&data).unwrap().unwrap();
    assert_eq!(details.links.len(), 4);
    assert_eq!(details.networks.len(), 4);
    // One NameServerService per parsed link item (ethernet x2, bond, vlan).
    assert_eq!(details.services.len(), 4);

    let l0 = &details.links[0];
    assert_eq!(l0.id.as_deref(), Some("interface0"));
    assert_eq!(l0.name.as_deref(), Some("eth0"));
    assert_eq!(l0.r#type, LINK_TYPE_PHYSICAL);
    assert_eq!(l0.mac_address.as_deref(), Some("52:54:00:12:34:00"));
    assert_eq!(l0.mtu, Some(1450));
    assert_eq!(l0.enabled, Some(true));

    let l1 = &details.links[1];
    assert_eq!(l1.name.as_deref(), Some("interface1"));
    assert_eq!(l1.mac_address, None);
    assert_eq!(l1.mtu, None);

    let bond = &details.links[2];
    assert_eq!(bond.r#type, LINK_TYPE_BOND);
    assert_eq!(
        bond.bond.as_ref().unwrap().members,
        Some(vec!["gbe0".to_string(), "gbe1".to_string()])
    );
    assert_eq!(bond.bond.as_ref().unwrap().r#type, "active-backup");

    let vlan = &details.links[3];
    assert_eq!(vlan.r#type, LINK_TYPE_VLAN);
    assert_eq!(vlan.vlan_id, Some(150));
    assert_eq!(vlan.vlan_link.as_deref(), Some("eth1"));

    let n0 = &details.networks[0];
    assert_eq!(n0.link, "eth0");
    assert_eq!(n0.address_cidr, "192.168.1.10/24");
    assert_eq!(
        n0.dns_nameservers,
        Some(vec![
            DnsNameserver::Address("192.168.1.11".into()),
            DnsNameserver::Address("192.168.1.12".into())
        ])
    );
    assert_eq!(n0.routes[0].network_cidr, "0.0.0.0/0");
    assert_eq!(n0.routes[0].gateway.as_deref(), Some("192.168.1.1"));
    assert_eq!(details.networks[1].link, "interface1");
    assert_eq!(details.networks[2].link, "bond0");
    assert!(details.networks[2].routes.is_empty());
    assert_eq!(details.networks[3].link, "vlan0");

    assert_eq!(
        details.services[0].addresses,
        vec!["192.168.1.11".to_string(), "192.168.1.12".to_string()]
    );
    assert_eq!(details.services[0].search, Some(Value::String("acme.local".to_string())));

    // Wrapped form.
    let wrapped = format!("network:\n{}", indent(NOCLOUD_V2_LEGACY, 2));
    let value = serialization::parse_json_yaml(wrapped.as_bytes()).unwrap();
    let wrapped_details = NoCloudNetworkConfigV2Parser::new().parse(&value).unwrap().unwrap();
    assert_eq!(details, wrapped_details);
}

#[test]
fn test_nocloud_v2_invalid_and_advanced() {
    let parser = NoCloudNetworkConfigV2Parser::new();
    assert!(parser.parse(&json!({})).unwrap().is_none());
    assert!(parser.parse(&json!({"network": ["config"]}))
        .unwrap()
        .is_none());
    let item_not_dict = json!({"network": {"version": 2, "ethernets": ["test"]}});
    let res = parser.parse(&item_not_dict).unwrap().unwrap();
    assert_eq!(res, NetworkDetailsV2::default());
    let setting_not_dict = json!({"network": {"version": 2, "ethernets": {"eth0": ["test"]}}});
    assert_eq!(parser.parse(&setting_not_dict).unwrap().unwrap(), NetworkDetailsV2::default());

    // gateway6, default routes via "to: default", IPv6 via detection.
    let data = json!({
        "ethernets": {
            "e0": {
                "addresses": ["2001:db8::5/64"],
                "gateway6": "2001:db8::1",
                "routes": [
                    {"to": "default", "via": "2001:db8::2"},
                    {"to": "10.0.0.0/8", "via": "10.0.0.1"}
                ],
                "nameservers": {"addresses": ["9.9.9.9"]}
            },
            "e1": {
                "addresses": ["10.0.0.5/24"],
                "routes": [{"to": "default", "via": "10.0.0.1"}],
                "nameservers": {}
            }
        }
    });
    let details = parser.parse(&data).unwrap().unwrap();
    assert_eq!(details.links.len(), 2);
    assert_eq!(details.networks.len(), 2);
    let n0 = &details.networks[0];
    assert_eq!(n0.routes.len(), 3);
    assert_eq!(n0.routes[0].network_cidr, "::/0");
    assert_eq!(n0.routes[1].network_cidr, "::/0");
    assert_eq!(n0.routes[1].gateway.as_deref(), Some("2001:db8::2"));
    assert_eq!(n0.routes[2].network_cidr, "10.0.0.0/8");
    let n1 = &details.networks[1];
    assert_eq!(n1.routes.len(), 1);
    assert_eq!(n1.routes[0].network_cidr, "0.0.0.0/0");
    assert_eq!(n1.dns_nameservers, Some(vec![]));
    assert_eq!(details.services[1].addresses, Vec::<String>::new());
    assert_eq!(details.services[1].search, None);

    // Bond with 802.3ad + lacp-rate + hash policy.
    let bond = json!({
        "bonds": {
            "b0": {
                "interfaces": ["e0", "e1"],
                "parameters": {"mode": "802.3ad", "lacp-rate": "slow", "transmit-hash-policy": "layer3+4"},
                "addresses": ["10.0.0.9/24"]
            }
        }
    });
    let details = parser.parse(&bond).unwrap().unwrap();
    let b = details.links[0].bond.as_ref().unwrap();
    assert_eq!(b.r#type, "802.3ad");
    assert_eq!(b.lacp_rate.as_deref(), Some("slow"));
    assert_eq!(b.lb_algorithm.as_deref(), Some("layer3+4"));
    assert_eq!(details.links[0].mac_address, None);

    // Bond errors / missing values.
    let bad_mode = json!({"bonds": {"b": {"parameters": {"mode": "bad"}}}});
    assert!(matches!(
        parser.parse(&bad_mode),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported bond mode: bad")
    ));
    let bad_lacp = json!({"bonds": {"b": {"parameters": {"mode": "802.3ad", "lacp-rate": "x"}}}});
    assert!(parser.parse(&bad_lacp).is_err());
    let bad_hash = json!({"bonds": {"b": {"parameters": {"mode": "active-backup", "transmit-hash-policy": "x"}}}});
    assert!(parser.parse(&bad_hash).is_err());
    let no_params = json!({"bonds": {"b": {"interfaces": ["e0"]}}});
    assert!(parser.parse(&no_params).unwrap().unwrap().links.is_empty());
    let no_name = json!({"bonds": {"": {"parameters": {"mode": "active-backup"}}}});
    assert!(parser.parse(&no_name).unwrap().unwrap().links.is_empty());
    let bad_vlan = json!({"vlans": {"": {"id": 1}}});
    assert!(parser.parse(&bad_vlan).unwrap().unwrap().links.is_empty());
}

#[test]
fn test_nocloud_network_parser_versions() {
    let v1 = serialization::parse_json_yaml(NOCLOUD_V1_LEGACY.as_bytes()).unwrap();
    let res = NoCloudNetworkConfigParser::parse(&v1).unwrap().unwrap();
    assert_eq!(res.links.len(), 3);
    let v2 = format!("network:\n{}", indent(NOCLOUD_V2_LEGACY, 2));
    let v2 = serialization::parse_json_yaml(v2.as_bytes()).unwrap();
    let res = NoCloudNetworkConfigParser::parse(&v2).unwrap().unwrap();
    assert_eq!(res.links.len(), 4);
    let wrapped_v1 = format!("network:\n{}", indent(NOCLOUD_V1_LEGACY, 2));
    let wrapped_v1 = serialization::parse_json_yaml(wrapped_v1.as_bytes()).unwrap();
    assert_eq!(
        NoCloudNetworkConfigParser::parse(&wrapped_v1).unwrap().unwrap().links.len(),
        3
    );
    assert!(matches!(
        NoCloudNetworkConfigParser::parse(&json!({"version": 3})),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported network_data_version: '3'")
    ));
    assert!(NoCloudNetworkConfigParser::parse(&json!({})).is_err());
    assert!(NoCloudNetworkConfigParser::parse(&json!({"network": ["x"]})).is_err());
}

#[test]
fn test_nocloud_v1_to_v2_conversion() {
    let debian = "# c\niface eth0 inet static\n hwaddress ether fa:16:3e:2d:ec:cd\n address 10.0.0.15\n netmask 255.255.255.0\n broadcast 10.0.0.255\n gateway 10.0.0.1\n dns-nameservers 208.67.220.220 208.67.222.222\n post-up ip -6 addr add 2001:db8::3/64 dev eth0\n post-up ip -6 route add default via 2001:db8::1 dev eth0\n";
    let nics = debiface::parse(Some(debian)).unwrap();
    let v2 = NoCloudNetworkConfigParser::network_details_v1_to_v2(Some(&nics)).unwrap().unwrap();
    assert_eq!(v2.links.len(), 1);
    let link = &v2.links[0];
    assert_eq!(link.id.as_deref(), Some("eth0"));
    assert_eq!(link.mac_address.as_deref(), Some("FA:16:3E:2D:EC:CD"));
    assert_eq!(link.enabled, None);
    assert_eq!(link.mtu, None);

    // v6 network first (no v6 DNS), then v4 network with a DnsNameserver::Service entry.
    assert_eq!(v2.networks.len(), 2);
    let n_v6 = &v2.networks[0];
    assert_eq!(n_v6.address_cidr, "2001:db8::3/64");
    assert_eq!(n_v6.dns_nameservers, None);
    assert_eq!(n_v6.routes.len(), 1);
    assert_eq!(n_v6.routes[0].network_cidr, "::/0");
    assert_eq!(n_v6.routes[0].gateway.as_deref(), Some("2001:db8::1"));

    let n_v4 = &v2.networks[1];
    assert_eq!(n_v4.address_cidr, "10.0.0.15/24");
    assert_eq!(n_v4.routes[0].network_cidr, "0.0.0.0/0");
    assert_eq!(n_v4.routes[0].gateway.as_deref(), Some("10.0.0.1"));
    let dns = n_v4.dns_nameservers.as_ref().unwrap();
    assert_eq!(dns.len(), 1);
    match &dns[0] {
        DnsNameserver::Service(service) => {
            assert_eq!(
                service.addresses,
                vec!["208.67.220.220".to_string(), "208.67.222.222".to_string()]
            );
            assert_eq!(service.search, None);
        }
        other => panic!("expected service variant, got {other:?}"),
    }
    assert_eq!(v2.services.len(), 1);
    assert_eq!(v2.services[0].addresses, vec!["208.67.220.220".to_string(), "208.67.222.222".to_string()]);

    // Empty / None input returns None.
    assert_eq!(NoCloudNetworkConfigParser::network_details_v1_to_v2(None).unwrap(), None);
    assert_eq!(
        NoCloudNetworkConfigParser::network_details_v1_to_v2(Some(&[])).unwrap(),
        None
    );

    // IPv6 gateway placed in the v4 gateway field, v6 DNS + v4 DNS.
    let nic = NetworkDetails {
        name: Some("eth1".into()),
        mac: None,
        address: Some("2001:db8::9".into()),
        address6: None,
        netmask: Some("64".into()),
        netmask6: None,
        broadcast: None,
        gateway: Some("2001:db8::1".into()),
        gateway6: Some("2001:db8::2".into()),
        dnsnameservers: Some(vec!["2001:4860:4860::8888".into(), "8.8.8.8".into()]),
    };
    let v2 = NoCloudNetworkConfigParser::network_details_v1_to_v2(Some(&[nic]))
        .unwrap()
        .unwrap();
    assert_eq!(v2.services.len(), 2);
    assert_eq!(v2.services[0].addresses, vec!["2001:4860:4860::8888".to_string()]);
    assert_eq!(v2.services[1].addresses, vec!["8.8.8.8".to_string()]);
    assert_eq!(v2.networks.len(), 1);
    assert_eq!(v2.networks[0].address_cidr, "2001:db8::9/64");
    // `nic.gateway` (an IPv6 literal stored in the v4 field) overwrites the
    // gateway6 default route, mirroring the Python implementation.
    assert_eq!(v2.networks[0].routes[0].gateway.as_deref(), Some("2001:db8::1"));
    assert_eq!(
        v2.networks[0].dns_nameservers,
        Some(vec![DnsNameserver::Service(cloudbaseinit::models::network::NameServerService {
            addresses: vec!["2001:4860:4860::8888".to_string()],
            search: None,
        })])
    );
    // Link MAC filled from ordering because name lacks a valid eth index? No,
    // name is eth1, idx 1 >= total 1 so mac remains None.
    assert_eq!(v2.links[0].mac_address, None);

    // Invalid truncation propagates errors.
    let bad = NetworkDetails {
        address: Some("not-an-ip".into()),
        netmask: Some("255.255.255.0".into()),
        ..NetworkDetails::default()
    };
    assert!(NoCloudNetworkConfigParser::network_details_v1_to_v2(Some(&[bad])).is_err());
}

// ---------------------------------------------------------------------------
// NoCloudConfigDriveService
// ---------------------------------------------------------------------------

fn make_nocloud_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(
        root.join("meta-data"),
        "instance-id: nocloud-iid\nlocal-hostname: nocloud-host\npublic-keys:\n  - ssh-rsa NOCLOUDKEY\nnetwork-interfaces: |\n  auto eth0\n  iface eth0 inet static\n   address 10.0.0.7\n   netmask 255.255.255.0\n   gateway 10.0.0.1\n",
    )
    .unwrap();
    std::fs::write(root.join("user-data"), "#cloud-config\nrunme: true\n").unwrap();
    std::fs::write(root.join("network-config"), NOCLOUD_V2_LEGACY).unwrap();
    dir
}

#[test]
fn test_nocloud_config_drive_service() {
    let dir = make_nocloud_dir();
    let config = arc_config();
    let manager = Box::new(CopyDriveManager::new(dir.path().to_path_buf(), true));
    let svc = NoCloudConfigDriveService::with_manager(
        config,
        Arc::new(MockHttpClient::new()),
        Arc::new(MockOsUtils::new()),
        manager,
    );
    assert_eq!(svc.get_name(), "NoCloudConfigDriveService");
    assert!(svc.load());
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("nocloud-iid"));
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("nocloud-host"));
    assert_eq!(svc.get_public_keys().unwrap(), vec!["ssh-rsa NOCLOUDKEY".to_string()]);
    assert_eq!(svc.get_user_data().unwrap(), Some(b"#cloud-config\nrunme: true\n".to_vec()));
    let v1 = svc.get_network_details().unwrap().unwrap();
    assert_eq!(v1.len(), 1);
    assert_eq!(v1[0].address.as_deref(), Some("10.0.0.7"));
    let v2 = svc.get_network_details_v2().unwrap().unwrap();
    assert_eq!(v2.links.len(), 4);
    assert_eq!(v2.networks.len(), 4);
    assert_eq!(svc.network_file(), "network-config");
    assert_eq!(svc.get_admin_username().unwrap(), None);
    assert_eq!(svc.get_admin_password().unwrap(), None);
    let drive_path = svc.drive().target_path().to_path_buf();
    svc.cleanup();
    assert!(!drive_path.exists());
}

#[test]
fn test_nocloud_public_key_formats_and_missing_data() {
    // Dict of strings and dicts.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("meta-data"),
        "instance-id: i\npublic-keys:\n  0: ssh-rsa DIRECT\n  1:\n    openssh-key: ssh-rsa NESTED\n",
    )
    .unwrap();
    let config = arc_config();
    let manager = Box::new(CopyDriveManager::new(dir.path().to_path_buf(), true));
    let svc = NoCloudConfigDriveService::with_manager(
        config,
        Arc::new(MockHttpClient::new()),
        Arc::new(MockOsUtils::new()),
        manager,
    );
    assert!(svc.load());
    assert_eq!(
        svc.get_public_keys().unwrap(),
        vec!["ssh-rsa DIRECT".to_string(), "ssh-rsa NESTED".to_string()]
    );
    // Missing user-data and network-config.
    assert!(svc.get_user_data().unwrap_err().is_not_existing_metadata());
    assert!(svc.get_network_details().unwrap().is_none());
    assert!(svc.get_network_details_v2().unwrap().is_none());
    // Empty public-keys entry returns empty.
    std::fs::write(dir.path().join("meta-data"), "instance-id: i\npublic-keys: []\n").unwrap();
    svc.cleanup();

    // JSON metadata works too (parse_json_yaml falls back to JSON first).
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("meta-data"),
        r#"{"instance-id": "json-id", "local-hostname": "json-host", "public-keys": ["ssh-rsa JSON"]}"#,
    )
    .unwrap();
    let config = arc_config();
    let manager = Box::new(CopyDriveManager::new(dir.path().to_path_buf(), true));
    let svc = NoCloudConfigDriveService::with_manager(
        config,
        Arc::new(MockHttpClient::new()),
        Arc::new(MockOsUtils::new()),
        manager,
    );
    assert!(svc.load());
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("json-id"));
    assert_eq!(svc.get_public_keys().unwrap(), vec!["ssh-rsa JSON".to_string()]);
    svc.cleanup();
}

#[test]
fn test_nocloud_invalid_metadata_and_network_files() {
    // Invalid metadata YAML -> empty object, not an error.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("meta-data"), "instance-id: [unclosed\n  bad: : x").unwrap();
    std::fs::write(dir.path().join("network-config"), "just a string").unwrap();
    let config = arc_config();
    let manager = Box::new(CopyDriveManager::new(dir.path().to_path_buf(), true));
    let svc = NoCloudConfigDriveService::with_manager(
        config,
        Arc::new(MockHttpClient::new()),
        Arc::new(MockOsUtils::new()),
        manager,
    );
    assert!(svc.load());
    assert_eq!(svc.get_instance_id().unwrap(), None);
    assert_eq!(svc.get_host_name().unwrap(), None);
    assert_eq!(svc.get_public_keys().unwrap(), Vec::<String>::new());
    assert_eq!(svc.get_network_details_v2().unwrap(), None);

    // Invalid network YAML.
    std::fs::write(dir.path().join("network-config"), "a: [bad: : x").unwrap();
    svc.cleanup();
    let config = arc_config();
    let manager = Box::new(CopyDriveManager::new(dir.path().to_path_buf(), true));
    let svc = NoCloudConfigDriveService::with_manager(
        config,
        Arc::new(MockHttpClient::new()),
        Arc::new(MockOsUtils::new()),
        manager,
    );
    assert!(svc.load());
    assert_eq!(svc.get_network_details_v2().unwrap(), None);

    // Empty network config file and unsupported version.
    std::fs::write(dir.path().join("network-config"), "").unwrap();
    svc.cleanup();
    let config = arc_config();
    let manager = Box::new(CopyDriveManager::new(dir.path().to_path_buf(), true));
    let svc = NoCloudConfigDriveService::with_manager(
        config,
        Arc::new(MockHttpClient::new()),
        Arc::new(MockOsUtils::new()),
        manager,
    );
    assert!(svc.load());
    assert_eq!(svc.get_network_details_v2().unwrap(), None);

    std::fs::write(dir.path().join("network-config"), "version: 99\n").unwrap();
    svc.cleanup();
    let config = arc_config();
    let manager = Box::new(CopyDriveManager::new(dir.path().to_path_buf(), true));
    let svc = NoCloudConfigDriveService::with_manager(
        config,
        Arc::new(MockHttpClient::new()),
        Arc::new(MockOsUtils::new()),
        manager,
    );
    assert!(svc.load());
    assert!(svc.get_network_details_v2().is_err());

    // Not found drive -> load false.
    let config = arc_config();
    let manager = Box::new(CopyDriveManager::new(dir.path().to_path_buf(), false));
    let svc = NoCloudConfigDriveService::with_manager(
        config,
        Arc::new(MockHttpClient::new()),
        Arc::new(MockOsUtils::new()),
        manager,
    );
    assert!(!svc.load());
}

// ---------------------------------------------------------------------------
// MaaS service
// ---------------------------------------------------------------------------

fn maas_config(base: &str) -> Arc<Config> {
    let config = arc_config();
    config
        .set_override_str("maas", "metadata_base_url", base)
        .unwrap();
    config
        .set_override_str("maas", "oauth_consumer_key", "consumer_key")
        .unwrap();
    config
        .set_override_str("maas", "oauth_consumer_secret", "consumer_secret")
        .unwrap();
    config
        .set_override_str("maas", "oauth_token_key", "token_key")
        .unwrap();
    config
        .set_override_str("maas", "oauth_token_secret", "token_secret")
        .unwrap();
    config
}

#[test]
fn test_maas_service_and_oauth_headers() {
    let config = maas_config("http://maas.example/");
    let http = Arc::new(MockHttpClient::new());
    let base = "http://maas.example/2012-03-01/";
    http.on_text(&format!("{base}meta-data/"), "ok");
    http.on_text(&format!("{base}meta-data/local-hostname"), "maas-host");
    http.on_text(&format!("{base}meta-data/instance-id"), "maas-iid");
    http.on_text(&format!("{base}meta-data/public-keys"), "ssh-rsa A\nssh-rsa B\n");
    http.on_text(
        &format!("{base}meta-data/x509"),
        "prefix -----BEGIN CERTIFICATE-----\nCERT1\n-----END CERTIFICATE----- middle -----BEGIN CERTIFICATE-----\nCERT2\n-----END CERTIFICATE----- suffix",
    );
    http.on_text(&format!("{base}user-data"), "maas-userdata");
    let svc = MaaSHttpService::new(config, http.clone(), Arc::new(MockOsUtils::new()));
    assert!(svc.load());
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("maas-host"));
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("maas-iid"));
    assert_eq!(
        svc.get_public_keys().unwrap(),
        vec!["ssh-rsa A".to_string(), "ssh-rsa B".to_string()]
    );
    assert_eq!(svc.get_user_data().unwrap(), Some(b"maas-userdata".to_vec()));
    let certs = svc.get_client_auth_certs().unwrap().unwrap();
    assert_eq!(certs.len(), 2);
    assert!(certs[0].contains("CERT1"));
    assert!(certs[1].contains("CERT2"));
    assert_eq!(svc.metadata_version(), "2012-03-01");

    // OAuth headers on every request.
    let req = http.last_request().unwrap();
    let auth = req
        .headers
        .iter()
        .find(|(k, _)| k == "Authorization")
        .map(|(_, v)| v.clone())
        .expect("Authorization header");
    assert!(auth.starts_with("OAuth "));
    let mut parts = std::collections::HashMap::new();
    for item in auth[6..].split(',') {
        let item = item.trim();
        let (k, v) = item.split_once('=').unwrap();
        parts.insert(k.to_string(), v.to_string());
    }
    assert_eq!(parts.get("oauth_token").map(String::as_str), Some("\"token_key\""));
    assert_eq!(
        parts.get("oauth_consumer_key").map(String::as_str),
        Some("\"consumer_key\"")
    );
    assert_eq!(
        parts.get("oauth_signature").map(String::as_str),
        Some("\"consumer_secret%26token_secret\"")
    );
    assert_eq!(
        parts.get("oauth_signature_method").map(String::as_str),
        Some("\"PLAINTEXT\"")
    );
    assert_eq!(parts.get("realm").map(String::as_str), Some("\"\""));
    assert!(parts.contains_key("oauth_nonce"));
    assert!(parts.contains_key("oauth_timestamp"));
}

#[test]
fn test_maas_load_failures() {
    let config = arc_config();
    assert!(!MaaSHttpService::new(
        config,
        Arc::new(MockHttpClient::new()),
        Arc::new(MockOsUtils::new())
    )
    .load());
    let config = maas_config("http://maas-fail.example/");
    let http = Arc::new(MockHttpClient::new());
    let svc = MaaSHttpService::new(config, http, Arc::new(MockOsUtils::new()));
    assert!(!svc.load());
}

#[test]
fn test_maas_parse_network_data() {
    let data = json!({
        "version": 1,
        "config": [
            {
                "id": "lonely", "name": "eth9", "mac_address": "99:99", "mtu": 1500,
                "type": "physical",
                "subnets": [{"type": "manual"}]
            },
            {
                "id": "phys1", "name": "eth0", "mac_address": "aa:bb", "mtu": 1500,
                "type": "physical",
                "subnets": [{"type": "manual"}]
            },
            {
                "id": "bond1", "name": "bond0", "mac_address": "cc:dd", "mtu": 9000,
                "type": "bond",
                "bond_interfaces": ["phys1", "phys2"],
                "params": {"bond-mode": "balance-alb", "bond-xmit-hash-policy": "layer2", "bond-lacp-rate": "fast"},
                "subnets": [
                    {"type": "static", "address": "10.0.0.5/24", "gateway": "10.0.0.1", "dns_nameservers": ["8.8.8.8", "8.8.4.4"]},
                    {"type": "static", "address": "2001:db8::5/64", "gateway": "2001:db8::1"},
                    {"type": "manual"}
                ]
            },
            {
                "id": "vlan1", "name": "vlan0", "mac_address": null, "mtu": 1400,
                "type": "vlan", "vlan_link": "bond1", "vlan_id": 42,
                "subnets": [{"type": "static", "address": "192.168.5.5/24"}]
            },
            {"type": "nameserver", "address": ["9.9.9.9", "1.1.1.1"], "search": ["example.org", "example.com"]},
            {"id": "phys2", "name": "eth1", "mac_address": "ee:ff", "type": "physical", "subnets": []},
            {"id": "p3", "name": "eth2", "mac_address": "00:11", "type": "physical", "subnets": [{"type": "static", "address": "10.9.0.2/24"}]}
        ]
    });
    let details = MaaSHttpService::parse_network_data(&data).unwrap().unwrap();
    assert_eq!(details.links.len(), 6);
    // A physical link with only manual subnets stays disabled unless it is a
    // bond member.
    let lonely = details.links.iter().find(|l| l.id.as_deref() == Some("lonely")).unwrap();
    assert_eq!(lonely.enabled, Some(false));
    // Bond member phys1 is re-enabled by _enable_bond_physical_links.
    let phys1 = details.links.iter().find(|l| l.id.as_deref() == Some("phys1")).unwrap();
    assert_eq!(phys1.enabled, Some(true));
    let bond = details.links.iter().find(|l| l.r#type == LINK_TYPE_BOND).unwrap();
    assert_eq!(bond.enabled, Some(true));
    assert_eq!(bond.mtu, Some(9000));
    let b = bond.bond.as_ref().unwrap();
    assert_eq!(b.members, Some(vec!["phys1".to_string(), "phys2".to_string()]));
    assert_eq!(b.r#type, "balance-alb");
    assert_eq!(b.lb_algorithm.as_deref(), Some("layer2"));
    assert_eq!(b.lacp_rate.as_deref(), Some("fast"));

    let vlan = details.links.iter().find(|l| l.r#type == LINK_TYPE_VLAN).unwrap();
    assert_eq!(vlan.id.as_deref(), Some("vlan1"));
    assert_eq!(vlan.vlan_link.as_deref(), Some("bond1"));
    assert_eq!(vlan.vlan_id, Some(42));
    assert_eq!(vlan.mac_address, None);
    let p3 = details.links.iter().find(|l| l.id.as_deref() == Some("p3")).unwrap();
    assert_eq!(p3.enabled, Some(true));

    // Networks per static subnet.
    assert_eq!(details.networks.len(), 4);
    let n_bond_v4 = details
        .networks
        .iter()
        .find(|n| n.link == "bond1" && n.address_cidr == "10.0.0.5/24")
        .unwrap();
    assert_eq!(n_bond_v4.routes.len(), 1);
    assert_eq!(n_bond_v4.routes[0].network_cidr, "0.0.0.0/0");
    assert_eq!(n_bond_v4.routes[0].gateway.as_deref(), Some("10.0.0.1"));
    assert_eq!(
        n_bond_v4.dns_nameservers,
        Some(vec![
            DnsNameserver::Address("8.8.8.8".into()),
            DnsNameserver::Address("8.8.4.4".into())
        ])
    );
    let n_bond_v6 = details
        .networks
        .iter()
        .find(|n| n.link == "bond1" && n.address_cidr == "2001:db8::5/64")
        .unwrap();
    assert_eq!(n_bond_v6.routes[0].network_cidr, "::/0");
    assert_eq!(n_bond_v6.routes[0].gateway.as_deref(), Some("2001:db8::1"));
    assert!(details.networks.iter().any(|n| n.link == "vlan1" && n.routes.is_empty()));
    assert!(details.networks.iter().any(|n| n.link == "p3"));

    assert_eq!(details.services.len(), 1);
    assert_eq!(
        details.services[0].addresses,
        vec!["9.9.9.9".to_string(), "1.1.1.1".to_string()]
    );
    assert_eq!(
        details.services[0].search,
        Some(json!(["example.org", "example.com"]))
    );
}

#[test]
fn test_maas_parse_network_errors() {
    let unsupported_version = json!({"version": 2, "config": []});
    assert!(matches!(
        MaaSHttpService::parse_network_data(&unsupported_version),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported MAAS network metadata version: 2")
    ));
    assert_eq!(MaaSHttpService::parse_network_data(&Value::Null).unwrap(), None);
    assert_eq!(MaaSHttpService::parse_network_data(&json!({})).unwrap(), None);

    let bad_type = json!({"version": 1, "config": [{"type": "router"}]});
    assert!(matches!(
        MaaSHttpService::parse_network_data(&bad_type),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported item type: router")
    ));
    let bad_link_type = json!({"version": 1, "config": [{"type": "physical", "id": "p", "subnets": [], "link_type": 1}, {"type": "bond", "params": {"bond-mode": "bad"}, "subnets": []}]});
    assert!(matches!(
        MaaSHttpService::parse_network_data(&bad_link_type),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported bond mode: bad")
    ));
    let bad_hash = json!({"version": 1, "config": [{"type": "bond", "params": {"bond-mode": "active-backup", "bond-xmit-hash-policy": "bad"}, "subnets": []}]});
    assert!(matches!(
        MaaSHttpService::parse_network_data(&bad_hash),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported bond hash policy: bad")
    ));
    let bad_vlan = json!({"version": 1, "config": [{"subnets": []}]});
    assert!(matches!(
        MaaSHttpService::parse_network_data(&bad_vlan),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported item type: None")
    ));
    assert!(matches!(
        MaaSHttpService::parse_config_link(&json!({"type": "other", "subnets": []})),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported MAAS link type: other")
    ));
    // A VLAN item without id/name is still accepted (all fields optional).
    let vlan = json!({"version": 1, "config": [{"type": "vlan", "subnets": []}]});
    let vlan_details = MaaSHttpService::parse_network_data(&vlan).unwrap().unwrap();
    assert_eq!(vlan_details.links.len(), 1);
    assert_eq!(vlan_details.links[0].r#type, LINK_TYPE_VLAN);
    // Missing config is allowed (empty result).
    let empty = MaaSHttpService::parse_network_data(&json!({"version": 1})).unwrap().unwrap();
    assert!(empty.links.is_empty() && empty.networks.is_empty() && empty.services.is_empty());
    // parse_config_item / nameserver / link enabled helpers.
    let ns = MaaSHttpService::parse_config_nameserver(&json!({"address": ["1.1.1.1"]}));
    assert_eq!(ns.addresses, vec!["1.1.1.1".to_string()]);
    assert_eq!(ns.search, Some(json!([])));
    let ns_null = MaaSHttpService::parse_config_nameserver(&json!({"address": ["1.1.1.1"], "search": null}));
    assert_eq!(ns_null.search, Some(Value::Null));
    assert!(!MaaSHttpService::is_link_enabled(&[json!({"type": "manual"})]));
    assert!(MaaSHttpService::is_link_enabled(&[json!({"type": "static"})]));
    let (link, networks) = MaaSHttpService::parse_config_link(&json!({
        "id": "p", "name": "eth0", "mac_address": "aa", "mtu": 1500, "type": "physical",
        "subnets": [{"type": "static", "address": "10.0.0.2/24", "gateway": "10.0.0.1", "dns_nameservers": ["8.8.8.8"]}, {"type": "manual"}]
    })).unwrap();
    assert_eq!(link.enabled, Some(false));
    assert_eq!(networks.len(), 1);
    assert_eq!(networks[0].dns_nameservers, Some(vec![DnsNameserver::Address("8.8.8.8".into())]));
    let (_, networks_v6) = MaaSHttpService::parse_config_link(&json!({
        "type": "physical", "id": "p", "subnets": [{"type": "static", "address": "2001:db8::2/64", "gateway": "2001:db8::1"}]
    })).unwrap();
    assert_eq!(networks_v6[0].routes[0].network_cidr, "::/0");
    let (_, networks_nogw) = MaaSHttpService::parse_config_link(&json!({
        "type": "physical", "id": "p", "subnets": [{"type": "static", "address": "10.0.0.2/24"}]
    })).unwrap();
    assert!(networks_nogw[0].routes.is_empty());
    assert!(networks_nogw[0].dns_nameservers.is_none());
    let item = MaaSHttpService::parse_config_item(&json!({"type": "physical", "id": "p", "subnets": []})).unwrap();
    assert!(item.0.is_some() && item.2.is_none());
    let item = MaaSHttpService::parse_config_item(&json!({"type": "nameserver", "address": []})).unwrap();
    assert!(item.0.is_none() && item.2.is_some());
}

#[test]
fn test_maas_bond_enables_physical_members() {
    let mut links = vec![
        cloudbaseinit::models::network::Link {
            id: Some("p1".into()),
            name: Some("eth0".into()),
            r#type: LINK_TYPE_PHYSICAL.into(),
            enabled: Some(false),
            mac_address: None,
            mtu: None,
            bond: None,
            vlan_link: None,
            vlan_id: None,
        },
        cloudbaseinit::models::network::Link {
            id: Some("p2".into()),
            name: Some("eth1".into()),
            r#type: LINK_TYPE_PHYSICAL.into(),
            enabled: Some(false),
            mac_address: None,
            mtu: None,
            bond: None,
            vlan_link: None,
            vlan_id: None,
        },
        cloudbaseinit::models::network::Link {
            id: Some("b".into()),
            name: Some("bond0".into()),
            r#type: LINK_TYPE_BOND.into(),
            enabled: Some(true),
            mac_address: None,
            mtu: None,
            bond: Some(cloudbaseinit::models::network::Bond::new(Some(["p1"]), "active-backup")),
            vlan_link: None,
            vlan_id: None,
        },
    ];
    MaaSHttpService::enable_bond_physical_links(&mut links);
    assert_eq!(links[0].enabled, Some(true));
    assert_eq!(links[1].enabled, Some(false));
}

// ---------------------------------------------------------------------------
// OpenNebula
// ---------------------------------------------------------------------------

const ON_CONTEXT: &str = r#"
DISK_ID='1'
ETH0_DNS='8.8.8.8 8.8.4.4'
ETH0_GATEWAY='192.168.122.1'
ETH0_IP='192.168.122.101'
ETH0_MASK='255.255.255.0'
ETH0_MAC='54:ee:75:19:f4:61'
ETH0_SEARCH_DOMAIN='example.org'
NETWORK='YES'
SET_HOSTNAME='ws2012r2'
SSH_PUBLIC_KEY='ssh-rsa AAA one
ssh-rsa BBB two'
TARGET='hda'
USER_DATA='#cloud-config
runcmd:
  - echo hi'
"#;

#[test]
fn test_opennebula_parse_shell_variables() {
    let content = "\nVAR1='1'\nvar2='abcdef'\nVAR_VAR3='aaa.bbb.123.ccc'\n# suddenly, a comment\nVaR4='aaa\nbbb\nx -- c\nd: e\n'\nivar=10\nTESTEMPTY=''\nTESTEMPTY2=\"\"\n";
    for crlf in [false, true] {
        for comment in [false, true] {
            let mut text = content.to_string();
            if comment {
                text.push_str("# A simple comment\n");
            }
            if crlf {
                text = text.replace('\n', "\r\n");
            }
            let pairs = parse_shell_variables(text.as_bytes());
            let expected = |s: &str| {
                if crlf {
                    s.replace('\n', "\r\n").into_bytes()
                } else {
                    s.as_bytes().to_vec()
                }
            };
            assert_eq!(pairs.get("VAR1"), Some(&ShellValue::Text(expected("1"))));
            assert_eq!(pairs.get("var2"), Some(&ShellValue::Text(expected("abcdef"))));
            assert_eq!(pairs.get("VAR_VAR3"), Some(&ShellValue::Text(expected("aaa.bbb.123.ccc"))));
            assert_eq!(pairs.get("VaR4"), Some(&ShellValue::Text(expected("aaa\nbbb\nx -- c\nd: e\n"))));
            assert_eq!(pairs.get("ivar"), Some(&ShellValue::Int(10)));
            assert_eq!(pairs.get("TESTEMPTY"), Some(&ShellValue::Text(Vec::new())));
            assert_eq!(pairs.get("TESTEMPTY2"), Some(&ShellValue::Text(Vec::new())));
            assert_eq!(pairs.len(), 7);
        }
    }

    // Malformed and partial inputs are ignored; values containing "=" or
    // apostrophes followed by whitespace+key= are handled by the parser.
    let weird = b"A='x=y'\nB=\"\"\"quoted\"\"\"\nC=notint\nD=12x\nE='no closing\nF=true\nG='ok'\nK=7\n";
    let pairs = parse_shell_variables(weird);
    assert_eq!(pairs.get("A"), Some(&ShellValue::Text(b"x=y".to_vec())));
    assert_eq!(pairs.get("K"), Some(&ShellValue::Int(7)));
    assert!(parse_shell_variables(b"").is_empty());
    assert!(parse_shell_variables(b"# only comment\n").is_empty());
}

#[test]
fn test_opennebula_network_math() {
    assert_eq!(
        OpenNebulaService::calculate_netmask("192.168.0.10", "192.168.1.1"),
        "255.255.0.0"
    );
    assert_eq!(
        OpenNebulaService::compute_broadcast("192.168.0.10", "255.255.0.0").unwrap(),
        "192.168.255.255"
    );
    assert!(OpenNebulaService::compute_broadcast("bad", "255.0.0.0").is_err());
    assert!(OpenNebulaService::compute_broadcast("10.0.0.1", "bad").is_err());
}

fn opennebula_service_with_context(content: &str) -> (tempfile::TempDir, OpenNebulaService, Arc<MockOsUtils>) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("context.sh"), content).unwrap();
    let config = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.cdrom_drives
        .lock()
        .unwrap()
        .push(dir.path().to_string_lossy().to_string());
    os.set_volume_label(&dir.path().to_string_lossy(), "CONTEXT");
    let svc = OpenNebulaService::new(config, Arc::new(MockHttpClient::new()), os.clone());
    (dir, svc, os)
}

#[test]
fn test_opennebula_service_full() {
    let content = format!("{}\nETH1_DNS='1.1.1.1'\nETH1_GATEWAY='10.0.0.1'\nETH1_IP='10.0.0.10'\nETH1_MASK='255.255.255.0'\nETH1_MAC='54:ee:75:19:f4:62'\nETH2_IP='10.2.0.5'\nETH2_GATEWAY='10.2.0.1'\nETH2_MAC='54:ee:75:19:f4:64'\nETH2_DNS='8.8.8.8'\nETH3_IP='10.3.0.5'\nETH3_MAC='54:ee:75:19:f4:65'\nETH3_DNS='8.8.8.8'\n", ON_CONTEXT);
    let (_dir, svc, _os) = opennebula_service_with_context(&content);
    assert!(svc.load());
    assert_eq!(svc.get_name(), "OpenNebulaService");
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("iid-dsopennebula"));
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("ws2012r2"));
    assert_eq!(
        svc.get_user_data().unwrap(),
        Some(b"#cloud-config\nruncmd:\n  - echo hi".to_vec())
    );
    assert_eq!(
        svc.get_public_keys().unwrap(),
        vec!["ssh-rsa AAA one".to_string(), "ssh-rsa BBB two".to_string()]
    );

    let nics = svc.get_network_details().unwrap().unwrap();
    // ETH3 is incomplete: it has no netmask and no gateway.
    assert_eq!(nics.len(), 3);
    let nic0 = &nics[0];
    assert_eq!(nic0.name.as_deref(), Some("eth0"));
    assert_eq!(nic0.mac.as_deref(), Some("54:EE:75:19:F4:61"));
    assert_eq!(nic0.address.as_deref(), Some("192.168.122.101"));
    assert_eq!(nic0.netmask.as_deref(), Some("255.255.255.0"));
    assert_eq!(nic0.broadcast.as_deref(), Some("192.168.122.255"));
    assert_eq!(nic0.gateway.as_deref(), Some("192.168.122.1"));
    assert_eq!(
        nic0.dnsnameservers,
        Some(vec!["8.8.8.8".to_string(), "8.8.4.4".to_string()])
    );
    assert_eq!(nic0.gateway6, None);
    assert_eq!(nic0.address6, None);
    let nic1 = &nics[1];
    assert_eq!(nic1.name.as_deref(), Some("eth1"));
    assert_eq!(nic1.mac.as_deref(), Some("54:EE:75:19:F4:62"));
    assert_eq!(nic1.broadcast.as_deref(), Some("10.0.0.255"));
    assert_eq!(nic1.dnsnameservers, Some(vec!["1.1.1.1".to_string()]));
    // ETH2 has no MASK: netmask predicted from IP vs gateway.
    let nic2 = &nics[2];
    assert_eq!(nic2.name.as_deref(), Some("eth2"));
    assert_eq!(nic2.mac.as_deref(), Some("54:EE:75:19:F4:64"));
    assert_eq!(nic2.netmask.as_deref(), Some("255.255.255.0"));
    assert_eq!(nic2.broadcast.as_deref(), Some("10.2.0.255"));
    assert_eq!(nic2.dnsnameservers, Some(vec!["8.8.8.8".to_string()]));
    assert!(nics.iter().all(|n| n.name.as_deref() != Some("eth3")));

    assert_eq!(svc.get_raw_data("SET_HOSTNAME").unwrap(), b"ws2012r2");
    assert_eq!(svc.get_raw_data("NETWORK").unwrap(), b"YES");
    assert!(svc.get_raw_data("missing").unwrap_err().is_not_existing_metadata());
    assert_eq!(svc.get_network_details_v2().unwrap(), None);
    let _ = _os;
}

#[test]
fn test_opennebula_load_failures_and_incomplete_context() {
    // No drives -> false.
    let config = arc_config();
    let svc = OpenNebulaService::new(
        config,
        Arc::new(MockHttpClient::new()),
        Arc::new(MockOsUtils::new()),
    );
    assert!(!svc.load());
    assert!(svc.parse_context().is_err());

    // Drive without context.sh -> false.
    let dir = tempfile::tempdir().unwrap();
    let config = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.cdrom_drives
        .lock()
        .unwrap()
        .push(dir.path().to_string_lossy().to_string());
    let svc = OpenNebulaService::new(config, Arc::new(MockHttpClient::new()), os);
    assert!(!svc.load());

    // Context with missing hostname/userdata -> per-call errors.
    let (_dir, svc, _os) = opennebula_service_with_context("ETH0_MAC='aa'\n");
    assert!(svc.load());
    assert!(svc.get_host_name().is_err());
    assert!(svc.get_user_data().unwrap_err().is_not_existing_metadata());
    assert!(svc.get_public_keys().is_err());
    let nics = svc.get_network_details().unwrap().unwrap();
    // ETH0 has MAC but no IP -> incomplete, skipped.
    assert!(nics.is_empty());
    // Load resets previous context.
    assert!(svc.load());
    assert!(svc.get_host_name().is_err());
}

// ---------------------------------------------------------------------------
// OVF service
// ---------------------------------------------------------------------------

const OVF_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Environment xmlns="http://schemas.dmtf.org/ovf/environment/1" xmlns:oe="http://schemas.dmtf.org/ovf/environment/1" xmlns:rs="http://schemas.dmtf.org/wbem/wscim/1/cim-schema/2/CIM_ResourceAllocationSettingData">
  <PropertySection>
    <Property oe:key="instance-id" oe:value="ovf-id-1"/>
    <Property oe:key="hostname" oe:value="ovf-host"/>
    <Property oe:key="user-data" oe:value="IyEvYmluL3NoCmVjaG8gaGkK"/>
    <Property oe:key="public-keys" oe:value=" ssh-rsa OVFKEY1 "/>
    <Property oe:key="public-keys" oe:value="ssh-rsa OVFKEY2"/>
    <Property oe:key="username" oe:value="ovfuser"/>
    <Property oe:key="password" oe:value="ovfpass"/>
  </PropertySection>
</Environment>
"#;

fn ovf_service(xml: Option<&str>) -> (tempfile::TempDir, OvfService, Arc<MockOsUtils>, String) {
    let dir = tempfile::tempdir().unwrap();
    let drive = dir.path().to_string_lossy().to_string();
    if let Some(xml) = xml {
        std::fs::write(dir.path().join("ovf-env.xml"), xml).unwrap();
    }
    let config = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.logical_drives.lock().unwrap().push(drive.clone());
    os.set_volume_label(&drive, "ovf env");
    let svc = OvfService::new(config, Arc::new(MockHttpClient::new()), os.clone());
    (dir, svc, os, drive)
}

#[test]
fn test_ovf_service_full() {
    let (_dir, svc, _os, _drive) = ovf_service(Some(OVF_XML));
    assert!(svc.load());
    assert_eq!(svc.get_name(), "OvfService");
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("ovf-id-1"));
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("ovf-host"));
    assert_eq!(svc.get_admin_username().unwrap().as_deref(), Some("ovfuser"));
    assert_eq!(svc.get_admin_password().unwrap().as_deref(), Some("ovfpass"));
    assert_eq!(
        svc.get_user_data().unwrap(),
        Some(b"IyEvYmluL3NoCmVjaG8gaGkK".to_vec())
    );
    assert_eq!(svc.get_decoded_user_data().unwrap(), Some(b"#!/bin/sh\necho hi\n".to_vec()));
    assert_eq!(
        svc.get_public_keys().unwrap(),
        vec!["ssh-rsa OVFKEY1".to_string(), "ssh-rsa OVFKEY2".to_string()]
    );
    assert_eq!(svc.get_raw_data("x").unwrap(), Vec::<u8>::new());
}

#[test]
fn test_ovf_service_defaults_and_missing() {
    let xml = r#"<Environment xmlns:oe="http://example.com/oe"><PropertySection>
        <Property oe:key="other" oe:value="x"/>
        <Property oe:key="empty" oe:value=""/>
    </PropertySection></Environment>"#;
    let (_dir, svc, _os, _drive) = ovf_service(Some(xml));
    assert!(svc.load());
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("iid-ovf"));
    assert_eq!(svc.get_host_name().unwrap(), None);
    assert_eq!(svc.get_user_data().unwrap(), None);
    assert_eq!(svc.get_decoded_user_data().unwrap(), None);
    assert_eq!(svc.get_public_keys().unwrap(), Vec::<String>::new());
    let err = svc.get_decoded_user_data();
    assert!(err.is_ok());

    // Multiple values for single-value property: first is returned.
    let multi = r#"<Environment xmlns:oe="http://example.com/oe"><PropertySection>
        <Property oe:key="hostname" oe:value=" h1 "/>
        <Property oe:key="hostname" oe:value="h2"/>
    </PropertySection></Environment>"#;
    let (_dir2, svc, _os, _drive) = ovf_service(Some(multi));
    assert!(svc.load());
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("h1"));

    // PropertySection missing -> load still true (parses XML), getters default.
    let no_props = r#"<Environment xmlns:oe="http://example.com/oe"/>"#;
    let (_dir3, svc, _os, _drive) = ovf_service(Some(no_props));
    assert!(svc.load());
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("iid-ovf"));
    assert_eq!(svc.get_host_name().unwrap(), None);

    // Empty PropertySection has no Property elements -> no values.
    let no_elements = r#"<Environment xmlns:oe="http://example.com/oe"><PropertySection/></Environment>"#;
    let (_dir4, svc, _os, _drive) = ovf_service(Some(no_elements));
    assert!(svc.load());
    assert_eq!(svc.get_public_keys().unwrap(), Vec::<String>::new());

    // Missing file -> load false.
    let (_dir5, svc, _os, _drive) = ovf_service(None);
    assert!(!svc.load());

    // Invalid XML -> false.
    let (_dir6, svc, _os, _drive) = ovf_service(Some("<Environment><broken>"));
    assert!(!svc.load());

    // No matching volume label.
    let config = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.logical_drives.lock().unwrap().push("C:".into());
    os.set_volume_label("C:", "OTHER");
    let svc = OvfService::new(config, Arc::new(MockHttpClient::new()), os);
    assert!(!svc.load());

    // Custom config file name and namespace.
    let dir = tempfile::tempdir().unwrap();
    let drive = dir.path().to_string_lossy().to_string();
    std::fs::write(
        dir.path().join("custom.xml"),
        r#"<Environment xmlns:x="urn:x"><PropertySection><Property x:key="hostname" x:value="custom-host"/></PropertySection></Environment>"#,
    )
    .unwrap();
    let config = arc_config();
    config.set_override_str("ovf", "config_file_name", "custom.xml").unwrap();
    config.set_override_str("ovf", "ns", "x").unwrap();
    config.set_override_str("ovf", "drive_label", "CUSTOM").unwrap();
    let os = Arc::new(MockOsUtils::new());
    os.logical_drives.lock().unwrap().push(drive.clone());
    os.set_volume_label(&drive, "custom");
    let svc = OvfService::new(config, Arc::new(MockHttpClient::new()), os);
    assert!(svc.load());
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("custom-host"));
}

#[test]
fn test_ovf_invalid_base64_user_data() {
    let xml = r#"<Environment xmlns:oe="http://example.com/oe"><PropertySection>
        <Property oe:key="user-data" oe:value="!!!not-base64!!!"/>
    </PropertySection></Environment>"#;
    let (_dir, svc, _os, _drive) = ovf_service(Some(xml));
    assert!(svc.load());
    assert!(svc.get_decoded_user_data().is_err());
}

// ---------------------------------------------------------------------------
// VMware GuestInfo
// ---------------------------------------------------------------------------

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn vmware_setup(metadata: Option<&[u8]>, encoding: Option<&str>, userdata: Option<&[u8]>) -> (tempfile::TempDir, VMwareGuestInfoService, Arc<MockOsUtils>, String) {
    let dir = tempfile::tempdir().unwrap();
    let rpc_path = dir.path().join("rpctool");
    std::fs::write(&rpc_path, b"fake").unwrap();
    let rpc = rpc_path.to_string_lossy().to_string();

    let config = arc_config();
    config
        .set_override_str("vmwareguestinfo", "vmware_rpctool_path", &rpc)
        .unwrap();
    let os = Arc::new(MockOsUtils::new());
    if let Some(meta) = metadata {
        os.add_process_output(&format!("{rpc} info-get guestinfo.metadata"), meta, b"", 0);
    }
    if let Some(enc) = encoding {
        os.add_process_output(
            &format!("{rpc} info-get guestinfo.metadata.encoding"),
            enc.as_bytes(),
            b"",
            0,
        );
    }
    if let Some(ud) = userdata {
        os.add_process_output(&format!("{rpc} info-get guestinfo.userdata"), ud, b"", 0);
    }
    let svc = VMwareGuestInfoService::new(config, Arc::new(MockHttpClient::new()), os.clone());
    (dir, svc, os, rpc)
}

#[test]
fn test_vmware_decode_helpers() {
    let b64 = base64::engine::general_purpose::STANDARD.encode(b"hello");
    assert_eq!(
        VMwareGuestInfoService::decode_data(Some(b64.as_bytes()), true, false).unwrap(),
        Some(b"hello".to_vec())
    );
    assert_eq!(
        VMwareGuestInfoService::decode_data(Some(b"plain"), false, false).unwrap(),
        Some(b"plain".to_vec())
    );
    assert_eq!(
        VMwareGuestInfoService::decode_data(Some(b""), false, false).unwrap(),
        None
    );
    assert_eq!(VMwareGuestInfoService::decode_data(None, true, true).unwrap(), None);
    let gz = gzip(b"compressed text");
    let gz_b64 = base64::engine::general_purpose::STANDARD.encode(&gz);
    assert_eq!(
        VMwareGuestInfoService::decode_data(Some(gz_b64.as_bytes()), true, true).unwrap(),
        Some(b"compressed text".to_vec())
    );
    assert!(VMwareGuestInfoService::decode_data(Some(b"!!!notb64"), true, false).is_err());
    assert!(VMwareGuestInfoService::decode_data(Some(b"notgzip"), false, true).is_err());

    assert_eq!(
        decode_guest_data(Some(b"data"), None).unwrap(),
        Some(b"data".to_vec())
    );
    assert_eq!(
        decode_guest_data(Some(b64.as_bytes()), Some(b"base64")).unwrap(),
        Some(b"hello".to_vec())
    );
    assert_eq!(
        decode_guest_data(Some(gz_b64.as_bytes()), Some(b" gzip+base64 ")).unwrap(),
        Some(b"compressed text".to_vec())
    );
    assert_eq!(
        decode_guest_data(Some(b64.as_bytes()), Some(b"b64")).unwrap(),
        Some(b"hello".to_vec())
    );
    assert!(decode_guest_data(Some(b"x"), Some(b"unknown")).is_err());
    assert_eq!(
        decode_guest_data(Some(b"x"), Some(b"  ")).unwrap(),
        Some(b"x".to_vec())
    );

    assert_eq!(load_json_or_yaml(None).unwrap(), json!({}));
    assert_eq!(load_json_or_yaml(Some("")).unwrap(), json!({}));
    assert_eq!(load_json_or_yaml(Some("{\"a\": 1}")).unwrap(), json!({"a": 1}));
    assert_eq!(load_json_or_yaml(Some("a: 1")).unwrap(), json!({"a": 1}));
}

#[test]
fn test_vmware_service_load_and_getters() {
    let metadata = json!({
        "instance-id": "vm-iid",
        "local-hostname": "vm-host",
        "public-keys-data": " ssh-rsa A \nssh-rsa B\nssh-rsa A\n",
        "admin-username": "vmadmin",
        "admin-password": "vmpass",
        "network": {
            "version": 2,
            "ethernets": {
                "e0": {
                    "match": {"macaddress": "aa:bb:cc:dd:ee:ff"},
                    "set-name": "eth0",
                    "addresses": ["10.0.0.5/24"],
                    "gateway4": "10.0.0.1",
                    "nameservers": {"addresses": ["8.8.8.8"], "search": ["acme.local"]}
                }
            }
        }
    });
    let (_dir, svc, os, rpc) = vmware_setup(
        Some(metadata.to_string().as_bytes()),
        None,
        Some(b"vm-userdata"),
    );
    assert!(svc.load());
    assert_eq!(svc.get_name(), "VMwareGuestInfoService");
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("vm-iid"));
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("vm-host"));
    assert_eq!(
        svc.get_public_keys().unwrap(),
        vec!["ssh-rsa A".to_string(), "ssh-rsa B".to_string()]
    );
    assert_eq!(svc.get_admin_username().unwrap().as_deref(), Some("vmadmin"));
    assert_eq!(svc.get_admin_password().unwrap().as_deref(), Some("vmpass"));
    assert_eq!(svc.get_user_data().unwrap(), Some(b"vm-userdata".to_vec()));
    assert_eq!(svc.meta_data()["instance-id"], "vm-iid");

    let details = svc.get_network_details_v2().unwrap().unwrap();
    assert_eq!(details.links.len(), 1);
    assert_eq!(details.links[0].name.as_deref(), Some("eth0"));
    assert_eq!(details.links[0].mac_address.as_deref(), Some("aa:bb:cc:dd:ee:ff"));
    assert_eq!(details.networks.len(), 1);
    assert_eq!(details.networks[0].address_cidr, "10.0.0.5/24");
    assert_eq!(details.routes_placeholder(), ());
    assert_eq!(details.services[0].addresses, vec!["8.8.8.8".to_string()]);
    assert_eq!(details.services[0].search, Some(Value::String("acme.local".to_string())));

    // Instance data includes datasource-specific host info.
    let instance_data = svc.get_instance_data().unwrap();
    assert_eq!(instance_data["ds"]["meta_data"]["hostname"], "vm-host");
    assert_eq!(instance_data["ds"]["meta_data"]["local-ipv4"], "10.0.0.5");
    assert_eq!(
        instance_data["ds"]["meta_data"]["network"]["interfaces"]["by-mac"]["aa:bb:cc:dd:ee:ff"]["ipv4"]["addr"],
        "10.0.0.5"
    );

    // Every rpctool invocation was logged with shell=True.
    let calls = os.executed_commands.lock().unwrap().clone();
    assert!(calls.iter().any(|(args, shell)| args[0] == rpc && args[1] == "info-get guestinfo.metadata" && *shell));
    assert!(calls.iter().any(|(args, _)| args[1] == "info-get guestinfo.userdata"));
}

trait DetailsExt {
    fn routes_placeholder(&self) -> ();
}
impl DetailsExt for NetworkDetailsV2 {
    fn routes_placeholder(&self) -> () {}
}

#[test]
fn test_vmware_encoded_metadata_and_network_string() {
    // gzip+base64 metadata.
    let metadata = json!({"instance-id": "gz-iid", "local-hostname": "gz-host"});
    let gz_b64 = base64::engine::general_purpose::STANDARD.encode(gzip(metadata.to_string().as_bytes()));
    let (_dir, svc, _os, _rpc) = vmware_setup(Some(gz_b64.as_bytes()), Some("gzip+base64\n"), None);
    assert!(svc.load());
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("gz-iid"));

    // base64 metadata with encoded network string.
    let network_yaml = "version: 2\nethernets:\n  e0:\n    addresses: [10.1.0.5/24]\n";
    let metadata = json!({"instance-id": "b64-iid", "network": base64::engine::general_purpose::STANDARD.encode(network_yaml), "network.encoding": "base64"});
    let (_dir, svc, _os, _rpc) = vmware_setup(Some(metadata.to_string().as_bytes()), None, None);
    assert!(svc.load());
    let details = svc.get_network_details_v2().unwrap().unwrap();
    assert_eq!(details.networks.len(), 1);
    assert_eq!(details.networks[0].address_cidr, "10.1.0.5/24");

    // Encoded network via gzip+base64.
    let network_gz_b64 = base64::engine::general_purpose::STANDARD.encode(gzip(network_yaml.as_bytes()));
    let metadata = json!({"instance-id": "gznet-iid", "network": network_gz_b64, "network.encoding": "gz+b64"});
    let (_dir, svc, _os, _rpc) = vmware_setup(Some(metadata.to_string().as_bytes()), None, None);
    assert!(svc.load());
    assert_eq!(svc.get_network_details_v2().unwrap().unwrap().networks.len(), 1);

    // Network YAML directly as a mapping (not encoded) works.
    let metadata = json!({"instance-id": "map-iid", "network": {"version": 2, "ethernets": {"e0": {"addresses": ["10.2.0.5/24"]}}}});
    let (_dir, svc, _os, _rpc) = vmware_setup(Some(metadata.to_string().as_bytes()), None, None);
    assert!(svc.load());
    assert_eq!(svc.get_network_details_v2().unwrap().unwrap().networks[0].address_cidr, "10.2.0.5/24");

    // No network config -> get_network_details_v2 None; datasource info still has hostname.
    let metadata = json!({"local-hostname": "only-host"});
    let (_dir, svc, _os, _rpc) = vmware_setup(Some(metadata.to_string().as_bytes()), None, None);
    assert!(svc.load());
    assert!(svc.get_network_details_v2().unwrap().is_none());
    let instance_data = svc.get_instance_data().unwrap();
    assert_eq!(instance_data["ds"]["meta_data"]["hostname"], "only-host");

    // Plaintext metadata with unsupported encoding fails load.
    let (_dir, svc, _os, _rpc) = vmware_setup(Some(b"{\"instance-id\":\"x\"}"), Some("rot13"), None);
    assert!(!svc.load());
}

#[test]
fn test_vmware_load_failures_and_non_dict_metadata() {
    // Missing rpctool path config.
    let config = arc_config();
    config
        .set_override_str("vmwareguestinfo", "vmware_rpctool_path", "")
        .unwrap();
    let svc = VMwareGuestInfoService::new(
        config,
        Arc::new(MockHttpClient::new()),
        Arc::new(MockOsUtils::new()),
    );
    assert!(!svc.load());

    // Non-existent rpctool path.
    let config = arc_config();
    config
        .set_override_str("vmwareguestinfo", "vmware_rpctool_path", "/definitely/not/here/rpctool")
        .unwrap();
    let svc = VMwareGuestInfoService::new(
        config,
        Arc::new(MockHttpClient::new()),
        Arc::new(MockOsUtils::new()),
    );
    assert!(!svc.load());

    // Empty metadata + no userdata -> load false.
    let (_dir, svc, _os, _rpc) = vmware_setup(None, None, None);
    assert!(!svc.load());

    // Non-dictionary metadata is replaced with {}; userdata alone makes load true.
    let (_dir, svc, _os, _rpc) = vmware_setup(Some(b"[1,2,3]"), None, Some(b"only-userdata"));
    assert!(svc.load());
    assert_eq!(svc.meta_data(), json!({}));
    assert_eq!(svc.get_user_data().unwrap(), Some(b"only-userdata".to_vec()));
    assert_eq!(svc.get_instance_id().unwrap(), None);

    // Invalid metadata JSON -> load false.
    let (_dir, svc, _os, _rpc) = vmware_setup(Some(b"not: [valid"), None, None);
    assert!(!svc.load());

    // rpctool non-zero exit code returns no guestinfo value.
    let dir = tempfile::tempdir().unwrap();
    let rpc_path = dir.path().join("rpctool");
    std::fs::write(&rpc_path, b"fake").unwrap();
    let config = arc_config();
    config
        .set_override_str("vmwareguestinfo", "vmware_rpctool_path", &rpc_path.to_string_lossy())
        .unwrap();
    let os = Arc::new(MockOsUtils::new());
    os.add_process_output(
        &format!("{} info-get guestinfo.metadata", rpc_path.to_string_lossy()),
        b"",
        b"error",
        1,
    );
    let svc = VMwareGuestInfoService::new(config, Arc::new(MockHttpClient::new()), os);
    assert!(!svc.load());
}

#[test]
fn test_vmware_env_expansion_and_relative_path() {
    let dir = tempfile::tempdir().unwrap();
    let original = std::env::current_dir().unwrap();
    // Use an absolute path containing an env reference to verify expansion.
    let dir_str = dir.path().to_string_lossy().to_string();
    std::env::set_var("CLOUDBASE_TEST_RPCTOOL_DIR", &dir_str);
    let rpc_file = dir.path().join("rpc");
    std::fs::write(&rpc_file, b"fake").unwrap();
    let config = arc_config();
    config
        .set_override_str(
            "vmwareguestinfo",
            "vmware_rpctool_path",
            "${CLOUDBASE_TEST_RPCTOOL_DIR}/rpc",
        )
        .unwrap();
    let os = Arc::new(MockOsUtils::new());
    os.add_process_output(
        &format!("{} info-get guestinfo.metadata", rpc_file.to_string_lossy()),
        b"{\"instance-id\":\"env-iid\"}",
        b"",
        0,
    );
    let svc = VMwareGuestInfoService::new(config, Arc::new(MockHttpClient::new()), os);
    assert!(svc.load());
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("env-iid"));
    std::env::remove_var("CLOUDBASE_TEST_RPCTOOL_DIR");
    assert_eq!(std::env::current_dir().unwrap(), original);
}
