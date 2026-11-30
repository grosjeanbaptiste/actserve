use std::path::Path;
use std::sync::Arc;

use crate::application::{
    fleet_status_service::probe_status,
    harden_service::HardenRun,
    item_runner::{describe, failed, find_host, push},
};
use crate::domain::{
    actif::{
        build_command, health_command, install_command, memory_command, prepare_command,
        release_dir, valid_commit,
    },
    errors::DomainError,
    fleet::HostStatus,
    harden::{ItemOutcome, ItemReport},
};
use crate::ports::outbound::{
    hostname_probe::HostnameProbePort,
    remote_copy::RemoteCopyPort,
    remote_shell::{RemoteOutput, RemoteShellPort},
    server_inventory::ServerInventoryPort,
    source_archive::SourceArchivePort,
};

const STEP: &str = "actif-deploy";
const ITEMS: [&str; 7] = [
    "memory", "prepare", "export", "upload", "build", "install", "health",
];

fn outcome(ran: Result<RemoteOutput, DomainError>) -> ItemOutcome {
    match ran {
        Ok(out) if out.code == Some(0) => ItemOutcome::Applied,
        Ok(out) => ItemOutcome::Failed(failed(&out)),
        Err(e) => ItemOutcome::Failed(describe(&e)),
    }
}

/// Deploys the Actif API at a commit: memory guard, release directory, `git archive` of the
/// commit, upload, image build on the server, manifest and unit install, `/health`.
/// Stops at the first failure; the running version is only touched by `install`.
pub struct ActifDeployService {
    inventory: Arc<dyn ServerInventoryPort>,
    probe: Arc<dyn HostnameProbePort>,
    shell: Arc<dyn RemoteShellPort>,
    copy: Arc<dyn RemoteCopyPort>,
    archive: Arc<dyn SourceArchivePort>,
}

impl ActifDeployService {
    pub fn new(
        inventory: Arc<dyn ServerInventoryPort>,
        probe: Arc<dyn HostnameProbePort>,
        shell: Arc<dyn RemoteShellPort>,
        copy: Arc<dyn RemoteCopyPort>,
        archive: Arc<dyn SourceArchivePort>,
    ) -> Self {
        Self {
            inventory,
            probe,
            shell,
            copy,
            archive,
        }
    }

    /// `tar` is the local file the export is written to (it must not exist yet).
    pub async fn deploy(
        &self,
        name: &str,
        repo: &Path,
        commit: &str,
        tar: &Path,
        dry_run: bool,
    ) -> Result<HardenRun, DomainError> {
        if !valid_commit(commit) {
            return Err(DomainError::ValidationError(format!(
                "actif-deploy: {commit:?} is not a full commit hash (40 lowercase hex digits)"
            )));
        }
        let host = find_host(&*self.inventory, name).await?;
        let status = probe_status(&*self.probe, &host).await;
        if status != HostStatus::Ok {
            return Ok(HardenRun::Refused(status));
        }
        let mut items = Vec::new();
        if dry_run {
            for item in ITEMS {
                push(&mut items, STEP, item, ItemOutcome::WouldApply);
            }
        } else {
            self.run(&mut items, host.ssh_target(), repo, commit, tar)
                .await;
        }
        Ok(HardenRun::Done(items))
    }

    async fn run(
        &self,
        items: &mut Vec<ItemReport>,
        t: &str,
        repo: &Path,
        commit: &str,
        tar: &Path,
    ) {
        let r = self.shell.run(t, &memory_command(), None).await;
        if !push(items, STEP, "memory", outcome(r)) {
            return;
        }
        let r = self.shell.run(t, &prepare_command(commit), None).await;
        if !push(items, STEP, "prepare", outcome(r)) {
            return;
        }
        let exported = match self.archive.archive(repo, commit, tar).await {
            Ok(()) => ItemOutcome::Applied,
            Err(e) => ItemOutcome::Failed(describe(&e)),
        };
        if !push(items, STEP, "export", exported) {
            return;
        }
        let r = self
            .copy
            .copy(t, &[tar.to_path_buf()], &release_dir(commit))
            .await;
        if !push(items, STEP, "upload", outcome(r)) {
            return;
        }
        let r = self.shell.run(t, &build_command(commit), None).await;
        if !push(items, STEP, "build", outcome(r)) {
            return;
        }
        let r = self.shell.run(t, &install_command(commit), None).await;
        if !push(items, STEP, "install", outcome(r)) {
            return;
        }
        let r = self.shell.run(t, &health_command(commit), None).await;
        push(items, STEP, "health", outcome(r));
    }
}
