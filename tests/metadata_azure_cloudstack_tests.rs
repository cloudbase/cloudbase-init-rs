mod common;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use cloudbaseinit::conf::Config;
use cloudbaseinit::exception::CloudbaseError;
use cloudbaseinit::metadata::services::azureservice::{
    AzureService, WIRESERVER_DHCP_OPTION, WIRE_SERVER_VERSION,
};
use cloudbaseinit::metadata::services::base::MetadataService;
use cloudbaseinit::metadata::services::cloudstack::CloudStack;
use cloudbaseinit::metadata::services::http::{
    HttpErrorKind, HttpRequestError, MockHttpClient,
};
use cloudbaseinit::utils::xml::XmlElement;
use common::{make_config, MockOsUtils};
use serde_json::json;

fn arc_config() -> Arc<Config> {
    Arc::new(make_config())
}

// ---------------------------------------------------------------------------
// CloudStack
// ---------------------------------------------------------------------------

fn cloudstack_service(base: &str) -> (Arc<Config>, Arc<MockHttpClient>, CloudStack) {
    let config = arc_config();
    config
        .set_override_str("cloudstack", "metadata_base_url", base)
        .unwrap();
    config
        .set_override_bool("cloudstack", "add_metadata_private_ip_route", false)
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    let svc = CloudStack::new(config.clone(), http.clone(), Arc::new(MockOsUtils::new()));
    (config, http, svc)
}

/// Run a tiny HTTP password server for `count` requests, returning the port
/// and a handle yielding the `DomU_Request` headers seen.
fn password_server(responses: Vec<(u16, String)>) -> (u16, std::thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let handle = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for (status, body) in responses {
            // Wait up to 3 seconds for the next request so a mismatched test
            // fails fast instead of hanging the whole suite.
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        if std::time::Instant::now() >= deadline {
                            return seen;
                        }
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => return seen,
                }
            };
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut data = Vec::new();
            let mut buf = [0u8; 1024];
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        data.extend_from_slice(&buf[..n]);
                        if data.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let text = String::from_utf8_lossy(&data).to_string();
            let domu = text
                .lines()
                .find_map(|line| {
                    let lower = line.to_lowercase();
                    lower
                        .strip_prefix("domu_request:")
                        .map(|v| v.trim().to_string())
                })
                .unwrap_or_default();
            seen.push(domu);
            let reason = match status {
                200 => "OK",
                400 => "Bad Request",
                _ => "Error",
            };
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
        seen
    });
    (port, handle)
}

fn cloudstack_config_with_port(base: &str, port: u16) -> Arc<Config> {
    let config = arc_config();
    config
        .set_override_str("cloudstack", "metadata_base_url", base)
        .unwrap();
    config
        .set_override_bool("cloudstack", "add_metadata_private_ip_route", false)
        .unwrap();
    config
        .set_override_int("cloudstack", "password_server_port", port as i64)
        .unwrap();
    config
}

#[test]
fn test_cloudstack_service_basic() {
    let (config, http, svc) = cloudstack_service("http://10.1.1.1/");
    http.on_text("http://10.1.1.1/latest/meta-data/service-offering", "available");
    http.on_text("http://10.1.1.1/latest/meta-data/instance-id", "cs-iid");
    http.on_text("http://10.1.1.1/latest/meta-data/local-hostname", "cs-host");
    http.on_text("http://10.1.1.1/latest/meta-data/public-keys", " ssh-rsa A \n\nssh-rsa B\n");
    http.on_text("http://10.1.1.1/latest/user-data", "cs-userdata");
    assert!(svc.load());
    assert_eq!(svc.get_name(), "CloudStack");
    assert_eq!(svc.get_instance_id().unwrap().as_deref(), Some("cs-iid"));
    assert_eq!(svc.get_host_name().unwrap().as_deref(), Some("cs-host"));
    assert_eq!(
        svc.get_public_keys().unwrap(),
        vec!["ssh-rsa A".to_string(), "ssh-rsa B".to_string()]
    );
    assert_eq!(svc.get_user_data().unwrap(), Some(b"cs-userdata".to_vec()));
    assert!(svc.can_update_password());
    assert_eq!(CloudStack::get_path("instance-id", "latest"), "latest/meta-data/instance-id");
    assert_eq!(CloudStack::get_path("../user-data", "latest"), "latest/user-data");
    let urls: Vec<String> = http
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.url.clone())
        .collect();
    assert!(urls.contains(&"http://10.1.1.1/latest/user-data".to_string()));
    assert_eq!(config.get_int("cloudstack", "password_server_port"), 8080);
}

