//! Mirrors `cloudbaseinit.utils.template_engine.jinja2_template`.
//!
//! Uses MiniJinja with `trim_blocks` enabled.  Missing variables are rendered
//! as `CI_MISSING_JINJA_VAR/<path>` just like the Python
//! `MissingJinjaVariable` (a `DebugUndefined` subclass).

use std::fmt;
use std::sync::Arc;

use minijinja::value::{Enumerator, Object, ObjectRepr, Value as MjValue};
use minijinja::{Environment, UndefinedBehavior};
use serde_json::Value;

use crate::exception::{CloudbaseError, Result};
use crate::utils::template_engine::base::{
    load_template, remove_template_definition, TemplateEngine,
};

pub const MISSING_JINJA_VARIABLE: &str = "CI_MISSING_JINJA_VAR/";

#[derive(Debug)]
struct TemplateObject {
    value: Value,
    path: String,
}

#[derive(Debug)]
struct MissingObject {
    path: String,
}

impl fmt::Display for MissingObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{MISSING_JINJA_VARIABLE}{}", self.path)
    }
}

fn child_path(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

fn to_mj(value: &Value, path: String) -> MjValue {
    match value {
        Value::Object(_) | Value::Array(_) => {
            MjValue::from_object(TemplateObject {
                value: value.clone(),
                path,
            })
        }
        _ => MjValue::from_serialize(value),
    }
}

impl Object for TemplateObject {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        match self.value {
            Value::Object(_) => ObjectRepr::Map,
            Value::Array(_) => ObjectRepr::Seq,
            _ => ObjectRepr::Plain,
        }
    }

    fn get_value(self: &Arc<Self>, key: &MjValue) -> Option<MjValue> {
        if let Some(key_str) = key.as_str() {
            return self.get_value_by_str(key_str);
        }
        if let Some(index) = key.as_i64() {
            if let Value::Array(items) = &self.value {
                if index >= 0 && (index as usize) < items.len() {
                    let child = child_path(&self.path, &index.to_string());
                    return Some(to_mj(&items[index as usize], child));
                }
            }
        }
        None
    }

    fn get_value_by_str(self: &Arc<Self>, key: &str) -> Option<MjValue> {
        match &self.value {
            Value::Object(map) => {
                let path = child_path(&self.path, key);
                match map.get(key) {
                    Some(v) => Some(to_mj(v, path)),
                    None => Some(MjValue::from_object(MissingObject { path })),
                }
            }
            // Accessing a scalar attribute yields undefined (None here lets
            // MiniJinja apply its undefined behavior).
            _ => None,
        }
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        match &self.value {
            Value::Object(map) => {
                let keys: Vec<MjValue> = map.keys().map(|k| MjValue::from(k.clone())).collect();
                Enumerator::Values(keys)
            }
            Value::Array(items) => {
                let values: Vec<MjValue> = items
                    .iter()
                    .enumerate()
                    .map(|(idx, item)| {
                        let child = child_path(&self.path, &idx.to_string());
                        to_mj(item, child)
                    })
                    .collect();
                Enumerator::Values(values)
            }
            _ => Enumerator::Empty,
        }
    }

    fn is_true(self: &Arc<Self>) -> bool {
        match &self.value {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
            Value::String(s) => !s.is_empty(),
            Value::Array(items) => !items.is_empty(),
            Value::Object(map) => !map.is_empty(),
        }
    }

    fn render(self: &Arc<Self>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.value {
            Value::String(s) => f.write_str(s),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Null => f.write_str("None"),
            other => write!(f, "{other}"),
        }
    }
}

impl Object for MissingObject {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn get_value_by_str(self: &Arc<Self>, key: &str) -> Option<MjValue> {
        Some(MjValue::from_object(MissingObject {
            path: child_path(&self.path, key),
        }))
    }

    fn is_true(self: &Arc<Self>) -> bool {
        false
    }

    fn render(self: &Arc<Self>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{MISSING_JINJA_VARIABLE}{}", self.path)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Jinja2TemplateEngine;

impl Jinja2TemplateEngine {
    pub fn new() -> Self {
        Self
    }

    /// Returns true if the template header declares the jinja engine.
    pub fn matches(&self, data: Option<&[u8]>) -> bool {
        load_template("jinja", data)
    }

    /// Render a template with the same missing-variable semantics as Python.
    pub fn render_template(&self, data: &Value, raw_template: &str) -> Result<String> {
        let template = remove_template_definition(Some(raw_template.as_bytes()))
            .unwrap_or_default();
        let source = String::from_utf8(template)
            .map_err(|err| CloudbaseError::InvalidUserData(format!("invalid template: {err}")))?;

        let mut env = Environment::new();
        env.set_trim_blocks(true);
        env.set_keep_trailing_newline(false);
        env.set_undefined_behavior(UndefinedBehavior::Chainable);
        env.add_template_owned("template", source)
            .map_err(|err| CloudbaseError::CloudbaseInit(format!("template error: {err}")))?;
        let tmpl = env
            .get_template("template")
            .map_err(|err| CloudbaseError::CloudbaseInit(format!("template error: {err}")))?;

        let root = TemplateObject {
            value: data.clone(),
            path: String::new(),
        };
        let context = MjValue::from_object(root);
        tmpl.render(context)
            .map_err(|err| CloudbaseError::CloudbaseInit(format!("template render error: {err}")))
    }
}

impl TemplateEngine for Jinja2TemplateEngine {
    fn get_template_type(&self) -> &'static str {
        "jinja"
    }

    fn render(&self, data: &Value, raw_template: &[u8]) -> Result<Vec<u8>> {
        let template = std::str::from_utf8(raw_template).map_err(|err| {
            CloudbaseError::InvalidUserData(format!("invalid template encoding: {err}"))
        })?;
        Ok(self.render_template(data, template)?.into_bytes())
    }
}

/// Convenience helper mirroring `BaseTemplateEngine.remove_template_definition`.
pub fn strip_header(raw_template: Option<&[u8]>) -> Option<Vec<u8>> {
    remove_template_definition(raw_template)
}
