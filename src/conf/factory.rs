//! Mirrors `cloudbaseinit.conf.factory` and `cloudbaseinit.conf.opts`.

use crate::conf::group_options;
use crate::conf::options::OptDef;
use crate::conf::default;

/// Option paths in the same order as the Python `_OPT_PATHS` tuple.
pub const OPT_PATHS: &[&str] = &[
    "cloudbaseinit.conf.cloudconfig.CloudConfigOptions",
    "cloudbaseinit.conf.cloudstack.CloudStackOptions",
    "cloudbaseinit.conf.default.GlobalOptions",
    "cloudbaseinit.conf.ec2.EC2Options",
    "cloudbaseinit.conf.maas.MAASOptions",
    "cloudbaseinit.conf.openstack.OpenStackOptions",
    "cloudbaseinit.conf.oraclecloud.OracleCloudOptions",
    "cloudbaseinit.conf.azure.AzureOptions",
    "cloudbaseinit.conf.ovf.OvfOptions",
    "cloudbaseinit.conf.packet.PacketOptions",
    "cloudbaseinit.conf.vmwareguestinfo.VMwareGuestInfoConfigOptions",
    "cloudbaseinit.conf.gce.GCEOptions",
    "cloudbaseinit.conf.nocloud.NoCloudOptions",
];

/// Return all option definitions, preserving the registration order.
pub fn get_options() -> Vec<OptDef> {
    let mut defs = Vec::new();
    defs.extend(group_options::cloudconfig::options());
    defs.extend(group_options::cloudstack::options());
    defs.extend(default::options());
    defs.extend(group_options::ec2::options());
    defs.extend(group_options::maas::options());
    defs.extend(group_options::openstack::options());
    defs.extend(group_options::oraclecloud::options());
    defs.extend(group_options::azure::options());
    defs.extend(group_options::ovf::options());
    defs.extend(group_options::packet::options());
    defs.extend(group_options::vmwareguestinfo::options());
    defs.extend(group_options::gce::options());
    defs.extend(group_options::nocloud::options());
    defs
}

/// Mirrors `cloudbaseinit.conf.opts.get_options`: returns `(group, options)`
/// pairs in first-seen group order.
pub fn get_options_by_group() -> Vec<(String, Vec<OptDef>)> {
    let mut result: Vec<(String, Vec<OptDef>)> = Vec::new();
    for def in get_options() {
        if let Some((_, list)) = result.iter_mut().find(|(group, _)| group == def.group) {
            list.push(def);
        } else {
            result.push((def.group.to_string(), vec![def]));
        }
    }
    result
}
