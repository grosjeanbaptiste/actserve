//! What a stack's containers are doing: the commands `ps` and `logs` run on the server
//! (rootless Podman, Quadlet units in the user session).
use crate::domain::errors::DomainError;

/// A stack on a server: core Quadlet stacks (`acteble_<stack>-<service>`) and
/// application stacks (`actif-api.service`, `actedu.service`, `actindexer.service`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stack {
    Api,
    Cdn,
    Edge,
    Actif,
    Actedu,
    Actindexer,
}

impl Stack {
    pub fn parse(name: &str) -> Result<Self, DomainError> {
        match name {
            "api" => Ok(Self::Api),
            "cdn" => Ok(Self::Cdn),
            "edge" => Ok(Self::Edge),
            "actif" => Ok(Self::Actif),
            "actedu" => Ok(Self::Actedu),
            "actindexer" => Ok(Self::Actindexer),
            other => Err(DomainError::ValidationError(format!(
                "unknown stack {other:?}: expected api, cdn, edge, actif, actedu or actindexer"
            ))),
        }
    }

    pub fn dir(self) -> &'static str {
        match self {
            Self::Api => "/opt/acteble/api",
            Self::Cdn => "/opt/acteble/cdn",
            Self::Edge => EDGE_DIR,
            Self::Actif => "/opt/acteble/actif",
            Self::Actedu => "/opt/acteble/actedu",
            Self::Actindexer => "/opt/acteble/actindexer",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Cdn => "cdn",
            Self::Edge => "edge",
            Self::Actif => "actif",
            Self::Actedu => "actedu",
            Self::Actindexer => "actindexer",
        }
    }

    pub fn default_service(self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Cdn => "cdn_checkpoint",
            Self::Edge => "caddy",
            Self::Actif => "api",
            Self::Actedu => "actedu",
            Self::Actindexer => "actindexer",
        }
    }
}

/// A service name: letters, digits, `_`, `-`, `.`; never leading `-`.
/// Anything else could break the single quotes it is placed in.
pub fn valid_service(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

pub fn ps_command(stack: Stack) -> String {
    match stack {
        Stack::Api | Stack::Cdn | Stack::Edge => {
            format!("podman ps --filter name=acteble_{}", stack.name())
        }
        Stack::Actif => "podman ps --filter name=actif-api".to_string(),
        Stack::Actedu => "podman ps --filter name=actedu".to_string(),
        Stack::Actindexer => "systemctl --user status --no-pager actindexer.service".to_string(),
    }
}

/// What the whole server is using: cpus, load, memory, disk, and what each
/// container holds. Read-only: nothing here changes the server.
pub fn resources_command() -> &'static str {
    "echo cpus; nproc; echo load; uptime; echo memory; free -m; echo disk; df -h /; \
     echo containers; podman stats --no-stream --format '{{.Name}} {{.MemUsage}}'"
}

pub fn logs_command(stack: Stack, service: &str) -> Result<String, DomainError> {
    if !valid_service(service) {
        return Err(DomainError::ValidationError(format!(
            "invalid service name {service:?}"
        )));
    }
    let name = stack.name();
    let unit = match stack {
        Stack::Api | Stack::Cdn | Stack::Edge => {
            let service = service
                .strip_prefix(&format!("{name}_"))
                .filter(|s| !s.is_empty())
                .unwrap_or(service);
            format!("acteble_{name}-{}", service.replace('_', "-"))
        }
        Stack::Actif => {
            let service = service
                .strip_prefix("actif_")
                .or_else(|| service.strip_prefix("actif-"))
                .filter(|s| !s.is_empty())
                .unwrap_or(service);
            format!("actif-{}", service.replace('_', "-"))
        }
        Stack::Actedu | Stack::Actindexer => {
            if service == name {
                name.to_string()
            } else {
                let stripped = service
                    .strip_prefix(&format!("{name}_"))
                    .or_else(|| service.strip_prefix(&format!("{name}-")))
                    .filter(|s| !s.is_empty())
                    .unwrap_or(service);
                format!("{name}-{}", stripped.replace('_', "-"))
            }
        }
    };
    Ok(format!("journalctl --user -u {unit}.service -f -n 100"))
}

pub const EDGE_DIR: &str = "/opt/acteble/edge";
pub const EDGE_SECRET: &str = "acteble-edge-prod";
pub const EDGE_ENV_PATH: &str = "/dev/shm/acteble-edge.env";

/// What the edge says about itself, read with its env file.
pub fn edge_status_command() -> String {
    format!("cd '{EDGE_DIR}' && ./edge status --runtime podman --env-file {EDGE_ENV_PATH}")
}
