//! Mirrors `cloudbaseinit.plugins.common.execcmd`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::bytes::Regex;

use crate::exception::{CloudbaseError, Result};
use crate::osutils::base::{OsUtils, ProcessOutput};
use crate::plugins::common::base::{
    PluginResult, PLUGIN_EXECUTE_ON_NEXT_BOOT, PLUGIN_EXECUTION_DONE,
};

pub const NO_REBOOT: i32 = 0;
/// Important return values range.
pub const RET_START: i32 = 1001;
pub const RET_END: i32 = 1003;

pub const SCRIPT_TAG: u8 = 1;
pub const POWERSHELL_TAG: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptKind {
    Shell,
    Python,
    Bash,
    PowershellSysnative,
    Powershell,
}

impl ScriptKind {
    pub fn extension(&self) -> Option<&'static str> {
        match self {
            ScriptKind::Shell => Some(".cmd"),
            ScriptKind::Python => Some(".py"),
            ScriptKind::Bash => Some(".sh"),
            ScriptKind::PowershellSysnative | ScriptKind::Powershell => Some(".ps1"),
        }
    }
}

#[derive(Debug)]
pub struct TempFileGuard {
    path: PathBuf,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[derive(Debug)]
pub enum UserDataCommand {
    Simple {
        kind: ScriptKind,
        target_path: PathBuf,
        _guard: Option<TempFileGuard>,
    },
    Ec2Config(CommandExecutor),
}

fn temporary_path(extension: Option<&str>) -> PathBuf {
    let mut name = format!("cloudbase-init-{:016x}", rand::random::<u64>());
    if let Some(ext) = extension {
        name.push_str(ext);
    }
    std::env::temp_dir().join(name)
}

impl UserDataCommand {
    /// Create a command that executes an existing file.
    pub fn from_path(kind: ScriptKind, target_path: &Path) -> Self {
        UserDataCommand::Simple {
            kind,
            target_path: target_path.to_path_buf(),
            _guard: None,
        }
    }

    /// Create a command from inline data, writing a temporary file.
    pub fn from_data(kind: ScriptKind, data: &[u8]) -> Result<Self> {
        let path = temporary_path(kind.extension());
        std::fs::write(&path, data)?;
        Ok(UserDataCommand::Simple {
            kind,
            target_path: path.clone(),
            _guard: Some(TempFileGuard { path }),
        })
    }

    /// `EC2Config.from_data`: split `<script>` / `<powershell>` blocks.
    pub fn ec2_config_from_data(multicmd: &[u8]) -> Self {
        let mut commands = Vec::new();
        for (code, tag) in ec2_find_sections(multicmd) {
            let kind = if tag == SCRIPT_TAG {
                ScriptKind::Shell
            } else {
                ScriptKind::PowershellSysnative
            };
            if let Ok(command) = UserDataCommand::from_data(kind, &code) {
                commands.push(command);
            }
        }
        UserDataCommand::Ec2Config(CommandExecutor { commands })
    }

    pub fn args(&self) -> Vec<String> {
        match self {
            UserDataCommand::Simple {
                kind, target_path, ..
            } => {
                let path = target_path.to_string_lossy().to_string();
                match kind {
                    ScriptKind::Shell | ScriptKind::PowershellSysnative | ScriptKind::Powershell => {
                        vec![path]
                    }
                    ScriptKind::Python => vec!["python".to_string(), path],
                    ScriptKind::Bash => vec!["bash".to_string(), path],
                }
            }
            UserDataCommand::Ec2Config(_) => Vec::new(),
        }
    }

    pub fn execute(&self, osutils: &dyn OsUtils) -> Result<ProcessOutput> {
        match self {
            UserDataCommand::Simple {
                kind, target_path, ..
            } => {
                let path = target_path.to_string_lossy().to_string();
                match kind {
                    ScriptKind::Shell => osutils.execute_process(&[path], true, false),
                    ScriptKind::Python => {
                        osutils.execute_process(&["python".to_string(), path], false, false)
                    }
                    ScriptKind::Bash => {
                        osutils.execute_process(&["bash".to_string(), path], false, false)
                    }
                    ScriptKind::PowershellSysnative => {
                        osutils.execute_powershell_script(&path, true)
                    }
                    ScriptKind::Powershell => osutils.execute_powershell_script(&path, false),
                }
            }
            UserDataCommand::Ec2Config(executor) => Ok(executor.execute(osutils)),
        }
    }
}

fn tag_regex(tag: u8) -> &'static Regex {
    static SCRIPT: OnceLock<Regex> = OnceLock::new();
    static POWERSHELL: OnceLock<Regex> = OnceLock::new();
    match tag {
        SCRIPT_TAG => SCRIPT.get_or_init(|| {
            Regex::new(r"<script>([\s\S]+?)</script>").expect("valid script regex")
        }),
        _ => POWERSHELL.get_or_init(|| {
            Regex::new(r"<powershell>([\s\S]+?)</powershell>")
                .expect("valid powershell regex")
        }),
    }
}

