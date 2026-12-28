//! `actserve edge-deploy SERVER FILE [--dry-run]`. FILE is the edge stack's manifest,
//! `deploy.toml` (ADR-190); scp is `$ACTSERVE_SCP`, secrets `$ACTSERVE_ACTESSKEY`.
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use crate::adapters::outbound::system::{
    actesskey_secret_store::ActesskeySecretStore, scp_remote_copy::ScpRemoteCopy,
    ssh_hostname_probe::SshHostnameProbe, ssh_remote_shell::SshRemoteShell,
};
use crate::application::edge_deploy_service::EdgeDeployService;
use crate::deploy_cli::{CliResult, finish, split_flag};
use crate::domain::stack_manifest::StackManifest;
use crate::fleet_cli::inventory_and_ssh;

const USAGE: &str = "usage: actserve edge-deploy SERVER FILE [--dry-run]";

pub(crate) fn service() -> Result<EdgeDeployService, Box<dyn std::error::Error>> {
    let (inventory, ssh) = inventory_and_ssh()?;
    let scp = crate::fleet_cli::program("ACTSERVE_SCP", "scp");
    let key = std::env::var("ACTSERVE_ACTESSKEY").unwrap_or_else(|_| "actesskey".to_string());
    Ok(EdgeDeployService::new(
        inventory,
        Arc::new(SshHostnameProbe::new(ssh.clone())),
        Arc::new(SshRemoteShell::new(ssh)),
        Arc::new(ScpRemoteCopy::new(scp)),
        Arc::new(ActesskeySecretStore::new(key)),
    ))
}

pub async fn run_edge_deploy(args: &[String]) -> CliResult {
    let parsed = split_flag(args).and_then(|(rest, dry)| match rest.as_slice() {
        [name, file] => Some((*name, *file, dry)),
        _ => None,
    });
    let Some((name, file, dry_run)) = parsed else {
        eprintln!("{USAGE}");
        return Ok(ExitCode::from(2));
    };
    let run = match StackManifest::load(Path::new(file)) {
        Ok(manifest) => service()?.deploy(name, &manifest, dry_run).await,
        Err(e) => Err(e),
    };
    finish(name, run)
}
