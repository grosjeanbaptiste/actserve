//! ADR-190: a stack describes its deploy in `deploy.toml`, at the root of its repository.
//! actserve keeps only the how; every name, path, image and secret of the stack is read here.
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::domain::errors::DomainError;

/// One stack's manifest. `files` are made absolute against the manifest's directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackManifest {
    pub name: String,
    /// Where the files go on the server.
    pub remote_dir: String,
    pub files: Vec<PathBuf>,
    /// The directory, among `files`, whose units go to systemd (`.socket`) or Quadlet.
    pub units: String,
    pub image: String,
    /// The secret store entry holding the stack's `.env`.
    pub secret: String,
    /// The tmpfs path the `.env` passes through on the server.
    pub env_path: String,
    /// The manifest file itself, named in every error.
    pub source: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    name: String,
    remote_dir: String,
    files: Vec<String>,
    units: String,
    image: String,
    secret: String,
    env_path: String,
}

impl StackManifest {
    pub fn load(path: &Path) -> Result<Self, DomainError> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            DomainError::ValidationError(format!("cannot read {}: {e}", path.display()))
        })?;
        Self::parse(&text, path)
    }

    /// `source` is the manifest's path: the files are relative to its directory.
    pub fn parse(text: &str, source: &Path) -> Result<Self, DomainError> {
        let raw: Raw = toml::from_str(text).map_err(|e| {
            DomainError::ValidationError(format!("{}: {}", source.display(), e.message()))
        })?;
        let base = source.parent().unwrap_or(Path::new("."));
        Ok(Self {
            name: raw.name,
            remote_dir: raw.remote_dir,
            files: raw.files.iter().map(|f| base.join(f)).collect(),
            units: raw.units,
            image: raw.image,
            secret: raw.secret,
            env_path: raw.env_path,
            source: source.to_path_buf(),
        })
    }
}
