//! `actserve actif-deploy NAME COMMIT [--dry-run]`. The source is the git repository
//! `$ACTIF_DIR` (default `~/Source/Acteble/Actif`); git is `$ACTSERVE_GIT`, scp `$ACTSERVE_SCP`.
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use crate::adapters::outbound::system::{
    git_source_archive::GitSourceArchive, scp_remote_copy::ScpRemoteCopy,
    ssh_hostname_probe::SshHostnameProbe, ssh_remote_shell::SshRemoteShell,
};
use crate::application::actif_deploy_service::ActifDeployService;
use crate::deploy_cli::{CliResult, finish, split_flag};
use crate::fleet_cli::{inventory_and_ssh, program};

const USAGE: &str = "usage: actserve actif-deploy NAME COMMIT [--dry-run]";

pub async fn run_actif_deploy(args: &[String]) -> CliResult {
    let parsed = split_flag(args).and_then(|(rest, dry)| match rest.as_slice() {
        [name, commit] => Some((*name, *commit, dry)),
        _ => None,
    });
    let Some((name, commit, dry_run)) = parsed else {
        eprintln!("{USAGE}");
        return Ok(ExitCode::from(2));
    };
    let (inventory, ssh) = inventory_and_ssh()?;
    let service = ActifDeployService::new(
        inventory,
        Arc::new(SshHostnameProbe::new(ssh.clone())),
        Arc::new(SshRemoteShell::new(ssh)),
        Arc::new(ScpRemoteCopy::new(program("ACTSERVE_SCP", "scp"))),
        Arc::new(GitSourceArchive::new(program("ACTSERVE_GIT", "git"))),
    );
    let repo = std::env::var("ACTIF_DIR").map(PathBuf::from).or_else(|_| {
        std::env::var("HOME").map(|h| PathBuf::from(h).join("Source/Acteble/Actif"))
    })?;
    // A private directory of its own: `git archive -o` refuses nothing, so the file name
    // must be new, and the source never sits in a shared temp file.
    let work = std::env::temp_dir().join(format!("actserve-actif-{}", std::process::id()));
    std::fs::create_dir_all(&work)?;
    let tar = work.join("source.tar");
    let run = service.deploy(name, &repo, commit, &tar, dry_run).await;
    let _ = std::fs::remove_dir_all(&work);
    finish(name, run)
}
