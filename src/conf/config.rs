//! oslo.config-compatible configuration object.
//!
//! Supports the same configuration file layout (`[DEFAULT]` and service
//! groups), deprecated option names/groups, CLI options including boolean
//! negation flags, programmatic overrides and sample configuration generation.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use crate::conf::options::{registry, ConfigValue, OptDef, OptType, Registry};
use crate::exception::{CloudbaseError, Result};

type Key = (String, String);

/// Result of processing command line arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Run,
    Help,
    Version,
    GenerateConfig(Option<String>),
}

/// A configuration store backed by the static option registry.
pub struct Config {
    registry: &'static Registry,
    loaded: RwLock<HashMap<Key, ConfigValue>>,
    overrides: RwLock<HashMap<Key, ConfigValue>>,
}

impl Default for Config {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("loaded", &self.loaded.read().map(|m| m.len()).unwrap_or(0))
            .field(
                "overrides",
                &self.overrides.read().map(|m| m.len()).unwrap_or(0),
            )
            .finish()
    }
}

fn parse_bool(raw: &str) -> Result<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" | "t" | "y" => Ok(true),
        "false" | "0" | "no" | "off" | "f" | "n" => Ok(false),
        other => Err(CloudbaseError::Config(format!(
            "invalid boolean value: {other}"
        ))),
    }
}

fn parse_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed
        .split(',')
        .map(|item| item.trim().to_string())
        .collect()
}

fn parse_int(raw: &str) -> Result<i64> {
    let cleaned = raw.trim().replace('_', "");
    cleaned
        .parse::<i64>()
        .map_err(|_| CloudbaseError::Config(format!("invalid integer value: {raw}")))
}

fn parse_float(raw: &str) -> Result<f64> {
    raw.trim()
        .parse::<f64>()
        .map_err(|_| CloudbaseError::Config(format!("invalid float value: {raw}")))
}

fn validate_choices(def: &OptDef, value: &ConfigValue) -> Result<()> {
    if def.choices.is_empty() {
        return Ok(());
    }
    if let ConfigValue::Str(Some(v)) = value {
        if !v.is_empty() && !def.choices.contains(&v.as_str()) {
            return Err(CloudbaseError::Config(format!(
                "option {} in group {} has invalid value {v:?}; valid choices are: {}",
                def.name,
                def.group,
                def.choices.join(", ")
            )));
        }
    }
    Ok(())
}

/// Parse a raw string into the option's declared type.
pub fn parse_opt_value(def: &OptDef, raw: &str) -> Result<ConfigValue> {
    let value = match def.opt_type {
        OptType::Bool => ConfigValue::Bool(Some(parse_bool(raw)?)),
        OptType::Int => ConfigValue::Int(Some(parse_int(raw)?)),
        OptType::Float => ConfigValue::Float(Some(parse_float(raw)?)),
        OptType::Str => ConfigValue::Str(Some(raw.trim().to_string())),
        OptType::List => ConfigValue::List(Some(parse_list(raw))),
    };
    validate_choices(def, &value)?;
    Ok(value)
}

impl Config {
    pub fn new() -> Self {
        Self {
            registry: registry(),
            loaded: RwLock::new(HashMap::new()),
            overrides: RwLock::new(HashMap::new()),
        }
    }

