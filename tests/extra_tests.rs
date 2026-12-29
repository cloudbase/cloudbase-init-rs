mod common;

use std::sync::Arc;

use cloudbaseinit::conf::Config;
use cloudbaseinit::exception::CloudbaseError;
use cloudbaseinit::metadata::services::base::MetadataService;
use cloudbaseinit::models::network::{Bond, Link, NameServerService, Network, Route};
use cloudbaseinit::plugins::common::base::{Plugin, PluginContext, SharedData};
use cloudbaseinit::utils::windows::{bootconfig, licensing, powercfg, rdp, security, storage, updates, winrmconfig, x509};
use common::{make_config, MockOsUtils, MockService};

fn arc_config() -> Arc<Config> {
    Arc::new(make_config())
}

#[test]
fn test_shipped_sample_config_matches_generator() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/etc/cloudbase-init/cloudbase-init.conf.sample"
    );
    let shipped = std::fs::read_to_string(path).unwrap();
    let generated = Config::new().generate_sample_config();
    assert_eq!(shipped, generated);

    let config = Config::new();
    config.apply_ini_str(&shipped, "sample.conf").unwrap();
    assert!(config.get_bool("DEFAULT", "allow_reboot"));
    assert_eq!(config.get_int("DEFAULT", "retry_count"), 5);
    assert_eq!(config.get_str("DEFAULT", "username"), Some("Admin".into()));

    let generator_conf = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/etc/cloudbase-init/cloudbase-init-config-generator.conf"
    );
    let text = std::fs::read_to_string(generator_conf).unwrap();
    assert!(text.contains("namespace = cloudbaseinit.conf"));
}

#[test]
fn test_windows_stub_utils_return_unsupported() {
    assert!(matches!(bootconfig::set_boot_status_policy("ignoreallfailures"), Err(CloudbaseError::UnsupportedPlatform(_))));
    assert!(bootconfig::get_boot_system_devices().is_err());
    assert!(bootconfig::set_current_bcd_device_to_boot_partition().is_err());
    assert!(bootconfig::enable_auto_recovery(true).is_err());

    let manager = licensing::get_licensing_manager().unwrap();
    assert!(manager.get_kms_product().is_err());
    assert!(manager.get_volume_activation_product_key("family", "KMS").is_err());
    assert!(manager.set_product_key("key").is_err());
    assert!(manager.set_kms_host("host", Some("1688")).is_err());
    assert!(manager.activate_windows().is_err());
    assert!(manager.get_licensing_info().is_err());
    assert!(manager.refresh_status().is_err());

    assert!(powercfg::set_display_idle_timeout(60).is_err());
    assert!(rdp::set_rdp_keepalive(true).is_err());
    assert!(rdp::get_rdp_certificate_thumbprint().is_err());

    let sec = security::WindowsSecurityUtils;
    assert!(!sec.get_uac_remote_restrictions());
    assert!(sec.set_uac_remote_restrictions(false).is_err());

    assert!(storage::factory::get_storage_manager().is_err());
    assert!(updates::set_automatic_updates(true).is_err());
    assert!(winrmconfig::WinRMConfig::new().is_err());
    assert_eq!(winrmconfig::LISTENER_PROTOCOL_HTTP, "HTTP");
    assert_eq!(winrmconfig::LISTENER_PROTOCOL_HTTPS, "HTTPS");

    let cert_mgr = x509::CryptoAPICertManager::new();
    assert!(cert_mgr
        .create_self_signed_cert("CN=x", true, x509::STORE_NAME_MY)
        .is_err());
    assert!(cert_mgr
        .delete_certificate_from_store("t", true, x509::STORE_NAME_MY)
        .is_err());
    assert!(cert_mgr
        .decode_pkcs7_base64_blob("d", "t", true, x509::STORE_NAME_MY)
        .is_err());
    assert!(cert_mgr
        .import_pfx_certificate(b"x", None, true, x509::STORE_NAME_MY)
        .is_err());
    assert!(cert_mgr.import_cert("c", x509::STORE_NAME_ROOT).is_err());
    assert_eq!(x509::STORE_NAME_ROOT, "Root");
    assert_eq!(licensing::VOLUME_LICENSING_STATUS_LICENSED, 1);
}

