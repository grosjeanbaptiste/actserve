//! A Podman volume saved to a local tar, and imported back on a server: the data
//! half of moving a VPS (the deploy verbs recreate everything else).
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::application::{
    fleet_status_service::probe_status,
    harden_service::{self, HardenRun},
    item_runner::{describe, failed, find_host},
};
use crate::domain::{
    backup::{
        RESTORE_DIR, export_script, import_script, prepare_script, valid_volume,
        volume_archive_name,
    },
    errors::DomainError,
    fleet::{FleetHost, HostStatus},
};
use crate::ports::outbound::{
    hostname_probe::HostnameProbePort, remote_copy::RemoteCopyPort,
    remote_download::RemoteDownloadPort, remote_shell::RemoteOutput, remote_shell::RemoteShellPort,
    server_inventory::ServerInventoryPort,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VolumeRun {
    Refused(HostStatus),
    Saved(PathBuf),
    Restored(String),
    Failed(String),
}

/// 0 done, 1 failed, 3 host refused.
pub fn exit_code(run: &VolumeRun) -> u8 {
    match run {
        VolumeRun::Saved(_) | VolumeRun::Restored(_) => 0,
        VolumeRun::Failed(_) => 1,
        VolumeRun::Refused(_) => 3,
    }
}

pub fn render(verb: &str, name: &str, run: &VolumeRun) -> String {
    match run {
        VolumeRun::Saved(path) => format!("==> Saved {}\n", path.display()),
        VolumeRun::Restored(volume) => format!("==> Restored {volume} on {name}\n"),
        VolumeRun::Failed(reason) => format!("{verb}: failed: {reason}\n"),
        VolumeRun::Refused(status) => {
            harden_service::render(name, &HardenRun::Refused(status.clone()))
        }
    }
}

fn invalid(what: &str, value: &str) -> DomainError {
    DomainError::ValidationError(format!(
        "{what} {value:?}: only letters, digits, '_', '.', '-', not first"
    ))
}

fn outcome(ran: Result<RemoteOutput, DomainError>) -> Result<(), String> {
    match ran {
        Ok(out) if out.code == Some(0) => Ok(()),
        Ok(out) => Err(failed(&out)),
        Err(e) => Err(describe(&e)),
    }
}

pub struct VolumeBackupService {
    inventory: Arc<dyn ServerInventoryPort>,
    probe: Arc<dyn HostnameProbePort>,
    download: Arc<dyn RemoteDownloadPort>,
    shell: Arc<dyn RemoteShellPort>,
    copy: Arc<dyn RemoteCopyPort>,
}

impl VolumeBackupService {
    pub fn new(
        inventory: Arc<dyn ServerInventoryPort>,
        probe: Arc<dyn HostnameProbePort>,
        download: Arc<dyn RemoteDownloadPort>,
        shell: Arc<dyn RemoteShellPort>,
        copy: Arc<dyn RemoteCopyPort>,
    ) -> Self {
        Self {
            inventory,
            probe,
            download,
            shell,
            copy,
        }
    }

    /// The host when it answers as expected, else why it is refused.
    async fn host(&self, name: &str) -> Result<Result<FleetHost, HostStatus>, DomainError> {
        let host = find_host(&*self.inventory, name).await?;
        Ok(match probe_status(&*self.probe, &host).await {
            HostStatus::Ok => Ok(host),
            status => Err(status),
        })
    }

    pub async fn backup(
        &self,
        name: &str,
        volume: &str,
        dir: &Path,
        stamp: &str,
    ) -> Result<VolumeRun, DomainError> {
        if !valid_volume(volume) {
            return Err(invalid("volume", volume));
        }
        let host = match self.host(name).await? {
            Ok(h) => h,
            Err(status) => return Ok(VolumeRun::Refused(status)),
        };
        let dest = dir.join(volume_archive_name(volume, stamp));
        let ran = self
            .download
            .download(host.ssh_target(), &export_script(volume), &dest)
            .await;
        Ok(match outcome(ran) {
            Ok(()) => VolumeRun::Saved(dest),
            Err(reason) => VolumeRun::Failed(format!("{reason}, nothing saved")),
        })
    }

    pub async fn restore(
        &self,
        name: &str,
        volume: &str,
        archive: &Path,
    ) -> Result<VolumeRun, DomainError> {
        if !valid_volume(volume) {
            return Err(invalid("volume", volume));
        }
        let file = archive
            .file_name()
            .and_then(|f| f.to_str())
            .filter(|f| valid_volume(f))
            .ok_or_else(|| invalid("archive", &archive.display().to_string()))?;
        if !self.copy.missing(&[archive.to_path_buf()]).await.is_empty() {
            return Ok(VolumeRun::Failed(format!(
                "no archive {}",
                archive.display()
            )));
        }
        let host = match self.host(name).await? {
            Ok(h) => h,
            Err(status) => return Ok(VolumeRun::Refused(status)),
        };
        let t = host.ssh_target();
        let steps = async {
            outcome(self.shell.run(t, &prepare_script(), None).await)?;
            outcome(
                self.copy
                    .copy(t, &[archive.to_path_buf()], RESTORE_DIR)
                    .await,
            )?;
            outcome(self.shell.run(t, &import_script(volume, file), None).await)
        };
        Ok(match steps.await {
            Ok(()) => VolumeRun::Restored(volume.to_string()),
            Err(reason) => VolumeRun::Failed(reason),
        })
    }
}
