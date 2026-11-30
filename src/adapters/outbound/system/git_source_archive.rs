use std::path::{Path, PathBuf};

use async_trait::async_trait;
use tokio::process::Command;

use crate::domain::errors::DomainError;
use crate::ports::outbound::source_archive::SourceArchivePort;

/// `git -C <repo> archive --format=tar -o <dest> <commit>`.
pub struct GitSourceArchive {
    git: PathBuf,
}

impl GitSourceArchive {
    pub fn new(git: impl Into<PathBuf>) -> Self {
        Self { git: git.into() }
    }
}

#[async_trait]
impl SourceArchivePort for GitSourceArchive {
    async fn archive(&self, repo: &Path, commit: &str, dest: &Path) -> Result<(), DomainError> {
        let out = Command::new(&self.git)
            .arg("-C")
            .arg(repo)
            .args(["archive", "--format=tar", "-o"])
            .arg(dest)
            .arg(commit)
            .output()
            .await
            .map_err(|e| DomainError::ExecutionFailed {
                reason: format!("Cannot run {}", self.git.display()),
                details: Some(e.to_string()),
            })?;
        if out.status.success() {
            return Ok(());
        }
        Err(DomainError::ExecutionFailed {
            reason: format!("git archive {commit} in {}", repo.display()),
            details: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        })
    }
}
