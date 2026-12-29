use std::sync::Arc;

use crate::application::{
    fleet_status_service::probe_status,
    harden_service::HardenRun,
    item_runner::{Cmd, check_apply, find_host, push},
};
use crate::domain::{
    errors::DomainError,
    fleet::{FleetHost, HostStatus},
    harden::{ItemOutcome, ItemReport},
    stack_manifest::StackManifest,
    stacks::{self, DeployOutcome, StackMode, parse_stacks},
};
use crate::ports::outbound::{
    declared_data::DeclaredDataPort, hostname_probe::HostnameProbePort,
    remote_shell::RemoteShellPort, server_inventory::ServerInventoryPort,
    stack_deploy::StackDeployPort,
};

/// A key the edge step needs, or the error naming it and the manifest.
fn required<'a>(m: &StackManifest, v: &'a Option<String>, key: &str) -> Result<&'a str, String> {
    v.as_deref()
        .ok_or_else(|| format!("{}: no `{key}` key", m.source.display()))
}

/// Steps 4 and 5 of the bootstrap: the edge (shared network, Caddy) and the
/// declared stacks. Same contract as `HardenService`; what a step starts, the
/// `StackDeployPort` starts.
pub struct StacksService {
    inventory: Arc<dyn ServerInventoryPort>,
    probe: Arc<dyn HostnameProbePort>,
    data: Arc<dyn DeclaredDataPort>,
    shell: Arc<dyn RemoteShellPort>,
    deploy: Arc<dyn StackDeployPort>,
    /// The edge manifest (network and Caddy unit), or why it could not be read.
    edge: Result<StackManifest, String>,
}

impl StacksService {
    pub fn new(
        inventory: Arc<dyn ServerInventoryPort>,
        probe: Arc<dyn HostnameProbePort>,
        data: Arc<dyn DeclaredDataPort>,
        shell: Arc<dyn RemoteShellPort>,
        deploy: Arc<dyn StackDeployPort>,
        edge: Result<StackManifest, String>,
    ) -> Self {
        Self {
            inventory,
            probe,
            data,
            shell,
            deploy,
            edge,
        }
    }

    /// The edge's network and Caddy unit, or why there are none.
    fn edge_names(&self) -> Result<(&str, &str), String> {
        let m = self.edge.as_ref().map_err(Clone::clone)?;
        Ok((
            required(m, &m.network, "network")?,
            required(m, &m.service, "service")?,
        ))
    }

    /// The host, once it answered as expected; otherwise the refusal.
    async fn host(&self, name: &str) -> Result<Result<FleetHost, HostStatus>, DomainError> {
        let host = find_host(&*self.inventory, name).await?;
        Ok(match probe_status(&*self.probe, &host).await {
            HostStatus::Ok => Ok(host),
            refused => Err(refused),
        })
    }

    /// Check; when it fails, start `stack` through the deploy port.
    async fn start_item(
        &self,
        target: &str,
        check: &str,
        stack: &str,
        dry_run: bool,
    ) -> Result<ItemOutcome, DomainError> {
        if self.shell.run(target, check, None).await?.code == Some(0) {
            return Ok(ItemOutcome::Ok);
        }
        if dry_run {
            return Ok(ItemOutcome::WouldApply);
        }
        Ok(match self.deploy.start(target, stack).await? {
            DeployOutcome::Started => ItemOutcome::Applied,
            DeployOutcome::Unavailable(reason) => ItemOutcome::Failed(reason),
        })
    }

    /// Step 4: the shared network, then the Caddy container.
    pub async fn edge(&self, name: &str, dry_run: bool) -> Result<HardenRun, DomainError> {
        let host = match self.host(name).await? {
            Ok(host) => host,
            Err(refused) => return Ok(HardenRun::Refused(refused)),
        };
        let t = host.ssh_target();
        let mut items = Vec::new();
        let (network, service) = match self.edge_names() {
            Ok(names) => names,
            Err(why) => {
                push(&mut items, "edge", "network", ItemOutcome::Failed(why));
                return Ok(HardenRun::Done(items));
            }
        };
        let (check, apply) = (
            stacks::network_check(network),
            stacks::network_apply(network),
        );
        let net = check_apply(
            &*self.shell,
            t,
            Cmd(&check, None),
            Cmd(&apply, None),
            dry_run,
        )
        .await?;
        if push(&mut items, "edge", "network", net) {
            let caddy = self
                .start_item(t, &stacks::unit_active(service), "edge", dry_run)
                .await?;
            push(&mut items, "edge", "caddy", caddy);
        }
        Ok(HardenRun::Done(items))
    }

    /// Step 5: the declared stacks in file order. A held stack is named and
    /// left alone; one to run is started only when it is not running.
    pub async fn stacks(&self, name: &str, dry_run: bool) -> Result<HardenRun, DomainError> {
        let find = find_host(&*self.inventory, name).await?;
        let declared = parse_stacks("stacks.txt", &self.data.read(name, "stacks.txt").await?)?;
        let host = match probe_status(&*self.probe, &find).await {
            HostStatus::Ok => find,
            refused => return Ok(HardenRun::Refused(refused)),
        };
        let mut items = Vec::new();
        for stack in declared {
            let item = stack.stack.name();
            let check = match (stack.mode, stack.stack.running_check()) {
                (StackMode::Run, Some(check)) => check,
                // `parse_stacks` lets only a stack with a check run.
                _ => {
                    items.push(ItemReport {
                        step: "stacks",
                        item,
                        outcome: ItemOutcome::Held,
                    });
                    continue;
                }
            };
            let o = self
                .start_item(host.ssh_target(), check, item, dry_run)
                .await?;
            if !push(&mut items, "stacks", item, o) {
                break;
            }
        }
        Ok(HardenRun::Done(items))
    }
}