#[test]
fn test_cloudstack_load_dhcp_fallback_and_failures() {
    // API fails on configured URL; DHCP server succeeds.
    let config = arc_config();
    config
        .set_override_str("cloudstack", "metadata_base_url", "http://bad.example/")
        .unwrap();
    config
        .set_override_bool("cloudstack", "add_metadata_private_ip_route", false)
        .unwrap();
    let os = Arc::new(MockOsUtils::new());
    os.dhcp_hosts
        .lock()
        .unwrap()
        .push(("eth0".into(), "aa:bb".into(), "10.2.3.4".into()));
    let http = Arc::new(MockHttpClient::new());
    http.on_text("http://10.2.3.4/latest/meta-data/service-offering", "available");
    let svc = CloudStack::new(config, http.clone(), os);
    assert!(svc.load());
    let urls: Vec<String> = http
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.url.clone())
        .collect();
    assert_eq!(
        urls,
        vec![
            "http://bad.example/latest/meta-data/service-offering".to_string(),
            "http://10.2.3.4/latest/meta-data/service-offering".to_string()
        ]
    );

    // No DHCP servers -> false.
    let config = arc_config();
    config
        .set_override_str("cloudstack", "metadata_base_url", "http://bad.example/")
        .unwrap();
    config
        .set_override_bool("cloudstack", "add_metadata_private_ip_route", false)
        .unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_status("http://bad.example/latest/meta-data/service-offering", 404);
    let svc = CloudStack::new(config, http, Arc::new(MockOsUtils::new()));
    assert!(!svc.load());

    // Error branches of _test_api: 500, 404, connection, TLS.
    for err in [
        HttpRequestError::status(500, "boom"),
        HttpRequestError::status(404, "not found"),
        HttpRequestError::connection("refused"),
        HttpRequestError::tls("bad cert"),
    ] {
        let (config, http, svc) = cloudstack_service("http://err.example/");
        http.on_error("http://err.example/latest/meta-data/service-offering", err);
        assert!(!svc.load());
        assert!(svc.get_instance_id().is_err());
        let _ = (config, http);
    }
}

#[test]
fn test_cloudstack_password_flow() {
    let responses = vec![
        (200, "s3cr3t-pw\n".to_string()),
        (200, "password removed".to_string()),
    ];
    let (port, handle) = password_server(responses);
    let base = format!("http://127.0.0.1:{port}/");
    let config = cloudstack_config_with_port(&base, port);
    let http = Arc::new(MockHttpClient::new());
    http.on_text(&format!("{base}latest/meta-data/service-offering"), "available");
    let svc = CloudStack::new(config, http, Arc::new(MockOsUtils::new()));
    assert!(svc.load());
    let password = svc.get_admin_password().unwrap();
    assert_eq!(password.as_deref(), Some("s3cr3t-pw"));
    let seen = handle.join().unwrap();
    assert_eq!(
        seen,
        vec!["send_my_password".to_string(), "saved_password".to_string()]
    );
}

