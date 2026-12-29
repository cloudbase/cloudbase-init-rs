//! Constants mirrored from `cloudbaseinit.constant`.

/// Config Drive types and possible locations.  The order is significant.
pub const CD_TYPES: &[&str] = &[
    "iso",  // "Raw" format containing ISO bytes.
    "vfat", // Visible device (with partition table).
];

pub const CD_LOCATIONS: &[&str] = &[
    // Look into optical devices. Only an ISO format could be used here
    // (vfat ignored).
    "cdrom",
    // Search through physical disks for raw ISO content or vfat filesystems
    // containing configuration drive's content.
    "hdd",
    // Search through partitions for raw ISO content or through volumes
    // containing configuration drive's content.
    "partition",
];

pub const POLICY_IGNORE_ALL_FAILURES: &str = "ignoreallfailures";

pub const SAN_POLICY_ONLINE_STR: &str = "OnlineAll";
pub const SAN_POLICY_OFFLINE_STR: &str = "OfflineAll";
pub const SAN_POLICY_OFFLINE_SHARED_STR: &str = "OfflineShared";

pub const CLEAR_TEXT_INJECTED_ONLY: &str = "clear_text_injected_only";
pub const ALWAYS_CHANGE: &str = "always";
pub const NEVER_CHANGE: &str = "no";
pub const LOGON_PASSWORD_CHANGE_OPTIONS: &[&str] =
    &[CLEAR_TEXT_INJECTED_ONLY, NEVER_CHANGE, ALWAYS_CHANGE];

pub const VOL_ACT_KMS: &str = "KMS";
pub const VOL_ACT_AVMA: &str = "AVMA";

pub const CERT_LOCATION_LOCAL_MACHINE: &str = "LocalMachine";
pub const CERT_LOCATION_CURRENT_USER: &str = "CurrentUser";

pub const SCRIPT_HEADER_CMD: &str = "rem cmd";
