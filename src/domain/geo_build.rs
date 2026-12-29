//! The geo build on the CDN host: stages and the commands run on the server, every value read
//! from the stack manifest. What stays here is the contract (ADR-190 point 4): the manifest's
//! `build` script answers `start STAGE` (env exported, ghcr login done) and `follow` (attached,
//! exits with the build's code).
use crate::domain::{errors::DomainError, stack_manifest::StackManifest};

/// The secret key that signs the geo manifest; a build without it is refused.
pub const SIGNING_KEY: &str = "CDN_MANIFEST_SIGNING_KEY";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeoStage {
    Catalog,
    Tree,
    Publish,
    All,
}

impl GeoStage {
    pub fn parse(s: &str) -> Result<Self, DomainError> {
        match s {
            "catalog" => Ok(Self::Catalog),
            "tree" => Ok(Self::Tree),
            "publish" => Ok(Self::Publish),
            "all" => Ok(Self::All),
            other => Err(DomainError::ValidationError(format!(
                "cdn-build-geo: stage {other:?} must be catalog|tree|publish|all"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Catalog => "catalog",
            Self::Tree => "tree",
            Self::Publish => "publish",
            Self::All => "all",
        }
    }
}

/// The manifest's build script, or a refusal naming the manifest.
fn build_script(m: &StackManifest) -> Result<String, DomainError> {
    let build = m.build.as_deref().ok_or_else(|| {
        DomainError::ValidationError(format!(
            "{}: no build script (key `build`)",
            m.source.display()
        ))
    })?;
    Ok(format!("sh '{}/{build}'", m.remote_dir))
}

/// Starts the build detached; the stage is one of four words, the env comes from the tmpfs.
pub fn build_command(m: &StackManifest, stage: GeoStage) -> Result<String, DomainError> {
    Ok(format!(
        "set -a && . {} && set +a && {} start {}",
        m.env_path,
        build_script(m)?,
        stage.as_str()
    ))
}

/// Streams the build's logs to the terminal; its exit code is the build's.
pub fn follow_command(m: &StackManifest) -> Result<String, DomainError> {
    Ok(format!("{} follow", build_script(m)?))
}

/// True when `env` (KEY=VALUE lines) sets `key` to a non-empty value.
pub fn env_has_value(env: &str, key: &str) -> bool {
    env.lines()
        .filter_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .any(|v| !v.is_empty())
}
