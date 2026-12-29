//! The real `StackDeployPort` for the CLI: the edge deploy with the manifest of its
//! directory (`$ACTEBLE_EDGE_DIR/deploy.toml`), the cdn deploy with `$ACTEBLE_CDN_DIR`.
//! Until `stacks.toml` (ADR-190 slice 5) names the manifests, the directory stays a variable.
use std::path::PathBuf;
use std::sync::Arc;

use crate::application::stack_deployer::ServiceStackDeploy;
use crate::{cdn_cli, edge_cli};

pub(crate) fn stack_deploy() -> Result<Arc<ServiceStackDeploy>, Box<dyn std::error::Error>> {
    Ok(Arc::new(ServiceStackDeploy::new(
        edge_cli::service()?,
        cdn_cli::service()?,
        &edge_manifest()?,
        &cdn_cli::cdn_dir()?,
    )))
}

pub(crate) fn edge_manifest() -> Result<PathBuf, Box<dyn std::error::Error>> {
    Ok(edge_dir()?.join("deploy.toml"))
}

/// The audit command of the edge manifest, or why there is none (the bootstrap's audit).
pub(crate) fn edge_audit_command() -> Result<String, String> {
    let path = edge_manifest().map_err(|e| e.to_string())?;
    crate::domain::stack_manifest::StackManifest::load(&path)
        .map(|m| crate::domain::edge_deploy::audit_command(&m))
        .map_err(|e| e.to_string())
}

fn edge_dir() -> Result<PathBuf, Box<dyn std::error::Error>> {
    Ok(std::env::var("ACTEBLE_EDGE_DIR")
        .map(PathBuf::from)
        .or_else(|_| {
            std::env::var("HOME").map(|h| PathBuf::from(h).join("Source/Acteble/acteble_edge"))
        })?)
}
