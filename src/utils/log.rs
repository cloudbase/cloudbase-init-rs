//! Mirrors `cloudbaseinit.utils.log`.
//!
//! The Python implementation configures oslo.log handlers and an optional
//! serial port handler.  The Rust port configures `env_logger` from the
//! `debug`/`verbose`/`log_file` options and treats serial logging as a
//! best-effort feature (no-op when the port cannot be opened).

use std::io::Write;
use std::sync::Mutex;

use crate::conf::Config;

static LOGGER_STATE: Mutex<()> = Mutex::new(());

/// Initialize logging for the given product.  Safe to call multiple times in
/// tests; subsequent calls are ignored by the global logger.
pub fn setup(config: &Config) {
    let _guard = LOGGER_STATE.lock();
    let debug = config.get_bool("DEFAULT", "debug") || config.get_bool("DEFAULT", "verbose");
    let level = if debug { log::LevelFilter::Debug } else { log::LevelFilter::Info };

    let mut builder = env_logger::Builder::new();
    builder.filter_level(level);
    builder.format_timestamp_secs();
    builder.format(|buf, record| {
        writeln!(
            buf,
            "{} {} {} {}",
            buf.timestamp(),
            record.level(),
            record.target(),
            record.args()
        )
    });

    if let Some(log_file) = config.get_str("DEFAULT", "log_file") {
        let path = if let Some(dir) = config.get_str("DEFAULT", "log_dir") {
            std::path::Path::new(&dir).join(&log_file).to_string_lossy().to_string()
        } else {
            log_file
        };
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            Ok(file) => {
                builder.target(env_logger::Target::Pipe(Box::new(file)));
            }
            Err(err) => {
                eprintln!("Could not open log file {path}: {err}");
            }
        }
    }

    if let Some(settings) = config.get_str("DEFAULT", "logging_serial_port_settings") {
        log::warn!("Serial port logging is not supported by this build: {settings}");
    }

    let _ = builder.try_init();
}

/// Closes currently used logging handlers.  env_logger's global logger cannot
/// be torn down in-process, so this mirrors the Python API as a no-op.
pub fn release_logging_handlers(_product_name: &str) {}
