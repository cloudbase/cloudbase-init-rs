//! Global options mirrored from `cloudbaseinit.conf.default`.

use crate::conf::options::{
    bool_opt, float_opt, int_opt, list_opt, opt_bool_opt, str_opt, OptDef,
};
use crate::constant;

pub const GROUP: &str = "DEFAULT";

pub const DEFAULT_METADATA_SERVICES: &[&str] = &[
    "cloudbaseinit.metadata.services.httpservice.HttpService",
    "cloudbaseinit.metadata.services.configdrive.ConfigDriveService",
    "cloudbaseinit.metadata.services.ec2service.EC2Service",
    "cloudbaseinit.metadata.services.maasservice.MaaSHttpService",
    "cloudbaseinit.metadata.services.cloudstack.CloudStack",
    "cloudbaseinit.metadata.services.opennebulaservice.OpenNebulaService",
];

pub const DEFAULT_PLUGINS: &[&str] = &[
    "cloudbaseinit.plugins.common.mtu.MTUPlugin",
    "cloudbaseinit.plugins.windows.ntpclient.NTPClientPlugin",
    "cloudbaseinit.plugins.common.sethostname.SetHostNamePlugin",
    "cloudbaseinit.plugins.windows.createuser.CreateUserPlugin",
    "cloudbaseinit.plugins.common.networkconfig.NetworkConfigPlugin",
    "cloudbaseinit.plugins.windows.licensing.WindowsLicensingPlugin",
    "cloudbaseinit.plugins.common.sshpublickeys.SetUserSSHPublicKeysPlugin",
    "cloudbaseinit.plugins.windows.extendvolumes.ExtendVolumesPlugin",
    "cloudbaseinit.plugins.common.userdata.UserDataPlugin",
    "cloudbaseinit.plugins.common.setuserpassword.SetUserPasswordPlugin",
    "cloudbaseinit.plugins.windows.winrmlistener.ConfigWinRMListenerPlugin",
    "cloudbaseinit.plugins.windows.winrmcertificateauth.ConfigWinRMCertificateAuthPlugin",
    "cloudbaseinit.plugins.common.localscripts.LocalScriptsPlugin",
];

pub const DEFAULT_USER_DATA_PLUGINS: &[&str] = &[
    "cloudbaseinit.plugins.common.userdataplugins.parthandler.PartHandlerPlugin",
    "cloudbaseinit.plugins.common.userdataplugins.cloudconfig.CloudConfigPlugin",
    "cloudbaseinit.plugins.common.userdataplugins.cloudboothook.CloudBootHookPlugin",
    "cloudbaseinit.plugins.common.userdataplugins.shellscript.ShellScriptPlugin",
    "cloudbaseinit.plugins.common.userdataplugins.multipartmixed.MultipartMixedPlugin",
    "cloudbaseinit.plugins.common.userdataplugins.heat.HeatPlugin",
];

const DEFAULT_LOG_LEVELS: &[&str] = &[
    "amqp=WARN",
    "boto=WARN",
    "sqlalchemy=WARN",
    "suds=INFO",
    "oslo.messaging=INFO",
    "oslo_messaging=INFO",
    "iso8601=WARN",
    "requests.packages.urllib3.connectionpool=WARN",
    "urllib3.connectionpool=WARN",
    "websocket=WARN",
    "requests.packages.urllib3.util.retry=WARN",
    "urllib3.util.retry=WARN",
    "keystonemiddleware=WARN",
    "routes.middleware=WARN",
    "stevedore=WARN",
    "taskflow=WARN",
    "keystoneauth=WARN",
    "oslo.cache=INFO",
    "oslo_policy=INFO",
    "dogpile.core.dogpile=INFO",
];