#[test]
fn test_cloudstack_is_password_changed_and_variants() {
    // Non-empty password -> changed.
    let (port, handle) = password_server(vec![(200, "newpass".to_string())]);
    let base = format!("http://127.0.0.1:{port}/");
    let config = cloudstack_config_with_port(&base, port);
    let http = Arc::new(MockHttpClient::new());
    http.on_text(&format!("{base}latest/meta-data/service-offering"), "available");
    let svc = CloudStack::new(config, http, Arc::new(MockOsUtils::new()));
    assert!(svc.load());
    assert!(svc.is_password_changed().unwrap());
    assert_eq!(handle.join().unwrap(), vec!["send_my_password".to_string()]);

    // Empty body and saved_password / bad_request responses yield no password
    // (retry_count 5 -> five requests).
    for body in ["", "saved_password", "bad_request"] {
        let count = if body.is_empty() { 5 } else { 1 };
        let responses = (0..count).map(|_| (200, body.to_string())).collect();
        let (port, handle) = password_server(responses);
        let base = format!("http://127.0.0.1:{port}/");
        let config = cloudstack_config_with_port(&base, port);
        let http = Arc::new(MockHttpClient::new());
        http.on_text(&format!("{base}latest/meta-data/service-offering"), "available");
        let svc = CloudStack::new(config, http, Arc::new(MockOsUtils::new()));
        assert!(svc.load());
        assert_eq!(svc.get_admin_password().unwrap(), None);
        let _ = handle.join().unwrap();
    }

    // First response empty, second returns a password.
    let responses = vec![(200, "".to_string()), (200, "second-pw".to_string())];
    let (port, handle) = password_server(responses);
    let base = format!("http://127.0.0.1:{port}/");
    let config = cloudstack_config_with_port(&base, port);
    let http = Arc::new(MockHttpClient::new());
    http.on_text(&format!("{base}latest/meta-data/service-offering"), "available");
    let svc = CloudStack::new(config, http, Arc::new(MockOsUtils::new()));
    assert!(svc.load());
    assert_eq!(svc.get_admin_password().unwrap().as_deref(), Some("second-pw"));
    assert_eq!(
        handle.join().unwrap(),
        vec!["send_my_password".to_string(), "send_my_password".to_string()]
    );
}

#[test]
fn test_cloudstack_password_error_and_retry_count_zero() {
    // Non-200 responses are retried and eventually produce None.
    let responses = (0..2).map(|_| (500, "err-body".to_string())).collect();
    let (port, handle) = password_server(responses);
    let base = format!("http://127.0.0.1:{port}/");
    let config = cloudstack_config_with_port(&base, port);
    config.set_override_int("DEFAULT", "retry_count", 2).unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text(&format!("{base}latest/meta-data/service-offering"), "available");
    let svc = CloudStack::new(config, http, Arc::new(MockOsUtils::new()));
    assert!(svc.load());
    assert_eq!(svc.get_admin_password().unwrap(), None);
    assert_eq!(handle.join().unwrap().len(), 2);

    // retry_count=0 performs no attempt at all.
    let config = cloudstack_config_with_port(&base, port);
    config.set_override_int("DEFAULT", "retry_count", 0).unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text(&format!("{base}latest/meta-data/service-offering"), "available");
    let svc = CloudStack::new(config, http, Arc::new(MockOsUtils::new()));
    assert!(svc.load());
    assert_eq!(svc.get_admin_password().unwrap(), None);

    // Connection refused is treated as a failed attempt.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_port = listener.local_addr().unwrap().port();
    drop(listener);
    let base = format!("http://127.0.0.1:{closed_port}/");
    let config = cloudstack_config_with_port(&base, closed_port);
    config.set_override_int("DEFAULT", "retry_count", 1).unwrap();
    let http = Arc::new(MockHttpClient::new());
    http.on_text(&format!("{base}latest/meta-data/service-offering"), "available");
    let svc = CloudStack::new(config, http, Arc::new(MockOsUtils::new()));
    assert!(svc.load());
    assert_eq!(svc.get_admin_password().unwrap(), None);
}

// ---------------------------------------------------------------------------
// Azure
// ---------------------------------------------------------------------------

const AZURE_OVF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<Environment xmlns:wa="http://schemas.microsoft.com/windowsazure" xmlns="http://schemas.dmtf.org/ovf/environment/1">
  <wa:ProvisioningSection>
    <wa:WindowsProvisioningConfigurationSet>
      <AdminUsername>azureuser</AdminUsername>
      <AdminPassword>azurepass</AdminPassword>
      <ComputerName>azurehost</ComputerName>
      <EnableAutomaticUpdates>true</EnableAutomaticUpdates>
      <CustomData>present</CustomData>
      <WinRM>
        <Listeners>
          <Listener><Protocol>HTTP</Protocol></Listener>
          <Listener><Protocol>HTTPS</Protocol><CertificateThumbprint>ABCDEF</CertificateThumbprint></Listener>
        </Listeners>
      </WinRM>
    </wa:WindowsProvisioningConfigurationSet>
  </wa:ProvisioningSection>
  <wa:PlatformSettingsSection>
    <PlatformSettings>
      <ProvisionGuestAgent>true</ProvisionGuestAgent>
      <GuestAgentPackageName>agent-pkg.zip</GuestAgentPackageName>
      <KmsServerHostname>kms.local:1688</KmsServerHostname>
      <UseAVMA>true</UseAVMA>
    </PlatformSettings>
  </wa:PlatformSettingsSection>
