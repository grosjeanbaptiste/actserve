//! The real `StackDeployPort` for the CLI: the edge and cdn deploys with the manifests of their
//! directories (`$ACTEBLE_EDGE_DIR/deploy.toml`, `$ACTEBLE_CDN_DIR/deploy.toml`).
//! Until `stacks.toml` (ADR-190 slice 5) names the manifests, the directory stays a variable.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::application::stack_deployer::ServiceStackDeploy;
use crate::domain::stack_manifest::StackManifest;
use crate::{cdn_cli, edge_cli};

/// The deploy port with the edge of `edge_manifest`.
pub(crate) fn stack_deploy(
    edge_manifest: &Path,
) -> Result<Arc<ServiceStackDeploy>, Box<dyn std::error::Error>> {
    Ok(Arc::new(ServiceStackDeploy::new(
        edge_cli::service()?,
        cdn_cli::service()?,
        edge_manifest,
        &stack_dir("ACTEBLE_CDN_DIR", "acteble_cdn")?.join("deploy.toml"),
    )))
}

/// The manifest at `path`, or why it could not be read: the edge step reports the reason.
pub(crate) fn read_manifest(path: &Path) -> Result<StackManifest, String> {
    StackManifest::load(path).map_err(|e| e.to_string())
}

pub(crate) fn edge_manifest() -> Result<PathBuf, Box<dyn std::error::Error>> {
    Ok(stack_dir("ACTEBLE_EDGE_DIR", "acteble_edge")?.join("deploy.toml"))
}

/// The audit command of the edge manifest, or why there is none (the bootstrap's audit).
pub(crate) fn edge_audit_command() -> Result<String, String> {
    let path = edge_manifest().map_err(|e| e.to_string())?;
    read_manifest(&path).map(|m| crate::domain::edge_deploy::audit_command(&m))
}

/// `$var`, else `~/Source/Acteble/<repo>`.
fn stack_dir(var: &str, repo: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    Ok(std::env::var(var).map(PathBuf::from).or_else(|_| {
        std::env::var("HOME").map(|h| PathBuf::from(h).join("Source/Acteble").join(repo))
    })?)
}
