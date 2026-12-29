//! Mirrors `cloudbaseinit.utils.template_engine.base_template`.

use regex::Regex;
use serde_json::Value;

use crate::exception::Result;

/// Contract for template engines (Python `BaseTemplateEngine` ABC).
pub trait TemplateEngine: Send + Sync {
    fn get_template_type(&self) -> &'static str;
    fn render(&self, data: &Value, raw_template: &[u8]) -> Result<Vec<u8>>;
}

/// Returns true when `data` starts with `## template:<template_type>`.
pub fn load_template(template_type: &str, data: Option<&[u8]>) -> bool {
    let Some(data) = data else {
        return false;
    };
    if data.is_empty() {
        return false;
    }
    let Ok(text) = std::str::from_utf8(data) else {
        return false;
    };
    let matcher = Regex::new(r"(?i)^##\s*template:(.*)").expect("valid template regex");
    let Some(caps) = matcher.captures(text) else {
        return false;
    };
    let found = caps
        .get(1)
        .map(|m| m.as_str().trim().to_lowercase())
        .unwrap_or_default();
    found == template_type
}

/// Remove the template definition line, keeping the rest of the payload.
///
/// Returns `None` only for `None` input.  Empty input returns an empty vector;
/// a single-line template (without newline) returns an empty vector.
pub fn remove_template_definition(raw_template: Option<&[u8]>) -> Option<Vec<u8>> {
    let raw = raw_template?;
    if raw.is_empty() {
        return Some(Vec::new());
    }
    match raw.iter().position(|&b| b == b'\n') {
        Some(pos) => Some(raw[pos + 1..].to_vec()),
        None => Some(Vec::new()),
    }
}
