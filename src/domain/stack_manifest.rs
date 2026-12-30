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
    /// The main systemd user unit of the stack, without `.service` (edge: its Caddy).
    pub service: Option<String>,
    /// The Podman network the stack owns.
    pub network: Option<String>,
    /// Where backups go, relative to `$HOME`.
    pub backup_dir: Option<String>,
    /// The script run on the server once the files and units are in place, relative to
    /// `remote_dir` (the cdn: its secret, its restart).
    pub start: Option<String>,
    /// The script of the stack's one-shot job, same rules as `start` (the cdn: its geo build).
    pub build: Option<String>,
    /// The env keys the `.env` must set, non-empty, before the server is touched.
    pub required: Vec<String>,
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
    service: Option<String>,
    network: Option<String>,
    backup_dir: Option<String>,
    start: Option<String>,
    build: Option<String>,
    #[serde(default)]
    required: Vec<String>,
}

/// A unit or network name goes into shell commands: `[A-Za-z0-9_.-]`, never a leading `-`.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Relative to `$HOME`, without `..`: a backup never lands outside the home.
fn valid_backup_dir(dir: &str) -> bool {
    let path = Path::new(dir);
    !dir.is_empty()
        && path.is_relative()
        && path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// Inside `remote_dir` and quotable as is: a relative path of `[A-Za-z0-9_.-/]`.
fn valid_start(path: &str) -> bool {
    valid_backup_dir(path)
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'))
}

/// An env key as the `.env` names it: `[A-Z0-9_]`, not empty.
fn valid_env_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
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
        let bad = |what: String| {
            Err(DomainError::ValidationError(format!(
                "{}: {what}",
                source.display()
            )))
        };
        for (key, value) in [("service", &raw.service), ("network", &raw.network)] {
            if let Some(v) = value.as_deref().filter(|v| !valid_name(v)) {
                return bad(format!("invalid {key} {v:?}"));
            }
        }
        if let Some(d) = raw.backup_dir.as_deref().filter(|d| !valid_backup_dir(d)) {
            return bad(format!(
                "invalid backup_dir {d:?}: relative to $HOME, no `..`"
            ));
        }
        for (key, value) in [("start", &raw.start), ("build", &raw.build)] {
            if let Some(s) = value.as_deref().filter(|s| !valid_start(s)) {
                return bad(format!(
                    "invalid {key} {s:?}: relative to remote_dir, no `..`, no quote or space"
                ));
            }
        }
        if let Some(k) = raw.required.iter().find(|k| !valid_env_key(k)) {
            return bad(format!("invalid required key {k:?}: `[A-Z0-9_]`"));
        }
        let base = source.parent().unwrap_or(Path::new("."));
        Ok(Self {
            name: raw.name,
            remote_dir: raw.remote_dir,
            files: raw.files.iter().map(|f| base.join(f)).collect(),
            units: raw.units,
            image: raw.image,
            secret: raw.secret,
            env_path: raw.env_path,
            service: raw.service,
            network: raw.network,
            backup_dir: raw.backup_dir,
            start: raw.start,
            build: raw.build,
            required: raw.required,
            source: source.to_path_buf(),
        })
    }
}