#[test]
fn test_more_windows_plugin_branches() {
    use cloudbaseinit::plugins::windows::azureguestagent::AzureGuestAgentPlugin;
    use cloudbaseinit::plugins::windows::bootconfig::{BCDConfigPlugin, BootStatusPolicyPlugin};
    use cloudbaseinit::plugins::windows::certificates::ServerCertificatesPlugin;
    use cloudbaseinit::plugins::windows::displayidletimeout::DisplayIdleTimeoutConfigPlugin;
    use cloudbaseinit::plugins::windows::extendvolumes::ExtendVolumesPlugin;
    use cloudbaseinit::plugins::windows::sanpolicy::SANPolicyPlugin;
    use cloudbaseinit::plugins::windows::winrmcertificateauth::ConfigWinRMCertificateAuthPlugin;
    use cloudbaseinit::plugins::windows::winrmlistener::ConfigWinRMListenerPlugin;
    use cloudbaseinit::metadata::services::base::{ServerCertificateInfo, VmAgentProvisioningData, WinrmListenerConfig};

    let os = Arc::new(MockOsUtils::new());

    // BootStatusPolicyPlugin with a configured policy reaches the stub.
    let mut config = make_config();
    config
        .set_override_str("DEFAULT", "bcd_boot_status_policy", "ignoreallfailures")
        .unwrap();
    let cfg = Arc::new(config);
    let mut ctx = PluginContext {
        config: &cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut SharedData::new(),
    };
    assert!(matches!(
        BootStatusPolicyPlugin::new().execute(&mut ctx),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));
    // With no policy configured it succeeds without touching BCD.
    let base_cfg = arc_config();
    let mut ctx2 = PluginContext {
        config: &base_cfg,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut SharedData::new(),
    };
    assert!(BootStatusPolicyPlugin::new().execute(&mut ctx2).is_ok());
    assert!(matches!(
        BCDConfigPlugin::new().execute(&mut ctx2),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));
    assert!(matches!(
        DisplayIdleTimeoutConfigPlugin::new().execute(&mut ctx2),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));
    // ExtendVolumes with configured volume indexes reaches the storage stub.
    let mut config = make_config();
    config.set_override_list("DEFAULT", "volumes_to_extend", &["1"]).unwrap();
    let cfg_vol = Arc::new(config);
    let mut ctx_vol = PluginContext {
        config: &cfg_vol,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut SharedData::new(),
    };
    assert!(matches!(
        ExtendVolumesPlugin::new().execute(&mut ctx_vol),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));
    // SANPolicyPlugin with a policy reaches the storage stub.
    let mut config = make_config();
    config.set_override_str("DEFAULT", "san_policy", "OnlineAll").unwrap();
    let cfg_san = Arc::new(config);
    let mut ctx_san = PluginContext {
        config: &cfg_san,
        osutils: os.as_ref(),
        service: None,
        shared_data: &mut SharedData::new(),
    };
    assert!(matches!(
        SANPolicyPlugin::new().execute(&mut ctx_san),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));
    // SANPolicyPlugin without a policy succeeds.
    assert!(SANPolicyPlugin::new().execute(&mut ctx2).is_ok());

    // ServerCertificatesPlugin with a cert imports via the stub after checking
    // the store location.
    let mut svc = MockService::new(arc_config(), os.clone());
    svc.server_certs = Some(vec![ServerCertificateInfo {
        store_name: "My".into(),
        store_location: "LocalMachine".into(),
        certificate_id: "1".into(),
        name: "cert".into(),
        pfx_data: vec![1, 2, 3],
    }]);
    let mut ctx_cert = PluginContext {
        config: &base_cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut SharedData::new(),
    };
    assert!(matches!(
        ServerCertificatesPlugin::new().execute(&mut ctx_cert),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));
    // Unsupported store location errors before importing.
    svc.server_certs.as_mut().unwrap()[0].store_location = "BadStore".into();
    let mut ctx_cert = PluginContext {
        config: &base_cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut SharedData::new(),
    };
    assert!(matches!(
        ServerCertificatesPlugin::new().execute(&mut ctx_cert),
        Err(CloudbaseError::ItemNotFound(_))
    ));

    // AzureGuestAgent with a package name reaches the unsupported installer.
    svc.vm_agent_data = Some(VmAgentProvisioningData {
        provision: true,
        package_name: Some("pkg.zip".into()),
    });
    let mut ctx_agent = PluginContext {
        config: &base_cfg,
        osutils: os.as_ref(),
        service: Some(&svc),
        shared_data: &mut SharedData::new(),
    };
    assert!(matches!(
        AzureGuestAgentPlugin::new().execute(&mut ctx_agent),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));

    // WinRM listener with the WinRM service available and a configured
    // listener reaches the unsupported WinRMConfig API.
    let os_wrm = Arc::new(MockOsUtils::new());
    os_wrm.existing_services.lock().unwrap().insert("WinRM".into());
    let mut svc_wrm = MockService::new(arc_config(), os_wrm.clone());
    svc_wrm.winrm_listeners = Some(vec![WinrmListenerConfig {
        protocol: "HTTP".into(),
        certificate_thumbprint: None,
    }]);
    let mut ctx_wrm = PluginContext {
        config: &base_cfg,
        osutils: os_wrm.as_ref(),
        service: Some(&svc_wrm),
        shared_data: &mut SharedData::new(),
    };
    assert!(matches!(
        ConfigWinRMListenerPlugin::new().execute(&mut ctx_wrm),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));

    // WinRM certificate auth with a certificate reaches the unsupported
    // WinRMConfig API.
    let mut svc_certs = MockService::new(arc_config(), os.clone());
    svc_certs.client_auth_certs = Some(vec!["-----BEGIN CERTIFICATE-----\nX\n-----END CERTIFICATE-----".into()]);
    let mut shared_cert = SharedData::new();
    shared_cert.insert("admin_user".into(), Some("u".into()));
    shared_cert.insert("admin_password".into(), Some("p".into()));
    let mut ctx_wcert = PluginContext {
        config: &base_cfg,
        osutils: os.as_ref(),
        service: Some(&svc_certs),
        shared_data: &mut shared_cert,
    };
    assert!(matches!(
        ConfigWinRMCertificateAuthPlugin::new().execute(&mut ctx_wcert),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));
}

