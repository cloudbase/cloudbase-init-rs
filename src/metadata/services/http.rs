//! HTTP transport abstraction used by metadata services.
//!
//! Python services call `requests.request(..., verify=...)`; tests patch that
//! function.  The Rust port injects an [`HttpClient`], making metadata services
//! fully testable without a network.  [`ReqwestHttpClient`] is the production
//! implementation (blocking, rustls).

use std::collections::HashMap;
use std::sync::Mutex;

use crate::exception::CloudbaseError;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum HttpsVerify {
    #[default]
    Default,
    Insecure,
    CaBundle(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpErrorKind {
    Status,
    Connection,
    Timeout,
    Tls,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequestError {
    pub kind: HttpErrorKind,
    pub status: Option<u16>,
    pub message: String,
}

impl HttpRequestError {
    pub fn status(code: u16, message: impl Into<String>) -> Self {
        Self {
            kind: HttpErrorKind::Status,
            status: Some(code),
            message: message.into(),
        }
    }

    pub fn connection(message: impl Into<String>) -> Self {
        Self {
            kind: HttpErrorKind::Connection,
            status: None,
            message: message.into(),
        }
    }

    pub fn timeout(message: impl Into<String>) -> Self {
        Self {
            kind: HttpErrorKind::Timeout,
            status: None,
            message: message.into(),
        }
    }

    pub fn tls(message: impl Into<String>) -> Self {
        Self {
            kind: HttpErrorKind::Tls,
            status: None,
            message: message.into(),
        }
    }

    pub fn other(message: impl Into<String>) -> Self {
        Self {
            kind: HttpErrorKind::Other,
            status: None,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for HttpRequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.status {
            Some(code) => write!(f, "HTTP {}: {}", code, self.message),
            None => write!(f, "{:?}: {}", self.kind, self.message),
        }
    }
}

impl std::error::Error for HttpRequestError {}

/// Transport contract.  `verify` mirrors the `verify` argument passed to
/// `requests.request` by each metadata service.
pub trait HttpClient: Send + Sync {
    fn request(
        &self,
        method: &str,
        url: &str,
        data: Option<&[u8]>,
        headers: &[(String, String)],
        verify: &HttpsVerify,
    ) -> Result<Vec<u8>, HttpRequestError>;
}

/// Production HTTP client backed by reqwest's blocking API and rustls.
pub struct ReqwestHttpClient {
    timeout: std::time::Duration,
}

impl Default for ReqwestHttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ReqwestHttpClient {
    pub fn new() -> Self {
        Self {
            timeout: std::time::Duration::from_secs(30),
        }
    }

    fn build_client(&self, verify: &HttpsVerify) -> Result<reqwest::blocking::Client, HttpRequestError> {
        let mut builder = reqwest::blocking::Client::builder()
            .timeout(self.timeout)
            .redirect(reqwest::redirect::Policy::limited(10));
        match verify {
            HttpsVerify::Default => {}
            HttpsVerify::Insecure => {
                builder = builder.danger_accept_invalid_certs(true);
            }
            HttpsVerify::CaBundle(path) => {
                let metadata = std::fs::metadata(path)
                    .map_err(|e| HttpRequestError::tls(format!("CA bundle {path}: {e}")))?;
                if metadata.is_dir() {
                    let entries = std::fs::read_dir(path)
                        .map_err(|e| HttpRequestError::tls(format!("CA bundle dir {path}: {e}")))?;
                    for entry in entries.flatten() {
                        if let Ok(bytes) = std::fs::read(entry.path()) {
                            if let Ok(cert) = reqwest::Certificate::from_pem(&bytes) {
                                builder = builder.add_root_certificate(cert);
                            }
                        }
                    }
                } else {
                    let bytes = std::fs::read(path)
                        .map_err(|e| HttpRequestError::tls(format!("CA bundle {path}: {e}")))?;
                    if let Ok(cert) = reqwest::Certificate::from_pem(&bytes) {
                        builder = builder.add_root_certificate(cert);
                    } else {
                        // A bundle may contain multiple PEM certificates.
                        for chunk in bytes.split(|&b| b == 0) {
                            if let Ok(cert) = reqwest::Certificate::from_pem(chunk) {
                                builder = builder.add_root_certificate(cert);
                            }
                        }
                    }
                }
            }
        }
        builder
            .build()
            .map_err(|e| HttpRequestError::other(e.to_string()))
    }
}

impl HttpClient for ReqwestHttpClient {
    fn request(
        &self,
        method: &str,
        url: &str,
        data: Option<&[u8]>,
        headers: &[(String, String)],
        verify: &HttpsVerify,
    ) -> Result<Vec<u8>, HttpRequestError> {
        let client = self.build_client(verify)?;
        let method = reqwest::Method::from_bytes(method.as_bytes())
            .map_err(|e| HttpRequestError::other(e.to_string()))?;
        let mut builder = client.request(method, url);
        for (name, value) in headers {
            builder = builder.header(name, value);
        }
        if let Some(body) = data {
            builder = builder.body(body.to_vec());
        }
        let response = builder.send().map_err(|err| {
            if err.is_timeout() {
                HttpRequestError::timeout(err.to_string())
            } else if err.is_connect() {
                HttpRequestError::connection(err.to_string())
            } else {
                let text = err.to_string();
                if text.to_ascii_lowercase().contains("certificate")
                    || text.to_ascii_lowercase().contains("tls")
                    || text.to_ascii_lowercase().contains("ssl")
                {
                    HttpRequestError::tls(text)
                } else {
                    HttpRequestError::connection(text)
                }
            }
        })?;
        let status = response.status();
        let bytes = response
            .bytes()
            .map_err(|err| HttpRequestError::connection(err.to_string()))?;
        if !status.is_success() {
            return Err(HttpRequestError::status(
                status.as_u16(),
                format!("{} {}", status.as_u16(), status.canonical_reason().unwrap_or("")),
            ));
        }
        Ok(bytes.to_vec())
    }
}

/// Convert an [`HttpRequestError`] into a [`CloudbaseError`], optionally
/// mapping 404 to `NotExistingMetadata` like `_get_data` does.
pub fn map_http_error(err: HttpRequestError, map_404: bool) -> CloudbaseError {
    if map_404 && err.status == Some(404) {
        return CloudbaseError::NotExistingMetadata;
    }
    if err.kind == HttpErrorKind::Tls {
        return CloudbaseError::CertificateVerifyFailed(
            "HTTPS certificate validation failed.".to_string(),
        );
    }
    match err.status {
        Some(status) => CloudbaseError::HttpStatus {
            status,
            message: err.message,
        },
        None => CloudbaseError::Http(err.to_string()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedRequest {
    pub method: String,
    pub url: String,
    pub data: Option<Vec<u8>>,
    pub headers: Vec<(String, String)>,
    pub verify: HttpsVerify,
}

#[derive(Debug, Clone)]
pub enum MockReply {
    Ok(Vec<u8>),
    Error(HttpRequestError),
}

/// In-memory [`HttpClient`] for tests.  Routes are matched by exact URL, then
/// by a prefix when the route ends with `*`, then by a suffix when the route
/// starts with `*`.
#[derive(Default)]
pub struct MockHttpClient {
    routes: Mutex<Vec<(String, MockReply)>>,
    pub requests: Mutex<Vec<RecordedRequest>>,
}

impl MockHttpClient {
    pub fn new() -> Self {
        Self::default()
    }

    fn insert_route(&self, route: &str, reply: MockReply) {
        let mut routes = self.routes.lock().unwrap();
        if let Some(existing) = routes.iter_mut().find(|(pattern, _)| pattern == route) {
            existing.1 = reply;
        } else {
            routes.push((route.to_string(), reply));
        }
    }

    pub fn on_bytes(&self, route: &str, body: impl Into<Vec<u8>>) -> &Self {
        self.insert_route(route, MockReply::Ok(body.into()));
        self
    }

    pub fn on_text(&self, route: &str, body: &str) -> &Self {
        self.on_bytes(route, body.as_bytes().to_vec())
    }

    pub fn on_error(&self, route: &str, err: HttpRequestError) -> &Self {
        self.insert_route(route, MockReply::Error(err));
        self
    }

    pub fn on_status(&self, route: &str, code: u16) -> &Self {
        self.on_error(route, HttpRequestError::status(code, format!("status {code}")))
    }

    fn find(&self, url: &str) -> Option<MockReply> {
        let routes = self.routes.lock().unwrap();
        for (pattern, reply) in routes.iter() {
            if pattern == url {
                return Some(reply.clone());
            }
        }
        for (pattern, reply) in routes.iter() {
            if let Some(prefix) = pattern.strip_suffix('*') {
                if url.starts_with(prefix) {
                    return Some(reply.clone());
                }
            }
            if let Some(suffix) = pattern.strip_prefix('*') {
                if url.ends_with(suffix) {
                    return Some(reply.clone());
                }
            }
        }
        None
    }

    pub fn last_request(&self) -> Option<RecordedRequest> {
        self.requests.lock().unwrap().last().cloned()
    }
}

impl HttpClient for MockHttpClient {
    fn request(
        &self,
        method: &str,
        url: &str,
        data: Option<&[u8]>,
        headers: &[(String, String)],
        verify: &HttpsVerify,
    ) -> Result<Vec<u8>, HttpRequestError> {
        self.requests.lock().unwrap().push(RecordedRequest {
            method: method.to_string(),
            url: url.to_string(),
            data: data.map(|d| d.to_vec()),
            headers: headers.to_vec(),
            verify: verify.clone(),
        });
        match self.find(url) {
            Some(MockReply::Ok(body)) => Ok(body),
            Some(MockReply::Error(err)) => Err(err),
            None => Err(HttpRequestError::status(404, "Not Found")),
        }
    }
}

/// Resolve a possibly relative URL against the metadata base URL.
pub fn build_full_url(
    base_url: Option<&str>,
    url: &str,
) -> Result<String, HttpRequestError> {
    if url.starts_with("http://") || url.starts_with("https://") {
        return Ok(url.to_string());
    }
    let base = base_url
        .filter(|b| !b.is_empty())
        .ok_or_else(|| HttpRequestError::other("metadata base url not set"))?;
    match url::Url::parse(base).and_then(|b| b.join(url)) {
        Ok(joined) => Ok(joined.to_string()),
        Err(_) => {
            // Mirror requests.compat.urljoin for scheme-less base strings
            // (e.g. MAAS URL configured as a bare host).
            if url.starts_with('/') {
                Ok(format!("{}{}", base.trim_end_matches('/'), url))
            } else {
                Ok(format!("{}/{}", base.trim_end_matches('/'), url))
            }
        }
    }
}

/// Execute a request on behalf of a metadata service: resolve the URL against
/// the service base URL, derive the HTTP method, and dispatch through the
/// injected [`HttpClient`].
pub fn execute_http(
    core: &crate::metadata::services::base::ServiceCore,
    base_url: Option<&str>,
    verify: &HttpsVerify,
    url: &str,
    data: Option<&[u8]>,
    headers: &[(String, String)],
    method: Option<&str>,
) -> Result<Vec<u8>, HttpRequestError> {
    let full_url = build_full_url(base_url, url)?;
    let method_upper = method
        .map(|m| m.to_uppercase())
        .unwrap_or_else(|| if data.is_some() { "POST".into() } else { "GET".into() });
    log::debug!("Executing http request {method_upper} at {full_url}");
    core.http.request(&method_upper, &full_url, data, headers, verify)
}

/// Collect headers into the `Vec<(String, String)>` form used by the trait.
pub fn header_pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Case-insensitive header lookup helper for tests and services.
pub fn find_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Merge headers: later values override earlier ones with the same name.
pub fn merge_headers(
    base: &[(String, String)],
    extra: &[(String, String)],
) -> Vec<(String, String)> {
    let mut result: Vec<(String, String)> = Vec::new();
    for (k, v) in base.iter().chain(extra.iter()) {
        if let Some(existing) = result
            .iter_mut()
            .find(|(ek, _)| ek.eq_ignore_ascii_case(k))
        {
            existing.1 = v.clone();
        } else {
            result.push((k.clone(), v.clone()));
        }
    }
    result
}

/// Build a HashMap from header pairs (used by tests).
pub fn headers_map(headers: &[(String, String)]) -> HashMap<String, String> {
    headers.iter().cloned().collect()
}
