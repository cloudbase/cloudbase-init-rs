//! Per-service configuration groups mirrored from the individual
//! `cloudbaseinit.conf.*` modules.

use crate::conf::options::{bool_opt, int_opt, list_opt, str_opt, OptDef};
use crate::constant;

pub mod azure {
    use super::*;
    pub const GROUP: &str = "azure";
    pub fn options() -> Vec<OptDef> {
        vec![str_opt(
            "transport_cert_store_name",
            GROUP,
            Some("Windows Azure Environment"),
            "Certificate store name for metadata certificates",
        )]
    }
}

pub mod cloudconfig {
    use super::*;
    pub const GROUP: &str = "config_drive";
    pub fn options() -> Vec<OptDef> {
        vec![
            bool_opt(
                "raw_hdd",
                GROUP,
                true,
                "Look for an ISO config drive in raw HDDs",
            )
            .with_deprecated(Some("config_drive_raw_hhd"), Some("DEFAULT"), true),
            bool_opt(
                "cdrom",
                GROUP,
                true,
                "Look for a config drive in the attached cdrom drives",
            )
            .with_deprecated(Some("config_drive_cdrom"), Some("DEFAULT"), true),
            bool_opt(
                "vfat",
                GROUP,
                true,
                "Look for a config drive in VFAT filesystems",
            )
            .with_deprecated(Some("config_drive_vfat"), Some("DEFAULT"), true),
            list_opt(
                "types",
                GROUP,
                Some(constant::CD_TYPES),
                "Supported formats of a configuration drive",
            )
            .with_deprecated(Some("config_drive_types"), Some("DEFAULT"), false),
            list_opt(
                "locations",
                GROUP,
                Some(constant::CD_LOCATIONS),
                "Supported configuration drive locations",
            )
            .with_deprecated(Some("config_drive_locations"), Some("DEFAULT"), false),
        ]
    }
}

pub mod cloudstack {
    use super::*;
    pub const GROUP: &str = "cloudstack";
    pub fn options() -> Vec<OptDef> {
        vec![
            str_opt(
                "metadata_base_url",
                GROUP,
                Some("http://10.1.1.1/"),
                "The base URL where the service looks for metadata",
            )
            .with_deprecated(Some("cloudstack_metadata_ip"), Some("DEFAULT"), false),
            int_opt(
                "password_server_port",
                GROUP,
                8080,
                "The port number used by the Password Server.",
            ),
            bool_opt(
                "https_allow_insecure",
                GROUP,
                false,
                "Whether to disable the validation of HTTPS certificates.",
            ),
            str_opt(
                "https_ca_bundle",
                GROUP,
                None,
                "The path to a CA_BUNDLE file or directory with certificates of trusted CAs.",
            ),
            bool_opt(
                "add_metadata_private_ip_route",
                GROUP,
                false,
                "Add a route for the metadata ip address to the gateway",
            ),
        ]
    }
}

pub mod ec2 {
    use super::*;
    pub const GROUP: &str = "ec2";
    pub fn options() -> Vec<OptDef> {
        vec![
            str_opt(
                "metadata_base_url",
                GROUP,
                Some("http://169.254.169.254/"),
                "The base URL where the service looks for metadata",
            )
            .with_deprecated(Some("ec2_metadata_base_url"), Some("DEFAULT"), false),
            bool_opt(
                "add_metadata_private_ip_route",
                GROUP,
                true,
                "Add a route for the metadata ip address to the gateway",
            )
            .with_deprecated(
                Some("ec2_add_metadata_private_ip_route"),
                Some("DEFAULT"),
                false,
            ),
            bool_opt(
                "https_allow_insecure",
                GROUP,
                false,
                "Whether to disable the validation of HTTPS certificates.",
            ),
            str_opt(
                "https_ca_bundle",
                GROUP,
                None,
                "The path to a CA_BUNDLE file or directory with certificates of trusted CAs.",
            ),
        ]
    }
}

pub mod gce {
    use super::*;
    pub const GROUP: &str = "gce";
    pub fn options() -> Vec<OptDef> {
        vec![
            str_opt(
                "metadata_base_url",
                GROUP,
                Some("http://metadata.google.internal/computeMetadata/v1/"),
                "The base URL where the service looks for metadata",
            ),
            bool_opt(
                "https_allow_insecure",
                GROUP,
                false,
                "Whether to disable the validation of HTTPS certificates.",
            ),
            str_opt(
                "https_ca_bundle",
                GROUP,
                None,
                "The path to a CA_BUNDLE file or directory with certificates of trusted CAs.",
            ),
        ]
    }
}