</Environment>"#;

const GOAL_STATE_XML: &str = r#"<GoalState>
  <Incarnation>7</Incarnation>
  <Machine><ExpectedState>Started</ExpectedState></Machine>
  <Container>
    <ContainerId>cid-1</ContainerId>
    <RoleInstanceList>
      <RoleInstance>
        <InstanceId>role-1</InstanceId>
        <Configuration>
          <HostingEnvironmentConfig>http://wire.test/hostenv</HostingEnvironmentConfig>
          <SharedConfig>http://wire.test/shared</SharedConfig>
          <ExtensionsConfig>http://wire.test/extensions</ExtensionsConfig>
          <FullConfig>http://wire.test/full</FullConfig>
        </Configuration>
      </RoleInstance>
    </RoleInstanceList>
  </Container>
</GoalState>"#;

struct AzureFixture {
    _drive: tempfile::TempDir,
    svc: AzureService,
    http: Arc<MockHttpClient>,
    os: Arc<MockOsUtils>,
    drive_path: String,
}

fn azure_fixture(ovf: Option<&str>, with_custom_data: bool, with_warning: bool) -> AzureFixture {
    let drive = tempfile::tempdir().unwrap();
    let drive_path = drive.path().to_string_lossy().to_string();
    std::fs::write(
        drive.path().join("E6DA6616-8EC4-48E0-BE93-58CE6ACE3CFB.tag"),
        "",
    )
    .unwrap();
    if let Some(ovf) = ovf {
        std::fs::write(drive.path().join("ovf-env.xml"), ovf).unwrap();
    }
    if with_custom_data {
        std::fs::write(drive.path().join("CustomData.bin"), b"custom-data-bytes").unwrap();
    }
    if with_warning {
        std::fs::create_dir_all(drive.path().join("$$/OEM")).unwrap();
        std::fs::write(
            drive.path().join("$$/OEM/DATALOSS_WARNING_README.txt"),
            b"warning",
        )
        .unwrap();
    }
    let config = arc_config();
    let http = Arc::new(MockHttpClient::new());
    http.on_text(
        "http://wire.test/?comp=Versions",
        &format!("<Versions><Supported><Version>{WIRE_SERVER_VERSION}</Version></Supported></Versions>"),
    );
    http.on_text("http://wire.test/machine?comp=goalstate", GOAL_STATE_XML);
    http.on_bytes("http://wire.test/machine?comp=health", b"");
    http.on_bytes("http://wire.test/machine?comp=roleProperties", b"");
    http.on_text("http://wire.test/hostenv", "<HostingEnvironmentConfig/>");
    http.on_text("http://wire.test/shared", "<SharedConfig/>");
    http.on_text("http://wire.test/extensions", "<ExtensionsConfig/>");
    http.on_text("http://wire.test/full", "<FullConfig/>");
    let os = Arc::new(MockOsUtils::new());
    os.logical_drives.lock().unwrap().push(drive_path.clone());
    let svc = AzureService::new(config, http.clone(), os.clone());
    svc.set_wire_server_endpoint_for_tests(Some("wire.test"));
    AzureFixture {
        _drive: drive,
        svc,
        http,
        os,
        drive_path,
    }
}