fn oslo_log_options() -> Vec<OptDef> {
    // Options registered by `oslo_log.log.register_options(CONF)` in the
    // pinned oslo.log version (8.3.2).  Both hyphenated and underscored
    // spellings are accepted by the config parser (`Registry::resolve`).
    vec![
        bool_opt("debug", GROUP, false, "If set to true, the logging level will be set to DEBUG instead of the default INFO level."),
        bool_opt("verbose", GROUP, false, "If set to true, the logging level will be set to VERBOSE instead of the default INFO level."),
        str_opt(
            "log_config_append",
            GROUP,
            None,
            "The name of a logging configuration file. This file is appended to any existing logging configuration files. For details about logging configuration files, see the Python logging module documentation. Note that when logging configuration files are used then all logging configuration is set in the configuration file and other logging configuration options are ignored (for example, log-date-format).",
        )
        .with_deprecated(Some("log_config"), Some(GROUP), false),
        str_opt(
            "log_date_format",
            GROUP,
            Some("%Y-%m-%d %H:%M:%S"),
            "Defines the format string for %(asctime)s in log records. Default: %(default)s . This option is ignored if log_config_append is set.",
        ),
        str_opt(
            "log_file",
            GROUP,
            None,
            "(Optional) Name of log file to send logging output to. If no default is set, logging will go to stderr as defined by use_stderr. This option is ignored if log_config_append is set.",
        )
        .with_deprecated(Some("logfile"), Some(GROUP), false),
        str_opt(
            "log_dir",
            GROUP,
            None,
            "(Optional) The base directory used for relative log_file paths. This option is ignored if log_config_append is set.",
        )
        .with_deprecated(Some("logdir"), Some(GROUP), false),
        bool_opt("use_syslog", GROUP, false, "Use syslog for logging. Existing syslog format is DEPRECATED and will be changed later to honor RFC5424. This option is ignored if log_config_append is set."),
        bool_opt("use_journal", GROUP, false, "Enable journald for logging. If running in a systemd environment you may wish to enable journal support. Doing so will use the journal native protocol which includes structured metadata in addition to log messages.This option is ignored if log_config_append is set."),
        str_opt("syslog_log_facility", GROUP, Some("LOG_USER"), "Syslog facility to receive log lines. This option is ignored if log_config_append is set."),
        bool_opt("use_json", GROUP, false, "Use JSON formatting for logging. This option is ignored if log_config_append is set."),
        bool_opt("use_stderr", GROUP, false, "Log output to standard error. This option is ignored if log_config_append is set."),
        bool_opt("log_color", GROUP, false, "(Optional) Set the 'color' key according to log levels. This option takes effect only when logging to stderr or stdout is used. This option is ignored if log_config_append is set."),
        int_opt("log_rotate_interval", GROUP, 1, "The amount of time before the log files are rotated. This option is ignored unless log_rotation_type is set to \"interval\"."),
        str_opt("log_rotate_interval_type", GROUP, Some("days"), "Rotation interval type. The time of the last file change (or the time when the service was started) is used when scheduling the next rotation."),
        int_opt("max_logfile_count", GROUP, 30, "Maximum number of rotated log files."),
        int_opt("max_logfile_size_mb", GROUP, 200, "Log file maximum size in MB. This option is ignored if \"log_rotation_type\" is not set to \"size\"."),
        str_opt("log_rotation_type", GROUP, Some("none"), "Log rotation type."),
        str_opt(
            "logging_context_format_string",
            GROUP,
            Some("%(asctime)s.%(msecs)03d %(process)d %(levelname)s %(name)s [%(global_request_id)s %(request_id)s %(user_identity)s] %(instance)s%(message)s"),
            "Format string to use for log messages with context. Used by oslo_log.formatters.ContextFormatter",
        ),
        str_opt(
            "logging_default_format_string",
            GROUP,
            Some("%(asctime)s.%(msecs)03d %(process)d %(levelname)s %(name)s [-] %(instance)s%(message)s"),
            "Format string to use for log messages when context is undefined. Used by oslo_log.formatters.ContextFormatter",
        ),
        str_opt(
            "logging_debug_format_suffix",
            GROUP,
            Some("%(funcName)s %(pathname)s:%(lineno)d"),
            "Additional data to append to log message when logging level for the message is DEBUG. Used by oslo_log.formatters.ContextFormatter",
        ),
        str_opt(
            "logging_exception_prefix",
            GROUP,
            Some("%(asctime)s.%(msecs)03d %(process)d ERROR %(name)s %(instance)s"),
            "Prefix each line of exception output with this format. Used by oslo_log.formatters.ContextFormatter",
        ),
        str_opt(
            "logging_user_identity_format",
            GROUP,
            Some("%(user)s %(project)s %(domain)s %(system_scope)s %(user_domain)s %(project_domain)s"),
            "Defines the format string for %(user_identity)s that is used in logging_context_format_string. Used by oslo_log.formatters.ContextFormatter",
        ),
        list_opt(
            "default_log_levels",
            GROUP,
            Some(DEFAULT_LOG_LEVELS),
            "List of package logging levels in logger=LEVEL pairs. This option is ignored if log_config_append is set.",
        ),
        bool_opt("publish_errors", GROUP, false, "Enables or disables publication of error events."),
        str_opt(
            "instance_format",
            GROUP,
            Some("[instance: %(uuid)s] "),
            "The format for an instance that is passed with the log message.",
        ),
        str_opt(
            "instance_uuid_format",
            GROUP,
            Some("[instance: %(uuid)s] "),
            "The format for an instance UUID that is passed with the log message.",
        ),
        int_opt("rate_limit_interval", GROUP, 0, "Interval, number of seconds, of log rate limiting."),
        int_opt("rate_limit_burst", GROUP, 0, "Maximum number of logged messages per rate_limit_interval."),
        str_opt("rate_limit_except_level", GROUP, Some("CRITICAL"), "Log level name used by rate limiting. Logs with level greater or equal to rate_limit_except_level are not filtered. An empty string means that all levels are filtered."),
        bool_opt("fatal_deprecations", GROUP, false, "Enables or disables fatal status of deprecations."),
        // Legacy options kept for compatibility with older cloudbase-init
        // deployments.
        bool_opt("watch_log_file", GROUP, false, "Uses logging.handlers.WatchedFileHandler."),
        bool_opt("use_keyring", GROUP, false, "(Optional) Use keystone keyring to store passwords."),
    ]
}

