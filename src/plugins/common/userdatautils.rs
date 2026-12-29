//! Mirrors `cloudbaseinit.plugins.common.userdatautils`.

use std::path::Path;
use std::sync::OnceLock;

use regex::bytes::Regex;

use crate::plugins::common::base::PluginContext;
use crate::plugins::common::execcmd::{ScriptKind, UserDataCommand};

#[derive(Debug, Clone, Copy)]
pub struct ScriptDef {
    pub extension: Option<&'static str>,
    pub kind: ScriptKind,
    pub script_type: Option<&'static str>,
}

/// The ordered script definitions from `_SCRIPTS`.
pub fn scripts() -> &'static [ScriptDef] {
    static SCRIPTS: &[ScriptDef] = &[
        ScriptDef {
            extension: Some("cmd"),
            kind: ScriptKind::Shell,
            script_type: Some(r"^rem\s+cmd\s"),
        },
        ScriptDef {
            extension: Some("py"),
            kind: ScriptKind::Python,
            script_type: Some(r"^#!\s*/usr/bin/env\s+python\s"),
        },
        ScriptDef {
            extension: Some("exe"),
            kind: ScriptKind::Shell,
            script_type: None,
        },
        ScriptDef {
            extension: Some("sh"),
            kind: ScriptKind::Bash,
            script_type: Some(r"^#!"),
        },
        ScriptDef {
            extension: Some("ps1"),
            kind: ScriptKind::PowershellSysnative,
            script_type: Some(r"^#(ps1|ps1_sysnative)\s"),
        },
        ScriptDef {
            extension: None,
            kind: ScriptKind::Powershell,
            script_type: Some(r"^#ps1_x86\s"),
        },
        ScriptDef {
            extension: None,
            kind: ScriptKind::Shell, // EC2Config handled separately below
            script_type: Some(r"</?(script|powershell)>"),
        },
    ];
    SCRIPTS
}

fn compiled_pattern(index: usize) -> Option<&'static Regex> {
    static PATTERNS: OnceLock<Vec<Option<Regex>>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        scripts()
            .iter()
            .map(|s| s.script_type.and_then(|p| Regex::new(p).ok()))
            .collect()
    });
    patterns.get(index).and_then(|p| p.as_ref())
}

const EC2_SCRIPT_INDEX: usize = 6;

/// Returns a specific command executor if the data type is found.
pub fn get_command(data: &[u8], is_path: bool) -> Option<UserDataCommand> {
    if is_path {
        // Extract extension like os.path.splitext(data)[1][1:].lower()
        let path = std::str::from_utf8(data).ok()?;
        let extension = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();
        for script in scripts() {
            if let Some(ext) = script.extension {
                if extension == ext {
                    // EC2Config has no extension; Shell covers .cmd/.exe.
                    return Some(UserDataCommand::from_path(script.kind, Path::new(path)));
                }
            }
        }
        let user_data = std::fs::read(path).ok()?;
        return get_command(&user_data, false);
    }

    for (index, script) in scripts().iter().enumerate() {
        let Some(_) = script.script_type else {
            continue;
        };
        let Some(pattern) = compiled_pattern(index) else {
            continue;
        };
        if pattern.is_match(data) {
            if index == EC2_SCRIPT_INDEX {
                return Some(UserDataCommand::ec2_config_from_data(data));
            }
            return UserDataCommand::from_data(script.kind, data).ok();
        }
    }
    None
}

pub fn get_command_from_data(data: &[u8]) -> Option<UserDataCommand> {
    get_command(data, false)
}

pub fn get_command_from_path(path: &Path) -> Option<UserDataCommand> {
    let bytes = path.to_string_lossy().as_bytes().to_vec();
    get_command(&bytes, true)
}

/// Execute user data as a script, returning its exit code.
pub fn execute_user_data_script(ctx: &PluginContext<'_>, user_data: &[u8]) -> i32 {
    let mut ret_val = 0;
    let Some(command) = get_command(user_data, false) else {
        log::warn!("Unsupported user_data format");
        return ret_val;
    };

    match command.execute(ctx.osutils) {
        Ok((out, err, code)) => {
            ret_val = code;
            log::debug!("User_data stdout:\n{}", String::from_utf8_lossy(&out));
            log::debug!("User_data stderr:\n{}", String::from_utf8_lossy(&err));
        }
        Err(exc) => {
            log::warn!("An error occurred during user_data execution: '{exc}'");
        }
    }
    log::info!("User_data script ended with return code: {ret_val}");
    ret_val
}
