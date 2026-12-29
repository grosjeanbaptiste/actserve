//! The edge and the stacks of a server (steps 4 and 5 of the bootstrap).
use crate::domain::errors::DomainError;

/// The names come from a manifest, which checks them (`[A-Za-z0-9_.-]`).
pub fn network_check(network: &str) -> String {
    format!("podman network exists {network}")
}

/// A network declared as a Quadlet `.network` unit: starting it creates the network.
pub fn network_apply(network: &str) -> String {
    format!("systemctl --user start {network}-network.service")
}

pub fn unit_active(service: &str) -> String {
    format!("systemctl --user is-active --quiet {service}.service")
}

/// A stack this code knows: what `stacks.txt` may name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stack {
    /// The object store and its checkpoint (`acteble_cdn`).
    Cdn,
    /// The platform API: no running check, its deploy is frozen.
    Api,
    /// The Actif API (`actserve actif-deploy`).
    Actif,
    /// The Actedu site.
    Actedu,
    /// The read-only Actindexer API, binary dropped on the host.
    Actindexer,
}

impl Stack {
    const ALL: [Stack; 5] = [
        Stack::Cdn,
        Stack::Api,
        Stack::Actif,
        Stack::Actedu,
        Stack::Actindexer,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Stack::Cdn => "cdn",
            Stack::Api => "api",
            Stack::Actif => "actif",
            Stack::Actedu => "actedu",
            Stack::Actindexer => "actindexer",
        }
    }

    fn parse(name: &str) -> Option<Stack> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Succeeds when the user units of the stack are active; `None` for a
    /// stack that has no check and so can only be held.
    pub fn running_check(self) -> Option<&'static str> {
        match self {
            Stack::Cdn => Some(
                "systemctl --user is-active --quiet acteble_cdn-minio.service && systemctl --user is-active --quiet acteble_cdn-checkpoint.service",
            ),
            Stack::Api => None,
            Stack::Actif => Some("systemctl --user is-active --quiet actif-api.service"),
            Stack::Actedu => Some("systemctl --user is-active --quiet actedu.service"),
            Stack::Actindexer => Some("systemctl --user is-active --quiet actindexer.service"),
        }
    }
}

/// Result of asking for a stack or the edge to be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeployOutcome {
    Started,
    /// Could not be started; the reason is shown to the operator.
    Unavailable(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackMode {
    /// Started when it is not running.
    Run,
    /// Named and left alone.
    Held,
}

/// One line of `servers/<name>/stacks.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredStack {
    pub stack: Stack,
    pub mode: StackMode,
}

/// The stacks of `servers/<name>/stacks.txt` (`NAME|MODE`), in file order.
/// NAME is a [`Stack`] this code knows, MODE is `run` or `held`; a stack
/// without a running check (`api`, whose deploy is frozen) can only be held. The edge is step 4, not a stack. Every problem is reported in one
/// pass as `<file>:<line>: …`.
pub fn parse_stacks(file: &str, text: &str) -> Result<Vec<DeclaredStack>, DomainError> {
    let mut stacks = Vec::new();
    let mut problems = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = i + 1;
        let parsed = line.split_once('|').and_then(|(name, mode)| {
            let mode = match mode {
                "run" => StackMode::Run,
                "held" => StackMode::Held,
                _ => return None,
            };
            Some((Stack::parse(name)?, mode))
        });
        match parsed {
            None => problems.push(format!(
                "{file}:{at}: \"{line}\" must be NAME|MODE, NAME one of {} (the edge is step 4), MODE run or held",
                Stack::ALL.map(Stack::name).join(", ")
            )),
            Some((stack, StackMode::Run)) if stack.running_check().is_none() => problems.push(format!(
                "{file}:{at}: {} can only be held: it has no running check and its deploy is frozen until the test suites are green",
                stack.name()
            )),
            Some((stack, mode)) => stacks.push(DeclaredStack { stack, mode }),
        }
    }
    if problems.is_empty() {
        Ok(stacks)
    } else {
        Err(DomainError::ValidationError(problems.join("\n")))
    }
}