#[test]
fn test_http_helpers_and_verify_settings() {
    use cloudbaseinit::metadata::services::http::{
        build_full_url, execute_http, find_header, header_pairs, headers_map, merge_headers,
        HttpClient, HttpsVerify, HttpErrorKind, HttpRequestError, MockHttpClient,
    };
    assert_eq!(
        build_full_url(Some("http://host/base/"), "rel").unwrap(),
        "http://host/base/rel"
    );
    assert_eq!(build_full_url(None, "http://absolute/x").unwrap(), "http://absolute/x");
    assert_eq!(build_full_url(Some("hostonly"), "path").unwrap(), "hostonly/path");
    assert_eq!(build_full_url(Some("hostonly/"), "/abs").unwrap(), "hostonly/abs");
    assert!(build_full_url(None, "rel").is_err());

    let merged = merge_headers(
        &[("A".into(), "1".into()), ("B".into(), "2".into())],
        &[("a".into(), "override".into()), ("C".into(), "3".into())],
    );
    assert_eq!(merged.len(), 3);
    assert_eq!(find_header(&merged, "A"), Some("override"));
    assert_eq!(find_header(&merged, "c"), Some("3"));
    assert_eq!(find_header(&merged, "missing"), None);
    let map = headers_map(&merged);
    assert_eq!(map.get("B").map(String::as_str), Some("2"));
    assert_eq!(
        header_pairs(&[("k", "v")]),
        vec![("k".to_string(), "v".to_string())]
    );

    let err = HttpRequestError::status(500, "boom");
    assert_eq!(err.status, Some(500));
    assert_eq!(err.kind, HttpErrorKind::Status);
    assert!(err.to_string().contains("500"));
    assert!(HttpRequestError::connection("c").kind == HttpErrorKind::Connection);
    assert!(HttpRequestError::timeout("t").kind == HttpErrorKind::Timeout);
    assert!(HttpRequestError::tls("s").kind == HttpErrorKind::Tls);
    assert!(HttpRequestError::other("o").kind == HttpErrorKind::Other);
    assert!(HttpRequestError::connection("c").to_string().contains("Connection"));

    // Mock client wildcard routes, replacement and last_request.
    let mock = MockHttpClient::new();
    mock.on_text("http://exact.example/", "exact");
    mock.on_text("http://prefix.example/*", "prefixed");
    mock.on_text("*.suffix.example/x", "suffixed");
    let verify = HttpsVerify::Default;
    assert_eq!(mock.request("GET", "http://exact.example/", None, &[], &verify).unwrap(), b"exact");
    assert_eq!(mock.request("GET", "http://prefix.example/anything", None, &[], &verify).unwrap(), b"prefixed");
    assert_eq!(mock.request("GET", "http://a.suffix.example/x", None, &[], &verify).unwrap(), b"suffixed");
    // Replacing a route keeps one entry with the new value.
    mock.on_text("http://exact.example/", "replaced");
    assert_eq!(mock.request("GET", "http://exact.example/", None, &[], &verify).unwrap(), b"replaced");
    assert_eq!(mock.last_request().unwrap().url, "http://exact.example/");
    assert!(mock.request("GET", "http://unknown.example/", None, &[], &verify).is_err());

    // Verify values through execute_http.
    let route = format!("{}/x", "http://prefix.example");
    let _ = route;
    let body = execute_http(
        &cloudbaseinit::metadata::services::base::ServiceCore::new(
            "test",
            arc_config(),
            Arc::new(mock),
            Arc::new(MockOsUtils::new()),
            false,
        ),
        Some("http://prefix.example/"),
        &HttpsVerify::Insecure,
        "other",
        None,
        &[],
        None,
    )
    .unwrap();
    assert_eq!(body, b"prefixed");
}

