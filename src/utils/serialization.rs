//! Mirrors `cloudbaseinit.utils.serialization`.

use serde_json::Value;

use crate::exception::{CloudbaseError, Result};

/// Parse data as JSON, falling back to YAML when JSON parsing fails.
///
/// Mirrors `parse_json_yaml`: JSON is attempted first, then YAML.  Invalid
/// input in both formats raises `YamlParserConfigError` (represented here by
/// [`CloudbaseError::YamlParserConfig`]).
pub fn parse_json_yaml(raw_data: &[u8]) -> Result<Value> {
    if let Ok(value) = serde_json::from_slice::<Value>(raw_data) {
        return Ok(value);
    }

    let yaml_value: serde_yaml::Value = serde_yaml::from_slice(raw_data)
        .map_err(|_| CloudbaseError::YamlParserConfig("Invalid yaml data provided.".to_string()))?;
    Ok(yaml_to_json(yaml_value))
}

/// Convenience wrapper for string input.
pub fn parse_json_yaml_str(raw_data: &str) -> Result<Value> {
    parse_json_yaml(raw_data.as_bytes())
}

/// Parse a YAML document directly into a JSON value.
pub fn parse_yaml(raw_data: &[u8]) -> Result<Value> {
    let yaml_value: serde_yaml::Value = serde_yaml::from_slice(raw_data)
        .map_err(|_| CloudbaseError::YamlParserConfig("Invalid yaml data provided.".to_string()))?;
    Ok(yaml_to_json(yaml_value))
}

fn yaml_to_json(value: serde_yaml::Value) -> Value {
    match value {
        serde_yaml::Value::Null => Value::Null,
        serde_yaml::Value::Bool(b) => Value::Bool(b),
        serde_yaml::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::from(i)
            } else if let Some(u) = n.as_u64() {
                Value::from(u)
            } else if let Some(f) = n.as_f64() {
                serde_json::Number::from_f64(f)
                    .map(Value::Number)
                    .unwrap_or(Value::Null)
            } else {
                Value::Null
            }
        }
        serde_yaml::Value::String(s) => Value::String(s),
        serde_yaml::Value::Sequence(seq) => {
            Value::Array(seq.into_iter().map(yaml_to_json).collect())
        }
        serde_yaml::Value::Mapping(map) => {
            let mut obj = serde_json::Map::new();
            for (k, v) in map {
                let key = match k {
                    serde_yaml::Value::String(s) => s,
                    other => serde_yaml::to_string(&other)
                        .map(|s| s.trim().to_string())
                        .unwrap_or_default(),
                };
                obj.insert(key, yaml_to_json(v));
            }
            Value::Object(obj)
        }
        serde_yaml::Value::Tagged(tagged) => yaml_to_json(tagged.value),
    }
}
