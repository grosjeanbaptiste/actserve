//! `DeployService`: deploy and rollback of the API, with every port faked.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

mod common;

use actserve::application::deploy_service::DeployService;
use actserve::application::harden_service::{HardenRun, exit_code, render};
use actserve::domain::{
    errors::DomainError,
    fleet::{FleetHost, HostStatus},
    harden::ItemOutcome,
    secret::SecretValue,
    stack_manifest::StackManifest,
};
use actserve::ports::outbound::{
    hostname_probe::HostnameProbePort,
    remote_copy::RemoteCopyPort,
    remote_shell::{RemoteOutput, RemoteShellPort},
    secret_store::SecretStorePort,
    server_inventory::ServerInventoryPort,
};

#[derive(Default)]
struct Log(Mutex<Vec<String>>);
impl Log {
    fn push(&self, s: String) {
        self.0.lock().unwrap().push(s);
    }
    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

struct Inventory;
#[async_trait]
impl ServerInventoryPort for Inventory {
    async fn hosts(&self) -> Result<Vec<FleetHost>, DomainError> {
        Ok(vec![FleetHost::new("a", "ta", "h1").unwrap()])
    }
}
struct Probe(&'static str);
#[async_trait]
impl HostnameProbePort for Probe {
    async fn hostname(&self, _: &str) -> Result<String, DomainError> {
        Ok(self.0.into())
    }
}
struct Shell(Arc<Log>, Vec<(&'static str, i32)>);
#[async_trait]
impl RemoteShellPort for Shell {
    async fn run(&self, t: &str, c: &str, i: Option<&str>) -> Result<RemoteOutput, DomainError> {
        self.0.push(format!("shell {t} [{}] {c}", i.unwrap_or("-")));
        let code = self
            .1
            .iter()
            .find(|(p, _)| c.contains(p))
            .map_or(0, |(_, r)| *r);
        Ok(RemoteOutput {
            code: Some(code),
            stdout: String::new(),
            stderr: "boom".into(),
        })
    }
}
struct Copy(Arc<Log>, Vec<PathBuf>, i32);
#[async_trait]
impl RemoteCopyPort for Copy {
    async fn missing(&self, _: &[PathBuf]) -> Vec<PathBuf> {
        self.1.clone()
    }
    async fn copy(&self, t: &str, f: &[PathBuf], d: &str) -> Result<RemoteOutput, DomainError> {
        let names: Vec<_> = f
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy())
            .collect();
        self.0.push(format!("copy {t} {} -> {d}", names.join(",")));
        Ok(RemoteOutput {
            code: Some(self.2),
            stdout: String::new(),
            stderr: "scp boom".into(),
        })
    }
}
struct Store(Arc<Log>, Vec<&'static str>, String);
#[async_trait]
impl SecretStorePort for Store {
    async fn get(&self, n: &str) -> Result<SecretValue, DomainError> {
        self.0.push(format!("secret {n}"));
        if self.1.contains(&n) {
            return Err(DomainError::ExecutionFailed {
                reason: format!("{n} locked"),
                details: None,
            });
        }
        if n == "demo-api-prod" {
            return Ok(SecretValue::new(self.2.clone()));
        }
        Ok(SecretValue::new(format!("value-of-{n}")))
    }
}

struct Opts {
    host: &'static str,
    shell: Vec<(&'static str, i32)>,
    missing: Vec<PathBuf>,
    copy_rc: i32,
    locked: Vec<&'static str>,
    env: String,
}
fn opts() -> Opts {
    Opts {
        host: "h1",
        shell: vec![],
        missing: vec![],
        copy_rc: 0,
        locked: vec![],
        env: common::full_api_env(),
    }
}
fn service(o: Opts) -> (DeployService, Arc<Log>) {
    let log = Arc::new(Log::default());
    let s = DeployService::new(
        Arc::new(Inventory),
        Arc::new(Probe(o.host)),
        Arc::new(Shell(log.clone(), o.shell)),
        Arc::new(Copy(log.clone(), o.missing, o.copy_rc)),
        Arc::new(Store(log.clone(), o.locked, o.env)),
    );
    (s, log)
}
fn m() -> StackManifest {
    common::api_manifest()
}
fn items(run: &HardenRun) -> Vec<(&'static str, ItemOutcome)> {
    match run {
        HardenRun::Done(v) => v.iter().map(|i| (i.item, i.outcome.clone())).collect(),
        HardenRun::Refused(s) => panic!("refused {s:?}"),
    }
}

#[tokio::test]
async fn a_deploy_reads_both_secrets_prepares_copies_installs_restarts_and_cleans_up() {
    let (s, log) = service(opts());
    let run = s.deploy("a", &m(), false).await.unwrap();
    assert_eq!(
        items(&run),
        [
            ("prepare", ItemOutcome::Applied),
            ("copy", ItemOutcome::Applied),
            ("units", ItemOutcome::Applied),
            ("restart", ItemOutcome::Applied)
        ]
    );
    assert_eq!(exit_code(&run), 0);
    let l = log.all();
    assert_eq!(l[0], "secret ghcr-read-packages");
    assert_eq!(l[1], "secret demo-api-prod");
    assert!(
        l[2].starts_with("shell ta [-] mkdir -p '/srv/demo/api'"),
        "{}",
        l[2]
    );
    assert_eq!(l[3], "copy ta quadlet,deploy -> /srv/demo/api");
    assert!(
        l[4].starts_with("shell ta [-] for f in '/srv/demo/api/quadlet'/*"),
        "{}",
        l[4]
    );
    assert_eq!(
        l[5],
        format!(
            "shell ta [{}] umask 077 && cat > '/dev/shm/demo-api.env'",
            common::full_api_env()
        )
    );
    assert!(
        l[6].starts_with("shell ta [value-of-ghcr-read-packages] podman login ghcr.io"),
        "{}",
        l[6]
    );
    assert!(
        l[6].contains(
            "set -a && . /dev/shm/demo-api.env && set +a && sh '/srv/demo/api/deploy/start.sh'"
        ),
        "{}",
        l[6]
    );
    assert_eq!(l[7], "shell ta [-] rm -f '/dev/shm/demo-api.env'");
    assert_eq!(l.len(), 8);
}

#[tokio::test]
async fn a_dry_run_touches_nothing_and_reads_no_secret() {
    let (s, log) = service(opts());
    let run = s.deploy("a", &m(), true).await.unwrap();
    assert_eq!(
        items(&run),
        [
            ("prepare", ItemOutcome::WouldApply),
            ("copy", ItemOutcome::WouldApply),
            ("units", ItemOutcome::WouldApply),
            ("restart", ItemOutcome::WouldApply)
        ]
    );
    assert!(log.all().is_empty());
    assert_eq!(
        render("a", &run),
        "deploy prepare   would apply\ndeploy copy      would apply\ndeploy units     would apply\ndeploy restart   would apply\n"
    );
}

#[tokio::test]
async fn a_missing_local_file_is_a_validation_error_naming_the_manifest_in_both_modes() {
    for dry in [false, true] {
        let (s, log) = service(Opts {
            missing: vec!["/src/api/server/quadlet".into()],
            ..opts()
        });
        let e = s.deploy("a", &m(), dry).await.unwrap_err();
        assert!(
            matches!(&e, DomainError::ValidationError(m) if m.contains("/src/api/server/quadlet") && m.contains("/src/api/deploy.toml")),
            "{e:?}"
        );
        assert!(log.all().is_empty());
    }
}

#[tokio::test]
async fn an_env_without_a_required_key_stops_before_the_server_is_touched() {
    let (s, log) = service(Opts {
        env: common::full_api_env()
            .replace("TURNSTILE_SECRET=v\n", "")
            .replace("LIVEKIT_URL=v\n", ""),
        ..opts()
    });
    let run = s.deploy("a", &m(), false).await.unwrap();
    let it = items(&run);
    assert!(
        matches!(&it[0], ("secrets", ItemOutcome::Failed(m))
            if m.contains("demo-api-prod") && m.contains("TURNSTILE_SECRET") && m.contains("LIVEKIT_URL")),
        "{it:?}"
    );
    assert_eq!((it.len(), exit_code(&run)), (1, 1));
    assert!(
        !log.all()
            .iter()
            .any(|l| l.starts_with("shell") || l.starts_with("copy"))
    );
}

#[tokio::test]
async fn a_failed_prepare_stops_before_the_copy() {
    let (s, log) = service(Opts {
        shell: vec![("mkdir", 1)],
        ..opts()
    });
    let run = s.deploy("a", &m(), false).await.unwrap();
    let it = items(&run);
    assert!(
        matches!(&it[0], ("prepare", ItemOutcome::Failed(_))),
        "{it:?}"
    );
    assert_eq!((it.len(), exit_code(&run)), (1, 1));
    assert!(!log.all().iter().any(|l| l.starts_with("copy")));
}

#[tokio::test]
async fn a_failed_copy_stops_before_any_secret_reaches_the_server() {
    let (s, log) = service(Opts {
        copy_rc: 1,
        ..opts()
    });
    let run = s.deploy("a", &m(), false).await.unwrap();
    let it = items(&run);
    assert!(
        matches!(&it[1], ("copy", ItemOutcome::Failed(m)) if m.contains("scp boom")),
        "{it:?}"
    );
    assert_eq!((it.len(), exit_code(&run)), (2, 1));
    assert!(!log.all().iter().any(|l| l.contains("cat >")));
}

#[tokio::test]
async fn a_failed_restart_is_reported_and_the_env_file_is_still_removed() {
    let (s, log) = service(Opts {
        shell: vec![("podman login", 5)],
        ..opts()
    });
    let run = s.deploy("a", &m(), false).await.unwrap();
    let it = items(&run);
    assert!(
        matches!(&it[3], ("restart", ItemOutcome::Failed(m)) if m.contains("exit 5")),
        "{it:?}"
    );
    assert_eq!(exit_code(&run), 1);
    assert!(
        log.all()
            .last()
            .unwrap()
            .contains("rm -f '/dev/shm/demo-api.env'")
    );
}

#[tokio::test]
async fn a_locked_secret_fails_before_anything_is_copied() {
    for locked in ["ghcr-read-packages", "demo-api-prod"] {
        let (s, log) = service(Opts {
            locked: vec![locked],
            ..opts()
        });
        let run = s.deploy("a", &m(), false).await.unwrap();
        let it = items(&run);
        assert!(
            matches!(&it[0], ("secrets", ItemOutcome::Failed(m)) if m.contains("locked")),
            "{it:?}"
        );
        assert_eq!(exit_code(&run), 1);
        assert!(
            !log.all()
                .iter()
                .any(|l| l.starts_with("copy") || l.starts_with("shell"))
        );
    }
}

#[tokio::test]
async fn the_wrong_host_is_refused_and_nothing_runs() {
    let (s, log) = service(Opts {
        host: "other",
        ..opts()
    });
    for run in [
        s.deploy("a", &m(), false).await.unwrap(),
        s.rollback("a", &m(), "previous", false).await.unwrap(),
    ] {
        assert!(matches!(
            run,
            HardenRun::Refused(HostStatus::WrongHost { .. })
        ));
        assert_eq!(exit_code(&run), 3);
    }
    assert!(log.all().is_empty());
}

#[tokio::test]
async fn an_unknown_server_is_not_found() {
    let (s, _) = service(opts());
    assert!(matches!(
        s.deploy("zz", &m(), false).await.unwrap_err(),
        DomainError::NotFound { .. }
    ));
}

#[tokio::test]
async fn a_rollback_retags_and_restarts_with_only_the_ghcr_secret() {
    let (s, log) = service(opts());
    let run = s.rollback("a", &m(), "sha-abc", false).await.unwrap();
    assert_eq!(items(&run), [("restart", ItemOutcome::Applied)]);
    let l = log.all();
    assert_eq!(l[0], "secret ghcr-read-packages");
    assert!(
        l[1].starts_with("shell ta [value-of-ghcr-read-packages] podman login ghcr.io"),
        "{}",
        l[1]
    );
    assert!(l[1].contains("podman pull registry.example/demo_api:sha-abc"));
    assert_eq!(l.len(), 2, "no env file, no copy: {l:?}");
    assert_eq!(render("a", &run), "rollback restart   applied\n");
}

#[tokio::test]
async fn a_failed_rollback_and_a_locked_ghcr_secret_are_reported() {
    let (s, _) = service(Opts {
        shell: vec![("podman login", 4)],
        ..opts()
    });
    let run = s.rollback("a", &m(), "previous", false).await.unwrap();
    assert!(matches!(&items(&run)[0], ("restart", ItemOutcome::Failed(m)) if m.contains("exit 4")));
    assert_eq!(exit_code(&run), 1);
    let (s, log) = service(Opts {
        locked: vec!["ghcr-read-packages"],
        ..opts()
    });
    let run = s.rollback("a", &m(), "previous", false).await.unwrap();
    assert!(matches!(&items(&run)[0], ("secrets", ItemOutcome::Failed(m)) if m.contains("locked")));
    assert!(!log.all().iter().any(|l| l.starts_with("shell")));
}

#[tokio::test]
async fn a_rollback_dry_run_and_a_bad_tag_touch_nothing() {
    let (s, log) = service(opts());
    let run = s.rollback("a", &m(), "previous", true).await.unwrap();
    assert_eq!(items(&run), [("restart", ItemOutcome::WouldApply)]);
    let e = s.rollback("a", &m(), "x y", false).await.unwrap_err();
    assert!(matches!(e, DomainError::ValidationError(_)));
    assert!(log.all().is_empty());
}

#[tokio::test]
async fn a_failed_unit_install_stops_before_any_secret_reaches_the_server() {
    let (s, log) = service(Opts {
        shell: vec![("for f in", 1)],
        ..opts()
    });
    let run = s.deploy("a", &m(), false).await.unwrap();
    let it = items(&run);
    assert!(
        matches!(&it[2], ("units", ItemOutcome::Failed(_))),
        "{it:?}"
    );
    assert_eq!((it.len(), exit_code(&run)), (3, 1));
    assert!(!log.all().iter().any(|l| l.contains("cat >")));
}

#[tokio::test]
async fn a_manifest_without_a_start_script_is_refused_in_both_modes_and_runs_nothing() {
    let text = common::API_MANIFEST.replace("start = \"deploy/start.sh\"\n", "");
    let manifest =
        StackManifest::parse(&text, std::path::Path::new("/src/api/deploy.toml")).unwrap();
    for dry in [false, true] {
        let (s, log) = service(opts());
        let e = s.deploy("a", &manifest, dry).await.unwrap_err();
        assert!(
            matches!(&e, DomainError::ValidationError(t) if t.contains("start")),
            "{e:?}"
        );
        assert!(log.all().is_empty());
    }
}

#[tokio::test]
async fn a_rollback_without_a_service_is_refused_and_touches_nothing() {
    let text = common::API_MANIFEST.replace("service = \"demo_api-api\"\n", "");
    let manifest =
        StackManifest::parse(&text, std::path::Path::new("/src/api/deploy.toml")).unwrap();
    let (s, log) = service(opts());
    let e = s
        .rollback("a", &manifest, "previous", false)
        .await
        .unwrap_err();
    assert!(matches!(e, DomainError::ValidationError(_)), "{e:?}");
    assert!(log.all().is_empty());
}
