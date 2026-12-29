//! Windows-specific utilities referenced by Windows plugins.
//!
//! The Python implementation uses `ctypes`, `win32com`, `wmi`, and `winreg`.
//! The Rust port keeps the same module structure and plugin control flow, but
//! low-level Windows API access is not implemented in this cross-platform
//! build; those operations return [`CloudbaseError::UnsupportedPlatform`].
//! Pure logic and plugin orchestration remain exercisable with mock `OsUtils`.

use crate::exception::{CloudbaseError, Result};

pub fn unsupported<T>(feature: &str) -> Result<T> {
    Err(CloudbaseError::UnsupportedPlatform(format!(
        "{feature} requires Windows API support not available in this build"
    )))
}

pub mod bootconfig {
    use super::*;

    pub fn set_boot_status_policy(_policy: &str) -> Result<()> {
        unsupported("bootconfig.set_boot_status_policy")
    }

    pub fn get_boot_system_devices() -> Result<Vec<String>> {
        unsupported("bootconfig.get_boot_system_devices")
    }

    pub fn set_current_bcd_device_to_boot_partition() -> Result<()> {
        unsupported("bootconfig.set_current_bcd_device_to_boot_partition")
    }

    pub fn enable_auto_recovery(_enable: bool) -> Result<()> {
        unsupported("bootconfig.enable_auto_recovery")
    }
}

pub mod licensing {
    use super::*;

    pub const VOLUME_LICENSING_STATUS_UNLICENSED: i32 = 0;
    pub const VOLUME_LICENSING_STATUS_LICENSED: i32 = 1;
    pub const VOLUME_LICENSING_STATUS_OOB_GRACE: i32 = 2;
    pub const VOLUME_LICENSING_STATUS_OUT_OF_TOLERANCE: i32 = 3;
    pub const VOLUME_LICENSING_STATUS_NOTIFICATION: i32 = 4;

    #[derive(Debug, Default)]
    pub struct LicensingManager;

    impl LicensingManager {
        pub fn get_kms_product(&self) -> Result<(String, String, bool)> {
            unsupported("licensing.get_kms_product")
        }

        pub fn get_volume_activation_product_key(
            &self,
            _license_family: &str,
            _activation_type: &str,
        ) -> Result<Option<String>> {
            unsupported("licensing.get_volume_activation_product_key")
        }

        pub fn set_product_key(&self, _product_key: &str) -> Result<()> {
            unsupported("licensing.set_product_key")
        }

        pub fn set_kms_host(&self, _host: &str, _port: Option<&str>) -> Result<()> {
            unsupported("licensing.set_kms_host")
        }

        pub fn activate_windows(&self) -> Result<String> {
            unsupported("licensing.activate_windows")
        }

        pub fn get_licensing_info(&self) -> Result<String> {
            unsupported("licensing.get_licensing_info")
        }

        pub fn refresh_status(&self) -> Result<()> {
            unsupported("licensing.refresh_status")
        }
    }

    pub fn get_licensing_manager() -> Result<LicensingManager> {
        Ok(LicensingManager)
    }
}

pub mod powercfg {
    use super::*;

    pub fn set_display_idle_timeout(_seconds: u32) -> Result<()> {
        unsupported("powercfg.set_display_idle_timeout")
    }
}

pub mod rdp {
    use super::*;

    pub const RDP_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Terminal Server";

    pub fn set_rdp_keepalive(_enable: bool) -> Result<()> {
        unsupported("rdp.set_rdp_keepalive")
    }

    pub fn get_rdp_certificate_thumbprint() -> Result<String> {
        unsupported("rdp.get_rdp_certificate_thumbprint")
    }
}

pub mod security {
    use super::*;

    #[derive(Debug, Default)]
    pub struct WindowsSecurityUtils;

    impl WindowsSecurityUtils {
        pub fn get_uac_remote_restrictions(&self) -> bool {
            false
        }

        pub fn set_uac_remote_restrictions(&self, _enable: bool) -> Result<()> {
            unsupported("security.set_uac_remote_restrictions")
        }
    }
}

pub mod storage {
    use super::*;

