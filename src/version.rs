//! Project version helpers mirroring `cloudbaseinit.version`.

use std::sync::OnceLock;

/// Full project version.  The Python implementation uses pbr, which derives
/// the version from git metadata or the packaged version.  The Rust port uses
/// the version declared in `Cargo.toml` (matching setup.cfg: 1.1.10).
pub fn get_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Short canonical version string.  Pbr strips any pre-release suffix; our
/// Cargo version is already canonical, so this is the same value.
pub fn get_canonical_version() -> &'static str {
    get_version()
}

const UPDATE_CHECK_URL: &str = "https://www.cloudbase.it/checkupdates.php?p={0}&v={1}";
const PRODUCT_NAME: &str = "Cloudbase-Init";

/// Cached result of a version check so tests can avoid network calls.
static LAST_CHECK: OnceLock<Option<String>> = OnceLock::new();

/// Fetch the latest version from the update service, returning `None` on any
/// error.  This is the synchronous equivalent of `_read_url`/the thread body
/// from the Python module.
pub fn fetch_latest_version() -> Option<String> {
    let url = UPDATE_CHECK_URL
        .replace("{0}", PRODUCT_NAME)
        .replace("{1}", get_version());
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .ok()?;
    let response = client
        .get(&url)
        .header("User-Agent", PRODUCT_NAME)
        .send()
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body = response.bytes().ok()?;
    let content: serde_json::Value = serde_json::from_slice(&body).ok()?;
    content
        .get("new_version")
        .and_then(|v| v.as_str())
        .map(ToString::to_string)
}

/// Check for a newer version and invoke `callback` with the version string.
///
/// The Python implementation performs this in a daemon thread so that the
/// boot process is never blocked.  We spawn an OS thread and use a bounded
/// timeout inside the HTTP client.
pub fn check_latest_version<F>(callback: F)
where
    F: FnOnce(&str) + Send + 'static,
{
    std::thread::spawn(move || {
        if let Some(version) = fetch_latest_version() {
            let _ = LAST_CHECK.set(Some(version.clone()));
            callback(&version);
        }
    });
}

/// Test helper allowing deterministic versions without touching the network.
pub fn set_check_result_for_tests(version: Option<String>) {
    let _ = LAST_CHECK.set(version);
}
