//! Mirrors `cloudbaseinit.utils.network_team`.

/// Abstract network team manager (Windows LBFO / NetLbfo).
pub trait NetworkTeamManager: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn create_team(
        &self,
        team_name: &str,
        mode: &str,
        load_balancing_algorithm: Option<&str>,
        members: &[String],
        mac_address: Option<&str>,
        primary_nic_name: Option<&str>,
        primary_nic_vlan_id: Option<u32>,
        lacp_timer: Option<&str>,
    ) -> crate::exception::Result<()>;

    fn add_team_nic(
        &self,
        team_name: &str,
        nic_name: &str,
        vlan_id: u32,
    ) -> crate::exception::Result<()>;

    fn delete_team(&self, name: &str) -> crate::exception::Result<()>;
}
