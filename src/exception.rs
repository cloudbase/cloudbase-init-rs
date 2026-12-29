//! Error types mirroring `cloudbaseinit.exception`.
//!
//! The Python implementation uses a family of exception classes.  In Rust we
//! keep the same distinctions as variants of a single [`CloudbaseError`] enum so
//! that callers can match on the failure kind without losing context.

use thiserror::Error;

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, CloudbaseError>;

/// Base error for all cloudbase-init failures.
#[derive(Debug, Error)]
pub enum CloudbaseError {
    /// Mirrors `NotExistingMetadataException` from
    /// `cloudbaseinit.metadata.services.base`.
    #[error("metadata not found")]
    NotExistingMetadata,

    /// Mirrors `cloudbaseinit.exception.ItemNotFoundException`.
    #[error("item not found: {0}")]
    ItemNotFound(String),

    /// Mirrors `cloudbaseinit.exception.InvalidStateException`.
    #[error("invalid state: {0}")]
    InvalidState(String),

    /// Mirrors `cloudbaseinit.exception.ServiceException`.
    #[error("service error: {0}")]
    Service(String),

    /// Mirrors `cloudbaseinit.exception.MetadataNotFoundException`.
    #[error("metadata service not found: {0}")]
    MetadataNotFound(String),

    /// Mirrors `cloudbaseinit.exception.MetadataEndpointException`.
    #[error("metadata endpoint error: {0}")]
    MetadataEndpoint(String),

    /// Mirrors `cloudbaseinit.exception.CertificateVerifyFailed`.
    #[error("HTTPS certificate validation failed: {0}")]
    CertificateVerifyFailed(String),

    /// Mirrors `cloudbaseinit.exception.CloudbaseInitException`.
    #[error("{0}")]
    CloudbaseInit(String),

    /// Raised by `utils.serialization.parse_json_yaml`.
    #[error("Invalid yaml data provided.")]
    YamlParserConfig(String),

    /// Raised by `utils.crypt`.
    #[error("crypt error: {0}")]
    Crypt(String),

    /// Raised when an OS feature is not supported on the current platform.
    #[error("not supported on this platform: {0}")]
    UnsupportedPlatform(String),

    /// Raised when an operation is not implemented (mirrors NotImplementedError).
    #[error("not implemented: {0}")]
    NotImplemented(String),

    /// Raised for unsupported configuration input.
    #[error("configuration error: {0}")]
    Config(String),

    /// Raised for cloud-config parsing problems.
    #[error("cloud-config error: {0}")]
    CloudConfig(String),

    /// Raised for invalid user data.
    #[error("invalid userdata: {0}")]
    InvalidUserData(String),

    /// Raised by utils.hostname / osutils calls.
    #[error("OS error: {0}")]
    Os(String),

    /// HTTP transport failures.
    #[error("HTTP error: {0}")]
    Http(String),

    /// HTTP status failures (mirrors `requests.HTTPError` with a response).
    #[error("HTTP status {status}: {message}")]
    HttpStatus { status: u16, message: String },

    /// XML parsing failures.
    #[error("XML error: {0}")]
    Xml(String),

    /// JSON serialization/deserialization failures.
    #[error("JSON error: {0}")]
    Json(String),

    /// Filesystem failures.
    #[error("IO error: {0}")]
    Io(String),
}

impl CloudbaseError {
    pub fn cloudbase_init<S: Into<String>>(msg: S) -> Self {
        Self::CloudbaseInit(msg.into())
    }

    pub fn item_not_found<S: Into<String>>(msg: S) -> Self {
        Self::ItemNotFound(msg.into())
    }

    pub fn metadata_not_found<S: Into<String>>(msg: S) -> Self {
        Self::MetadataNotFound(msg.into())
    }

    pub fn is_not_existing_metadata(&self) -> bool {
        matches!(self, Self::NotExistingMetadata)
    }
}

impl From<std::io::Error> for CloudbaseError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

impl From<serde_json::Error> for CloudbaseError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value.to_string())
    }
}

impl From<serde_yaml::Error> for CloudbaseError {
    fn from(value: serde_yaml::Error) -> Self {
        Self::YamlParserConfig(value.to_string())
    }
}

impl From<base64::DecodeError> for CloudbaseError {
    fn from(value: base64::DecodeError) -> Self {
        Self::CloudbaseInit(format!("invalid base64 data: {value}"))
    }
}

impl From<reqwest::Error> for CloudbaseError {
    fn from(value: reqwest::Error) -> Self {
        if value.is_timeout() || value.is_connect() {
            Self::Http(value.to_string())
        } else if value.is_builder() {
            Self::CloudbaseInit(value.to_string())
        } else {
            Self::Http(value.to_string())
        }
    }
}
