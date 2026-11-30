//! `actserve edge-backup NAME [DIR]`: DIR defaults to `$HOME/Backups/acteble-edge`.
//! Exit 0 saved, 1 failed, 3 not the expected host, 2 unknown name or usage.
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use crate::adapters::outbound::system::{
    ssh_hostname_probe::SshHostnameProbe, ssh_remote_download::SshRemoteDownload,
};
use crate::application::edge_backup_service::{EdgeBackupService, exit_code, render};
use crate::deploy_cli::CliResult;
use crate::domain::{backup::DEFAULT_DIR, errors::DomainError};
use crate::fleet_cli::inventory_and_ssh;

const USAGE: &str = "usage: actserve edge-backup NAME [DIR]";

fn service() -> Result<EdgeBackupService, Box<dyn std::error::Error>> {
    let (inventory, ssh) = inventory_and_ssh()?;
    Ok(EdgeBackupService::new(
        inventory,
        Arc::new(SshHostnameProbe::new(ssh.clone())),
        Arc::new(SshRemoteDownload::new(ssh)),
    ))
}

fn directory(given: Option<&String>) -> Result<PathBuf, Box<dyn std::error::Error>> {
    match given {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => Ok(PathBuf::from(std::env::var("HOME")?).join(DEFAULT_DIR)),
    }
}

pub async fn run_edge_backup(args: &[String]) -> CliResult {
    let [name, rest @ ..] = args else {
        eprintln!("{USAGE}");
        return Ok(ExitCode::from(2));
    };
    if name.starts_with('-') || rest.len() > 1 || rest.iter().any(|a| a.starts_with('-')) {
        eprintln!("{USAGE}");
        return Ok(ExitCode::from(2));
    }
    let stamp = chrono::Local::now().format("%Y%m%dT%H%M%S").to_string();
    match service()?
        .backup(name, &directory(rest.first())?, &stamp)
        .await
    {
        Ok(run) => {
            let text = render(name, &run);
            if exit_code(&run) == 1 {
                eprint!("{text}");
            } else {
                print!("{text}");
            }
            Ok(ExitCode::from(exit_code(&run)))
        }
        Err(DomainError::NotFound { id, .. }) => {
            eprintln!("actserve: unknown server: {id}");
            Ok(ExitCode::from(2))
        }
        Err(e) => Err(e.into()),
    }
}

/// `actserve volume-backup NAME VOLUME [DIR]` (DIR defaults to `$HOME/Backups/actserve-volumes`)
/// and `actserve volume-restore NAME VOLUME ARCHIVE`.
/// Exit 0 done, 1 failed, 3 not the expected host, 2 unknown name, bad name or usage.
const VOLUME_USAGE: &str =
    "usage: actserve volume-backup NAME VOLUME [DIR] | volume-restore NAME VOLUME ARCHIVE";

fn volume_service() -> Result<
    crate::application::volume_backup_service::VolumeBackupService,
    Box<dyn std::error::Error>,
> {
    use crate::adapters::outbound::system::{
        scp_remote_copy::ScpRemoteCopy, ssh_remote_shell::SshRemoteShell,
    };
    let (inventory, ssh) = inventory_and_ssh()?;
    let scp = crate::fleet_cli::program("ACTSERVE_SCP", "scp");
    Ok(
        crate::application::volume_backup_service::VolumeBackupService::new(
            inventory,
            Arc::new(SshHostnameProbe::new(ssh.clone())),
            Arc::new(SshRemoteDownload::new(ssh.clone())),
            Arc::new(SshRemoteShell::new(ssh)),
            Arc::new(ScpRemoteCopy::new(scp)),
        ),
    )
}

pub async fn run_volume(verb: &str, args: &[String]) -> CliResult {
    use crate::application::volume_backup_service as v;
    let usage = || {
        eprintln!("{VOLUME_USAGE}");
        Ok(ExitCode::from(2))
    };
    if args.iter().any(|a| a.starts_with('-')) {
        return usage();
    }
    let ran = match (verb, args) {
        ("volume-backup", [name, volume, rest @ ..]) if rest.len() <= 1 => {
            let dir = match rest.first() {
                Some(d) => PathBuf::from(d),
                None => {
                    PathBuf::from(std::env::var("HOME")?).join(crate::domain::backup::VOLUME_DIR)
                }
            };
            let stamp = chrono::Local::now().format("%Y%m%dT%H%M%S").to_string();
            (
                name,
                volume_service()?.backup(name, volume, &dir, &stamp).await,
            )
        }
        ("volume-restore", [name, volume, archive]) => (
            name,
            volume_service()?
                .restore(name, volume, &PathBuf::from(archive))
                .await,
        ),
        _ => return usage(),
    };
    match ran {
        (name, Ok(run)) => {
            let text = v::render(verb, name, &run);
            if v::exit_code(&run) == 1 {
                eprint!("{text}");
            } else {
                print!("{text}");
            }
            Ok(ExitCode::from(v::exit_code(&run)))
        }
        (_, Err(DomainError::NotFound { id, .. })) => {
            eprintln!("actserve: unknown server: {id}");
            Ok(ExitCode::from(2))
        }
        (_, Err(DomainError::ValidationError(m))) => {
            eprintln!("{verb}: {m}");
            Ok(ExitCode::from(2))
        }
        (_, Err(e)) => Err(e.into()),
    }
}
