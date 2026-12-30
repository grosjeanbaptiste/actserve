//! `actserve deploy SERVER FILE [--dry-run]` and `actserve rollback SERVER FILE [TAG] [--dry-run]`.
//! FILE is the API stack's manifest, `deploy.toml` (ADR-190); scp is `$ACTSERVE_SCP` (default
//! `scp`), secrets come from `$ACTSERVE_ACTESSKEY` (default `actesskey`).
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use crate::adapters::outbound::system::{
    actesskey_secret_store::ActesskeySecretStore, scp_remote_copy::ScpRemoteCopy,
    ssh_hostname_probe::SshHostnameProbe, ssh_remote_shell::SshRemoteShell,
};
use crate::application::{
    deploy_service::DeployService,
    harden_service::{self, HardenRun},
};
use crate::domain::{errors::DomainError, stack_manifest::StackManifest};
use crate::fleet_cli::inventory_and_ssh;

pub(crate) type CliResult = Result<ExitCode, Box<dyn std::error::Error>>;

const DEPLOY_USAGE: &str = "usage: actserve deploy SERVER FILE [--dry-run]";
const ROLLBACK_USAGE: &str = "usage: actserve rollback SERVER FILE [TAG] [--dry-run]";

pub(crate) fn service() -> Result<DeployService, Box<dyn std::error::Error>> {
    let (inventory, ssh) = inventory_and_ssh()?;
    let scp = crate::fleet_cli::program("ACTSERVE_SCP", "scp");
    let key = std::env::var("ACTSERVE_ACTESSKEY").unwrap_or_else(|_| "actesskey".to_string());
    Ok(DeployService::new(
        inventory,
        Arc::new(SshHostnameProbe::new(ssh.clone())),
        Arc::new(SshRemoteShell::new(ssh)),
        Arc::new(ScpRemoteCopy::new(scp)),
        Arc::new(ActesskeySecretStore::new(key)),
    ))
}

/// Exit 0 done, 1 a step failed or invalid input, 3 not the expected host, 2 unknown name.
pub(crate) fn finish(name: &str, run: Result<HardenRun, DomainError>) -> CliResult {
    match run {
        Ok(run) => {
            print!("{}", harden_service::render(name, &run));
            Ok(ExitCode::from(harden_service::exit_code(&run)))
        }
        Err(DomainError::NotFound { id, .. }) => {
            eprintln!("actserve: unknown server: {id}");
            Ok(ExitCode::from(2))
        }
        Err(DomainError::ValidationError(m)) => {
            eprintln!("actserve: {m}");
            Ok(ExitCode::from(1))
        }
        Err(e) => Err(e.into()),
    }
}

/// Splits `--dry-run` from the other arguments; a lone dash-word is not a name or tag.
pub(crate) fn split_flag(args: &[String]) -> Option<(Vec<&str>, bool)> {
    let dry = args.iter().any(|a| a == "--dry-run");
    let rest: Vec<&str> = args
        .iter()
        .filter(|a| *a != "--dry-run")
        .map(String::as_str)
        .collect();
    rest.iter()
        .all(|a| !a.starts_with('-'))
        .then_some((rest, dry))
}

pub async fn run_deploy(args: &[String]) -> CliResult {
    let Some((rest, dry_run)) = split_flag(args) else {
        eprintln!("{DEPLOY_USAGE}");
        return Ok(ExitCode::from(2));
    };
    let [name, file] = rest.as_slice() else {
        eprintln!("{DEPLOY_USAGE}");
        return Ok(ExitCode::from(2));
    };
    let run = match StackManifest::load(Path::new(file)) {
        Ok(m) => service()?.deploy(name, &m, dry_run).await,
        Err(e) => Err(e),
    };
    finish(name, run)
}

pub async fn run_rollback(args: &[String]) -> CliResult {
    let parsed = split_flag(args).and_then(|(rest, dry)| match rest.as_slice() {
        [n, f] => Some((*n, *f, "previous", dry)),
        [n, f, t] => Some((*n, *f, *t, dry)),
        _ => None,
    });
    let Some((name, file, tag, dry_run)) = parsed else {
        eprintln!("{ROLLBACK_USAGE}");
        return Ok(ExitCode::from(2));
    };
    let run = match StackManifest::load(Path::new(file)) {
        Ok(m) => service()?.rollback(name, &m, tag, dry_run).await,
        Err(e) => Err(e),
    };
    finish(name, run)
}
