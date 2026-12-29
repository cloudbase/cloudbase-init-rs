//! Mirrors `cloudbaseinit.shell` (console entry point).

use std::io::Write;
use std::sync::Arc;

use crate::conf::{CliAction, Config};
use crate::exception::Result;
use crate::init::InitManager;
use crate::metadata::services::http::ReqwestHttpClient;
use crate::osutils::factory as osutils_factory;
use crate::utils::log as logging;
use crate::version;

pub const HELP_TEXT: &str = "\
usage: cloudbase-init [--config-file <path>] [--config-dir <dir>]
                      [--<option> <value> | --<group>.<option> <value>]
                      [--no<boolean-option>]
                      [--generate-config [path]] [--version] [--help]

Portable multi-cloud initialization service.

Options are read from oslo.config-compatible INI files (sections [DEFAULT]
and provider groups) and may be overridden on the command line.
";

/// Execute the CLI with the given arguments (excluding argv[0]).
/// Returns the process exit code.
pub fn run_with_args(args: &[String], program_name: &str) -> i32 {
    let config = Config::new();
    let action = match config.parse_cli(args) {
        Ok(action) => action,
        Err(err) => {
            eprintln!("cloudbase-init: {err}");
            return 2;
        }
    };

    match action {
        CliAction::Help => {
            print!("{HELP_TEXT}");
            0
        }
        CliAction::Version => {
            println!("cloudbase-init {}", version::get_version());
            0
        }
        CliAction::GenerateConfig(path) => {
            let sample = config.generate_sample_config();
            match path {
                Some(path) => {
                    let path = std::path::PathBuf::from(path);
                    if let Some(parent) = path.parent() {
                        if !parent.as_os_str().is_empty() {
                            if let Err(err) = std::fs::create_dir_all(parent) {
                                eprintln!("cloudbase-init: {err}");
                                return 1;
                            }
                        }
                    }
                    if let Err(err) = std::fs::write(&path, sample) {
                        eprintln!("cloudbase-init: failed to write {}: {err}", path.display());
                        return 1;
                    }
                    println!("Configuration sample written to {}", path.display());
                }
                None => {
                    print!("{sample}");
                }
            }
            0
        }
        CliAction::Run => {
            logging::setup(&config);
            let _ = program_name;
            let config = Arc::new(config);
            let osutils = osutils_factory::get_os_utils();
            let http = Arc::new(ReqwestHttpClient::new());
            let manager = InitManager::new(config, osutils, http);
            match manager.configure_host() {
                Ok(()) => 0,
                Err(err) => {
                    log::error!("{err}");
                    eprintln!("cloudbase-init: {err}");
                    1
                }
            }
        }
    }
}

/// Entry point used by `src/main.rs`.
pub fn main() -> i32 {
    let mut args: Vec<String> = std::env::args().collect();
    let program_name = if args.is_empty() {
        "cloudbase-init".to_string()
    } else {
        args.remove(0)
    };
    run_with_args(&args, &program_name)
}

/// Convenience function for tests and embedders.
pub fn run_config(config: Arc<Config>, osutils: Arc<dyn crate::osutils::base::OsUtils>) -> Result<()>
{
    logging::setup(&config);
    let http = Arc::new(ReqwestHttpClient::new());
    let manager = InitManager::new(config, osutils, http);
    manager.configure_host()
}

/// Flush helper retained for API parity with print-based CLI paths.
pub fn flush_stdout() {
    let _ = std::io::stdout().flush();
}
