//! Mirrors `cloudbaseinit.metadata.services.ovfservice`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use base64::Engine;

use crate::conf::Config;
use crate::exception::{CloudbaseError, Result};
use crate::metadata::services::base::{MetadataService, ServiceCore};
use crate::metadata::services::http::HttpClient;
use crate::osutils::base::OsUtils;
use crate::utils::xml::XmlElement;

pub const INSTANCE_ID: &str = "iid-ovf";

pub struct OvfService {
    core: ServiceCore,
    config_drive_path: Mutex<Option<String>>,
    ovf_env: Mutex<Option<XmlElement>>,
}

impl OvfService {
    pub fn new(
        config: Arc<Config>,
        http: Arc<dyn HttpClient>,
        osutils: Arc<dyn OsUtils>,
    ) -> Self {
        let core = ServiceCore::new("OvfService", config, http, osutils, false);
        Self {
            core,
            config_drive_path: Mutex::new(None),
            ovf_env: Mutex::new(None),
        }
    }

    fn get_config_drive_path(&self) -> Result<String> {
        if let Ok(guard) = self.config_drive_path.lock() {
            if let Some(path) = guard.as_ref() {
                return Ok(path.clone());
            }
        }
        let drive_label = self
            .core
            .config
            .get_str("ovf", "drive_label")
            .unwrap_or_else(|| "OVF ENV".to_string());
        let drives = self.core.osutils.get_logical_drives()?;
        let mut found: Option<String> = None;
        for drive_letter in drives {
            let label = self.core.osutils.get_volume_label(&drive_letter)?;
            if let Some(label) = label {
                if !label.is_empty() && label.eq_ignore_ascii_case(&drive_label) {
                    found = Some(drive_letter);
                }
            }
        }
        match found {
            Some(path) => {
                if let Ok(mut guard) = self.config_drive_path.lock() {
                    *guard = Some(path.clone());
                }
                Ok(path)
            }
            None => {
                log::debug!("No drive with label {drive_label} could be found");
                Err(CloudbaseError::NotExistingMetadata)
            }
        }
    }

    fn get_ovf_env_path(&self) -> Result<String> {
        let drive_path = self.get_config_drive_path()?;
        let config_file_name = self
            .core
            .config
            .get_str("ovf", "config_file_name")
            .unwrap_or_else(|| "ovf-env.xml".to_string());
        let path = PathBuf::from(&drive_path).join(&config_file_name);
        if !path.exists() {
            return Err(CloudbaseError::NotExistingMetadata);
        }
        Ok(path.to_string_lossy().to_string())
    }

    fn get_ovf_env(&self) -> Result<XmlElement> {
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

    fn property_values(&self, property_name: &str) -> Result<Option<Vec<String>>> {
        let ovf_env = self.get_ovf_env()?;
        let Some(environment) = ovf_env.child_or_self("Environment") else {
            log::warn!("PropertySection not found in ovf file");
            return Ok(None);
        };
        let Some(prop_section) = environment.child("PropertySection") else {
            log::warn!("PropertySection not found in ovf file");
            return Ok(None);
        };
        let properties = prop_section.children_named("Property");
        if properties.is_empty() {
            log::warn!("PropertySection in ovf file has no Property elements");
            return Ok(None);
        }
        let ns = self
            .core
            .config
            .get_str("ovf", "ns")
            .unwrap_or_else(|| "oe".to_string());
        let key_attr = format!("{ns}:key");
        let value_attr = format!("{ns}:value");

        let mut prop_values = Vec::new();
        for child_property in properties {
            let property_key = child_property.attr(&key_attr);
            if let Some(property_key) = property_key {
                if !property_key.is_empty() && property_key == property_name {
                    if let Some(property_value) = child_property.attr(&value_attr) {
                        if !property_value.is_empty() {
                            prop_values.push(property_value.trim().to_string());
                        }
                    }
                }
            }
        }
        if prop_values.is_empty() {
            log::warn!(
                "Property {property_name} not found in PropertySection in ovf file"
            );
        }
        Ok(Some(prop_values))
    }

    fn get_property_value(&self, property_name: &str) -> Result<Option<String>> {
        let Some(prop_values) = self.property_values(property_name)? else {
            return Ok(None);
        };
        if !prop_values.is_empty() {
            if prop_values.len() > 1 {
                log::warn!(
                    "Expected one value for property {property_name}, found more. Returning first one"
                );
            }
            return Ok(Some(prop_values[0].clone()));
        }
        Ok(None)
    }
}

impl MetadataService for OvfService {
    fn core(&self) -> &ServiceCore {
        &self.core
    }

    fn load(&self) -> bool {
        self.core.reset_cache();
        match self.get_ovf_env() {
            Ok(_) => true,
            Err(err) => {
                log::error!("Failed to load OVF metadata: {err}");
                false
            }
        }
    }

    fn get_raw_data(&self, _path: &str) -> Result<Vec<u8>> {
        Ok(Vec::new())
    }

    fn get_instance_id(&self) -> Result<Option<String>> {
        Ok(Some(
            self.get_property_value("instance-id")?
                .unwrap_or_else(|| INSTANCE_ID.to_string()),
        ))
    }

    fn get_user_data(&self) -> Result<Option<Vec<u8>>> {
        Ok(self
            .get_property_value("user-data")?
            .map(|v| v.into_bytes()))
    }

    fn get_decoded_user_data(&self) -> Result<Option<Vec<u8>>> {
        let Some(user_data) = self.get_user_data()? else {
            return Ok(None);
        };
        let cleaned: Vec<u8> = user_data
            .into_iter()
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(&cleaned)
            .map_err(|err| CloudbaseError::CloudbaseInit(format!("invalid base64 user data: {err}")))?;
        Ok(Some(decoded))
    }

    fn get_host_name(&self) -> Result<Option<String>> {
        self.get_property_value("hostname")
    }

    fn get_public_keys(&self) -> Result<Vec<String>> {
        Ok(self.property_values("public-keys")?.unwrap_or_default())
    }

    fn get_admin_username(&self) -> Result<Option<String>> {
        self.get_property_value("username")
    }

    fn get_admin_password(&self) -> Result<Option<String>> {
        self.get_property_value("password")
    }
}