#[test]
fn test_azure_service_full() {
    let f = azure_fixture(Some(AZURE_OVF), true, true);
    assert!(f.svc.load());
    assert_eq!(f.svc.get_name(), "AzureService");
    assert_eq!(f.svc.get_instance_id().unwrap().as_deref(), Some("role-1"));
    assert_eq!(f.svc.get_admin_username().unwrap().as_deref(), Some("azureuser"));
    assert_eq!(f.svc.get_admin_password().unwrap().as_deref(), Some("azurepass"));
    assert_eq!(f.svc.get_host_name().unwrap().as_deref(), Some("azurehost"));
    assert_eq!(f.svc.get_enable_automatic_updates().unwrap(), Some(true));

    let listeners = f.svc.get_winrm_listeners_configuration().unwrap().unwrap();
    assert_eq!(listeners.len(), 2);
    assert_eq!(listeners[0].protocol, "HTTP");
    assert_eq!(listeners[0].certificate_thumbprint, None);
    assert_eq!(listeners[1].protocol, "HTTPS");
    assert_eq!(listeners[1].certificate_thumbprint.as_deref(), Some("ABCDEF"));

    let vm_agent = f.svc.get_vm_agent_package_provisioning_data().unwrap().unwrap();
    assert!(vm_agent.provision);
    assert_eq!(vm_agent.package_name.as_deref(), Some("agent-pkg.zip"));
    assert_eq!(f.svc.get_kms_host().unwrap().as_deref(), Some("kms.local:1688"));
    assert_eq!(f.svc.get_use_avma_licensing().unwrap(), Some(true));
    assert_eq!(f.svc.get_content("CustomData.bin").unwrap(), Some(b"custom-data-bytes".to_vec()));
    assert_eq!(f.svc.get_user_data().unwrap(), Some(b"custom-data-bytes".to_vec()));
    assert_eq!(f.svc.get_decoded_user_data().unwrap(), Some(b"custom-data-bytes".to_vec()));
    assert_eq!(f.svc.get_ephemeral_disk_data_loss_warning().unwrap(), b"warning");
    assert_eq!(f.svc.get_content("missing.bin").unwrap_err().is_not_existing_metadata(), true);
    assert_eq!(f.svc.get_server_certs().unwrap(), Some(vec![]));
    assert!(f.svc.can_post_rdp_cert_thumbprint());

    // First request is Versions with the guest agent header.
    let requests = f.http.requests.lock().unwrap().clone();
    assert_eq!(requests[0].url, "http://wire.test/?comp=Versions");
    assert_eq!(
        requests[0]
            .headers
            .iter()
            .find(|(k, _)| k == "x-ms-guest-agent-name")
            .map(|(_, v)| v.as_str()),
        Some("cloudbase-init")
    );
    assert_eq!(
        requests[1].url,
        "http://wire.test/machine?comp=goalstate"
    );
    assert_eq!(
        requests[1]
            .headers
            .iter()
            .find(|(k, _)| k == "x-ms-version")
            .map(|(_, v)| v.as_str()),
        Some(WIRE_SERVER_VERSION)
    );

    // Second load reuses headers (no second Versions call).
    let before_versions = requests.iter().filter(|r| r.url == "http://wire.test/?comp=Versions").count();
    assert!(f.svc.load());
    let after = f.http.requests.lock().unwrap().clone();
    let after_versions = after
        .iter()
        .filter(|r| r.url == "http://wire.test/?comp=Versions")
        .count();
    assert_eq!(before_versions, after_versions);
}

