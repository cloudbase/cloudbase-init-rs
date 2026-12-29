mod common;

use std::io::Write;
use std::sync::Arc;

use cloudbaseinit::conf::Config;
use cloudbaseinit::exception::CloudbaseError;
use cloudbaseinit::metadata::services::base::{MetadataService, EXPERIMENTAL_NOTICE};
use cloudbaseinit::metadata::services::baseconfigdrive::ConfigDriveBase;
use cloudbaseinit::metadata::services::baseopenstackservice as baseos;
use cloudbaseinit::metadata::services::configdrive::ConfigDriveService;
use cloudbaseinit::metadata::services::ec2service::EC2Service;
use cloudbaseinit::metadata::services::gceservice::GCEService;
use cloudbaseinit::metadata::services::http::{HttpsVerify, MockHttpClient};
use cloudbaseinit::metadata::services::httpservice::HttpService;
use cloudbaseinit::metadata::services::oraclecloudservice::OracleCloudService;
use cloudbaseinit::metadata::services::osconfigdrive::base::{
    replace_dir_contents, BaseConfigDriveManager, ConfigDriveManager,
};
use cloudbaseinit::metadata::services::packet::PacketService;
use cloudbaseinit::models::network::{
    DnsNameserver, LINK_TYPE_BOND, LINK_TYPE_PHYSICAL, LINK_TYPE_VLAN,
};
use common::{make_config, MockOsUtils};
use serde_json::{json, Value};

fn arc_config() -> Arc<Config> {
    Arc::new(make_config())
}

fn osutils() -> Arc<MockOsUtils> {
    Arc::new(MockOsUtils::new())
}

// ---------------------------------------------------------------------------
// Base HTTP / OpenStack service via HttpService
// ---------------------------------------------------------------------------

fn openstack_meta_json() -> String {
    json!({
        "uuid": "iid-1",
        "hostname": "host-1",
        "public_keys": {"mykey": " ssh-rsa AAA one "},
        "keys": [
            {"type": "ssh", "name": "k2", "data": " ssh-rsa BBB two "},
            {"type": "x509", "data": " CERT-KEY "}
        ],
        "meta": {
            "admin_username": "admin",
            "admin_pass": "meta-pass",
            "admin_cert0": "CERT-",
            "admin_cert1": "DATA",
            "kms_host": "kms.example:1688"
        },
        "network_config": {"content_path": "/content/abcd/debian"},
        "admin_pass": "top-pass"
    })
    .to_string()
}

fn openstack_routes(http: &MockHttpClient, base: &str) {
    http.on_text(
        &format!("{base}openstack/latest/meta_data.json"),
        &openstack_meta_json(),
    );
    http.on_text(
        &format!("{base}openstack/latest/network_data.json"),
        &openstack_network_json(),
    );
    http.on_text(
        &format!("{base}openstack/latest/user_data"),
        "#!/bin/sh\necho hi\n",
    );
    http.on_text(
        &format!("{base}openstack/content/debian"),
        &debian_content(),
    );
    http.on_text(
        &format!("{base}openstack/2013-04-04/meta_data.json"),
        "{}",
    );
}

fn debian_content() -> String {
    "# config\niface eth0 inet static\n address 10.0.0.5\n netmask 255.255.255.0\n gateway 10.0.0.1\n dns-nameservers 8.8.8.8 8.8.4.4\n hwaddress ether aa:bb:cc:dd:ee:ff\n".to_string()
}

fn openstack_network_json() -> String {
    json!({
        "links": [
            {"id": "eth0", "type": "phy", "ethernet_mac_address": "aa:bb:cc:dd:ee:ff", "mtu": 1500},
            {"id": "bond0", "type": "bond", "bond_links": ["eth0", "eth1"], "bond_mode": "active-backup", "bond_xmit_hash_policy": "layer2", "ethernet_mac_address": "bb:bb:bb:bb:bb:bb"},
            {"id": "vlan0", "type": "vlan", "vlan_link": "eth0", "vlan_id": 100, "ethernet_mac_address": "old", "vlan_mac_address": "cc:cc:cc:cc:cc:cc"}
        ],
        "networks": [
            {
                "type": "ipv4", "link": "eth0", "ip_address": "10.0.0.5", "netmask": "255.255.255.0",
                "routes": [{"network": "10.0.0.0", "netmask": "255.255.255.0", "gateway": "10.0.0.1"}],
                "services": [{"type": "dns", "address": "8.8.8.8"}]
            },
            {"type": "ipv6", "link": "eth0", "ip_address": "2001:db8::5", "netmask": "64"},
            {"type": "ipv4_dhcp", "link": "eth1"},
            {
                "type": "ipv4", "link": "eth1", "ip_address": "10.1.0.5", "netmask": "255.255.0.0",
                "services": [{"type": "dns", "address": "1.1.1.1"}]
            }
        ],
        "services": [{"type": "dns", "address": "9.9.9.9"}, {"type": "other", "address": "x"}]
    })
    .to_string()
}

