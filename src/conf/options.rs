//! Option definitions used to model `oslo_config.cfg` options and values.
//!
//! Every option in `cloudbaseinit.conf.*` is represented by an [`OptDef`]
//! carrying its name, group, type, default, help text, choices and deprecation
//! aliases.  This is what powers INI/CLI parsing and sample configuration
//! generation.

use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptType {
    Bool,
    Int,
    Float,
    Str,
    List,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConfigValue {
    Bool(Option<bool>),
    Int(Option<i64>),
    Float(Option<f64>),
    Str(Option<String>),
    List(Option<Vec<String>>),
}

impl ConfigValue {
    pub fn opt_type(&self) -> OptType {
        match self {
            ConfigValue::Bool(_) => OptType::Bool,
            ConfigValue::Int(_) => OptType::Int,
            ConfigValue::Float(_) => OptType::Float,
            ConfigValue::Str(_) => OptType::Str,
            ConfigValue::List(_) => OptType::List,
        }
    }

    pub fn is_none(&self) -> bool {
        match self {
            ConfigValue::Bool(v) => v.is_none(),
            ConfigValue::Int(v) => v.is_none(),
            ConfigValue::Float(v) => v.is_none(),
            ConfigValue::Str(v) => v.is_none(),
            ConfigValue::List(v) => v.is_none(),
        }
    }

    /// Format a value the way oslo-config-generator renders defaults in the
    /// generated sample file.
    pub fn sample_string(&self) -> String {
        match self {
            ConfigValue::Bool(Some(true)) => "true".to_string(),
            ConfigValue::Bool(Some(false)) | ConfigValue::Bool(None) => "false".to_string(),
            ConfigValue::Int(Some(v)) => v.to_string(),
            ConfigValue::Int(None) => String::new(),
            ConfigValue::Float(Some(v)) => {
                if v.fract() == 0.0 {
                    format!("{v:.1}")
                } else {
                    v.to_string()
                }
            }
            ConfigValue::Float(None) => String::new(),
            ConfigValue::Str(Some(v)) => v.clone(),
            ConfigValue::Str(None) => String::new(),
            ConfigValue::List(Some(items)) => items.join(","),
            ConfigValue::List(None) => String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct OptDef {
    pub name: &'static str,
    pub group: &'static str,
    pub opt_type: OptType,
    pub default: ConfigValue,
    pub help: &'static str,
    pub choices: &'static [&'static str],
    pub deprecated_name: Option<&'static str>,
    pub deprecated_group: Option<&'static str>,
    pub deprecated_for_removal: bool,
    pub cli: bool,
}

impl OptDef {
    pub fn new(
        name: &'static str,
        group: &'static str,
        opt_type: OptType,
        default: ConfigValue,
        help: &'static str,
    ) -> Self {
        Self {
            name,
            group,
            opt_type,
            default,
            help,
            choices: &[],
            deprecated_name: None,
            deprecated_group: None,
            deprecated_for_removal: false,
            cli: false,
        }
    }

    pub fn with_choices(mut self, choices: &'static [&'static str]) -> Self {
        self.choices = choices;
        self
    }

    pub fn with_deprecated(
        mut self,
        deprecated_name: Option<&'static str>,
        deprecated_group: Option<&'static str>,
        for_removal: bool,
    ) -> Self {
        self.deprecated_name = deprecated_name;
        self.deprecated_group = deprecated_group;
        self.deprecated_for_removal = for_removal;
        self
    }

    pub fn as_cli(mut self) -> Self {
        self.cli = true;
        self
    }
}

pub fn bool_opt(name: &'static str, group: &'static str, default: bool, help: &'static str) -> OptDef {
    OptDef::new(name, group, OptType::Bool, ConfigValue::Bool(Some(default)), help)
}

pub fn opt_bool_opt(name: &'static str, group: &'static str, help: &'static str) -> OptDef {
    OptDef::new(name, group, OptType::Bool, ConfigValue::Bool(None), help)
}

pub fn int_opt(name: &'static str, group: &'static str, default: i64, help: &'static str) -> OptDef {
    OptDef::new(name, group, OptType::Int, ConfigValue::Int(Some(default)), help)
}

pub fn float_opt(name: &'static str, group: &'static str, default: f64, help: &'static str) -> OptDef {
    OptDef::new(name, group, OptType::Float, ConfigValue::Float(Some(default)), help)
}

pub fn str_opt(name: &'static str, group: &'static str, default: Option<&'static str>, help: &'static str) -> OptDef {
    OptDef::new(
        name,
        group,
        OptType::Str,
        ConfigValue::Str(default.map(ToString::to_string)),
        help,
    )
}

pub fn list_opt(
    name: &'static str,
    group: &'static str,
    default: Option<&[&'static str]>,
    help: &'static str,
) -> OptDef {
    OptDef::new(
        name,
        group,
        OptType::List,
        ConfigValue::List(default.map(|items| items.iter().map(|s| s.to_string()).collect())),
        help,
    )
}

/// Title used for a configuration group in generated sample files.
pub fn group_title(group: &str) -> Option<&'static str> {
    match group {
        "azure" => Some("Azure Options"),
        "config_drive" => Some("Cloud Config Options"),
        "cloudstack" => Some("CloudStack Options"),
        "ec2" => Some("EC2 Options"),
        "gce" => Some("GCE Options"),
        "maas" => Some("MAAS Options"),
        "nocloud" => Some("NoCloud Options"),
        "openstack" => Some("OpenStack Options"),
        "oraclecloud" => Some("OracleCloud Options"),
        "ovf" => Some("Ovf Options"),
        "packet" => Some("Packet Options"),
        "vmwareguestinfo" => Some("VMware GuestInfo Options"),
        _ => None,
    }
}

/// Registry of all known options, with lookup and alias maps.
#[derive(Debug)]
pub struct Registry {
    pub defs: Vec<OptDef>,
    pub index: HashMap<(String, String), usize>,
    pub aliases: HashMap<(String, String), (String, String)>,
    pub groups: Vec<(String, Option<&'static str>)>,
}

impl Registry {
    pub fn new(defs: Vec<OptDef>) -> Self {
        let mut index = HashMap::new();
        let mut aliases = HashMap::new();
        let mut groups: Vec<(String, Option<&'static str>)> = Vec::new();
        let mut seen_groups = std::collections::HashSet::new();

        for (i, def) in defs.iter().enumerate() {
            index.insert((def.group.to_string(), def.name.to_string()), i);
            if seen_groups.insert(def.group) {
                groups.push((def.group.to_string(), group_title(def.group)));
            }
        }

        for def in &defs {
            let target = (def.group.to_string(), def.name.to_string());
            match (def.deprecated_name, def.deprecated_group) {
                (Some(old_name), Some(old_group)) => {
                    aliases
                        .entry((old_group.to_string(), old_name.to_string()))
                        .or_insert(target);
                }
                (None, Some(old_group)) => {
                    aliases
                        .entry((old_group.to_string(), def.name.to_string()))
                        .or_insert(target);
                }
                (Some(old_name), None) => {
                    aliases
                        .entry((def.group.to_string(), old_name.to_string()))
                        .or_insert(target);
                }
                (None, None) => {}
            }
        }

        Self {
            defs,
            index,
            aliases,
            groups,
        }
    }

    pub fn resolve(&self, group: &str, name: &str) -> Option<(String, String)> {
        let candidates = [
            name.to_string(),
            name.replace('-', "_"),
            name.replace('_', "-"),
        ];
        for candidate in &candidates {
            let key = (group.to_string(), candidate.clone());
            if let Some(&idx) = self.index.get(&key) {
                let def = &self.defs[idx];
                return Some((def.group.to_string(), def.name.to_string()));
            }
            if let Some(target) = self.aliases.get(&key) {
                return Some(target.clone());
            }
        }
        None
    }

    pub fn def_by_key(&self, group: &str, name: &str) -> Option<&OptDef> {
        let (g, n) = self.resolve(group, name)?;
        self.index.get(&(g, n)).map(|&i| &self.defs[i])
    }
}

/// Return the global option registry, built once from all option modules.
pub fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| Registry::new(crate::conf::factory::get_options()))
}
