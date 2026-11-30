use std::path::Path;

use async_trait::async_trait;

use crate::domain::errors::DomainError;

/// Writes the files of `commit` of the git repository `repo` (tracked files only: no worktree
/// changes, no ignored files) as a tar to the new local file `dest`.
#[async_trait]
pub trait SourceArchivePort: Send + Sync {
    async fn archive(&self, repo: &Path, commit: &str, dest: &Path) -> Result<(), DomainError>;
}