/// Extract code blocks between `<script>`/`<powershell>` tags.  All cmd
/// scripts are yielded before powershell scripts, mirroring the Python
/// generator.
pub fn ec2_find_sections(data: &[u8]) -> Vec<(Vec<u8>, u8)> {
    let mut result = Vec::new();
    for tag in [SCRIPT_TAG, POWERSHELL_TAG] {
        let regex = tag_regex(tag);
        for caps in regex.captures_iter(data) {
            if let Some(m) = caps.get(1) {
                let code = m.as_bytes();
                let start = code
                    .iter()
                    .position(|b| !b.is_ascii_whitespace())
                    .unwrap_or(code.len());
                let end = code
                    .iter()
                    .rposition(|b| !b.is_ascii_whitespace())
                    .map(|p| p + 1)
                    .unwrap_or(0);
                if start >= end {
                    continue;
                }
                result.push((code[start..end].to_vec(), tag));
            }
        }
    }
    result
}

/// Split EC2Config-style XML into executable commands.
pub fn split_sections(multicmd: &[u8]) -> Vec<UserDataCommand> {
    ec2_find_sections(multicmd)
        .into_iter()
        .filter_map(|(code, tag)| {
            let kind = if tag == SCRIPT_TAG {
                ScriptKind::Shell
            } else {
                ScriptKind::PowershellSysnative
            };
            UserDataCommand::from_data(kind, &code).ok()
        })
        .collect()
}

/// Mirrors `get_plugin_return_value`.
pub fn get_plugin_return_value(ret_val: Option<i64>) -> PluginResult {
    let value = ret_val.unwrap_or(0);
    let mut plugin_status = PLUGIN_EXECUTION_DONE;
    let mut reboot = false;
    if value != 0 && (RET_START as i64) <= value && value <= (RET_END as i64) {
        reboot = (value & 1) != 0;
        if value & 2 != 0 {
            plugin_status = PLUGIN_EXECUTE_ON_NEXT_BOOT;
        }
    }
    PluginResult {
        status: plugin_status,
        reboot_required: reboot,
    }
}

/// Execute multiple commands and gather outputs.
#[derive(Debug, Default)]
pub struct CommandExecutor {
    pub commands: Vec<UserDataCommand>,
}

impl CommandExecutor {
    pub const SEP: &'static [u8] = b"\n";

    pub fn new(commands: Vec<UserDataCommand>) -> Self {
        Self { commands }
    }

    pub fn execute(&self, osutils: &dyn OsUtils) -> ProcessOutput {
        let mut out_total: Vec<u8> = Vec::new();
        let mut err_total: Vec<u8> = Vec::new();
        let mut ret_total: i32 = 0;
        let mut first = true;
        for command in &self.commands {
            match command.execute(osutils) {
                Ok((out, err, ret_val)) => {
                    if !first {
                        out_total.extend_from_slice(Self::SEP);
                        err_total.extend_from_slice(Self::SEP);
                    }
                    first = false;
                    out_total.extend_from_slice(&out);
                    err_total.extend_from_slice(&err);
                    ret_total += ret_val;
                }
                Err(exc) => {
                    log::error!("An error occurred during part execution: {exc}");
                }
            }
        }
        (out_total, err_total, ret_total)
    }
}

impl UserDataCommand {
    /// Execute multiple EC2 sections (mirrors `EC2Config.from_data` result).
    pub fn ec2_execute(data: &[u8], osutils: &dyn OsUtils) -> ProcessOutput {
        let commands = split_sections(data);
        CommandExecutor { commands }.execute(osutils)
    }
}

/// Helper returning an error for empty command data.
pub fn empty_command_error() -> CloudbaseError {
    CloudbaseError::CloudbaseInit("empty command".to_string())
}