#[test]
fn test_azure_health_and_role_properties_xml() {
    let f = azure_fixture(Some(AZURE_OVF), true, true);
    assert!(f.svc.load());
    let xml = f
        .svc
        .get_health_report_xml("FakeState", Some("FakeStatus"), Some("FakeDescription"))
        .unwrap();
    let expected = "<?xml version='1.0' encoding='utf-8'?>\n<Health>\
<GoalStateIncarnation>7</GoalStateIncarnation><Container><ContainerId>cid-1</ContainerId>\
<RoleInstanceList><Role><InstanceId>role-1</InstanceId>\
<Health><State>FakeState</State><Details><SubStatus>FakeStatus</SubStatus>\
<Description>FakeDescription</Description></Details></Health>\
</Role></RoleInstanceList></Container></Health>";
    assert_eq!(String::from_utf8(xml.clone()).unwrap(), expected);

    // No details when sub_status is None.
    let ready = f.svc.get_health_report_xml("Ready", None, None).unwrap();
    let ready_str = String::from_utf8(ready).unwrap();
    assert!(ready_str.contains("<State>Ready</State></Health>"));
    assert!(!ready_str.contains("<Details>"));

    // Sub-status without description -> self-closing Description.
    let no_desc = f.svc.get_health_report_xml("NotReady", Some("Sub"), None).unwrap();
    assert!(String::from_utf8(no_desc).unwrap().contains("<SubStatus>Sub</SubStatus><Description /></Details>"));

    let props = f
        .svc
        .get_role_properties_xml(&[("CertificateThumbprint".to_string(), "THUMB".to_string())])
        .unwrap();
    let props_str = String::from_utf8(props).unwrap();
    assert_eq!(
        props_str,
        "<?xml version='1.0' encoding='utf-8'?>\n<RoleProperties><Container><ContainerId>cid-1</ContainerId><RoleInstances><RoleInstance><Id>role-1</Id><Properties><Property name=\"CertificateThumbprint\" value=\"THUMB\" /></Properties></RoleInstance></RoleInstances></Container></RoleProperties>"
    );

    // Provisioning reports post the expected XML with the XML content type.
    f.svc.provisioning_started().unwrap();
    let req = f.http.last_request().unwrap();
    assert_eq!(req.url, "http://wire.test/machine?comp=health");
    assert_eq!(req.method, "POST");
    let body = String::from_utf8(req.data.unwrap()).unwrap();
    assert!(body.contains("<State>NotReady</State>"));
    assert!(body.contains("<SubStatus>Provisioning</SubStatus>"));
    assert!(body.contains("Cloudbase-Init is preparing your computer for first use..."));
    assert_eq!(
        req.headers.iter().find(|(k, _)| k == "Content-Type").map(|(_, v)| v.as_str()),
        Some("text/xml; charset=utf-8")
    );

    f.svc.provisioning_completed().unwrap();
    let body = String::from_utf8(f.http.last_request().unwrap().data.unwrap()).unwrap();
    assert!(body.contains("<State>Ready</State>"));
    assert!(!body.contains("Details"));

    f.svc.provisioning_failed().unwrap();
    let body = String::from_utf8(f.http.last_request().unwrap().data.unwrap()).unwrap();
    assert!(body.contains("<SubStatus>ProvisioningFailed</SubStatus>"));
    assert!(body.contains("Provisioning failed"));

    f.svc.post_rdp_cert_thumbprint("THUMBPRINT").unwrap();
    let req = f.http.last_request().unwrap();
    assert_eq!(req.url, "http://wire.test/machine?comp=roleProperties");
    let body = String::from_utf8(req.data.unwrap()).unwrap();
    assert!(body.contains("name=\"CertificateThumbprint\" value=\"THUMBPRINT\""));
}