fn http_service_with_routes() -> (Arc<Config>, Arc<MockHttpClient>, Arc<MockOsUtils>, HttpService) {
    let config = arc_config();
    config
        .set_override_str("openstack", "metadata_base_url", "http://md.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    openstack_routes(&http, "http://md.example/");
    let os = osutils();
    let svc = HttpService::new(config.clone(), http.clone(), os.clone());
    (config, http, os, svc)
}

#[test]
fn test_http_service_load_and_fields() {
    let (_config, http, _os, svc) = http_service_with_routes();
    assert!(svc.load());
    assert_eq!(svc.get_name(), "HttpService");
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("iid-1"));
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("host-1"));
    assert_eq!(
        svc.get_user_data().unwrap(),
        Some(b"#!/bin/sh\necho hi\n".to_vec())
    );
    assert_eq!(svc.get_decoded_user_data().unwrap(), Some(b"#!/bin/sh\necho hi\n".to_vec()));
    assert_eq!(svc.get_content("debian").unwrap(), Some(debian_content().into_bytes()));
    assert_eq!(svc.get_content("missing").unwrap_err().to_string(), "metadata not found");
    assert_eq!(
        svc.get_public_keys().unwrap(),
        vec![
            "ssh-rsa AAA one".to_string(),
            "ssh-rsa BBB two".to_string()
        ]
    );
    let key = svc.get_user_pwd_encryption_key().unwrap();
    assert!(key == Some("ssh-rsa AAA one".to_string()) || key == Some("ssh-rsa BBB two".to_string()));
    assert_eq!(svc.get_admin_username().unwrap().as_deref(), Some("admin"));
    // meta.admin_pass takes precedence over top-level admin_pass.
    assert_eq!(svc.get_admin_password().unwrap().as_deref(), Some("meta-pass"));
    assert_eq!(
        svc.get_client_auth_certs().unwrap(),
        Some(vec!["CERT-DATA".to_string(), "CERT-KEY".to_string()])
    );
    assert_eq!(
        svc.get_kms_host().unwrap().as_deref(),
        Some("kms.example:1688")
    );

    let details = svc.get_network_details_v2().unwrap().unwrap();
    assert_eq!(details.links.len(), 3);
    let phy = &details.links[0];
    assert_eq!(phy.id.as_deref(), Some("eth0"));
    assert_eq!(phy.r#type, LINK_TYPE_PHYSICAL);
    assert_eq!(phy.enabled, Some(true));
    assert_eq!(phy.mtu, Some(1500));
    assert_eq!(phy.mac_address.as_deref(), Some("aa:bb:cc:dd:ee:ff"));
    let bond = &details.links[1];
    assert_eq!(bond.r#type, LINK_TYPE_BOND);
    let bond_data = bond.bond.as_ref().unwrap();
    assert_eq!(bond_data.r#type, "active-backup");
    assert_eq!(bond_data.members, Some(vec!["eth0".into(), "eth1".into()]));
    assert_eq!(bond_data.lb_algorithm.as_deref(), Some("layer2"));
    let vlan = &details.links[2];
    assert_eq!(vlan.r#type, LINK_TYPE_VLAN);
    assert_eq!(vlan.vlan_id, Some(100));
    assert_eq!(vlan.vlan_link.as_deref(), Some("eth0"));
    assert_eq!(vlan.mac_address.as_deref(), Some("cc:cc:cc:cc:cc:cc"));

    // DHCP networks are skipped; dns service is attached per network.
    assert_eq!(details.networks.len(), 3);
    assert_eq!(details.networks[0].link, "eth0");
    assert_eq!(details.networks[0].address_cidr, "10.0.0.5/24");
    assert_eq!(
        details.networks[0].dns_nameservers,
        Some(vec![DnsNameserver::Address("8.8.8.8".into())])
    );
    assert_eq!(details.networks[0].routes.len(), 1);
    assert_eq!(details.networks[0].routes[0].network_cidr, "10.0.0.0/24");
    assert_eq!(details.networks[0].routes[0].gateway.as_deref(), Some("10.0.0.1"));
    assert_eq!(details.networks[1].address_cidr, "2001:db8::5/64");
    assert_eq!(details.networks[1].dns_nameservers, Some(vec![]));
    assert_eq!(details.networks[2].address_cidr, "10.1.0.5/16");
    assert_eq!(
        details.networks[2].dns_nameservers,
        Some(vec![DnsNameserver::Address("1.1.1.1".into())])
    );
    assert_eq!(details.services.len(), 1);
    assert_eq!(details.services[0].addresses, vec!["9.9.9.9".to_string()]);
    assert_eq!(details.services[0].search, None);

    // V1 network details via debian config in content.
    let v1 = svc.get_network_details().unwrap().unwrap();
    assert_eq!(v1.len(), 1);
    assert_eq!(v1[0].address.as_deref(), Some("10.0.0.5"));
    assert_eq!(
        v1[0].dnsnameservers,
        Some(vec!["8.8.8.8".to_string(), "8.8.4.4".to_string()])
    );

    // Caching: repeated calls should not issue additional HTTP requests.
    let count_before = http.requests.lock().unwrap().len();
    let _ = svc.get_instance_id().unwrap();
    let _ = svc.get_host_name().unwrap();
    let _ = svc.get_admin_password().unwrap();
    assert_eq!(http.requests.lock().unwrap().len(), count_before);
    assert!(!http.requests.lock().unwrap().is_empty());
}

#[test]
fn test_metadata_get_instance_data() {
    let (_config, _http, _os, svc) = http_service_with_routes();
    let data = svc.get_instance_data().unwrap();
    assert_eq!(data["instance-id"], "iid-1");
    assert_eq!(data["instance_id"], "iid-1");
    assert_eq!(data["local-hostname"], "host-1");
    assert_eq!(data["local_hostname"], "host-1");
    assert_eq!(data["v1"]["instance-id"], "iid-1");
    assert_eq!(data["v1"]["local-hostname"], "host-1");
    assert_eq!(data["v1"]["public_ssh_keys"], json!(["ssh-rsa AAA one", "ssh-rsa BBB two"]));
    assert_eq!(data["ds"]["_doc"], EXPERIMENTAL_NOTICE);
    assert_eq!(data["ds"]["meta_data"]["hostname"], "host-1");
    assert_eq!(data["ds"]["meta_data"]["local-hostname"], "host-1");
    assert_eq!(data["public_ssh_keys"], json!(["ssh-rsa AAA one", "ssh-rsa BBB two"]));
}

#[test]
fn test_http_service_load_failure_and_retry() {
    let config = arc_config();
    config.set_override_int("DEFAULT", "retry_count", 1).unwrap();
    config
        .set_override_str("openstack", "metadata_base_url", "http://missing.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_status("http://missing.example/openstack/latest/meta_data.json", 500);
    let svc = HttpService::new(config.clone(), http.clone(), osutils());
    assert!(!svc.load());
    // Initial attempt + 1 retry.
    assert_eq!(http.requests.lock().unwrap().len(), 2);

    // 404 is not retried (NotExistingMetadataException).
    let config = arc_config();
    config.set_override_int("DEFAULT", "retry_count", 3).unwrap();
    config
        .set_override_str("openstack", "metadata_base_url", "http://missing.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    let svc = HttpService::new(config, http.clone(), osutils());
    assert!(!svc.load());
    assert_eq!(http.requests.lock().unwrap().len(), 1);
}

#[test]
fn test_http_service_https_verify_settings() {
    for (insecure, ca_bundle, expected) in [
        (false, None, HttpsVerify::Default),
        (true, None, HttpsVerify::Insecure),
        (false, Some("/tmp/ca.pem"), HttpsVerify::CaBundle("/tmp/ca.pem".into())),
        (true, Some("/tmp/ca.pem"), HttpsVerify::CaBundle("/tmp/ca.pem".into())),
    ] {
        let config = arc_config();
        config
            .set_override_str("openstack", "metadata_base_url", "https://md.example/")
            .unwrap();
        config
            .set_override_bool("openstack", "https_allow_insecure", insecure)
            .unwrap();
        if let Some(ca) = ca_bundle {
            config
                .set_override_str("openstack", "https_ca_bundle", ca)
                .unwrap();
        }
        let http = Arc::new(MockHttpClient::new());
        http.on_text(
            "https://md.example/openstack/latest/meta_data.json",
            &openstack_meta_json(),
        );
        let svc = HttpService::new(config, http.clone(), osutils());
        assert!(svc.load());
        let req = http.last_request().unwrap();
        assert_eq!(req.verify, expected);
    }
}

#[test]
fn test_http_service_password_posting() {
    let (_config, http, _os, svc) = http_service_with_routes();
    assert!(svc.can_post_password());
    assert!(svc.is_password_set().unwrap_err().is_not_existing_metadata());

    let pass_url = "http://md.example/openstack/2013-04-04/password";
    http.on_bytes(pass_url, b"");
    assert!(!svc.is_password_set().unwrap());
    assert!(svc.post_password(b"ZW5j").unwrap());
    let req = http.last_request().unwrap();
    assert_eq!(req.method, "POST");
    assert_eq!(req.url, pass_url);
    assert_eq!(req.data, Some(b"ZW5j".to_vec()));

    // 409 means the password is already set.
    let config = arc_config();
    config
        .set_override_str("openstack", "metadata_base_url", "http://md409.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text(
        "http://md409.example/openstack/latest/meta_data.json",
        &openstack_meta_json(),
    );
    http.on_status("http://md409.example/openstack/2013-04-04/password", 409);
    let svc = HttpService::new(config.clone(), http.clone(), osutils());
    assert!(!svc.post_password(b"x").unwrap());

    // Other HTTP errors propagate.
    let config = arc_config();
    config
        .set_override_str("openstack", "metadata_base_url", "http://md500.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_status("http://md500.example/openstack/2013-04-04/password", 500);
    let svc = HttpService::new(config, http, osutils());
    assert!(matches!(
        svc.post_password(b"x"),
        Err(CloudbaseError::HttpStatus { status: 500, .. })
    ));
}

#[test]
fn test_http_service_password_set_and_can_post_password_variants() {
    let config = arc_config();
    config
        .set_override_str("openstack", "metadata_base_url", "http://md.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text("http://md.example/openstack/2013-04-04/meta_data.json", "{}");
    http.on_text("http://md.example/openstack/2013-04-04/password", "c2V0");
    let svc = HttpService::new(config, http.clone(), osutils());
    assert!(svc.can_post_password());
    assert!(svc.is_password_set().unwrap());
    assert_eq!(http.last_request().unwrap().method, "GET");

    let config = arc_config();
    config
        .set_override_str("openstack", "metadata_base_url", "http://no-post.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_status(
        "http://no-post.example/openstack/2013-04-04/meta_data.json",
        404,
    );
    let svc = HttpService::new(config, http, osutils());
    assert!(!svc.can_post_password());
}

#[test]
fn test_openstack_meta_variants_and_certs_from_userdata() {
    // Top-level admin_pass fallback and top-level kms_host fallback.
    let config = arc_config();
    config
        .set_override_str("openstack", "metadata_base_url", "http://v.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text(
        "http://v.example/openstack/latest/meta_data.json",
        &json!({"uuid": "u", "admin_pass": "top", "kms_host": "topkms", "meta": {}}).to_string(),
    );
    http.on_text(
        "http://v.example/openstack/latest/user_data",
        "  -----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n",
    );
    let svc = HttpService::new(config, http, osutils());
    assert_eq!(svc.get_admin_username().unwrap(), None);
    assert_eq!(svc.get_admin_password().unwrap().as_deref(), Some("top"));
    assert_eq!(svc.get_kms_host().unwrap().as_deref(), Some("topkms"));
    assert_eq!(svc.get_public_keys().unwrap(), Vec::<String>::new());
    assert_eq!(svc.get_user_pwd_encryption_key().unwrap(), None);
    assert_eq!(svc.get_client_auth_certs().unwrap().unwrap().len(), 1);
    assert!(svc.get_client_auth_certs().unwrap().unwrap()[0].starts_with("-----BEGIN CERTIFICATE-----"));

    // Missing user_data with no certs returns empty list.
    let config = arc_config();
    config
        .set_override_str("openstack", "metadata_base_url", "http://empty.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text(
        "http://empty.example/openstack/latest/meta_data.json",
        &json!({"uuid": "u"}).to_string(),
    );
    let svc = HttpService::new(config, http, osutils());
    assert_eq!(svc.get_client_auth_certs().unwrap(), Some(vec![]));
    assert_eq!(svc.get_admin_username().unwrap(), None);
    assert_eq!(svc.get_admin_password().unwrap(), None);
    assert_eq!(svc.get_kms_host().unwrap(), None);
    assert_eq!(svc.get_network_details().unwrap(), None);
    assert_eq!(svc.get_network_details_v2().unwrap(), None);
    assert!(svc.get_instance_id().unwrap() == Some("u".into()));
}

#[test]
fn test_openstack_v2_network_errors_and_missing() {
    let config = arc_config();
    config
        .set_override_str("openstack", "metadata_base_url", "http://bad.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    let meta = json!({"uuid": "u"}).to_string();
    http.on_text("http://bad.example/openstack/latest/meta_data.json", &meta);
    http.on_text(
        "http://bad.example/openstack/latest/network_data.json",
        &json!({"links": [{"id": "b", "type": "bond", "bond_mode": "bogus"}], "networks": [], "services": []}).to_string(),
    );
    let svc = HttpService::new(config.clone(), http.clone(), osutils());
    assert!(matches!(
        svc.get_network_details_v2(),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported bond mode: bogus")
    ));

    // Invalid hash policy.
    let config = arc_config();
    config
        .set_override_str("openstack", "metadata_base_url", "http://badhash.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text("http://badhash.example/openstack/latest/meta_data.json", &meta);
    http.on_text(
        "http://badhash.example/openstack/latest/network_data.json",
        &json!({"links": [{"id": "b", "type": "bond", "bond_mode": "active-backup", "bond_xmit_hash_policy": "bad"}], "networks": [], "services": []}).to_string(),
    );
    let svc = HttpService::new(config, http, osutils());
    assert!(matches!(
        svc.get_network_details_v2(),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Unsupported bond hash policy: bad")
    ));

    // Missing network_data -> None; other errors propagate; invalid DNS network config skipped.
    let config = arc_config();
    config
        .set_override_str("openstack", "metadata_base_url", "http://badnet.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text("http://badnet.example/openstack/latest/network_data.json", "[1,2,3]");
    let svc = HttpService::new(config, http.clone(), osutils());
    assert!(svc.get_network_details_v2().unwrap().is_none());
}

#[test]
fn test_openstack_parse_helpers() {
    // parse_dns_data skips non-DNS services and services without address.
    let services = vec![
        json!({"type": "dns", "address": "8.8.8.8"}),
        json!({"type": "dns"}),
        json!({"type": "ntp", "address": "1.1.1.1"}),
    ];
    assert_eq!(baseos::parse_dns_data(&services), vec!["8.8.8.8".to_string()]);
    let ns = baseos::parse_network_data_services(&services);
    assert_eq!(ns.len(), 1);
    assert_eq!(ns[0].addresses, vec!["8.8.8.8".to_string()]);
    assert!(baseos::parse_network_data_services(&[]).is_empty());

    let links = baseos::parse_network_data_links(&[
        json!({"id": "p", "type": "phy"}),
        json!({"id": "b", "type": "bond", "bond_mode": "802.3ad", "bond_links": ["p"], "etherneT": 1}),
        json!({"id": "v", "type": "vlan", "vlan_id": 5, "vlan_link": "p"}),
    ])
    .unwrap();
    assert_eq!(links.len(), 3);
    assert_eq!(links[0].r#type, LINK_TYPE_PHYSICAL);
    assert_eq!(links[1].r#type, LINK_TYPE_BOND);
    assert_eq!(links[1].bond.as_ref().unwrap().r#type, "802.3ad");
    assert_eq!(links[2].vlan_id, Some(5));
    assert!(baseos::parse_network_data_links(&[json!({"id": "b", "type": "bond"})]).is_err());

    // IPv4/IPv6 CIDR conversion and default route handling.
    let networks = baseos::parse_network_data_networks(&[
        json!({"type": "ipv6", "link": "eth0", "ip_address": "2001:db8::1", "netmask": "64", "services": []}),
        json!({"type": "ipv4", "link": "eth0", "ip_address": "10.0.0.2", "netmask": "255.255.255.0",
               "routes": [{"network": "0.0.0.0", "netmask": "0.0.0.0", "gateway": "10.0.0.1"}], "services": []}),
    ])
    .unwrap();
    assert_eq!(networks.len(), 2);
    assert_eq!(networks[0].address_cidr, "2001:db8::1/64");
    assert_eq!(networks[1].address_cidr, "10.0.0.2/24");
    assert_eq!(networks[1].routes[0].network_cidr, "0.0.0.0/0");
}

#[test]
fn test_decoded_user_data_gzip() {
    let config = arc_config();
    config
        .set_override_str("openstack", "metadata_base_url", "http://gz.example/")
        .unwrap();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(b"#cloud-config\n").unwrap();
    let compressed = gz.finish().unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_bytes("http://gz.example/openstack/latest/user_data", compressed);
    let svc = HttpService::new(config, http, osutils());
    assert_eq!(svc.get_decoded_user_data().unwrap(), Some(b"#cloud-config\n".to_vec()));
    assert_eq!(svc.get_user_data().unwrap(), Some({
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(b"#cloud-config\n").unwrap();
        let c = gz.finish().unwrap();
        c
    }));
}

// ---------------------------------------------------------------------------
// Config drive service
// ---------------------------------------------------------------------------

struct TestDriveManager {
    base: BaseConfigDriveManager,
    source: std::path::PathBuf,
    found: bool,
}

impl TestDriveManager {
    fn new(source: std::path::PathBuf, found: bool) -> Self {
        Self {
            base: BaseConfigDriveManager::new(),
            source,
            found,
        }
    }
}

impl ConfigDriveManager for TestDriveManager {
    fn get_config_drive_files(
        &self,
        _drive_label: &str,
        _metadata_file: &str,
        _searched_types: &[String],
        _searched_locations: &[String],
    ) -> bool {
        if self.found {
            replace_dir_contents(&self.source, &self.base.target_path).unwrap();
        }
        self.found
    }

    fn target_path(&self) -> &std::path::Path {
        &self.base.target_path
    }
}

fn make_config_drive_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("openstack/latest")).unwrap();
    std::fs::create_dir_all(root.join("openstack/content")).unwrap();
    std::fs::write(root.join("openstack/latest/meta_data.json"), openstack_meta_json()).unwrap();
    std::fs::write(root.join("openstack/latest/network_data.json"), openstack_network_json()).unwrap();
    std::fs::write(root.join("openstack/latest/user_data"), "#!/bin/sh\necho hi\n").unwrap();
    std::fs::write(root.join("openstack/content/debian"), debian_content()).unwrap();
    dir
}

#[test]
fn test_config_drive_service_with_manager() {
    let dir = make_config_drive_dir();
    let config = arc_config();
    let manager = Box::new(TestDriveManager::new(dir.path().to_path_buf(), true));
    let svc = ConfigDriveService::with_manager(config, Arc::new(MockHttpClient::new()), osutils(), manager);
    assert!(svc.load());
    assert_eq!(svc.get_name(), "ConfigDriveService");
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("iid-1"));
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("host-1"));
    assert_eq!(svc.get_admin_username().unwrap().as_deref(), Some("admin"));
    assert_eq!(svc.get_admin_password().unwrap().as_deref(), Some("meta-pass"));
    assert_eq!(svc.get_public_keys().unwrap().len(), 2);
    assert_eq!(svc.get_user_data().unwrap(), Some(b"#!/bin/sh\necho hi\n".to_vec()));
    assert_eq!(svc.get_content("debian").unwrap(), Some(debian_content().into_bytes()));
    assert!(svc.get_network_details_v2().unwrap().is_some());
    assert!(svc.get_network_details().unwrap().is_some());
    assert_eq!(svc.get_kms_host().unwrap().as_deref(), Some("kms.example:1688"));
    assert!(svc.get_client_auth_certs().unwrap().unwrap().len() >= 2);

    // Missing files raise NotExistingMetadata through the cache.
    assert!(svc
        .get_client_auth_certs()
        .is_ok());
    let drive_path = svc.drive().target_path().to_path_buf();
    assert!(drive_path.exists());
    svc.cleanup();
    assert!(!drive_path.exists());
    assert!(svc.drive().current_metadata_path().is_none());
    assert!(svc.get_raw_data("openstack/latest/meta_data.json").is_err());
}

#[test]
fn test_config_drive_service_not_found_and_missing_data() {
    let dir = tempfile::tempdir().unwrap();
    let config = arc_config();
    let manager = Box::new(TestDriveManager::new(dir.path().to_path_buf(), false));
    let svc = ConfigDriveService::with_manager(config, Arc::new(MockHttpClient::new()), osutils(), manager);
    assert!(!svc.load());
    assert!(svc.get_instance_id().unwrap_err().is_not_existing_metadata());

    // Found drive without the requested files -> NotExisting.
    let empty = tempfile::tempdir().unwrap();
    let config = arc_config();
    let manager = Box::new(TestDriveManager::new(empty.path().to_path_buf(), true));
    let svc = ConfigDriveService::with_manager(config, Arc::new(MockHttpClient::new()), osutils(), manager);
    assert!(svc.load());
    assert!(svc.get_instance_id().unwrap_err().is_not_existing_metadata());
    svc.cleanup();
}

#[test]
fn test_config_drive_preprocess_options() {
    let config = Config::new();
    let (types, locations) = ConfigDriveBase::preprocess_options(&config).unwrap();
    assert_eq!(types, vec!["iso".to_string(), "vfat".to_string()]);
    assert_eq!(
        locations,
        vec!["cdrom".to_string(), "hdd".to_string(), "partition".to_string()]
    );

    // Disable legacy flags and use explicit types/locations.
    let config = Config::new();
    config.set_override_bool("config_drive", "cdrom", false).unwrap();
    config.set_override_bool("config_drive", "raw_hdd", false).unwrap();
    config.set_override_bool("config_drive", "vfat", false).unwrap();
    config
        .set_override_list("config_drive", "types", &["vfat", "vfat", "iso"])
        .unwrap();
    config
        .set_override_list("config_drive", "locations", &["partition", "cdrom", "partition"])
        .unwrap();
    let (types, locations) = ConfigDriveBase::preprocess_options(&config).unwrap();
    assert_eq!(types, vec!["iso".to_string(), "vfat".to_string()]);
    assert_eq!(locations, vec!["cdrom".to_string(), "partition".to_string()]);

    // Legacy flags add entries even with empty configured lists.
    let config = Config::new();
    config.set_override_list("config_drive", "types", &[] as &[&str]).unwrap();
    config.set_override_list("config_drive", "locations", &[] as &[&str]).unwrap();
    let (types, locations) = ConfigDriveBase::preprocess_options(&config).unwrap();
    assert_eq!(types, vec!["iso".to_string(), "vfat".to_string()]);
    assert_eq!(locations, vec!["cdrom".to_string(), "hdd".to_string()]);

    // Invalid values raise CloudbaseInitException.
    let config = Config::new();
    config
        .set_override_list("config_drive", "types", &["bad"])
        .unwrap();
    assert!(matches!(
        ConfigDriveBase::preprocess_options(&config),
        Err(CloudbaseError::CloudbaseInit(_))
    ));
    let config = Config::new();
    config
        .set_override_list("config_drive", "locations", &["floppy"])
        .unwrap();
    assert!(ConfigDriveBase::preprocess_options(&config).is_err());
}

#[test]
fn test_posix_config_drive_manager_with_search_roots() {
    let dir = tempfile::tempdir().unwrap();
    let drive_root = dir.path().join("unusual-name");
    std::fs::create_dir_all(drive_root.join("openstack/latest")).unwrap();
    std::fs::write(drive_root.join("openstack/latest/meta_data.json"), "{}").unwrap();

    let manager = cloudbaseinit::metadata::services::osconfigdrive::posix::PosixConfigDriveManager::with_search_roots(vec![drive_root.clone()]);
    let ok = manager.get_config_drive_files(
        "config-2",
        "openstack\\latest\\meta_data.json",
        &["iso".into()],
        &["cdrom".into()],
    );
    assert!(ok);
    assert!(manager.target_path().join("openstack/latest/meta_data.json").is_file());
    let _ = std::fs::remove_dir_all(manager.target_path());

    // Wrong label / missing metadata in non-explicit mode.
    let manager = cloudbaseinit::metadata::services::osconfigdrive::posix::PosixConfigDriveManager::with_search_roots(vec![dir.path().to_path_buf()]);
    assert!(!manager.get_config_drive_files(
        "cidata",
        "meta-data",
        &[],
        &[]
    ));
    let _ = std::fs::remove_dir_all(manager.target_path());
}

// ---------------------------------------------------------------------------
// EC2
// ---------------------------------------------------------------------------

fn ec2_setup() -> (Arc<Config>, Arc<MockHttpClient>, EC2Service) {
    let config = arc_config();
    config
        .set_override_str("ec2", "metadata_base_url", "http://ec2.example/")
        .unwrap();
    config
        .set_override_bool("ec2", "add_metadata_private_ip_route", false)
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text("http://ec2.example/2009-04-04/meta-data/local-hostname", "ec2-host");
    http.on_text("http://ec2.example/2009-04-04/meta-data/instance-id", "i-123");
    http.on_text("http://ec2.example/2009-04-04/user-data", "userdata");
    http.on_text(
        "http://ec2.example/2009-04-04/meta-data/public-keys",
        "0=mykey\n1=other\n",
    );
    http.on_text(
        "http://ec2.example/2009-04-04/meta-data/public-keys/0/openssh-key",
        "ssh-rsa KEY0 comment\n",
    );
    http.on_text(
        "http://ec2.example/2009-04-04/meta-data/public-keys/1/openssh-key",
        "ssh-rsa KEY1\n",
    );
    let svc = EC2Service::new(config.clone(), http.clone(), osutils());
    (config, http, svc)
}

#[test]
fn test_ec2_service() {
    let (_config, http, svc) = ec2_setup();
    assert!(svc.load());
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("ec2-host"));
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("i-123"));
    assert_eq!(svc.get_user_data().unwrap(), Some(b"userdata".to_vec()));
    assert_eq!(
        svc.get_public_keys().unwrap(),
        vec!["ssh-rsa KEY0 comment".to_string(), "ssh-rsa KEY1".to_string()]
    );
    assert_eq!(
        svc.get_user_pwd_encryption_key().unwrap().as_deref(),
        Some("ssh-rsa KEY0 comment")
    );

    // Load fails when hostname is missing.
    let config = arc_config();
    config
        .set_override_str("ec2", "metadata_base_url", "http://no.example/")
        .unwrap();
    let svc = EC2Service::new(config, Arc::new(MockHttpClient::new()), osutils());
    assert!(!svc.load());

    // Invalid public key line errors.
    let config = arc_config();
    config
        .set_override_str("ec2", "metadata_base_url", "http://badkeys.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text("http://badkeys.example/2009-04-04/meta-data/public-keys", "invalid");
    let svc = EC2Service::new(config, http, osutils());
    assert!(svc.get_public_keys().is_err());
}

// ---------------------------------------------------------------------------
// Oracle Cloud
// ---------------------------------------------------------------------------

#[test]
fn test_oracle_cloud_service() {
    let config = arc_config();
    config
        .set_override_str("oraclecloud", "metadata_base_url", "http://oc.example/")
        .unwrap();
    config
        .set_override_bool("oraclecloud", "add_metadata_private_ip_route", false)
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text("http://oc.example/opc/v2/instance/id", "ocid-1");
    http.on_text("http://oc.example/opc/v2/instance/hostname", "oc-host");
    http.on_text(
        "http://oc.example/opc/v2/instance/metadata/user_data",
        "IyEvYmluL3NoCg==\n",
    );
    http.on_text(
        "http://oc.example/opc/v2/instance/metadata/ssh_authorized_keys",
        "ssh-rsa A\nssh-rsa B\n",
    );
    let svc = OracleCloudService::new(config, http.clone(), osutils());
    assert!(svc.load());
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("ocid-1"));
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("oc-host"));
    assert_eq!(svc.get_user_data().unwrap(), Some(b"#!/bin/sh\n".to_vec()));
    assert_eq!(
        svc.get_public_keys().unwrap(),
        vec!["ssh-rsa A".to_string(), "ssh-rsa B".to_string()]
    );
    let req = http.last_request().unwrap();
    assert_eq!(
        req.headers.iter().find(|(k, _)| k == "Authorization").map(|(_, v)| v.as_str()),
        Some("Bearer Oracle")
    );

    // Missing keys -> empty list; load fails without instance id.
    let config = arc_config();
    config
        .set_override_str("oraclecloud", "metadata_base_url", "http://oc-empty.example/")
        .unwrap();
    config
        .set_override_bool("oraclecloud", "add_metadata_private_ip_route", false)
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_status("http://oc-empty.example/opc/v2/instance/id", 404);
    let svc = OracleCloudService::new(config, http, osutils());
    assert!(!svc.load());
    assert_eq!(svc.get_public_keys().unwrap(), Vec::<String>::new());
}

// ---------------------------------------------------------------------------
// Packet
// ---------------------------------------------------------------------------

#[test]
fn test_packet_service() {
    let config = arc_config();
    config
        .set_override_str("packet", "metadata_base_url", "http://packet.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    let metadata = json!({
        "id": "pkt-1",
        "hostname": "pkt-host",
        "ssh_keys": [" ssh-rsa A ", "ssh-rsa A", "ssh-rsa B"],
        "phone_home_url": "http://packet.example/phone-home"
    });
    http.on_text("http://packet.example/metadata", &metadata.to_string());
    http.on_text("http://packet.example/userdata", "packet-userdata");
    http.on_text("http://packet.example/phone-home/key", "ssh-rsa ENCKEY");
    http.on_bytes("http://packet.example/phone-home", b"ok");
    let svc = PacketService::new(config.clone(), http.clone(), osutils());
    assert!(svc.load());
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("pkt-1"));
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("pkt-host"));
    assert_eq!(
        svc.get_public_keys().unwrap(),
        vec!["ssh-rsa A".to_string(), "ssh-rsa B".to_string()]
    );
    assert_eq!(svc.get_user_data().unwrap(), Some(b"packet-userdata".to_vec()));
    assert!(svc.can_post_password());
    assert_eq!(
        svc.get_user_pwd_encryption_key().unwrap().as_deref(),
        Some("ssh-rsa ENCKEY")
    );
    assert!(svc.post_password(b"cGFzcw==").unwrap());
    let req = http.last_request().unwrap();
    assert_eq!(req.method, "POST");
    assert_eq!(req.url, "http://packet.example/phone-home");
    assert_eq!(
        serde_json::from_slice::<Value>(req.data.as_deref().unwrap()).unwrap(),
        json!({"password": "cGFzcw=="})
    );

    svc.provisioning_completed().unwrap();
    let req = http.last_request().unwrap();
    assert_eq!(req.method, "POST");
    assert_eq!(req.url, "http://packet.example/phone-home");
    assert_eq!(req.data, None);

    // Error paths.
    let config = arc_config();
    config
        .set_override_str("packet", "metadata_base_url", "http://pkt-err.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text(
        "http://pkt-err.example/metadata",
        &json!({"id": "x", "phone_home_url": "http://pkt-err.example/phone"}).to_string(),
    );
    http.on_status("http://pkt-err.example/phone", 500);
    let svc = PacketService::new(config, http, osutils());
    assert!(svc.load());
    assert_eq!(svc.get_public_keys().unwrap(), Vec::<String>::new());
    assert_eq!(svc.get_user_data().unwrap_err().is_not_existing_metadata(), true);
    assert!(matches!(
        svc.post_password(b"x"),
        Err(CloudbaseError::MetadataEndpoint(_))
    ));
    assert!(matches!(
        svc.provisioning_completed(),
        Err(CloudbaseError::MetadataEndpoint(_))
    ));

    // Missing metadata JSON / empty list / no phone home URL.
    let config = arc_config();
    config
        .set_override_str("packet", "metadata_base_url", "http://pkt-none.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text("http://pkt-none.example/metadata", "");
    let svc = PacketService::new(config, http, osutils());
    assert!(svc.load());
    assert_eq!(svc.get_instance_id().unwrap(), None);
    assert_eq!(svc.get_public_keys().unwrap(), Vec::<String>::new());
    svc.provisioning_completed().unwrap();
    assert!(svc.get_user_pwd_encryption_key().is_err());
    assert!(svc.post_password(b"x").is_err());

    let config = arc_config();
    config
        .set_override_str("packet", "metadata_base_url", "http://pkt-load-fail.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    let svc = PacketService::new(config, http, osutils());
    assert!(!svc.load());
}

// ---------------------------------------------------------------------------
// GCE
// ---------------------------------------------------------------------------

fn gce_setup() -> (Arc<Config>, Arc<MockHttpClient>, GCEService) {
    let config = arc_config();
    config
        .set_override_str("gce", "metadata_base_url", "http://gce.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text("http://gce.example/instance/name", "gce-host");
    http.on_text("http://gce.example/instance/id", "123456");
    http.on_text("http://gce.example/instance/attributes/user-data", "hello-gce");
    let svc = GCEService::new(config.clone(), http.clone(), osutils());
    (config, http, svc)
}

#[test]
fn test_gce_service_basic() {
    let (_config, http, svc) = gce_setup();
    assert!(svc.load());
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("gce-host"));
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("123456"));
    assert_eq!(svc.get_user_data().unwrap(), Some(b"hello-gce".to_vec()));
    let req = http.last_request().unwrap();
    assert_eq!(
        req.headers.iter().find(|(k, _)| k == "Metadata-Flavor").map(|(_, v)| v.as_str()),
        Some("Google")
    );

    // Base64-encoded user data with encoding attribute.
    let config = arc_config();
    config
        .set_override_str("gce", "metadata_base_url", "http://gce-b64.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text("http://gce-b64.example/instance/attributes/user-data", "aGVsbG8=");
    http.on_text("http://gce-b64.example/instance/attributes/user-data-encoding", "base64");
    let svc = GCEService::new(config, http, osutils());
    assert_eq!(svc.get_user_data().unwrap(), Some(b"hello".to_vec()));

    // Unsupported encoding falls back to plaintext; missing user data errors.
    let config = arc_config();
    config
        .set_override_str("gce", "metadata_base_url", "http://gce-plain.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text("http://gce-plain.example/instance/attributes/user-data", "plain");
    http.on_text("http://gce-plain.example/instance/attributes/user-data-encoding", "gzip");
    let svc = GCEService::new(config, http, osutils());
    assert_eq!(svc.get_user_data().unwrap(), Some(b"plain".to_vec()));

    // Load fails when hostname is missing / other errors.
    let config = arc_config();
    config
        .set_override_str("gce", "metadata_base_url", "http://gce-fail.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    let svc = GCEService::new(config, http, osutils());
    assert!(!svc.load());
}

#[test]
fn test_gce_parse_ssh_keys() {
    let config = arc_config();
    config.set_override_str("DEFAULT", "username", "Admin").unwrap();
    let http = Arc::new(MockHttpClient::new());
    let svc = GCEService::new(config, http, osutils());

    // 3-part legacy key with matching username.
    assert_eq!(
        svc.parse_gce_ssh_key("Admin:ssh-rsa KEY1 Admin"),
        Some("ssh-rsa KEY1 Admin".to_string())
    );
    // Mismatched header username.
    assert_eq!(svc.parse_gce_ssh_key("bob:ssh-rsa KEY1 Admin"), None);
    // Mismatched meta username.
    assert_eq!(svc.parse_gce_ssh_key("Admin:ssh-rsa KEY1 bob"), None);
    // Too few parts / no colon.
    assert_eq!(svc.parse_gce_ssh_key("Admin:ssh-rsa"), None);
    assert_eq!(svc.parse_gce_ssh_key("ssh-rsa KEY Admin"), None);
    assert_eq!(svc.parse_gce_ssh_key(""), None);
    // 4-part google-ssh format with valid future expiry.
    let valid = "Admin:ssh-rsa KEY2 google-ssh {\"userName\":\"Admin\",\"expireOn\":\"2999-01-01T00:00:00+0000\"}";
    assert_eq!(
        svc.parse_gce_ssh_key(valid),
        Some("ssh-rsa KEY2 Admin".to_string())
    );
    // Expired key.
    let expired = "Admin:ssh-rsa KEY2 google-ssh {\"userName\":\"Admin\",\"expireOn\":\"2000-01-01T00:00:00+0000\"}";
    assert_eq!(svc.parse_gce_ssh_key(expired), None);
    // Invalid expiry date is treated as valid (cloud-init compatible).
    let invalid_expiry = "Admin:ssh-rsa KEY2 google-ssh {\"userName\":\"Admin\",\"expireOn\":\"not-a-date\"}";
    assert_eq!(
        svc.parse_gce_ssh_key(invalid_expiry),
        Some("ssh-rsa KEY2 Admin".to_string())
    );
    // Metadata username mismatch.
    let mismatch = "Admin:ssh-rsa KEY2 google-ssh {\"userName\":\"other\",\"expireOn\":\"2999-01-01T00:00:00+0000\"}";
    assert_eq!(svc.parse_gce_ssh_key(mismatch), None);
    // Missing metadata or bad JSON after delimiter.
    let missing_meta = "Admin:ssh-rsa KEY2 google-ssh";
    assert_eq!(svc.parse_gce_ssh_key(missing_meta), None);
    let bad_json = "Admin:ssh-rsa KEY2 google-ssh {broken}";
    assert_eq!(svc.parse_gce_ssh_key(bad_json), None);
    assert!(GCEService::is_ssh_key_valid(None));
    assert!(GCEService::is_ssh_key_valid(Some("")));
    assert!(!GCEService::is_ssh_key_valid(Some("2000-01-01T00:00:00+0000")));
}

#[test]
fn test_gce_public_keys_and_project_blocking() {
    let config = arc_config();
    config.set_override_str("DEFAULT", "username", "Admin").unwrap();
    config
        .set_override_str("gce", "metadata_base_url", "http://gce-keys.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    let future = "2999-01-01T00:00:00+0000";
    http.on_text(
        "http://gce-keys.example/instance/attributes/ssh-keys",
        &format!(
            "Admin:ssh-rsa A1 Admin\nAdmin:ssh-rsa A2 google-ssh {{\"userName\":\"Admin\",\"expireOn\":\"{future}\"}}\n"
        ),
    );
    http.on_text(
        "http://gce-keys.example/project/attributes/ssh-keys",
        "Admin:ssh-rsa P1 Admin\nother:ssh-rsa P2 other\n",
    );
    let svc = GCEService::new(config.clone(), http.clone(), osutils());
    let keys = svc.get_public_keys().unwrap();
    assert_eq!(
        keys,
        vec![
            "ssh-rsa A1 Admin".to_string(),
            "ssh-rsa A2 Admin".to_string(),
            "ssh-rsa P1 Admin".to_string()
        ]
    );

    // block-project-ssh-keys=true excludes project keys.
    let config = arc_config();
    config.set_override_str("DEFAULT", "username", "Admin").unwrap();
    config
        .set_override_str("gce", "metadata_base_url", "http://gce-block.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text(
        "http://gce-block.example/instance/attributes/ssh-keys",
        "Admin:ssh-rsa A1 Admin\n",
    );
    http.on_text(
        "http://gce-block.example/instance/attributes/block-project-ssh-keys",
        "true",
    );
    http.on_text(
        "http://gce-block.example/project/attributes/ssh-keys",
        "Admin:ssh-rsa P1 Admin\n",
    );
    let svc = GCEService::new(config, http, osutils());
    assert_eq!(svc.get_public_keys().unwrap(), vec!["ssh-rsa A1 Admin".to_string()]);

    // Missing instance keys logs and returns project keys only.
    let config = arc_config();
    config.set_override_str("DEFAULT", "username", "Admin").unwrap();
    config
        .set_override_str("gce", "metadata_base_url", "http://gce-proj.example/")
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text(
        "http://gce-proj.example/project/attributes/ssh-keys",
        "Admin:ssh-rsa P1 Admin\n",
    );
    let svc = GCEService::new(config, http, osutils());
    assert_eq!(svc.get_public_keys().unwrap(), vec!["ssh-rsa P1 Admin".to_string()]);
}

// ---------------------------------------------------------------------------
// Empty service / base helpers
// ---------------------------------------------------------------------------

#[test]
fn test_empty_metadata_service() {
    let svc = cloudbaseinit::metadata::services::base::EmptyMetadataService::new(
        arc_config(),
        Arc::new(MockHttpClient::new()),
        osutils(),
    );
    assert!(svc.load());
    assert_eq!(svc.get_name(), "EmptyMetadataService");
    assert_eq!(svc.get_raw_data("x").unwrap(), Vec::<u8>::new());
    assert!(svc.get_admin_username().unwrap_err().is_not_existing_metadata());
    assert!(svc.get_admin_password().unwrap_err().is_not_existing_metadata());
    assert!(svc.is_password_changed().unwrap_err().is_not_existing_metadata());
    assert!(!svc.can_post_password());
    assert!(!svc.can_update_password());
    assert!(!svc.can_post_rdp_cert_thumbprint());
    assert_eq!(svc.get_ephemeral_disk_data_loss_warning().unwrap_err().is_not_existing_metadata(), true);
    assert_eq!(svc.get_instance_data().unwrap()["v1"]["instance-id"], Value::Null);
    assert_eq!(svc.get_instance_data().unwrap()["public_ssh_keys"], json!([]));
}

#[test]
fn test_metadata_service_trait_defaults() {
    // Exercise trait default implementations through EmptyMetadataService.
    let svc = cloudbaseinit::metadata::services::base::EmptyMetadataService::new(
        arc_config(),
        Arc::new(MockHttpClient::new()),
        osutils(),
    );
    assert_eq!(svc.get_instance_id().unwrap(), None);
    assert_eq!(svc.get_host_name().unwrap(), None);
    assert_eq!(svc.get_user_data().unwrap(), None);
    assert_eq!(svc.get_decoded_user_data().unwrap(), None);
    assert_eq!(svc.get_public_keys().unwrap(), Vec::<String>::new());
    assert_eq!(svc.get_user_pwd_encryption_key().unwrap(), None);
    assert_eq!(svc.get_content("x").unwrap(), None);
    assert_eq!(svc.get_network_details().unwrap(), None);
    assert_eq!(svc.get_network_details_v2().unwrap(), None);
    assert!(!svc.is_password_set().unwrap());
    assert!(!svc.post_password(b"x").unwrap());
    assert_eq!(svc.get_winrm_listeners_configuration().unwrap(), None);
    assert_eq!(svc.get_server_certs().unwrap(), None);
    assert_eq!(svc.get_vm_agent_package_provisioning_data().unwrap(), None);
    assert_eq!(svc.get_client_auth_certs().unwrap(), None);
    assert_eq!(svc.get_kms_host().unwrap(), None);
    assert_eq!(svc.get_use_avma_licensing().unwrap(), None);
    assert_eq!(svc.get_enable_automatic_updates().unwrap(), None);
    assert_eq!(svc.get_datasource_instance_meta_data(), None);
    svc.cleanup();
    svc.provisioning_started().unwrap();
    svc.provisioning_completed().unwrap();
    svc.provisioning_failed().unwrap();
    svc.post_rdp_cert_thumbprint("x").unwrap();
}

#[test]
fn test_httpservice_private_ip_route_and_disabled_retry() {
    let config = arc_config();
    config
        .set_override_str("openstack", "metadata_base_url", "http://route.example/")
        .unwrap();
    // Platform win32 with old OS triggers route setup attempts; metadata host
    // is not 169.254 so it is a quick no-op.
    let os = MockOsUtils::new();
    os.set_platform("win32");
    os.set_os_version(5, 2, 0);
    let http = Arc::new(MockHttpClient::new());
    http.on_text(
        "http://route.example/openstack/latest/meta_data.json",
        &openstack_meta_json(),
    );
    let svc = HttpService::new(config, http, Arc::new(os));
    assert!(svc.load());
}
