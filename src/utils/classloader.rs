//! Mirrors `cloudbaseinit.utils.classloader`.
//!
//! Python uses dynamic imports (`__import__`) so configuration files can name
//! arbitrary classes.  The Rust port has no runtime reflection; the metadata
//! and plugin factories maintain explicit registries keyed by the same class
//! path strings.  This module keeps the module loading helpers for API
//! compatibility.

use crate::exception::{CloudbaseError, Result};

/// Placeholder error returned when trying to import a Python module by path.
///
/// The Rust port intentionally does not embed a Python interpreter.  Callers
/// that need user-supplied Python modules (e.g. cloud-init part handlers)
/// should rely on the Rust plugin registry instead.
pub fn load_module_from_path(_module_name: &str, path: &str) -> Result<()> {
    Err(CloudbaseError::UnsupportedPlatform(format!(
        "loading Python modules is not supported in the Rust port: {path}"
    )))
}

/// Mirrors `ClassLoader.load_module`; Python modules are not loadable.
pub fn load_module(path: &str) -> Result<()> {
    load_module_from_path("", path)
}
