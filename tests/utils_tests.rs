mod common;

use std::collections::HashMap;
use std::time::Duration;

use base64::Engine;
use rsa::traits::PublicKeyParts;
use cloudbaseinit::models::network::{
    Bond, DnsNameserver, Link, NameServerService, Network, NetworkDetails, NetworkDetailsV2,
    Route, LINK_TYPE_PHYSICAL,
};
use cloudbaseinit::utils::debiface;
use cloudbaseinit::utils::dhcp;
use cloudbaseinit::utils::encoding;
use cloudbaseinit::utils::hostname as hostname_utils;
use cloudbaseinit::utils::network;
use cloudbaseinit::utils::retry_decorator;
use cloudbaseinit::utils::serialization;
use cloudbaseinit::utils::template_engine::base::{load_template, remove_template_definition};
use cloudbaseinit::utils::template_engine::factory::get_template_engine;
use cloudbaseinit::utils::template_engine::jinja2::Jinja2TemplateEngine;
use cloudbaseinit::utils::template_engine::TemplateEngine;
use cloudbaseinit::utils::xml::{escape_xml_attr, escape_xml_text, XmlElement};
use cloudbaseinit::utils::crypt::CryptManager;
use cloudbaseinit::plugins::common::mime::MimePart;
use cloudbaseinit::exception::CloudbaseError;
use serde_json::json;

// ---------------------------------------------------------------------------
// encoding
// ---------------------------------------------------------------------------

#[test]
fn test_encoding_get_as_string() {
    assert_eq!(encoding::get_as_string(None), None);
    assert_eq!(encoding::get_as_string(Some(b"hello")), Some("hello".to_string()));
    assert_eq!(encoding::get_as_string(Some(&[0xff, 0xfe])), None);
    assert_eq!(encoding::decode_utf8("héllo".as_bytes()).unwrap(), "héllo");
    assert!(encoding::decode_utf8(&[0xff]).is_err());
}

#[test]
fn test_encoding_write_and_append_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file.bin");
    encoding::write_file(&path, b"abc").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"abc");
    encoding::write_file(&path, b"xyz").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"xyz");
    encoding::append_file(&path, b"123").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"xyz123");
    encoding::append_file(&dir.path().join("new.bin"), b"new").unwrap();
    assert_eq!(std::fs::read(dir.path().join("new.bin")).unwrap(), b"new");
}

#[test]
fn test_encoding_hex_to_bytes() {
    assert_eq!(encoding::hex_to_bytes("00ff10").unwrap(), vec![0, 255, 16]);
    assert_eq!(encoding::hex_to_bytes("").unwrap(), Vec::<u8>::new());
    assert!(encoding::hex_to_bytes("0").is_err());
    assert!(encoding::hex_to_bytes("zz").is_err());
}

#[test]
fn test_encoding_expand_vars() {
    // PATH is guaranteed to be set in the test environment.
    let path = std::env::var("PATH").unwrap();
    assert_eq!(encoding::expand_vars("$PATH"), path);
    assert_eq!(encoding::expand_vars("${PATH}"), path);
    assert_eq!(encoding::expand_vars("%PATH%"), path);
    assert_eq!(
        encoding::expand_vars("$CLOUDBASE_INIT_SURELY_UNSET_VAR_XYZ/x"),
        "$CLOUDBASE_INIT_SURELY_UNSET_VAR_XYZ/x"
    );
    assert_eq!(encoding::expand_vars("plain text"), "plain text");
    assert_eq!(encoding::expand_vars("%%"), "%%");
    assert_eq!(encoding::expand_vars("%1BAD%"), "%1BAD%");
}

// ---------------------------------------------------------------------------
// serialization
// ---------------------------------------------------------------------------

