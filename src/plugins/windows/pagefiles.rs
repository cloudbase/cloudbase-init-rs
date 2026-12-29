//! Mirrors `cloudbaseinit.plugins.windows.pagefiles`.

use std::collections::BTreeSet;
use std::path::Path;

use crate::exception::{CloudbaseError, Result};
use crate::osutils::base::OsUtils;
use crate::plugins::common::base::{Plugin, PluginContext, PluginResult};

#[derive(Debug, Default, Clone, Copy)]
pub struct PageFilesPlugin;

impl PageFilesPlugin {
    pub fn new() -> Self {
        Self
    }

    fn get_page_file_volumes_by_mount_point(
        ctx: &PluginContext<'_>,
        osutils: &dyn OsUtils,
    ) -> Result<Vec<String>> {
        let mut paths_out = Vec::new();
        for mount_point in ctx
            .config
            .get_list_or_empty("DEFAULT", "page_file_volume_mount_points")
        {
            match osutils.get_volume_path_names_by_mount_point(&mount_point) {
                Ok(paths) => {
                    if let Some(first) = paths.into_iter().next() {
                        paths_out.push(first);
                    }
                }
                Err(CloudbaseError::ItemNotFound(_)) => {
                    log::info!("Mount point not found: {mount_point}");
                }
                Err(err) => return Err(err),
            }
        }
        Ok(paths_out)
    }

    fn get_page_file_volumes_by_label(
        ctx: &PluginContext<'_>,
        osutils: &dyn OsUtils,
    ) -> Result<Vec<String>> {
        let labels: Vec<String> = ctx
            .config
            .get_list_or_empty("DEFAULT", "page_file_volume_labels")
            .into_iter()
            .map(|l| l.to_uppercase())
            .collect();
        let mut drives = Vec::new();
        for logical_drive in osutils.get_logical_drives()? {
            if let Some(label) = osutils.get_volume_label(&logical_drive)? {
                if labels.contains(&label.to_uppercase()) {
                    drives.push(logical_drive);
                }
            }
        }
        Ok(drives)
    }

    fn get_page_file_volumes(
        ctx: &PluginContext<'_>,
        osutils: &dyn OsUtils,
    ) -> Result<Vec<String>> {
        let mut set: BTreeSet<String> = BTreeSet::new();
        set.extend(Self::get_page_file_volumes_by_mount_point(ctx, osutils)?);
        set.extend(Self::get_page_file_volumes_by_label(ctx, osutils)?);
        Ok(set.into_iter().collect())
    }
}

impl Plugin for PageFilesPlugin {
    fn name(&self) -> &'static str {
        "PageFilesPlugin"
    }

    fn get_os_requirements(&self) -> (Option<&'static str>, Option<(u32, u32)>) {
        (Some("win32"), Some((5, 2)))
    }

    fn execute(&self, ctx: &mut PluginContext<'_>) -> Result<PluginResult> {
        let osutils = ctx.osutils;
        let mut page_file_volumes = Self::get_page_file_volumes(ctx, osutils)?;
        page_file_volumes.sort();
        let mut reboot_required = false;

        if page_file_volumes.is_empty() {
            log::info!("No page file volume found, skipping configuration");
        } else {
            let page_files: Vec<(String, i64, i64)> = page_file_volumes
                .iter()
                .map(|v| {
                    (
                        Path::new(v)
                            .join("pagefile.sys")
                            .to_string_lossy()
                            .to_string(),
                        0,
                        0,
                    )
                })
                .collect();
            let current_page_files = osutils.get_page_files()?;
            let mut sorted_current = current_page_files.clone();
            sorted_current.sort();
            let mut sorted_expected = page_files.clone();
            sorted_expected.sort();
            if sorted_current != sorted_expected {
                osutils.set_page_files(&page_files)?;
                log::info!("Page file configuration set: {page_files:?}");
                reboot_required = true;
            }
        }
        Ok(PluginResult::execute_on_next_boot(reboot_required))
    }
}