#[test]
fn test_azure_ovf_variants() {
    // Minimal OVF: no updates flag, no WinRM, no platform settings.
    let minimal = r#"<Environment xmlns:wa="http://schemas.microsoft.com/windowsazure">
  <wa:ProvisioningSection><wa:WindowsProvisioningConfigurationSet>
    <AdminUsername>u</AdminUsername><ComputerName>h</ComputerName>
  </wa:WindowsProvisioningConfigurationSet></wa:ProvisioningSection>
</Environment>"#;
    let f = azure_fixture(Some(minimal), false, false);
    assert!(f.svc.load());
    assert_eq!(f.svc.get_enable_automatic_updates().unwrap(), Some(false));
    assert_eq!(f.svc.get_winrm_listeners_configuration().unwrap(), Some(vec![]));
    assert_eq!(f.svc.get_vm_agent_package_provisioning_data().unwrap(), None);
    assert_eq!(f.svc.get_kms_host().unwrap().as_deref(), Some("kms.core.windows.net"));
    assert_eq!(f.svc.get_use_avma_licensing().unwrap(), Some(false));
    // CustomData element absent -> NotExistingMetadata.
    assert!(f.svc.get_user_data().unwrap_err().is_not_existing_metadata());

    // CustomData declared but file missing -> ItemNotFoundException.
    let with_custom = r#"<Environment xmlns:wa="http://schemas.microsoft.com/windowsazure">
  <wa:ProvisioningSection><wa:WindowsProvisioningConfigurationSet>
    <AdminUsername>u</AdminUsername><CustomData>x</CustomData>
  </wa:WindowsProvisioningConfigurationSet></wa:ProvisioningSection>
</Environment>"#;
    let f = azure_fixture(Some(with_custom), false, false);
    assert!(f.svc.load());
    assert!(matches!(
        f.svc.get_user_data(),
        Err(CloudbaseError::ItemNotFound(msg)) if msg.contains("Custom data configuration exists")
    ));

    // Platform settings without optional values.
    let platform = r#"<Environment xmlns:wa="http://schemas.microsoft.com/windowsazure">
  <wa:ProvisioningSection><wa:WindowsProvisioningConfigurationSet>
    <AdminUsername>u</AdminUsername>
  </wa:WindowsProvisioningConfigurationSet></wa:ProvisioningSection>
  <wa:PlatformSettingsSection><PlatformSettings>
    <ProvisionGuestAgent>false</ProvisionGuestAgent>
  </PlatformSettings></wa:PlatformSettingsSection>
</Environment>"#;
    let f = azure_fixture(Some(platform), false, false);
    assert!(f.svc.load());
    let vm = f.svc.get_vm_agent_package_provisioning_data().unwrap().unwrap();
    assert!(!vm.provision);
    assert_eq!(vm.package_name, None);
    assert_eq!(f.svc.get_use_avma_licensing().unwrap(), Some(false));
    assert_eq!(f.svc.get_kms_host().unwrap().as_deref(), Some("kms.core.windows.net"));

    // WinRM with only HTTPS and no thumbprint.
    let winrm = r#"<Environment xmlns:wa="http://schemas.microsoft.com/windowsazure">
  <wa:ProvisioningSection><wa:WindowsProvisioningConfigurationSet>
    <AdminUsername>u</AdminUsername>
    <WinRM><Listeners><Listener><Protocol>HTTPS</Protocol></Listener></Listeners></WinRM>
  </wa:WindowsProvisioningConfigurationSet></wa:ProvisioningSection>
</Environment>"#;
    let f = azure_fixture(Some(winrm), false, false);
    assert!(f.svc.load());
    let listeners = f.svc.get_winrm_listeners_configuration().unwrap().unwrap();
    assert_eq!(listeners.len(), 1);
    assert_eq!(listeners[0].protocol, "HTTPS");
    assert_eq!(listeners[0].certificate_thumbprint, None);
}

#[test]
fn test_azure_load_failures() {
    // Unsupported WireServer version.
    let f = azure_fixture(Some(AZURE_OVF), true, true);
    f.http.on_text(
        "http://wire.test/?comp=Versions",
        "<Versions><Supported><Version>1999-01-01</Version></Supported></Versions>",
    );
    assert!(!f.svc.load());

    // Missing OVF env file.
    let f = azure_fixture(None, false, false);
    assert!(!f.svc.load());

    // Invalid OVF XML.
    let f = azure_fixture(Some("<Environment><broken>"), false, false);
    assert!(!f.svc.load());

    // GoalState missing / wrong expected state / missing configuration.
    let f = azure_fixture(Some(AZURE_OVF), true, true);
    f.http.on_text("http://wire.test/machine?comp=goalstate", "<GoalState/>");
    // Load itself only checks the version header and OVF env.
    assert!(f.svc.load());
    assert!(f.svc.get_instance_id().is_err());
    let f = azure_fixture(Some(AZURE_OVF), true, true);
    f.http.on_text(
        "http://wire.test/machine?comp=goalstate",
        "<GoalState><Incarnation>7</Incarnation><Machine><ExpectedState>Stopped</ExpectedState></Machine><Container><ContainerId>cid</ContainerId><RoleInstanceList><RoleInstance><InstanceId>r</InstanceId><Configuration><HostingEnvironmentConfig>u</HostingEnvironmentConfig></Configuration></RoleInstance></RoleInstanceList></Container></GoalState>",
    );
    assert!(f.svc.load()); // load does not fetch goal state
    assert!(matches!(
        f.svc.get_instance_id(),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Invalid machine expected state: Stopped")
    ));

    // No drive containing the tag file.
    let config = arc_config();
    let os = Arc::new(MockOsUtils::new());
    os.logical_drives.lock().unwrap().push("/nonexistent-drive".into());
    let http = Arc::new(MockHttpClient::new());
    let svc = AzureService::new(config, http, os);
    svc.set_wire_server_endpoint_for_tests(Some("wire.test"));
    assert!(!svc.load());
    assert!(matches!(
        svc.get_content("CustomData.bin"),
        Err(CloudbaseError::ItemNotFound(_))
    ));

    // Wire server request without base URL.
    let config = arc_config();
    let http = Arc::new(MockHttpClient::new());
    let svc = AzureService::new(config, http, Arc::new(MockOsUtils::new()));
    assert!(matches!(
        svc.provisioning_started(),
        Err(CloudbaseError::CloudbaseInit(msg)) if msg.contains("Azure WireServer base url not set")
    ));
}

