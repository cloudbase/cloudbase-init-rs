//! Mirrors `cloudbaseinit.utils.encoding`.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use crate::exception::{CloudbaseError, Result};

/// Decode bytes as UTF-8, returning `None` on invalid input.  This mirrors
/// `encoding.get_as_string`, which returns `None` (and logs) on decode errors.
pub fn get_as_string(value: Option<&[u8]>) -> Option<String> {
    let value = value?;
    match std::str::from_utf8(value) {
        Ok(text) => Some(text.to_string()),
        Err(err) => {
            log::error!("Couldn't decode: {err:?}");
            None
        }
    }
}

/// Decode a required byte slice as UTF-8, mapping failures to an error.
pub fn decode_utf8(value: &[u8]) -> Result<String> {
    String::from_utf8(value.to_vec())
        .map_err(|err| CloudbaseError::InvalidUserData(format!("invalid UTF-8: {err}")))
}

/// Write `data` to `target_path`, creating/truncating the file.  A string
/// payload is encoded as UTF-8 (Rust callers pass bytes directly).
pub fn write_file(target_path: &Path, data: &[u8]) -> Result<()> {
    let mut file = std::fs::File::create(target_path)?;
    file.write_all(data)?;
    Ok(())
}

/// Append `data` to `target_path`, creating it when missing.
pub fn append_file(target_path: &Path, data: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(target_path)?;
    file.write_all(data)?;
    Ok(())
}

/// Expand `%VAR%`, `$VAR` and `${VAR}` environment references like
/// `os.path.expandvars` (supporting both Windows and POSIX syntax so config
/// values remain portable).
pub fn expand_vars(input: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '%' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&ch| ch == '%') {
                let end = i + 1 + rel_end;
                let name: String = chars[i + 1..end].iter().collect();
                if !name.is_empty()
                    && name
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
                {
                    if let Ok(val) = std::env::var(&name) {
                        out.push_str(&val);
                        i = end + 1;
                        continue;
                    }
                }
            }
        } else if c == '$' && i + 1 < chars.len() {
            if chars[i + 1] == '{' {
                if let Some(rel_end) = chars[i + 2..].iter().position(|&ch| ch == '}') {
                    let end = i + 2 + rel_end;
                    let name: String = chars[i + 2..end].iter().collect();
                    if let Ok(val) = std::env::var(&name) {
                        out.push_str(&val);
                        i = end + 1;
                        continue;
                    }
                }
            } else {
                let mut end = i + 1;
                while end < chars.len()
                    && (chars[end].is_ascii_alphanumeric() || chars[end] == '_')
                {
                    end += 1;
                }
                if end > i + 1 {
                    let name: String = chars[i + 1..end].iter().collect();
                    if let Ok(val) = std::env::var(&name) {
                        out.push_str(&val);
                        i = end;
                        continue;
                    }
                }
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Mirrors `encoding.hex_to_bytes`.
pub fn hex_to_bytes(value: &str) -> Result<Vec<u8>> {
    if value.len() % 2 != 0 {
        return Err(CloudbaseError::CloudbaseInit(
            "hex string has an odd number of digits".to_string(),
        ));
    }
    let mut out = Vec::with_capacity(value.len() / 2);
    let bytes = value.as_bytes();
    for chunk in bytes.chunks(2) {
        let hi = (chunk[0] as char).to_digit(16);
        let lo = (chunk[1] as char).to_digit(16);
        match (hi, lo) {
            (Some(hi), Some(lo)) => out.push(((hi << 4) | lo) as u8),
            _ => {
                return Err(CloudbaseError::CloudbaseInit(format!(
                    "invalid hex input: {value}"
                )))
            }
        }
    }
    Ok(out)
}