    pub fn registry(&self) -> &'static Registry {
        self.registry
    }

    fn resolve_key(&self, group: &str, name: &str) -> Option<Key> {
        self.registry.resolve(group, name)
    }

    fn default_for(&self, key: &Key) -> Option<ConfigValue> {
        self.registry
            .index
            .get(key)
            .map(|&idx| self.registry.defs[idx].default.clone())
    }

    /// Look up the effective value for an option.
    pub fn get_value(&self, group: &str, name: &str) -> Option<ConfigValue> {
        let key = self.resolve_key(group, name)?;
        if let Ok(overrides) = self.overrides.read() {
            if let Some(v) = overrides.get(&key) {
                return Some(v.clone());
            }
        }
        if let Ok(loaded) = self.loaded.read() {
            if let Some(v) = loaded.get(&key) {
                return Some(v.clone());
            }
        }
        self.default_for(&key)
    }

    pub fn get_bool(&self, group: &str, name: &str) -> bool {
        match self.get_value(group, name) {
            Some(ConfigValue::Bool(Some(v))) => v,
            _ => false,
        }
    }

    pub fn get_opt_bool(&self, group: &str, name: &str) -> Option<bool> {
        match self.get_value(group, name) {
            Some(ConfigValue::Bool(v)) => v,
            _ => None,
        }
    }

    pub fn get_int(&self, group: &str, name: &str) -> i64 {
        match self.get_value(group, name) {
            Some(ConfigValue::Int(Some(v))) => v,
            _ => 0,
        }
    }

    pub fn get_float(&self, group: &str, name: &str) -> f64 {
        match self.get_value(group, name) {
            Some(ConfigValue::Float(Some(v))) => v,
            _ => 0.0,
        }
    }

    pub fn get_str(&self, group: &str, name: &str) -> Option<String> {
        match self.get_value(group, name) {
            Some(ConfigValue::Str(v)) => v,
            _ => None,
        }
    }

    pub fn get_list(&self, group: &str, name: &str) -> Option<Vec<String>> {
        match self.get_value(group, name) {
            Some(ConfigValue::List(v)) => v,
            _ => None,
        }
    }

    pub fn get_list_or_empty(&self, group: &str, name: &str) -> Vec<String> {
        self.get_list(group, name).unwrap_or_default()
    }

    /// Type of an option, if known.
    pub fn opt_type(&self, group: &str, name: &str) -> Option<OptType> {
        self.registry.def_by_key(group, name).map(|d| d.opt_type)
    }

    /// Set an override with a typed value (mirrors `CONF.set_override`).
    pub fn set_override(&self, group: &str, name: &str, value: ConfigValue) -> Result<()> {
        let def = self
            .registry
            .def_by_key(group, name)
            .ok_or_else(|| CloudbaseError::Config(format!("unknown option {group}.{name}")))?;
        if def.opt_type != value.opt_type() {
            return Err(CloudbaseError::Config(format!(
                "option {group}.{name} expects {:?}, got {:?}",
                def.opt_type,
                value.opt_type()
            )));
        }
        validate_choices(def, &value)?;
        let key = (def.group.to_string(), def.name.to_string());
        let mut overrides = self
            .overrides
            .write()
            .map_err(|_| CloudbaseError::Config("config lock poisoned".into()))?;
        overrides.insert(key, value);
        Ok(())
    }

    /// Set an override from a raw string, parsed according to the option type.
    pub fn set_override_str(&self, group: &str, name: &str, raw: &str) -> Result<()> {
        let def = self
            .registry
            .def_by_key(group, name)
            .ok_or_else(|| CloudbaseError::Config(format!("unknown option {group}.{name}")))?;
        let value = parse_opt_value(def, raw)?;
        self.set_override(group, name, value)
    }

    pub fn set_override_bool(&self, group: &str, name: &str, value: bool) -> Result<()> {
        self.set_override(group, name, ConfigValue::Bool(Some(value)))
    }

    pub fn set_override_int(&self, group: &str, name: &str, value: i64) -> Result<()> {
        self.set_override(group, name, ConfigValue::Int(Some(value)))
    }

    pub fn set_override_float(&self, group: &str, name: &str, value: f64) -> Result<()> {
        self.set_override(group, name, ConfigValue::Float(Some(value)))
    }

    pub fn set_override_list<S: AsRef<str>>(
        &self,
        group: &str,
        name: &str,
        value: &[S],
    ) -> Result<()> {
        self.set_override(
            group,
            name,
            ConfigValue::List(Some(value.iter().map(|v| v.as_ref().to_string()).collect())),
        )
    }

    /// Remove an override, restoring the loaded/default value.
    pub fn clear_override(&self, group: &str, name: &str) {
        if let Some(key) = self.resolve_key(group, name) {
            if let Ok(mut overrides) = self.overrides.write() {
                overrides.remove(&key);
            }
        }
    }

    pub fn clear_all_overrides(&self) {
        if let Ok(mut overrides) = self.overrides.write() {
            overrides.clear();
        }
    }

    fn set_loaded_value(&self, group: &str, name: &str, value: ConfigValue, origin: &str) -> Result<()> {
        let def = self
            .registry
            .def_by_key(group, name)
            .ok_or_else(|| {
                CloudbaseError::Config(format!(
                    "Unknown option: {name} in section [{group}] ({origin})"
                ))
            })?;
        if def.opt_type != value.opt_type() {
            return Err(CloudbaseError::Config(format!(
                "option {}.{} expects {:?}",
                def.group, def.name, def.opt_type
            )));
        }
        validate_choices(def, &value)?;
        let key = (def.group.to_string(), def.name.to_string());
        let mut loaded = self
            .loaded
            .write()
            .map_err(|_| CloudbaseError::Config("config lock poisoned".into()))?;
        loaded.insert(key, value);
        Ok(())
    }

    fn set_loaded_raw(&self, group: &str, name: &str, raw: &str, origin: &str) -> Result<()> {
        let def = self
            .registry
            .def_by_key(group, name)
            .or_else(|| self.registry.def_by_key(group, &name.to_lowercase()))
            .ok_or_else(|| {
                CloudbaseError::Config(format!(
                    "Unknown option: {name} in section [{group}] ({origin})"
                ))
            })?;
        let value = parse_opt_value(def, raw).map_err(|err| {
            CloudbaseError::Config(format!(
                "Failed to parse value for {}.{} in {origin}: {err}",
                def.group, def.name
            ))
        })?;
        self.set_loaded_value(def.group, def.name, value, origin)
    }

    /// Parse an INI configuration string using oslo.config conventions.
    pub fn apply_ini_str(&self, content: &str, origin: &str) -> Result<()> {
        let mut section = "DEFAULT".to_string();
        // Entries collected as (section, key, value) with continuation
        // support like Python's configparser.
        let mut entries: Vec<(String, String, String)> = Vec::new();
        let mut last_key: Option<(String, String)> = None;

        for raw_line in content.lines() {
            let line = raw_line.trim_end_matches('\r');
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
                continue;
            }
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                section = trimmed[1..trimmed.len() - 1].trim().to_string();
                last_key = None;
                continue;
            }
            if line.starts_with(' ') || line.starts_with('\t') {
                if let Some((sec, key)) = &last_key {
                    if let Some(entry) = entries
                        .iter_mut()
                        .rev()
                        .find(|(s, k, _)| s == sec && k == key)
                    {
                        entry.2.push('\n');
                        entry.2.push_str(trimmed);
                    }
                } else {
                    return Err(CloudbaseError::Config(format!(
                        "Unexpected continuation line in {origin}: {line}"
                    )));
                }
                continue;
            }

            let sep = match (line.find('='), line.find(':')) {
                (Some(a), Some(b)) => Some(std::cmp::min(a, b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            let Some(pos) = sep else {
                return Err(CloudbaseError::Config(format!(
                    "Failed to parse line in {origin}: {line}"
                )));
            };
            let key = line[..pos].trim().to_string();
            let value = line[pos + 1..].trim().to_string();
            if key.is_empty() {
                return Err(CloudbaseError::Config(format!(
                    "Empty option name in {origin}: {line}"
                )));
            }
            entries.push((section.clone(), key.clone(), value));
            last_key = Some((section.clone(), key));
        }

        for (sec, key, value) in entries {
            self.set_loaded_raw(&sec, &key, &value, origin)?;
        }
        Ok(())
    }

    pub fn load_file(&self, path: &Path) -> Result<()> {
        let content = std::fs::read_to_string(path).map_err(|err| {
            CloudbaseError::Config(format!("Failed to read config file {}: {err}", path.display()))
        })?;
        self.apply_ini_str(&content, &path.display().to_string())
    }

    pub fn load_dir(&self, dir: &Path) -> Result<()> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(|err| {
                CloudbaseError::Config(format!("Failed to read config dir {}: {err}", dir.display()))
            })?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("conf"))
            .collect();
        files.sort();
        for file in files {
            self.load_file(&file)?;
        }
        Ok(())
    }

    /// Process command-line arguments.  Configuration files are loaded first;
    /// command-line options then override file values.
    pub fn parse_cli(&self, args: &[String]) -> Result<CliAction> {
        // First pass: configuration files and simple actions.
        let mut i = 0;
        while i < args.len() {
            let arg = &args[i];
            let (name, inline_value) = match arg.strip_prefix("--") {
                Some(rest) => match rest.split_once('=') {
                    Some((n, v)) => (n, Some(v)),
                    None => (rest, None),
                },
                None => ("", None),
            };
            match name {
                "help" | "h" => return Ok(CliAction::Help),
                "version" => return Ok(CliAction::Version),
                "generate-config" | "generate-config-file" => {
                    let path = match inline_value {
                        Some(v) => Some(v.to_string()),
                        None => {
                            let next = args.get(i + 1);
                            if next.map(|n| !n.starts_with('-')).unwrap_or(false) {
                                Some(next.unwrap().clone())
                            } else {
                                None
                            }
                        }
                    };
                    return Ok(CliAction::GenerateConfig(path));
                }
                "config-file" => {
                    let value = inline_value.map(ToString::to_string).or_else(|| {
                        i += 1;
                        args.get(i).cloned()
                    });
                    let value = value.ok_or_else(|| {
                        CloudbaseError::Config("--config-file requires a path".into())
                    })?;
                    self.load_file(Path::new(&value))?;
                }
                "config-dir" => {
                    let value = inline_value.map(ToString::to_string).or_else(|| {
                        i += 1;
                        args.get(i).cloned()
                    });
                    let value = value.ok_or_else(|| {
                        CloudbaseError::Config("--config-dir requires a path".into())
                    })?;
                    self.load_dir(Path::new(&value))?;
                }
                _ => {}
            }
            i += 1;
        }

        if args.iter().any(|a| a == "-h") {
            return Ok(CliAction::Help);
        }

        // Second pass: option overrides.
        let mut i = 0;
        let mut seen_cli_lists: HashSet<Key> = HashSet::new();
        while i < args.len() {
            let arg = &args[i];
            if !arg.starts_with('-') || arg == "-" {
                return Err(CloudbaseError::Config(format!(
                    "unrecognized arguments: {arg}"
                )));
            }
            if !arg.starts_with("--") {
                return Err(CloudbaseError::Config(format!(
                    "unrecognized argument: {arg}"
                )));
            }
            let rest = &arg[2..];
            let (raw_name, inline_value) = match rest.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (rest, None),
            };
            let normalized = raw_name.replace('-', "_");

            // Skip config file flags (already processed).
            if matches!(normalized.as_str(), "config_file" | "config_dir") {
                if inline_value.is_none() {
                    i += 1;
                }
                i += 1;
                continue;
            }
            if matches!(
                normalized.as_str(),
                "help" | "h" | "version" | "generate_config" | "generate_config_file"
            ) {
                i += 1;
                continue;
            }

            let (group, opt_name) = match normalized.split_once('.') {
                Some((g, n)) => (g.to_string(), n.to_string()),
                None => ("DEFAULT".to_string(), normalized.clone()),
            };

            let def = self.registry.def_by_key(&group, &opt_name).cloned();
            let (def, negated) = match def {
                Some(def) => (def, false),
                None => {
                    // Support boolean negation: --noflag and --no_flag.
                    let rest_name = normalized
                        .strip_prefix("no_")
                        .or_else(|| normalized.strip_prefix("no"))
                        .map(ToString::to_string);
                    let candidate = match rest_name.and_then(|n| match n.split_once('.') {
                        Some((g, name)) => Some((g.to_string(), name.to_string())),
                        None => Some(("DEFAULT".to_string(), n)),
                    }) {
                        Some((g, n)) => self.registry.def_by_key(&g, &n).cloned(),
                        None => None,
                    };
                    match candidate {
                        Some(def) if def.opt_type == OptType::Bool && inline_value.is_none() => {
                            (def, true)
                        }
                        _ => {
                            return Err(CloudbaseError::Config(format!(
                                "unrecognized argument: {arg}"
                            )))
                        }
                    }
                }
            };

            if negated {
                self.set_loaded_value(
                    &def.group,
                    &def.name,
                    ConfigValue::Bool(Some(false)),
                    "command line",
                )?;
                i += 1;
                continue;
            }

            match def.opt_type {
                OptType::Bool => {
                    let value = match inline_value {
                        Some(raw) => parse_bool(raw)?,
                        None => true,
                    };
                    self.set_loaded_value(
                        &def.group,
                        &def.name,
                        ConfigValue::Bool(Some(value)),
                        "command line",
                    )?;
                }
                _ => {
                    let raw_value = match inline_value {
                        Some(v) => v.to_string(),
                        None => {
                            i += 1;
                            args.get(i).cloned().ok_or_else(|| {
                                CloudbaseError::Config(format!(
                                    "argument --{raw_name}: expected one argument"
                                ))
                            })?
                        }
                    };
                    let parsed = parse_opt_value(&def, &raw_value)?;
                    if def.opt_type == OptType::List {
                        let key = (def.group.to_string(), def.name.to_string());
                        if seen_cli_lists.contains(&key) {
                            let existing = self
                                .loaded
                                .read()
                                .ok()
                                .and_then(|m| m.get(&key).cloned());
                            let mut merged = match existing {
                                Some(ConfigValue::List(Some(items))) => items,
                                _ => Vec::new(),
                            };
                            if let ConfigValue::List(Some(new_items)) = parsed {
                                merged.extend(new_items);
                            }
                            self.set_loaded_value(
                                &def.group,
                                &def.name,
                                ConfigValue::List(Some(merged)),
                                "command line",
                            )?;
                        } else {
                            seen_cli_lists.insert(key);
                            self.set_loaded_value(
                                &def.group,
                                &def.name,
                                parsed,
                                "command line",
                            )?;
                        }
                    } else {
                        self.set_loaded_value(&def.group, &def.name, parsed, "command line")?;
                    }
                }
            }

            i += 1;
        }

        Ok(CliAction::Run)
    }

    /// Convenience helper: load config files and parse CLI arguments.
    pub fn load_and_parse(&self, args: &[String]) -> Result<CliAction> {
        self.parse_cli(args)
    }

    /// Generate a sample configuration file in oslo-config-generator style.
    pub fn generate_sample_config(&self) -> String {
        let mut out = String::new();
        let groups = &self.registry.groups;
        let defs = &self.registry.defs;

        // DEFAULT section first.
        for (group, _) in groups.iter().filter(|(g, _)| g == "DEFAULT") {
            out.push_str(&format!("[{group}]\n"));
            for def in defs.iter().filter(|d| d.group == group) {
                append_option(&mut out, def);
            }
            out.push('\n');
        }

        for (group, title) in groups.iter().filter(|(g, _)| g != "DEFAULT") {
            out.push_str(&format!("[{group}]\n"));
            if let Some(title) = title {
                out.push_str(&format!("# {title}\n"));
            }
            for def in defs.iter().filter(|d| d.group == group) {
                append_option(&mut out, def);
            }
            out.push('\n');
        }
        out
    }
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            if current.is_empty() {
                current.push_str(word);
            } else if current.len() + 1 + word.len() > width {
                lines.push(current);
                current = word.to_string();
            } else {
                current.push(' ');
                current.push_str(word);
            }
        }
        if !current.is_empty() || paragraph.trim().is_empty() {
            lines.push(current);
        }
    }
    lines
}

fn append_option(out: &mut String, def: &OptDef) {
    for line in wrap_text(def.help, 77) {
        if line.is_empty() {
            out.push_str("#\n");
        } else {
            out.push_str(&format!("# {line}\n"));
        }
    }
    let type_label = match def.opt_type {
        OptType::Bool => "boolean value",
        OptType::Int => "integer value",
        OptType::Float => "floating point value",
        OptType::Str => "string value",
        OptType::List => "list value",
    };
    out.push_str(&format!("# ({type_label})\n"));
    if !def.choices.is_empty() {
        out.push_str("# Possible values:\n");
        for choice in def.choices {
            out.push_str(&format!("# - {choice}\n"));
        }
    }
    if def.deprecated_for_removal || def.deprecated_name.is_some() || def.deprecated_group.is_some() {
        out.push_str("# Deprecated: this option is deprecated.\n");
    }
    let rendered = if def.default.is_none() {
        "<None>".to_string()
    } else {
        def.default.sample_string()
    };
    out.push_str(&format!("#{} = {}\n\n", def.name, rendered));
}