    pub mod base {
        pub const SAN_POLICY_ONLINE: u32 = 1;
        pub const SAN_POLICY_OFFLINE: u32 = 2;
        pub const SAN_POLICY_OFFLINE_SHARED: u32 = 3;
    }

    pub trait StorageManager: Send + Sync {
        fn get_san_policy(&self) -> Result<u32>;
        fn set_san_policy(&self, policy: u32) -> Result<()>;
        fn extend_volumes(&self, volumes_indexes: Option<Vec<u32>>) -> Result<()>;
    }

    pub mod factory {
        use super::StorageManager;
        use crate::exception::Result;
        use crate::utils::windows::unsupported;

        pub fn get_storage_manager() -> Result<Box<dyn StorageManager>> {
            unsupported("storage.get_storage_manager")
        }
    }
}

pub mod updates {
    use super::*;

    pub fn set_automatic_updates(_enable: bool) -> Result<()> {
        unsupported("updates.set_automatic_updates")
    }
}

pub mod winrmconfig {
    use super::*;

    pub const LISTENER_PROTOCOL_HTTP: &str = "HTTP";
    pub const LISTENER_PROTOCOL_HTTPS: &str = "HTTPS";

    #[derive(Debug, Default)]
    pub struct WinRMConfig;

    impl WinRMConfig {
        pub fn new() -> Result<Self> {
            unsupported("winrmconfig.WinRMConfig")
        }

        pub fn set_auth_config(&self, _basic: Option<bool>, _certificate: Option<bool>) -> Result<()> {
            unsupported("winrmconfig.set_auth_config")
        }

        pub fn get_listener(&self, _protocol: &str) -> Result<Option<std::collections::HashMap<String, String>>> {
            unsupported("winrmconfig.get_listener")
        }

        pub fn delete_listener(&self, _protocol: &str) -> Result<()> {
            unsupported("winrmconfig.delete_listener")
        }

        pub fn create_listener(
            &self,
            _cert_thumbprint: Option<&str>,
            _protocol: &str,
        ) -> Result<()> {
            unsupported("winrmconfig.create_listener")
        }

        pub fn get_cert_mapping(&self, _thumbprint: &str, _upn: &str) -> Result<Option<String>> {
            unsupported("winrmconfig.get_cert_mapping")
        }

        pub fn delete_cert_mapping(&self, _thumbprint: &str, _upn: &str) -> Result<()> {
            unsupported("winrmconfig.delete_cert_mapping")
        }

        pub fn create_cert_mapping(
            &self,
            _thumbprint: &str,
            _upn: &str,
            _user_name: &str,
            _password: &str,
        ) -> Result<()> {
            unsupported("winrmconfig.create_cert_mapping")
        }
    }
}

pub mod x509 {
    use super::*;

    pub const STORE_NAME_ROOT: &str = "Root";
    pub const STORE_NAME_MY: &str = "My";

    #[derive(Debug, Default)]
    pub struct CryptoAPICertManager;

    impl CryptoAPICertManager {
        pub fn new() -> Self {
            Self
        }

        pub fn create_self_signed_cert(
            &self,
            _subject: &str,
            _machine_keyset: bool,
            _store_name: &str,
        ) -> Result<(String, String)> {
            unsupported("x509.create_self_signed_cert")
        }

        pub fn delete_certificate_from_store(
            &self,
            _thumbprint: &str,
            _machine_keyset: bool,
            _store_name: &str,
        ) -> Result<()> {
            unsupported("x509.delete_certificate_from_store")
        }

        pub fn decode_pkcs7_base64_blob(
            &self,
            _cert_data: &str,
            _thumbprint: &str,
            _machine_keyset: bool,
            _store_name: &str,
        ) -> Result<Vec<u8>> {
            unsupported("x509.decode_pkcs7_base64_blob")
        }

        pub fn import_pfx_certificate(
            &self,
            _pfx_data: &[u8],
            _pfx_password: Option<&str>,
            _machine_keyset: bool,
            _store_name: &str,
        ) -> Result<()> {
            unsupported("x509.import_pfx_certificate")
        }

        pub fn import_cert(
            &self,
            _cert_data: &str,
            _store_name: &str,
        ) -> Result<(String, Option<String>)> {
            unsupported("x509.import_cert")
        }
    }
}