#[test]
fn test_azure_wire_server_endpoint_resolution() {
    let mut options = HashMap::new();
    options.insert(WIRESERVER_DHCP_OPTION, vec![10, 1, 2, 3]);
    let endpoint = AzureService::resolve_wire_server_endpoint(
        || Some(options.clone()),
        0,
        Duration::ZERO,
    )
    .unwrap();
    assert_eq!(endpoint, "10.1.2.3");

    // Missing option -> error after retries (max_retries + 1 attempts).
    let mut calls = 0;
    let err = AzureService::resolve_wire_server_endpoint(
        || {
            calls += 1;
            None
        },
        2,
        Duration::ZERO,
    )
    .unwrap_err();
    assert!(matches!(err, CloudbaseError::MetadataNotFound(_)));
    assert_eq!(calls, 3);

    // Invalid endpoint length.
    let mut bad = HashMap::new();
    bad.insert(WIRESERVER_DHCP_OPTION, vec![1, 2, 3]);
    assert!(AzureService::resolve_wire_server_endpoint(|| Some(bad.clone()), 0, Duration::ZERO).is_err());

    // Fails once then succeeds.
    let mut hmap = HashMap::new();
    hmap.insert(WIRESERVER_DHCP_OPTION, vec![168, 63, 129, 16]);
    let mut attempts = 0;
    let endpoint = AzureService::resolve_wire_server_endpoint(
        || {
            attempts += 1;
            if attempts < 2 {
                None
            } else {
                Some(hmap.clone())
            }
        },
        3,
        Duration::ZERO,
    )
    .unwrap();
    assert_eq!(endpoint, "168.63.129.16");
    assert_eq!(attempts, 2);
}

#[test]
fn test_azure_goals_state_and_config_helpers() {
    let f = azure_fixture(Some(AZURE_OVF), true, true);
    assert!(f.svc.load());
    // Loading again after a failure doesn't poison state.
    assert!(f.svc.get_instance_id().is_ok());
    let goal_state = f.http.last_request().unwrap();
    assert_eq!(goal_state.url, "http://wire.test/machine?comp=goalstate");
    // The OVF env is cached: no extra file reads are observable, but repeated
    // getters work and return consistent values.
    assert_eq!(f.svc.get_admin_username().unwrap().as_deref(), Some("azureuser"));
    assert_eq!(f.svc.get_admin_password().unwrap().as_deref(), Some("azurepass"));

    // Parsing the goal state XML via the generic XML helper.
    let root = XmlElement::parse(GOAL_STATE_XML).unwrap();
    assert_eq!(root.child_text("Incarnation").as_deref(), Some("7"));
    assert_eq!(
        root.child("Machine").and_then(|m| m.child_text("ExpectedState")).as_deref(),
        Some("Started")
    );
    assert_eq!(root.child_or_self("GoalState").map(|e| e.name.as_str()), Some("GoalState"));
    let _ = &f.drive_path;
    let _ = &f.os;
}

#[test]
fn test_azure_unencoded_custom_data_debug() {
    // Ensure empty file content is still returned as Some(empty).
    let f = azure_fixture(Some(AZURE_OVF), true, true);
    std::fs::write(std::path::Path::new(&f.drive_path).join("CustomData.bin"), b"").unwrap();
    assert!(f.svc.load());
    assert_eq!(f.svc.get_user_data().unwrap(), Some(Vec::new()));
    // JSON shape of error variants used above.
    let _ = json!({"ok": true});
    let _ = HttpErrorKind::Status;
}