/// Options available all across the project (and the CLI-only option).
pub fn options() -> Vec<OptDef> {
    let mut options = vec![
        bool_opt(
            "allow_reboot",
            GROUP,
            true,
            "Allows OS reboots requested by plugins",
        ),
        bool_opt(
            "stop_service_on_exit",
            GROUP,
            true,
            "In case of execution as a service, specifies if the service must be gracefully stopped before exiting",
        ),
        bool_opt(
            "check_latest_version",
            GROUP,
            false,
            "Check if there is a newer version of cloudbase-init available.  If this option is activated, a log message  will be  emitted if there is a newer version available.",
        ),
        int_opt(
            "retry_count",
            GROUP,
            5,
            "Max. number of attempts for fetching metadata in case of transient errors",
        ),
        float_opt(
            "retry_count_interval",
            GROUP,
            4.0,
            "Interval between attempts in case of transient errors, expressed in seconds",
        ),
        str_opt(
            "mtools_path",
            GROUP,
            None,
            "Path to \"mtools\" program suite, used for interacting with VFAT filesystems",
        ),
        str_opt(
            "bsdtar_path",
            GROUP,
            Some("bsdtar.exe"),
            "Path to \"bsdtar\", used to extract ISO ConfigDrive files",
        ),
        bool_opt(
            "netbios_host_name_compatibility",
            GROUP,
            true,
            "Truncates the hostname to 15 characters for Netbios compatibility",
        ),
        str_opt(
            "logging_serial_port_settings",
            GROUP,
            None,
            "Serial port logging settings. Format: \"port,baudrate,parity,bytesize\", e.g.: \"COM1,115200,N,8\". Set to None (default) to disable.",
        ),
        bool_opt(
            "activate_windows",
            GROUP,
            false,
            "Activates Windows automatically",
        ),
        bool_opt(
            "set_kms_product_key",
            GROUP,
            false,
            "Sets the KMS product key for this operating system",
        ),
        bool_opt(
            "set_avma_product_key",
            GROUP,
            false,
            "Sets the AVMA product key for this operating system",
        ),
        str_opt(
            "kms_host",
            GROUP,
            None,
            "The KMS host address in form <host>[:<port>], e.g: \"kmshost:1688\"",
        ),
        bool_opt(
            "log_licensing_info",
            GROUP,
            true,
            "Logs the operating system licensing information",
        ),
        bool_opt(
            "winrm_enable_basic_auth",
            GROUP,
            true,
            "Enables basic authentication for the WinRM HTTPS listener",
        ),
        bool_opt(
            "winrm_configure_http_listener",
            GROUP,
            false,
            "Configures the WinRM HTTP listener",
        ),
        bool_opt(
            "winrm_configure_https_listener",
            GROUP,
            true,
            "Configures the WinRM HTTPS listener",
        ),
        list_opt(
            "volumes_to_extend",
            GROUP,
            None,
            "List of volumes that need to be extended if contiguous space is available on the disk. By default all the available volumes can be extended. Volumes must be specified using a comma separated list of volume indexes, e.g.: \"1,2\"",
        ),
        str_opt(
            "san_policy",
            GROUP,
            None,
            "If not None, the SAN policy is set to the given value",
        )
        .with_choices(&[
            constant::SAN_POLICY_ONLINE_STR,
            constant::SAN_POLICY_OFFLINE_STR,
            constant::SAN_POLICY_OFFLINE_SHARED_STR,
        ]),
        str_opt(
            "local_scripts_path",
            GROUP,
            None,
            "Path location containing scripts to be executed when the plugin runs",
        ),
        bool_opt(
            "mtu_use_dhcp_config",
            GROUP,
            true,
            "Configures the network interfaces MTU based on the values provided via DHCP",
        ),
        str_opt(
            "username",
            GROUP,
            Some("Admin"),
            "User to be added to the system or updated if already existing",
        ),
        list_opt(
            "groups",
            GROUP,
            Some(&["Administrators"]),
            "List of local groups to which the user specified in \"username\" will be added",
        ),
        bool_opt(
            "rename_admin_user",
            GROUP,
            false,
            "Renames the builtin admin user instead of creating a new user",
        ),
        str_opt(
            "heat_config_dir",
            GROUP,
            Some("C:\\cfn"),
            "The directory where the Heat configuration files must be saved",
        ),
        bool_opt(
            "ntp_enable_service",
            GROUP,
            true,
            "Enables the NTP client service",
        ),
        bool_opt(
            "ntp_use_dhcp_config",
            GROUP,
            false,
            "Configures NTP client time synchronization using the NTP servers provided via DHCP",
        ),
        bool_opt(
            "real_time_clock_utc",
            GROUP,
            false,
            "Sets the real time clock to use universal time (True) or local time (False)",
        ),
        bool_opt(
            "inject_user_password",
            GROUP,
            true,
            "Set the password provided in the configuration. If False or no password is provided, a random one will be set",
        ),
        str_opt(
            "first_logon_behaviour",
            GROUP,
            Some(constant::CLEAR_TEXT_INJECTED_ONLY),
            "Control the behaviour of what happens at next logon. If this option is set to `always`, then the user will be forced to change the password at next logon. If it is set to `clear_text_injected_only`, then the user will have to change the password only if the password is a clear text password, coming from the metadata. The last option is `no`, when the user is never forced to change the password.",
        )
        .with_choices(constant::LOGON_PASSWORD_CHANGE_OPTIONS),
        list_opt(
            "metadata_services",
            GROUP,
            Some(DEFAULT_METADATA_SERVICES),
            "List of enabled metadata service classes, to be tested for availability in the provided order. The first available service will be used to retrieve metadata",
        ),
        list_opt(
            "plugins",
            GROUP,
            Some(DEFAULT_PLUGINS),
            "List of enabled plugin classes, to be executed in the provided order",
        ),
        list_opt(
            "user_data_plugins",
            GROUP,
            Some(DEFAULT_USER_DATA_PLUGINS),
            "List of enabled userdata content plugins",
        ),
        list_opt(
            "cloud_config_plugins",
            GROUP,
            Some(&[]),
            "List which contains the name of the cloud config plugins ordered by priority.",
        ),
        bool_opt(
            "rdp_set_keepalive",
            GROUP,
            true,
            "Sets the RDP KeepAlive policy",
        ),
        str_opt(
            "bcd_boot_status_policy",
            GROUP,
            None,
            "Sets the Windows BCD boot status policy",
        )
        .with_choices(&[constant::POLICY_IGNORE_ALL_FAILURES]),
        bool_opt(
            "bcd_enable_auto_recovery",
            GROUP,
            false,
            "Enables or disables the BCD auto recovery",
        ),
        bool_opt(
            "set_unique_boot_disk_id",
            GROUP,
            true,
            "Sets a new random unique id on the boot disk to avoid collisions",
        ),
        int_opt(
            "display_idle_timeout",
            GROUP,
            0,
            "The idle timeout, in seconds, before powering off the display. Set 0 to leave the display always on",
        ),
        list_opt(
            "page_file_volume_labels",
            GROUP,
            Some(&[]),
            "Labels of volumes on which a Windows page file needs to be created. E.g.: \"Temporary Storage\"",
        ),
        list_opt(
            "page_file_volume_mount_points",
            GROUP,
            Some(&[]),
            "Volume mount points on which a Windows page file needs to be created. E.g.: \"\\\\?\\GLOBALROOT\\device\\Harddisk1\\Partition1\\\"",
        ),
        bool_opt(
            "trim_enabled",
            GROUP,
            false,
            "Enables or disables TRIM delete notifications for the underlying storage device.",
        ),
        bool_opt(
            "process_userdata",
            GROUP,
            true,
            "Processes the userdata content based on the type, e.g. executing a PowerShell script",
        ),
        str_opt(
            "userdata_save_path",
            GROUP,
            None,
            "Copies the userdata to the given file path. The path can include environment variables that will be expanded, e.g. \"%%SYSTEMDRIVE%%\\CloudbaseInit\\UserData.bin\"",
        ),
        opt_bool_opt(
            "enable_automatic_updates",
            GROUP,
            "If set, enables or disables automatic operating system updates.",
        ),
        bool_opt(
            "metadata_report_provisioning_started",
            GROUP,
            false,
            "Reports to the metadata service that provisioning has started",
        ),
        bool_opt(
            "metadata_report_provisioning_completed",
            GROUP,
            false,
            "Reports to the metadata service that provisioning completed successfully or failed",
        ),
        str_opt(
            "ephemeral_disk_volume_label",
            GROUP,
            None,
            "Ephemeral disk volume label, e.g.: \"Temporary Storage\"",
        ),
        str_opt(
            "ephemeral_disk_volume_mount_point",
            GROUP,
            None,
            "Ephemeral disk volume mount point, e.g.:\"\\\\?\\GLOBALROOT\\device\\Harddisk1\\Partition1\\\"",
        ),
        str_opt(
            "ephemeral_disk_data_loss_warning_path",
            GROUP,
            None,
            "Ephemeral disk data loss warning path, relative to the ephemeral disk volume path. E.g.: DATALOSS_WARNING_README.txt",
        ),
        int_opt(
            "user_password_length",
            GROUP,
            20,
            "The length of the generated password for the user defined by the `username` config option.",
        ),
        bool_opt(
            "reset_service_password",
            GROUP,
            true,
            "If set to True, the service user password will be reset at each execution with a new random value of appropriate length and complexity, unless the user is a built-in or domain account.This is needed to avoid \"pass the hash\" attacks on Windows cloned instances.",
        )
        .as_cli(),
    ];
    options.extend(oslo_log_options());
    options
}
