use std::path::{Path, PathBuf};

use async_trait::async_trait;

use crate::application::{
    cdn_deploy_service::CdnDeployService, edge_deploy_service::EdgeDeployService,
};
use crate::domain::{
    errors::DomainError,
    harden::{ItemOutcome, ItemReport},
    stack_manifest::StackManifest,
    stacks::DeployOutcome,
};
use crate::ports::outbound::stack_deploy::StackDeployPort;

/// The real `StackDeployPort`: `"edge"` and `"cdn"` are the deploys of their manifests, read
/// at each start. The caller (`StacksService`) already checked the host, so the
/// services run on the bare target. Any other stack is refused by name.
pub struct ServiceStackDeploy {
    edge: EdgeDeployService,
    cdn: CdnDeployService,
    edge_manifest: PathBuf,
    cdn_manifest: PathBuf,
}

impl ServiceStackDeploy {
    pub fn new(
        edge: EdgeDeployService,
        cdn: CdnDeployService,
        edge_manifest: &Path,
        cdn_manifest: &Path,
    ) -> Self {
        Self {
            edge,
            cdn,
            edge_manifest: edge_manifest.to_path_buf(),
            cdn_manifest: cdn_manifest.to_path_buf(),
        }
    }
}

/// `Started` when every step applied; otherwise the first failed step, named.
fn outcome(reports: &[ItemReport]) -> DeployOutcome {
    for r in reports {
        if let ItemOutcome::Failed(reason) = &r.outcome {
            return DeployOutcome::Unavailable(format!("{} {}: {reason}", r.step, r.item));
        }
    }
    DeployOutcome::Started
}

#[async_trait]
impl StackDeployPort for ServiceStackDeploy {
    async fn start(&self, ssh_target: &str, stack: &str) -> Result<DeployOutcome, DomainError> {
        let ran = match stack {
            "edge" => match StackManifest::load(&self.edge_manifest) {
                Ok(m) => self.edge.deploy_verified(ssh_target, &m, false).await,
                Err(e) => Err(e),
            },
            "cdn" => match StackManifest::load(&self.cdn_manifest) {
                Ok(m) => self.cdn.deploy_verified(ssh_target, &m, false).await,
                Err(e) => Err(e),
            },
            other => {
                return Ok(DeployOutcome::Unavailable(format!(
                    "{other} is not started by the bootstrap: use `actserve deploy`"
                )));
            }
        };
        Ok(match ran {
            Ok(reports) => outcome(&reports),
            // Only the local checks (manifest, files) can fail here; reported, not raised.
            Err(e) => DeployOutcome::Unavailable(e.to_string()),
        })
    }
}
