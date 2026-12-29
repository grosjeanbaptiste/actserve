use std::path::PathBuf;

use async_trait::async_trait;
use tokio::process::Command;

use super::spawn_retry::retry_busy;
use crate::domain::{
    errors::DomainError,
    fleet_audit::{AuditReport, AuditVerdict},
};
use crate::ports::outbound::edge_audit::EdgeAuditPort;

/// Runs `ssh -o BatchMode=yes -- <target> <command>`, the command being
/// `edge_deploy::audit_command` of the edge manifest: exit 0 is conforming, 1 a deviation,
/// any other status is unreadable. Without a command (the manifest could not be read), every
/// audit is unreadable, with that reason, and ssh is not run.
pub struct SshEdgeAudit {
    ssh: PathBuf,
    command: Result<String, String>,
}

impl SshEdgeAudit {
    pub fn new(ssh: impl Into<PathBuf>, command: Result<String, String>) -> Self {
        Self {
            ssh: ssh.into(),
            command,
        }
    }
}

#[async_trait]
impl EdgeAuditPort for SshEdgeAudit {
    async fn audit(&self, ssh_target: &str) -> Result<AuditReport, DomainError> {
        let command = match &self.command {
            Ok(command) => command,
            Err(reason) => {
                return Ok(AuditReport {
                    verdict: AuditVerdict::Unreadable {
                        reason: reason.clone(),
                    },
                    output: String::new(),
                });
            }
        };
        let out = retry_busy(|| {
            Command::new(&self.ssh)
                .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=10"])
                .args(["--", ssh_target, command])
                .output()
        })
        .await
        .map_err(|e| DomainError::ExecutionFailed {
            reason: format!("Cannot run {}", self.ssh.display()),
            details: Some(e.to_string()),
        })?;
        let verdict = match out.status.code() {
            Some(0) => AuditVerdict::Conforming,
            Some(1) => AuditVerdict::Deviation,
            _ => AuditVerdict::Unreadable {
                reason: format!(
                    "ssh {ssh_target} failed ({}): {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
            },
        };
        Ok(AuditReport {
            verdict,
            output: String::from_utf8_lossy(&out.stdout).into_owned(),
        })
    }
}