#[test]
fn test_serialization_json_and_yaml() {
    let v = serialization::parse_json_yaml(br#"{"a": 1, "b": [true, null, "x"]}"#).unwrap();
    assert_eq!(v["a"], 1);
    assert_eq!(v["b"][2], "x");

    let y = serialization::parse_json_yaml(b"a: 1\nb:\n  - true\n  - x\n").unwrap();
    assert_eq!(y["a"], 1);
    assert_eq!(y["b"][0], true);
    assert_eq!(y["b"][1], "x");

    // YAML fallback for legacy colon/quote syntax.
    let inline = serialization::parse_json_yaml(b"{test: abc}").unwrap();
    assert_eq!(inline["test"], "abc");

    // Empty input parses to null (like yaml.load('')).
    assert_eq!(serialization::parse_json_yaml(b"").unwrap(), serde_json::Value::Null);
    assert_eq!(
        serialization::parse_json_yaml_str("version: 1\nconfig: []\n").unwrap()["version"],
        1
    );
    assert_eq!(serialization::parse_yaml(b"k: v").unwrap()["k"], "v");
    assert_eq!(serialization::parse_yaml(b"").unwrap(), serde_json::Value::Null);
}

#[test]
fn test_serialization_invalid() {
    let err = serialization::parse_json_yaml(b"a: [unclosed\n  b: : c").unwrap_err();
    assert!(matches!(err, CloudbaseError::YamlParserConfig(_)));
    assert!(serialization::parse_yaml(b"\t- bad: :\n  - [").is_err());
}

// ---------------------------------------------------------------------------
// debiface
// ---------------------------------------------------------------------------

fn debian_config() -> String {
    r#"
# Injected by Nova on instance boot
#
auto lo
iface lo inet loopback

auto eth0
iface eth0 inet static
    hwaddress ether fa:16:3e:2d:ec:cd
    address 10.0.0.15
    netmask 255.255.255.0
    broadcast 10.0.0.255
    gateway 10.0.0.1
    dns-nameservers 208.67.220.220 208.67.222.222
    post-up ip -6 addr add 2001:db8::3/64 dev eth0
    post-up ip -6 route add default via 2001:db8::1 dev eth0

auto eth1
iface eth1 inet static
    address 10.1.0.2
    netmask 255.255.255.0
    broadcast 10.1.0.255
    gateway 10.1.0.1
iface eth2 inet6 static
    address ::ffff:a00:1
    netmask None
    gateway 2001::ffff:a00:1b
"#
    .to_string()
}

#[test]
fn test_debiface_parse() {
    let data = debian_config();
    let nics = debiface::parse(Some(&data)).unwrap();
    assert_eq!(nics.len(), 3);

    let nic0 = &nics[0];
    assert_eq!(nic0.name.as_deref(), Some("eth0"));
    assert_eq!(nic0.mac.as_deref(), Some("FA:16:3E:2D:EC:CD"));
    assert_eq!(nic0.address.as_deref(), Some("10.0.0.15"));
    assert_eq!(nic0.address6.as_deref(), Some("2001:db8::3"));
    assert_eq!(nic0.netmask.as_deref(), Some("255.255.255.0"));
    assert_eq!(nic0.netmask6.as_deref(), Some("64"));
    assert_eq!(nic0.broadcast.as_deref(), Some("10.0.0.255"));
    assert_eq!(nic0.gateway.as_deref(), Some("10.0.0.1"));
    assert_eq!(nic0.gateway6.as_deref(), Some("2001:db8::1"));
    assert_eq!(
        nic0.dnsnameservers,
        Some(vec!["208.67.220.220".to_string(), "208.67.222.222".to_string()])
    );

    let nic1 = &nics[1];
    assert_eq!(nic1.name.as_deref(), Some("eth1"));
    assert_eq!(nic1.mac, None);
    assert_eq!(nic1.address.as_deref(), Some("10.1.0.2"));
    assert_eq!(nic1.address6, None);
    assert_eq!(nic1.netmask6, None);
    assert_eq!(nic1.gateway6, None);
    assert_eq!(nic1.dnsnameservers, None);

    // Mirrors the Python parser's handling of the inet6 block.
    let nic2 = &nics[2];
    assert_eq!(nic2.name.as_deref(), Some("eth2"));
    assert_eq!(nic2.address.as_deref(), Some("::ffff:a00:1"));
    assert_eq!(nic2.address6, None);
    assert_eq!(nic2.netmask, None);
    assert_eq!(nic2.netmask6, None);
    assert_eq!(nic2.broadcast, None);
    assert_eq!(nic2.gateway.as_deref(), Some("2001::ffff:a00:1b"));
    assert_eq!(nic2.gateway6, None);
    assert_eq!(nic2.dnsnameservers, None);
}

#[test]
fn test_debiface_invalid_and_empty() {
    assert_eq!(debiface::parse(None), None);
    assert_eq!(debiface::parse(Some("")), None);
    // Only loopback block (no static fields) yields no NICs.
    let only_lo = "auto lo\niface lo inet loopback\n";
    assert_eq!(debiface::parse(Some(only_lo)), Some(vec![]));
}

#[test]
fn test_debiface_inet6_block_as_first_iface() {
    // The Python parser resets `crt_lines` to the v4 list after every `iface`
    // line, so an inet6 block's `address`/`netmask`/`gateway` fields land in
    // the v4 slots.  The Rust port mirrors this behaviour.
    let data = "iface eth9 inet6 static\naddress 2001:db8::9\nnetmask 64\ngateway 2001:db8::1\n";
    let nics = debiface::parse(Some(data)).unwrap();
    assert_eq!(nics.len(), 1);
    let nic = &nics[0];
    assert_eq!(nic.name.as_deref(), Some("eth9"));
    assert_eq!(nic.address.as_deref(), Some("2001:db8::9"));
    assert_eq!(nic.address6, None);
    assert_eq!(nic.netmask.as_deref(), Some("64"));
    assert_eq!(nic.netmask6, None);
    assert_eq!(nic.gateway.as_deref(), Some("2001:db8::1"));
    assert_eq!(nic.gateway6, None);
}

// ---------------------------------------------------------------------------
// network utils
// ---------------------------------------------------------------------------

#[test]
fn test_address6_to_4_truncate() {
    let cases = [
        ("0:0:0:0:0:ffff:c0a8:f", "192.168.0.15"),
        ("::ffff:c0a8:e", "192.168.0.14"),
        ("::1", "0.0.0.1"),
        ("1:2:3:4:5::8", "0.0.0.8"),
        ("::", "0.0.0.0"),
        ("::7f00:1", "127.0.0.1"),
    ];
    for (v6, v4) in cases {
        assert_eq!(network::address6_to_4_truncate(v6).unwrap(), v4);
    }
    assert!(network::address6_to_4_truncate("invalid").is_err());
    assert!(network::address6_to_4_truncate("::zzzz:1").is_err());
}

#[test]
fn test_netmask6_to_4_truncate() {
    assert_eq!(network::netmask6_to_4_truncate("128").unwrap(), "255.255.255.255");
    assert_eq!(network::netmask6_to_4_truncate("96").unwrap(), "255.255.255.0");
    assert_eq!(network::netmask6_to_4_truncate("0").unwrap(), "0.0.0.0");
    assert_eq!(network::netmask6_to_4_truncate("100").unwrap(), "255.255.255.128");
    assert!(network::netmask6_to_4_truncate("abc").is_err());
    assert!(network::netmask6_to_4_truncate("512").is_err());
}

#[test]
fn test_ip_netmask_to_cidr() {
    assert_eq!(
        network::ip_netmask_to_cidr("10.1.1.1", Some("255.255.255.0")).unwrap(),
        "10.1.1.1/24"
    );
    assert_eq!(network::ip_netmask_to_cidr("10.1.1.1", None).unwrap(), "10.1.1.1");
    assert_eq!(network::ip_netmask_to_cidr("10.1.1.1", Some("")).unwrap(), "10.1.1.1");
    assert_eq!(
        network::ip_netmask_to_cidr("10.1.1.1", Some("16")).unwrap(),
        "10.1.1.1/16"
    );
    assert_eq!(
        network::ip_netmask_to_cidr("2001:db8::3", Some("64")).unwrap(),
        "2001:db8::3/64"
    );
    assert_eq!(
        network::ip_netmask_to_cidr("2001:db8::3", Some("ffff:ffff:ffff:ffff::")).unwrap(),
        "2001:db8::3/64"
    );
    assert!(network::ip_netmask_to_cidr("10.1.1.1", Some("255.0.255.0")).is_err());
    assert!(network::ip_netmask_to_cidr("10.1.1.1", Some("33")).is_err());
    assert!(network::ip_netmask_to_cidr("not-an-ip", Some("24")).is_err());
}

fn link0() -> Link {
    Link {
        id: Some("eth0".into()),
        name: Some("eth0".into()),
        r#type: LINK_TYPE_PHYSICAL.into(),
        mac_address: Some("ab:cd:ef:ef:cd:ab".into()),
        enabled: None,
        mtu: None,
        bond: None,
        vlan_link: None,
        vlan_id: None,
    }
}

fn net(link: &str, cidr: &str, routes: Vec<Route>, dns: Option<Vec<DnsNameserver>>) -> Network {
    Network {
        link: link.into(),
        address_cidr: cidr.into(),
        routes,
        dns_nameservers: dns,
    }
}

#[test]
fn test_get_default_ip_addresses() {
    let details = NetworkDetailsV2 {
        links: vec![link0()],
        networks: vec![net(
            "eth0",
            "192.168.1.2/24",
            vec![Route::new("0.0.0.0/0", Some("192.168.1.1"))],
            Some(vec![]),
        )],
        services: vec![],
    };
    assert_eq!(
        network::get_default_ip_addresses(Some(&details)),
        (Some("192.168.1.2".into()), None)
    );

    // Non-default route yields nothing.
    let details = NetworkDetailsV2 {
        links: vec![link0()],
        networks: vec![net(
            "eth0",
            "172.10.1.2/24",
            vec![Route::new("172.10.1.0/24", Some("172.10.1.1"))],
            Some(vec![]),
        )],
        services: vec![],
    };
    assert_eq!(network::get_default_ip_addresses(Some(&details)), (None, None));

    // Public default route.
    let details = NetworkDetailsV2 {
        links: vec![link0()],
        networks: vec![net(
            "eth0",
            "2.3.4.2/24",
            vec![Route::new("0.0.0.0/0", Some("2.3.4.1"))],
            Some(vec![]),
        )],
        services: vec![],
    };
    assert_eq!(
        network::get_default_ip_addresses(Some(&details)),
        (Some("2.3.4.2".into()), None)
    );

    // IPv6 default route.
    let ipv6 = "1a8f:9aaf:2904:858f:1bce:6f85:2b04:f38";
    let details = NetworkDetailsV2 {
        links: vec![link0()],
        networks: vec![net(
            "eth0",
            &format!("{ipv6}/64"),
            vec![Route::new("::/0", Some("::1"))],
            Some(vec![]),
        )],
        services: vec![],
    };
    assert_eq!(
        network::get_default_ip_addresses(Some(&details)),
        (None, Some(ipv6.to_string()))
    );

    // IPv6 without default route yields nothing.
    let details = NetworkDetailsV2 {
        links: vec![link0()],
        networks: vec![net(
            "eth0",
            "fe80::216:3eff:fe16:db54/64",
            vec![],
            Some(vec![]),
        )],
        services: vec![],
    };
    assert_eq!(network::get_default_ip_addresses(Some(&details)), (None, None));

    // Dual stack and None input.
    let details = NetworkDetailsV2 {
        links: vec![link0()],
        networks: vec![
            net(
                "eth0",
                "192.168.1.2/24",
                vec![Route::new("0.0.0.0/0", Some("192.168.1.1"))],
                Some(vec![]),
            ),
            net(
                "eth0",
                "2.3.4.2/24",
                vec![Route::new("2.3.4.1/24", Some("2.3.4.1"))],
                Some(vec![]),
            ),
            net(
                "eth0",
                &format!("{ipv6}/64"),
                vec![Route::new("::/0", Some("::1"))],
                Some(vec![]),
            ),
        ],
        services: vec![],
    };
    assert_eq!(
        network::get_default_ip_addresses(Some(&details)),
        (Some("192.168.1.2".into()), Some(ipv6.into()))
    );
    assert_eq!(network::get_default_ip_addresses(None), (None, None));
}

#[test]
fn test_get_host_info() {
    let ipv6 = "1a8f:9aaf:2904:858f:1bce:6f85:2b04:f38";
    let details = NetworkDetailsV2 {
        links: vec![link0()],
        networks: vec![
            net(
                "eth0",
                "192.168.1.2/24",
                vec![Route::new("0.0.0.0/0", Some("192.168.1.1"))],
                Some(vec![]),
            ),
            net(
                "eth0",
                "2.3.4.2/24",
                vec![Route::new("2.3.4.1/24", Some("2.3.4.1"))],
                Some(vec![]),
            ),
            net(
                "eth0",
                &format!("{ipv6}/64"),
                vec![Route::new("::/0", Some("::1"))],
                Some(vec![]),
            ),
        ],
        services: vec![NameServerService::new(
            vec!["8.8.8.8".into()],
            Some(json!("acme.local")),
        )],
    };
    let info = network::get_host_info(Some("fake_host"), Some(&details));
    let expected = json!({
        "hostname": "fake_host",
        "local-hostname": "fake_host",
        "local_hostname": "fake_host",
        "local-ipv4": "192.168.1.2",
        "local_ipv4": "192.168.1.2",
        "local-ipv6": ipv6,
        "local_ipv6": ipv6,
        "network": {"interfaces": {
            "by-mac": {
                "ab:cd:ef:ef:cd:ab": {
                    "ipv4": {
                        "addr": "2.3.4.2",
                        "netmask": "255.255.255.0",
                        "broadcast": "2.3.4.255"
                    },
                    "ipv6": {
                        "addr": ipv6,
                        "broadcast": "1a8f:9aaf:2904:858f:ffff:ffff:ffff:ffff"
                    }
                }
            },
            "by-ipv4": {
                "192.168.1.2": {
                    "mac": "ab:cd:ef:ef:cd:ab",
                    "netmask": "255.255.255.0",
                    "broadcast": "192.168.1.255"
                },
                "2.3.4.2": {
                    "mac": "ab:cd:ef:ef:cd:ab",
                    "netmask": "255.255.255.0",
                    "broadcast": "2.3.4.255"
                }
            },
            "by-ipv6": {
                ipv6: {
                    "mac": "ab:cd:ef:ef:cd:ab",
                    "broadcast": "1a8f:9aaf:2904:858f:ffff:ffff:ffff:ffff"
                }
            }
        }}
    });
    assert_eq!(info, expected);

    // No network details: just hostname + empty interface buckets.
    let empty = network::get_host_info(Some("host"), None);
    assert_eq!(empty["local-hostname"], "host");
    assert_eq!(empty["network"]["interfaces"]["by-mac"], json!({}));
    assert_eq!(network::get_host_info(None, None)["hostname"], serde_json::Value::Null);

    // All-zero MAC is skipped.
    let zero_mac = Link {
        mac_address: Some("00:00:00:00:00:00".into()),
        ..link0()
    };
    let details = NetworkDetailsV2 {
        links: vec![zero_mac],
        networks: vec![net(
            "eth0",
            "10.0.0.2/24",
            vec![Route::new("0.0.0.0/0", Some("10.0.0.1"))],
            Some(vec![]),
        )],
        services: vec![],
    };
    let info = network::get_host_info(Some("h"), Some(&details));
    assert_eq!(info["network"]["interfaces"]["by-mac"], json!({}));
    assert_eq!(info["local-ipv4"], "10.0.0.2");
}

#[test]
fn test_network_misc_helpers() {
    assert_eq!(network::get_local_ip(Some("127.0.0.1")).unwrap(), "127.0.0.1");
    assert!(!network::check_url("not-a-valid-url", 1));
    let mock = common::MockOsUtils::new();
    // Non-Windows platform is a no-op (no panic, no calls).
    network::check_metadata_ip_route("http://169.254.169.254/", &mock);
    mock.set_platform("win32");
    network::check_metadata_ip_route("http://example.com/", &mock);
    let route = network::default_route("10.0.0.1", false);
    assert_eq!(route.network_cidr, "0.0.0.0/0");
    assert_eq!(network::default_route("::1", true).network_cidr, "::/0");
    let link = network::physical_link("eth0", Some("aa:bb"));
    assert_eq!(link.name.as_deref(), Some("eth0"));
    assert!(network::network_details_to_json(&details_for_json()).is_object());
    assert!(network::empty_host_info()["network"].is_object());
}

fn details_for_json() -> NetworkDetailsV2 {
    NetworkDetailsV2 {
        links: vec![link0()],
        networks: vec![],
        services: vec![],
    }
}

// ---------------------------------------------------------------------------
// hostname
// ---------------------------------------------------------------------------

#[test]
fn test_set_hostname_truncation_and_reboot_flag() {
    let config = cloudbaseinit::conf::Config::new();
    let mock = common::MockOsUtils::new();
    let long = "averyveryverylonghostname.example.com";
    let (name, reboot) = hostname_utils::set_hostname(&mock, long, &config).unwrap();
    assert_eq!(name, "averyveryverylo");
    assert_eq!(name.len(), 15);
    assert!(reboot);
    assert_eq!(
        mock.calls(),
        vec!["set_host_name:averyveryverylo".to_string()]
    );
}

#[test]
fn test_set_hostname_without_netbios_limit_and_trailing_dash() {
    let config = cloudbaseinit::conf::Config::new();
    config
        .set_override_bool("DEFAULT", "netbios_host_name_compatibility", false)
        .unwrap();
    let mock = common::MockOsUtils::new();
    let (name, reboot) = hostname_utils::set_hostname(&mock, "long-hostname-that-exceeds.example", &config).unwrap();
    assert_eq!(name, "long-hostname-that-exceeds");
    assert!(reboot);
    let (name, reboot) = hostname_utils::set_hostname(&mock, "host-", &config).unwrap();
    assert_eq!(name, "host0");
    assert!(reboot);
    let (name, _) = hostname_utils::set_hostname(&mock, "host--", &config).unwrap();
    assert_eq!(name, "host-0");
}

#[test]
fn test_set_hostname_already_set() {
    let config = cloudbaseinit::conf::Config::new();
    config
        .set_override_bool("DEFAULT", "netbios_host_name_compatibility", false)
        .unwrap();
    let current = hostname_utils::current_hostname();
    let desired = current.split('.').next().unwrap_or(&current).to_string();
    if desired.is_empty() || desired.ends_with('-') {
        return;
    }
    let mock = common::MockOsUtils::new();
    let (name, reboot) = hostname_utils::set_hostname(&mock, &desired, &config).unwrap();
    assert_eq!(name.to_lowercase(), desired.to_lowercase());
    assert!(!reboot);
    assert!(mock.calls().is_empty());
    assert!(!hostname_utils::current_hostname().is_empty());
}

// ---------------------------------------------------------------------------
// crypt
// ---------------------------------------------------------------------------

fn ssh_mpint(value: &rsa::BigUint) -> Vec<u8> {
    let bytes = value.to_bytes_be();
    let mut out = Vec::new();
    let needs_zero = !bytes.is_empty() && (bytes[0] & 0x80) != 0;
    let len = bytes.len() + if needs_zero { 1 } else { 0 };
    out.extend_from_slice(&(len as u32).to_be_bytes());
    if needs_zero {
        out.push(0);
    }
    out.extend_from_slice(&bytes);
    out
}

fn ssh_string(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
    out
}

fn make_ssh_public_key(private_key: &rsa::RsaPrivateKey) -> String {
    let public_key = rsa::RsaPublicKey::from(private_key);
    let mut blob = Vec::new();
    blob.extend_from_slice(&ssh_string(b"ssh-rsa"));
    blob.extend_from_slice(&ssh_mpint(public_key.e()));
    blob.extend_from_slice(&ssh_mpint(public_key.n()));
    format!(
        "ssh-rsa {} test@example",
        base64::engine::general_purpose::STANDARD.encode(blob)
    )
}

#[test]
fn test_crypt_public_encrypt_roundtrip() {
    let mut rng = rand::rngs::OsRng;
    let private_key = rsa::RsaPrivateKey::new(&mut rng, 1024).unwrap();
    let public_key = make_ssh_public_key(&private_key);
    let encrypted_b64 = CryptManager::new()
        .public_encrypt(&public_key, "secret-password")
        .unwrap();
    let enc_text = String::from_utf8(encrypted_b64.clone()).unwrap();
    let ciphertext = base64::engine::general_purpose::STANDARD
        .decode(enc_text)
        .unwrap();
    let decrypted = private_key
        .decrypt(rsa::Pkcs1v15Encrypt, &ciphertext)
        .unwrap();
    assert_eq!(decrypted, b"secret-password");
}

#[test]
fn test_crypt_invalid_keys() {
    let cm = CryptManager::new();
    assert!(matches!(
        cm.public_encrypt("ssh-dss AAAA", "pw"),
        Err(CloudbaseError::Crypt(_))
    ));
    assert!(matches!(
        cm.public_encrypt("ssh-rsa !!!notbase64", "pw"),
        Err(CloudbaseError::Crypt(_))
    ));
    let blob = base64::engine::general_purpose::STANDARD.encode(ssh_string(b"ssh-rsa"));
    assert!(cm.public_encrypt(&format!("ssh-rsa {blob}"), "pw").is_err());
    let not_rsa = base64::engine::general_purpose::STANDARD.encode(ssh_string(b"ssh-dss"));
    assert!(cm
        .public_encrypt(&format!("ssh-rsa {not_rsa} other"), "pw")
        .is_err());
    let empty = base64::engine::general_purpose::STANDARD.encode(Vec::<u8>::new());
    assert!(cm.public_encrypt(&format!("ssh-rsa {empty}"), "pw").is_err());
}

// ---------------------------------------------------------------------------
// dhcp
// ---------------------------------------------------------------------------

#[test]
fn test_dhcp_request_packet_layout() {
    let data = dhcp::get_dhcp_request_data(
        0x12345678,
        "54:ee:75:19:f4:61",
        &[dhcp::OPTION_MTU, dhcp::OPTION_NTP_SERVERS],
        "cloudbase-init",
    )
    .unwrap();
    assert_eq!(data[0], 1);
    assert_eq!(data[1], 1);
    assert_eq!(data[2], 6);
    assert_eq!(data[3], 0);
    assert_eq!(&data[4..8], &[0x12, 0x34, 0x56, 0x78]);
    assert_eq!(&data[28..34], &[0x54, 0xee, 0x75, 0x19, 0xf4, 0x61]);
    assert_eq!(&data[34..44], &[0u8; 10]);
    assert_eq!(&data[236..240], b"\x63\x82\x53\x63");
    assert_eq!(&data[240..243], &[0x35, 0x01, 0x01]);
    let tail = String::from_utf8_lossy(&data[243..]);
    assert!(tail.contains("cloudbase-init"));
    assert_eq!(*data.last().unwrap(), 0xff);

    // Without vendor id.
    let data2 = dhcp::get_dhcp_request_data(1, "54:ee:75:19:f4:61", &[26], "").unwrap();
    assert!(!String::from_utf8_lossy(&data2).contains("cloudbase-init"));
    assert!(dhcp::get_dhcp_request_data(1, "zz:ee", &[], "").is_err());
    assert!(dhcp::get_dhcp_request_data(1, "54:ee", &[], "").is_err());
}

#[test]
fn test_dhcp_parse_reply() {
    let mut reply = vec![0u8; 240];
    reply[0] = 2;
    reply[4..8].copy_from_slice(&42u32.to_be_bytes());
    reply[236..240].copy_from_slice(b"\x63\x82\x53\x63");
    reply.extend_from_slice(&[26, 2, 0x05, 0xdc]); // MTU 1500
    reply.extend_from_slice(&[42, 8, 8, 8, 8, 8, 1, 1, 1, 1]);
    reply.push(255);

    let (ok, options) = dhcp::parse_dhcp_reply(&reply, 42);
    assert!(ok);
    assert_eq!(options.get(&26).unwrap(), &vec![0x05, 0xdc]);
    assert_eq!(options.get(&42).unwrap().len(), 8);
    assert_eq!(dhcp::unpack_mtu(options.get(&26).unwrap()), Some(1500));
    assert_eq!(
        dhcp::unpack_ipv4_list(options.get(&42).unwrap()),
        vec!["8.8.8.8".to_string(), "1.1.1.1".to_string()]
    );
    assert_eq!(dhcp::unpack_mtu(&[1]), None);

    // Invalid replies.
    assert!(!dhcp::parse_dhcp_reply(&[], 42).0);
    let mut wrong_type = reply.clone();
    wrong_type[0] = 1;
    assert!(!dhcp::parse_dhcp_reply(&wrong_type, 42).0);
    assert!(!dhcp::parse_dhcp_reply(&reply, 41).0);
    let mut wrong_cookie = reply.clone();
    wrong_cookie[239] = 0;
    assert!(!dhcp::parse_dhcp_reply(&wrong_cookie, 42).0);
    assert!(!dhcp::parse_dhcp_reply(&reply[..100], 42).0);

    // Truncated option data is tolerated like Python slicing.
    let mut truncated = vec![0u8; 240];
    truncated[0] = 2;
    truncated[4..8].copy_from_slice(&1u32.to_be_bytes());
    truncated[236..240].copy_from_slice(b"\x63\x82\x53\x63");
    truncated.extend_from_slice(&[26, 10, 1, 2]);
    let (ok, options) = dhcp::parse_dhcp_reply(&truncated, 1);
    assert!(ok);
    assert_eq!(options.get(&26).unwrap(), &vec![1, 2]);
}

// ---------------------------------------------------------------------------
// retry_decorator
// ---------------------------------------------------------------------------

#[test]
fn test_retry_success_and_retry_count() {
    let mut attempts = 0;
    let result: Result<i32, &str> = retry_decorator::retry(
        Some(3),
        None,
        Duration::ZERO,
        Duration::ZERO,
        || {
            attempts += 1;
            if attempts < 3 {
                Err("transient")
            } else {
                Ok(42)
            }
        },
    );
    assert_eq!(result.unwrap(), 42);
    assert_eq!(attempts, 3);

    let mut attempts = 0;
    let result: Result<i32, &str> = retry_decorator::retry(
        Some(2),
        None,
        Duration::ZERO,
        Duration::ZERO,
        || {
            attempts += 1;
            Err("always")
        },
    );
    assert_eq!(result.unwrap_err(), "always");
    // initial try + 2 retries
    assert_eq!(attempts, 3);

    // max_retry_count=0 performs no retry.
    let mut attempts = 0;
    let result: Result<i32, &str> = retry_decorator::retry(
        Some(0),
        None,
        Duration::ZERO,
        Duration::ZERO,
        || {
            attempts += 1;
            Err("fatal")
        },
    );
    assert!(result.is_err());
    assert_eq!(attempts, 1);
}

#[test]
fn test_retry_timeout_and_sleep_cap() {
    let mut attempts = 0;
    let result: Result<i32, &str> = retry_decorator::retry(
        None,
        Some(Duration::from_millis(1)),
        Duration::from_millis(2),
        Duration::from_millis(5),
        || {
            attempts += 1;
            Err("x")
        },
    );
    assert!(result.is_err());
    assert!(attempts >= 1);

    // Unlimited retries with eventual success.
    let mut attempts = 0;
    let result: Result<i32, &str> = retry_decorator::retry(
        None,
        None,
        Duration::ZERO,
        Duration::from_millis(1),
        || {
            attempts += 1;
            if attempts < 5 {
                Err("e")
            } else {
                Ok(7)
            }
        },
    );
    assert_eq!(result.unwrap(), 7);
    assert_eq!(attempts, 5);
}

// ---------------------------------------------------------------------------
// xml
// ---------------------------------------------------------------------------

#[test]
fn test_xml_parsing_and_helpers() {
    let xml = r#"<?xml version="1.0"?>
<Environment xmlns:oe="http://example.com/oe" xmlns:wa="http://example.com/wa">
  <wa:ProvisioningSection>
    <wa:WindowsProvisioningConfigurationSet>
      <AdminUsername>alice</AdminUsername>
      <AdminPassword>secret &amp; more</AdminPassword>
      <ComputerName>host1</ComputerName>
    </wa:WindowsProvisioningConfigurationSet>
  </wa:ProvisioningSection>
  <PropertySection>
    <Property oe:key="instance-id" oe:value="iid-1"/>
    <Property oe:key="public-keys" oe:value="key one"/>
    <Property oe:key="public-keys" oe:value="key two"/>
    <Property oe:key="empty" oe:value=" "/>
  </PropertySection>
</Environment>"#;
    let root = XmlElement::parse(xml).unwrap();
    assert_eq!(root.name, "Environment");
    let prov = root.child("wa_ProvisioningSection").unwrap();
    let win = prov
        .child("WindowsProvisioningConfigurationSet")
        .unwrap();
    assert_eq!(win.child_text("AdminUsername").as_deref(), Some("alice"));
    assert_eq!(
        win.child_text("AdminPassword").as_deref(),
        Some("secret & more")
    );
    assert_eq!(win.child("ComputerName").unwrap().cdata(), "host1");
    assert!(win.child("Missing").is_none());

    let prop_section = root.child("PropertySection").unwrap();
    let props = prop_section.children_named("Property");
    assert_eq!(props.len(), 4);
    assert_eq!(props[0].attr("oe:key"), Some("instance-id"));
    assert_eq!(props[0].attr("oe:value"), Some("iid-1"));
    assert_eq!(props[0].attr("missing"), None);
    // Normalized attribute lookup.
    assert_eq!(props[0].attr("oe_key"), Some("instance-id"));
    assert_eq!(props[0].attr("oe-key"), Some("instance-id"));

    // Hyphenated tag names normalize to underscores (untangle style).
    let hyphen = XmlElement::parse("<root><child-name>v</child-name></root>").unwrap();
    assert_eq!(hyphen.child_text("child_name").as_deref(), Some("v"));
}

#[test]
fn test_xml_errors_and_escaping() {
    assert!(matches!(
        XmlElement::parse("<root><unclosed></root>"),
        Err(CloudbaseError::Xml(_))
    ));
    assert_eq!(escape_xml_text("a<b>&c"), "a&lt;b&gt;&amp;c");
    assert_eq!(
        escape_xml_attr("a\"b'c<&"),
        "a&quot;b&apos;c&lt;&amp;"
    );
    let text = XmlElement::parse("<r>hello<child/>world</r>").unwrap();
    assert_eq!(text.cdata(), "helloworld");
}

// ---------------------------------------------------------------------------
// template engine
// ---------------------------------------------------------------------------

#[test]
fn test_template_headers_and_loader() {
    assert_eq!(remove_template_definition(None), None);
    assert_eq!(remove_template_definition(Some(b"")), Some(vec![]));
    assert_eq!(
        remove_template_definition(Some(b"## template:jinja test")),
        Some(vec![])
    );
    assert_eq!(
        remove_template_definition(Some(b"## template:jinja \ntest")),
        Some(b"test".to_vec())
    );
    assert_eq!(
        remove_template_definition(Some(b"a\nb\nc")),
        Some(b"b\nc".to_vec())
    );

    assert!(!load_template("jinja", None));
    assert!(!load_template("jinja", Some(b"")));
    assert!(load_template(
        "jinja",
        Some(b"## template:jinja \n#ps1 \nmkdir")
    ));
    assert!(!load_template("jinja", Some(b"## template:jinja test")));
    assert!(!load_template("jinja", Some(b"## template:jinjanone \ntest")));
    assert!(load_template("jinja", Some(b"## TEMPLATE:Jinja\nx")));
    assert!(load_template("jinja", Some(b"##template:jinja\nx")));
    assert!(!load_template("jinja", Some(&[0xff, 0xfe])));
    assert_eq!(
        cloudbaseinit::utils::template_engine::base::load_template("other", Some(b"## template:other")),
        true
    );
}

#[test]
fn test_jinja2_render() {
    let engine = Jinja2TemplateEngine::new();
    let header = "## template:jinja\n";
    let data = json!({"v1": {"local_hostname": "fake_hostname"}});
    let out = engine
        .render(&data, format!("{header}{{{{v1.local_hostname}}}}").as_bytes())
        .unwrap();
    assert_eq!(out, b"fake_hostname");
    assert_eq!(
        engine
            .render_template(&data, &format!("{header}{{{{ v1.local_hostname }}}}"))
            .unwrap(),
        "fake_hostname"
    );

    let wrong = json!({"v1": {"localhostname": "fake_hostname"}});
    assert_eq!(
        engine
            .render(&wrong, format!("{header}{{{{v1.local_hostname}}}}").as_bytes())
            .unwrap(),
        b"CI_MISSING_JINJA_VAR/v1.local_hostname"
    );
    assert_eq!(
        engine
            .render(&json!({}), format!("{header}{{{{ missing }}}}").as_bytes())
            .unwrap(),
        b"CI_MISSING_JINJA_VAR/missing"
    );
    assert_eq!(
        engine
            .render(&json!({"a": {}}), format!("{header}{{{{ a.b.c }}}}").as_bytes())
            .unwrap(),
        b"CI_MISSING_JINJA_VAR/a.b.c"
    );

    let multi = json!({
        "v1": {"localhostname": "fake"},
        "ds": {"meta_data": {"hostname": "fake_hostname"}}
    });
    assert_eq!(
        engine
            .render(&multi, format!("{header}{{{{ds.meta_data.hostname}}}}").as_bytes())
            .unwrap(),
        b"fake_hostname"
    );
    assert_eq!(
        engine
            .render(
                &json!({"items": ["a", "b", "c"]}),
                format!("{header}{{% for i in items %}}{{{{i}}}}{{% endfor %}}").as_bytes()
            )
            .unwrap(),
        b"abc"
    );
    assert_eq!(
        engine
            .render(
                &json!({"x": 5, "flag": true}),
                format!("{header}{{{{ x }}}} {{{{ flag }}}}").as_bytes()
            )
            .unwrap(),
        b"5 True"
    );

    // Header is stripped before rendering; trim_blocks removes block newlines.
    assert_eq!(
        engine
            .render(&json!({"x": "v"}), b"## template:jinja\nvalue={{ x }}\n")
            .unwrap(),
        b"value=v"
    );
    assert_eq!(
        engine
            .render(&json!({"t": true}), b"## template:jinja\n{% if t %}\nyes\n{% endif %}\n")
            .unwrap(),
        b"yes\n"
    );
    assert_eq!(engine.get_template_type(), "jinja");
    assert!(engine.matches(Some(b"## template:jinja\n")));
    assert!(!engine.matches(Some(b"plain")));
    assert!(engine.render(&data, &[0xff, 0xfe]).is_err());
    // Invalid syntax surfaces an error.
    assert!(engine
        .render(&data, b"## template:jinja\n{% for x in %}")
        .is_err());

    // Python removes the first line unconditionally; a template without the
    // header therefore renders as empty through the raw rendering API.
    assert_eq!(engine.render(&data, b"{{ v1.local_hostname }}").unwrap(), b"");
}

#[test]
fn test_template_engine_factory() {
    let engine = get_template_engine(b"## template:jinja\n{{ v1.local-hostname }}");
    // The key with a hyphen is interpreted as subtraction by Jinja; just check detection.
    assert!(get_template_engine(b"## template:jinja\n{{ v1.local_hostname }}").is_some());
    assert!(engine.is_some());
    assert!(get_template_engine(b"plain").is_none());
    assert!(get_template_engine(b"").is_none());
    assert!(get_template_engine(b"## template:fake\nx").is_none());
    let engine = get_template_engine(b"## template:jinja\nHello {{ name }}").unwrap();
    let out = engine.render(&json!({"name": "World"}), b"## template:jinja\nHello {{ name }}").unwrap();
    assert_eq!(out, b"Hello World");
}

// ---------------------------------------------------------------------------
// mime
// ---------------------------------------------------------------------------

#[test]
fn test_mime_multipart_parsing() {
    let raw = concat!(
        "Content-Type: multipart/mixed; boundary=\"===============123==\"\r\n",
        "MIME-Version: 1.0\r\n",
        "\r\n",
        "This is a preamble\r\n",
        "--===============123==\r\n",
        "Content-Type: text/x-shellscript; charset=\"us-ascii\"\r\n",
        "Content-Disposition: attachment; filename=\"script.sh\"\r\n",
        "Content-Transfer-Encoding: base64\r\n",
        "\r\n",
        "IyEvYmluL2Jhc2gKZWNobyBoaQo=\r\n",
        "--===============123==\r\n",
        "Content-Type: text/cloud-config; name=\"config.yaml\"\r\n",
        "Content-Transfer-Encoding: quoted-printable\r\n",
        "\r\n",
        "#cloud-config\r\n",
        "runcmd=3A\r\n",
        "  - echo hello =\r\n",
        "world\r\n",
        "--===============123==--\r\n",
        "epilogue\r\n",
    );
    let root = MimePart::parse_message(raw);
    assert_eq!(root.content_type(), "multipart/mixed");
    assert!(root.is_multipart());
    assert_eq!(root.parts.len(), 2);

    let part1 = &root.parts[0];
    assert_eq!(part1.content_type(), "text/x-shellscript");
    assert_eq!(part1.filename(), Some("script.sh"));
    assert_eq!(part1.payload(), b"#!/bin/bash\necho hi\n");

    let part2 = &root.parts[1];
    assert_eq!(part2.content_type(), "text/cloud-config");
    assert_eq!(part2.filename(), Some("config.yaml"));
    assert_eq!(
        part2.payload(),
        b"#cloud-config\r\nruncmd:\r\n  - echo hello world"
    );

    let walked = root.walk();
    assert_eq!(walked.len(), 3);
    assert_eq!(walked[0].content_type(), "multipart/mixed");
    assert_eq!(walked[1].content_type(), "text/x-shellscript");
    assert_eq!(walked[2].content_type(), "text/cloud-config");
}

#[test]
fn test_mime_single_part_defaults_and_folded_headers() {
    let raw = "Content-Type: text/plain;\n charset=utf-8\nSubject: folded\n  header\n\nhello world";
    let part = MimePart::parse_message(raw);
    assert_eq!(part.content_type(), "text/plain");
    assert_eq!(part.content_type_params.get("charset").map(String::as_str), Some("utf-8"));
    assert_eq!(part.filename(), None);
    assert_eq!(part.payload(), b"hello world");
    assert_eq!(part.walk().len(), 1);

    let no_headers = MimePart::parse_message("just a body");
    assert_eq!(no_headers.content_type(), "text/plain");
    assert_eq!(no_headers.payload(), b"just a body");

    let no_boundary = MimePart::parse_message("Content-Type: multipart/mixed\n\n--x\nbody");
    assert!(!no_boundary.is_multipart());

    // Header folding for Content-Type without charset.
    let folded = MimePart::parse_message(
        "Content-Type: multipart/mixed;\r\n boundary=abc\r\n\r\n--abc\r\nContent-Type: text/plain\r\n\r\nhi\r\n--abc--\r\n",
    );
    assert_eq!(folded.parts.len(), 1);
    assert_eq!(folded.parts[0].payload(), b"hi");

    // Duplicate headers: first Content-Type wins.
    let dup = MimePart::parse_message("Content-Type: text/a\nContent-Type: text/b\n\nbody");
    assert_eq!(dup.content_type(), "text/a");
}

#[test]
fn test_mime_quoted_printable_and_invalid_base64() {
    let qp = MimePart::parse_message(
        "Content-Type: text/plain\nContent-Transfer-Encoding: quoted-printable\n\ncaf=C3=A9 =\nline",
    );
    assert_eq!(qp.payload(), "café line".as_bytes());

    let bad64 = MimePart::parse_message(
        "Content-Type: text/plain\nContent-Transfer-Encoding: base64\n\n!!!notbase64!!!",
    );
    assert_eq!(bad64.payload(), b"!!!notbase64!!!");

    let binary = MimePart::parse_message("Content-Type: application/octet-stream\n\nraw");
    assert_eq!(binary.payload(), b"raw");
}

#[test]
fn test_mime_nested_multipart() {
    let raw = concat!(
        "Content-Type: multipart/mixed; boundary=outer\r\n\r\n",
        "--outer\r\n",
        "Content-Type: multipart/alternative; boundary=inner\r\n\r\n",
        "--inner\r\n",
        "Content-Type: text/plain\r\n\r\n",
        "plain body\r\n",
        "--inner--\r\n",
        "--outer--\r\n"
    );
    let root = MimePart::parse_message(raw);
    assert_eq!(root.parts.len(), 1);
    assert_eq!(root.parts[0].content_type(), "multipart/alternative");
    assert_eq!(root.parts[0].parts.len(), 1);
    assert_eq!(root.parts[0].parts[0].payload(), b"plain body");
    assert_eq!(root.walk().len(), 3);
}

#[test]
fn test_mime_helpers_map_type() {
    // Ensure helper types from models compile and compare as expected.
    let details = NetworkDetails::default();
    let mut map: HashMap<&str, DnsNameserver> = HashMap::new();
    map.insert("a", DnsNameserver::Address("1.1.1.1".into()));
    assert_eq!(map["a"].addresses(), vec!["1.1.1.1".to_string()]);
    let service = NameServerService::new(vec!["8.8.8.8".into()], None);
    assert_eq!(service.addresses, vec!["8.8.8.8".to_string()]);
    let dns = DnsNameserver::Service(service.clone());
    assert_eq!(dns.addresses(), vec!["8.8.8.8".to_string()]);
    let bond = Bond::new(Some(["e0", "e1"]), "active-backup");
    assert_eq!(bond.members, Some(vec!["e0".into(), "e1".into()]));
    assert_eq!(details.name, None);
}
