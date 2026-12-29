//! `actserve cdn-build-geo SERVER FILE [--stage catalog|tree|publish|all] [--dry-run]`. FILE is
//! the cdn stack's manifest (ADR-190); its `build` script runs the build.
//! Secrets come from `$ACTSERVE_ACTESSKEY`, ssh from `$ACTSERVE_SSH`.
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use crate::adapters::outbound::system::{
    actesskey_secret_store::ActesskeySecretStore, ssh_hostname_probe::SshHostnameProbe,
    ssh_remote_shell::SshRemoteShell, ssh_terminal::SshTerminal,
};
use crate::application::geo_build_service::GeoBuildService;
use crate::deploy_cli::{CliResult, finish};
use crate::domain::{geo_build::GeoStage, stack_manifest::StackManifest};
use crate::fleet_cli::inventory_and_ssh;

const USAGE: &str =
    "usage: actserve cdn-build-geo SERVER FILE [--stage catalog|tree|publish|all] [--dry-run]";

struct Request<'a> {
    name: &'a str,
    file: &'a str,
    stage: &'a str,
    dry_run: bool,
}

/// A server and a manifest, optionally `--stage S` and `--dry-run`; anything else is a usage error.
fn parse(args: &[String]) -> Option<Request<'_>> {
    let (mut positional, mut stage, mut dry_run) = (Vec::new(), "all", false);
    let mut it = args.iter().map(String::as_str);
    while let Some(arg) = it.next() {
        match arg {
            "--dry-run" => dry_run = true,
            "--stage" => stage = it.next().filter(|s| !s.starts_with('-'))?,
            a if a.starts_with('-') => return None,
            a => positional.push(a),
        }
    }
    let [name, file] = positional[..] else {
        return None;
    };
    Some(Request {
        name,
        file,
        stage,
        dry_run,
    })
}

fn service() -> Result<GeoBuildService, Box<dyn std::error::Error>> {
    let (inventory, ssh) = inventory_and_ssh()?;
    let key = std::env::var("ACTSERVE_ACTESSKEY").unwrap_or_else(|_| "actesskey".to_string());
    Ok(GeoBuildService::new(
        inventory,
        Arc::new(SshHostnameProbe::new(ssh.clone())),
        Arc::new(SshRemoteShell::new(ssh.clone())),
        Arc::new(SshTerminal::new(ssh)),
        Arc::new(ActesskeySecretStore::new(key)),
    ))
}

pub async fn run_cdn_build_geo(args: &[String]) -> CliResult {
    let Some(req) = parse(args) else {
        eprintln!("{USAGE}");
        return Ok(ExitCode::from(2));
    };
    // A bad stage is refused before any server or secret is looked at.
    let stage = match GeoStage::parse(req.stage) {
        Ok(s) => s,
        Err(e) => return finish(req.name, Err(e)),
    };
    let run = match StackManifest::load(Path::new(req.file)) {
        Ok(m) => service()?.build(req.name, &m, stage, req.dry_run).await,
        Err(e) => Err(e),
    };
    finish(req.name, run)
}