pub mod maas {
    use super::*;
    pub const GROUP: &str = "maas";
    pub fn options() -> Vec<OptDef> {
        vec![
            str_opt(
                "metadata_base_url",
                GROUP,
                None,
                "The base URL for MaaS metadata",
            )
            .with_deprecated(Some("maas_metadata_url"), Some("DEFAULT"), false),
            str_opt(
                "oauth_consumer_key",
                GROUP,
                Some(""),
                "The MaaS OAuth consumer key",
            )
            .with_deprecated(Some("maas_oauth_consumer_key"), Some("DEFAULT"), false),
            str_opt(
                "oauth_consumer_secret",
                GROUP,
                Some(""),
                "The MaaS OAuth consumer secret",
            )
            .with_deprecated(
                Some("maas_oauth_consumer_secret"),
                Some("DEFAULT"),
                false,
            ),
            str_opt("oauth_token_key", GROUP, Some(""), "The MaaS OAuth token key")
                .with_deprecated(Some("maas_oauth_token_key"), Some("DEFAULT"), false),
            str_opt(
                "oauth_token_secret",
                GROUP,
                Some(""),
                "The MaaS OAuth token secret",
            )
            .with_deprecated(
                Some("maas_oauth_token_secret"),
                Some("DEFAULT"),
                false,
            ),
            bool_opt(
                "https_allow_insecure",
                GROUP,
                false,
                "Whether to disable the validation of HTTPS certificates.",
            ),
            str_opt(
                "https_ca_bundle",
                GROUP,
                None,
                "The path to a CA_BUNDLE file or directory with certificates of trusted CAs.",
            ),
        ]
    }
}

pub mod nocloud {
    use super::*;
    pub const GROUP: &str = "nocloud";
    pub fn options() -> Vec<OptDef> {
        vec![
            str_opt(
                "metadata_file",
                GROUP,
                Some("meta-data"),
                "The file name where the service looks formetadata",
            ),
            str_opt(
                "userdata_file",
                GROUP,
                Some("user-data"),
                "The file name where the service looks foruserdata",
            ),
            str_opt(
                "network_file",
                GROUP,
                Some("network-config"),
                "The file name where the service looks fornetwork configuration",
            ),
        ]
    }
}

pub mod openstack {
    use super::*;
    pub const GROUP: &str = "openstack";
    pub fn options() -> Vec<OptDef> {
        vec![
            str_opt(
                "metadata_base_url",
                GROUP,
                Some("http://169.254.169.254/"),
                "The base URL where the service looks for metadata",
            )
            .with_deprecated(None, Some("DEFAULT"), false),
            bool_opt(
                "add_metadata_private_ip_route",
                GROUP,
                true,
                "Add a route for the metadata ip address to the gateway",
            )
            .with_deprecated(None, Some("DEFAULT"), false),
            bool_opt(
                "https_allow_insecure",
                GROUP,
                false,
                "Whether to disable the validation of HTTPS certificates.",
            ),
            str_opt(
                "https_ca_bundle",
                GROUP,
                None,
                "The path to a CA_BUNDLE file or directory with certificates of trusted CAs.",
            ),
        ]
    }
}

pub mod oraclecloud {
    use super::*;
    pub const GROUP: &str = "oraclecloud";
    pub fn options() -> Vec<OptDef> {
        vec![
            str_opt(
                "metadata_base_url",
                GROUP,
                Some("http://169.254.169.254/"),
                "The base URL where the service looks for metadata",
            )
            .with_deprecated(None, Some("DEFAULT"), false),
            bool_opt(
                "add_metadata_private_ip_route",
                GROUP,
                true,
                "Add a route for the metadata ip address to the gateway",
            )
            .with_deprecated(None, Some("DEFAULT"), false),
            bool_opt(
                "https_allow_insecure",
                GROUP,
                false,
                "Whether to disable the validation of HTTPS certificates.",
            ),
            str_opt(
                "https_ca_bundle",
                GROUP,
                None,
                "The path to a CA_BUNDLE file or directory with certificates of trusted CAs.",
            ),
        ]
    }
}

pub mod ovf {
    use super::*;
    pub const GROUP: &str = "ovf";
    pub fn options() -> Vec<OptDef> {
        vec![
            str_opt("config_file_name", GROUP, Some("ovf-env.xml"), "Configuration file name"),
            str_opt(
                "drive_label",
                GROUP,
                Some("OVF ENV"),
                "Look for configuration file in drives with this label",
            ),
            str_opt("ns", GROUP, Some("oe"), "Namespace prefix for ovf environment"),
        ]
    }
}

pub mod packet {
    use super::*;
    pub const GROUP: &str = "packet";
    pub fn options() -> Vec<OptDef> {
        vec![
            str_opt(
                "metadata_base_url",
                GROUP,
                Some("https://metadata.packet.net/"),
                "The URL where the service looks for metadata",
            ),
            bool_opt(
                "https_allow_insecure",
                GROUP,
                false,
                "Whether to disable the validation of HTTPS certificates.",
            ),
            str_opt(
                "https_ca_bundle",
                GROUP,
                None,
                "The path to a CA_BUNDLE file or directory with certificates of trusted CAs.",
            ),
        ]
    }
}

pub mod vmwareguestinfo {
    use super::*;
    pub const GROUP: &str = "vmwareguestinfo";
    pub fn options() -> Vec<OptDef> {
        vec![str_opt(
            "vmware_rpctool_path",
            GROUP,
            Some("%ProgramFiles%/VMware/VMware Tools/rpctool.exe"),
            "The local path where VMware rpctool is found",
        )]
    }
}
