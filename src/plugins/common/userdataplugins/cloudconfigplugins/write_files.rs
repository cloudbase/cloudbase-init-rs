//! Mirrors `...cloudconfigplugins.write_files`.

use std::io::Read;
use std::path::Path;

use flate2::read::GzDecoder;
use serde_json::Value;

use crate::exception::{CloudbaseError, Result};
use crate::plugins::common::base::PluginContext;
use crate::plugins::common::userdataplugins::cloudconfigplugins::base::CloudConfigPlugin;

pub const DEFAULT_PERMISSIONS: u32 = 0o644;
pub const BASE64_MIME: &str = "application/base64";
pub const GZIP_MIME: &str = "application/x-gzip";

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

/// Determine the decoding pipeline for an encoding string.
pub fn decode_steps(encoding: Option<&str>) -> Vec<&'static str> {
    let encoding = encoding.unwrap_or("").to_lowercase();
    let encoding = encoding.trim();
    match encoding {
        "gz" | "gzip" => vec![GZIP_MIME],
        "gz+base64" | "gzip+base64" | "gz+b64" | "gzip+b64" => {
            vec![BASE64_MIME, GZIP_MIME]
        }
        "b64" | "base64" => vec![BASE64_MIME],
        _ => Vec::new(),
    }
}

/// Convert YAML permissions values to an integer mode.
pub fn convert_permissions(permissions: Option<&Value>) -> u32 {
    let raw_display = permissions
        .map(|v| v.to_string())
        .unwrap_or_else(|| "None".to_string());
    if let Some(value) = permissions {
        match value {
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    return i as u32;
                }
                if let Some(f) = n.as_f64() {
                    return f as u32;
                }
            }
            Value::String(s) => {
                let trimmed = s.trim();
                let cleaned = if let Some(rest) = trimmed.strip_prefix("0o") {
                    rest
                } else if let Some(rest) = trimmed.strip_prefix("0O") {
                    rest
                } else {
                    trimmed
                };
                if let Ok(parsed) = u32::from_str_radix(cleaned, 8) {
                    return parsed;
                }
            }
            _ => {}
        }
    }
    log::warn!(
        "Fail to process permissions {raw_display}, assuming {DEFAULT_PERMISSIONS}"
    );
    DEFAULT_PERMISSIONS
}

/// Decode content according to the encoding.
pub fn process_content(content: &Value, encoding: Option<&str>) -> Result<Vec<u8>> {
    let mut result = match content {
        Value::String(s) => s.as_bytes().to_vec(),
        other => {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "write_files content must be a string, got {other}"
            )))
        }
    };
    let Some(encoding) = encoding.filter(|e| !e.is_empty()) else {
        return Ok(result);
    };
    let steps = decode_steps(Some(encoding));
    if steps.is_empty() {
        log::warn!("Unknown encoding, assuming plain text.");
        return Ok(result);
    }
    for step in steps {
        if step == GZIP_MIME {
            let mut decoder = GzDecoder::new(result.as_slice());
            let mut decoded = Vec::new();
            match decoder.read_to_end(&mut decoded) {
                Ok(_) => result = decoded,
                Err(err) => log::error!("Fail to decompress gzip content: {err}"),
            }
        } else if step == BASE64_MIME {
            use base64::Engine;
            let cleaned: Vec<u8> = result
                .iter()
                .copied()
                .filter(|b| !b.is_ascii_whitespace())
                .collect();
            match base64::engine::general_purpose::STANDARD.decode(&cleaned) {
                Ok(decoded) => result = decoded,
                Err(err) => log::error!("Fail to decode base64 content: {err}"),
            }
        }
    }
    Ok(result)
}

/// Write a file with the given content, permissions and mode.
pub fn write_file(path: &Path, content: &[u8], permissions: u32, append: bool) -> Result<bool> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.is_dir() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                log::error!("Failed to create directory {}: {err}", parent.display());
                return Ok(false);
            }
        }
    }

    use std::io::Write;
    let mut file = if append {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
    } else {
        std::fs::File::create(path)?
    };
    file.write_all(content)?;
    file.flush()?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(permissions))?;
    }
    #[cfg(not(unix))]
    {
        // Windows has no direct POSIX mode equivalent; keep the parameter
        // meaningful while avoiding an unused-variable warning.
        let _ = permissions;
    }
    Ok(true)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct WriteFilesPlugin;

impl WriteFilesPlugin {
    pub fn new() -> Self {
        Self
    }

    fn process_item(&self, item: &Value) -> Result<()> {
        let Some(obj) = item.as_object() else {
            log::warn!("Missing required keys from file information {item}");
            return Ok(());
        };
        if !obj.contains_key("path") || !obj.contains_key("content") {
            log::warn!("Missing required keys from file information {item}");
            return Ok(());
        }
        let raw_path = obj
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| CloudbaseError::CloudbaseInit("invalid write_files path".into()))?;
        let path = std::path::absolute(Path::new(raw_path)).unwrap_or_else(|_| Path::new(raw_path).to_path_buf());
        let encoding = obj.get("encoding").and_then(Value::as_str);
        let content = process_content(obj.get("content").unwrap_or(&Value::Null), encoding)?;
        let permissions = convert_permissions(obj.get("permissions"));
        let append = obj
            .get("append")
            .map(is_truthy)
            .unwrap_or(false);
        write_file(&path, &content, permissions, append)?;
        Ok(())
    }
}

impl CloudConfigPlugin for WriteFilesPlugin {
    fn process(&self, _ctx: &mut PluginContext<'_>, data: &Value) -> Result<bool> {
        if !data.is_array() && !data.is_object() {
            return Err(CloudbaseError::CloudbaseInit(format!(
                "Can't process the type of data {:?}",
                data_type_name(data)
            )));
        }
        if data.is_object() {
            self.process_item(data)?;
        } else if let Value::Array(items) = data {
            for item in items {
                self.process_item(item)?;
            }
        }
        Ok(false)
    }
}

fn data_type_name(data: &Value) -> &'static str {
    match data {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}