#[test]
fn test_misc_helpers_and_serde() {
    // classloader always reports Python module loading as unsupported.
    assert!(matches!(
        cloudbaseinit::utils::classloader::load_module("x.py"),
        Err(CloudbaseError::UnsupportedPlatform(_))
    ));
    assert!(cloudbaseinit::utils::classloader::load_module_from_path("m", "x.py").is_err());

    // Network models serialize/deserialize round-trip.
    let details = cloudbaseinit::models::network::NetworkDetailsV2 {
        links: vec![Link {
            id: Some("eth0".into()),
            name: Some("eth0".into()),
            r#type: "physical".into(),
            enabled: Some(true),
            mac_address: Some("aa:bb".into()),
            mtu: Some(1500),
            bond: None,
            vlan_link: None,
            vlan_id: None,
        }],
        networks: vec![Network {
            link: "eth0".into(),
            address_cidr: "10.0.0.2/24".into(),
            dns_nameservers: Some(vec!["8.8.8.8".into()]),
            routes: vec![Route::new("0.0.0.0/0", Some("10.0.0.1"))],
        }],
        services: vec![NameServerService::new(vec!["1.1.1.1".into()], None)],
    };
    let json = serde_json::to_value(&details).unwrap();
    assert_eq!(json["links"][0]["type"], "physical");
    assert_eq!(json["networks"][0]["dns_nameservers"][0], "8.8.8.8");
    let roundtrip: cloudbaseinit::models::network::NetworkDetailsV2 =
        serde_json::from_value(json).unwrap();
    assert_eq!(roundtrip, details);
    let bond = Bond::new(Some(["a", "b"]), "802.3ad");
    assert_eq!(bond.r#type, "802.3ad");
    let _ = cloudbaseinit::models::network::LINK_TYPE_PHYSICAL;
    let _ = cloudbaseinit::models::network::AVAILABLE_BOND_LACP_RATES.len();

    // Extra OpenNebula helper APIs.
    use cloudbaseinit::metadata::services::opennebulaservice::{
        parse_context_content, OpenNebulaService, ShellValue,
    };
    let parsed = parse_context_content(b"A='x'\nB=2\n");
    assert_eq!(parsed.get("A"), Some(&ShellValue::Text(b"x".to_vec())));
    let svc = OpenNebulaService::new(
        arc_config(),
        Arc::new(cloudbaseinit::metadata::services::http::MockHttpClient::new()),
        Arc::new(MockOsUtils::new()),
    );
    svc.set_context_path("/nonexistent");
    assert_eq!(svc.dict_len(), 0);
    assert!(svc.parse_context().is_err());
    assert_eq!(svc.parse_shell_variables_method(b"K='v'").len(), 1);

    // Oracle helper functions.
    let mut headers = vec![("Other".to_string(), "1".to_string())];
    cloudbaseinit::metadata::services::oraclecloudservice::add_auth_header(&mut headers);
    assert!(headers.iter().any(|(k, v)| k == "Authorization" && v == "Bearer Oracle"));
    assert_eq!(
        cloudbaseinit::metadata::services::oraclecloudservice::request_headers()
            .unwrap()
            .len(),
        1
    );

    // Packet helper.
    assert!(matches!(
        cloudbaseinit::metadata::services::packet::map_packet_http_error(500, "x"),
        CloudbaseError::HttpStatus { status: 500, .. }
    ));

    // Base helper.
    let base = cloudbaseinit::metadata::services::base::HttpBase::new(
        Some("http://x"),
        false,
        Some("/ca"),
    );
    assert_eq!(
        cloudbaseinit::metadata::services::base::verify_for(&base),
        cloudbaseinit::metadata::services::http::HttpsVerify::CaBundle("/ca".into())
    );
}

#[test]
fn test_shell_run_config_function() {
    let mut config = make_config();
    config
        .set_override_list(
            "DEFAULT",
            "metadata_services",
            &["cloudbaseinit.metadata.services.base.EmptyMetadataService"],
        )
        .unwrap();
    config.set_override_list("DEFAULT", "plugins", &[] as &[&str]).unwrap();
    config
        .set_override_bool("DEFAULT", "stop_service_on_exit", false)
        .unwrap();
    let os = Arc::new(MockOsUtils::new());
    cloudbaseinit::shell::run_config(Arc::new(config), os.clone()).unwrap();
    assert_eq!(*os.wait_boot_calls.lock().unwrap(), 1);
    assert_eq!(*os.terminate_calls.lock().unwrap(), 0);

    // Error path propagates unknown metadata service class.
    let mut config = make_config();
    config
        .set_override_list("DEFAULT", "metadata_services", &["bad.Service"])
        .unwrap();
    config.set_override_list("DEFAULT", "plugins", &[] as &[&str]).unwrap();
    let os = Arc::new(MockOsUtils::new());
    assert!(cloudbaseinit::shell::run_config(Arc::new(config), os).is_err());

    // MockService only helper sanity for the instance-data trait default.
    let svc = MockService::new(arc_config(), Arc::new(MockOsUtils::new()));
    let _ = svc.core().reset_cache();
    assert_eq!(svc.get_name(), "MockService");
    let _ = MetadataService::get_instance_id(&svc).unwrap();
}
