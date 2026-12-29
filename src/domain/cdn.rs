//! The CDN deploy: the commands run on the server, every value read from the stack manifest.
//! What stays here is the contract (ADR-190 point 4): the stack's `start` script runs with its
//! `.env` exported, once its units are in Quadlet's directory; the script does the rest.
pub use crate::domain::edge_deploy::{prepare_command, units_command};
use crate::domain::{errors::DomainError, stack_manifest::StackManifest};

/// Runs the manifest's `start` script from where `files` landed; a manifest without one is
/// refused before the server is touched.
pub fn start_command(m: &StackManifest) -> Result<String, DomainError> {
    let start = m.start.as_deref().ok_or_else(|| {
        DomainError::ValidationError(format!(
            "{}: no start script (key `start`)",
            m.source.display()
        ))
    })?;
    Ok(format!(
        "set -a && . {} && set +a && sh '{}/{start}'",
        m.env_path, m.remote_dir
    ))
}
