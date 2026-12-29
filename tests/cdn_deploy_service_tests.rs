//! `CdnDeployService`: the CDN deploy, every port faked.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use actserve::application::cdn_deploy_service::CdnDeployService;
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
struct Copy(Arc<Log>, Vec<PathBuf>, i32, Option<&'static str>);
#[async_trait]
impl RemoteCopyPort for Copy {
    async fn missing(&self, _: &[PathBuf]) -> Vec<PathBuf> {
        self.1.clone()
    }
    async fn copy(&self, t: &str, f: &[PathBuf], d: &str) -> Result<RemoteOutput, DomainError> {
        let names: Vec<_> = f.iter().map(|p| p.display().to_string()).collect();
        self.0.push(format!("copy {t} {} -> {d}", names.join(",")));
        let code = if self.3.is_some_and(|only| d == only) {
            1
        } else {
            self.2
        };
        Ok(RemoteOutput {
            code: Some(code),
            stdout: String::new(),
            stderr: "scp boom".into(),
        })
    }
}
struct Store(Arc<Log>, Vec<&'static str>);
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
        Ok(SecretValue::new(format!("value-of-{n}")))
    }
}

struct Opts {
    host: &'static str,
    shell: Vec<(&'static str, i32)>,
    missing: Vec<PathBuf>,
    copy_rc: i32,
    copy_fail_dest: Option<&'static str>,
    locked: Vec<&'static str>,
}
fn opts() -> Opts {
    Opts {
        host: "h1",
        shell: vec![],
        missing: vec![],
        copy_rc: 0,
        copy_fail_dest: None,
        locked: vec![],
    }
}
fn service(o: Opts) -> (CdnDeployService, Arc<Log>) {
    let log = Arc::new(Log::default());
    let s = CdnDeployService::new(
        Arc::new(Inventory),
        Arc::new(Probe(o.host)),
        Arc::new(Shell(log.clone(), o.shell)),
        Arc::new(Copy(log.clone(), o.missing, o.copy_rc, o.copy_fail_dest)),
        Arc::new(Store(log.clone(), o.locked)),
    );
    (s, log)
}
fn manifest_with(extra: &str) -> StackManifest {
    StackManifest::parse(
        &format!(
            r#"
name = "cdn"
remote_dir = "/srv/demo/cdn"
files = ["quadlet", "quadlet/health.sh", "deploy"]
units = "quadlet"
image = "registry.example/demo_geo:1"
secret = "demo-cdn-prod"
env_path = "/dev/shm/demo-cdn.env"
{extra}"#
        ),
        Path::new("/src/cdn/deploy.toml"),
    )
    .unwrap()
}
fn manifest() -> StackManifest {
    manifest_with("start = \"deploy/start.sh\"\n")
}
fn items(run: &HardenRun) -> Vec<(&'static str, ItemOutcome)> {
    match run {
        HardenRun::Done(v) => v.iter().map(|i| (i.item, i.outcome.clone())).collect(),
        HardenRun::Refused(s) => panic!("refused {s:?}"),
    }
}
fn names(run: &HardenRun) -> Vec<&'static str> {
    items(run).iter().map(|(n, _)| *n).collect()
}

#[tokio::test]
async fn a_deploy_runs_every_step_in_order_and_cleans_the_env_file() {
    let (s, log) = service(opts());
    let run = s.deploy("a", &manifest(), false).await.unwrap();
    assert_eq!(names(&run), ["prepare", "copy", "units", "start"]);
    assert!(items(&run).iter().all(|(_, o)| *o == ItemOutcome::Applied));
    assert_eq!(exit_code(&run), 0);
    let l = log.all();
    assert_eq!(l[0], "secret ghcr-read-packages");
    assert_eq!(l[1], "secret demo-cdn-prod");
    assert!(
        l[2].starts_with("shell ta [-] mkdir -p '/srv/demo/cdn'"),
        "{}",
        l[2]
    );
    assert_eq!(
        l[3],
        "copy ta /src/cdn/quadlet,/src/cdn/quadlet/health.sh,/src/cdn/deploy -> /srv/demo/cdn"
    );
    assert!(
        l[4].starts_with("shell ta [-] for f in '/srv/demo/cdn/quadlet'/*"),
        "{}",
        l[4]
    );
    assert_eq!(
        l[5],
        "shell ta [value-of-demo-cdn-prod] umask 077 && cat > '/dev/shm/demo-cdn.env'"
    );
    assert!(
        l[6].starts_with("shell ta [value-of-ghcr-read-packages] podman login ghcr.io"),
        "{}",
        l[6]
    );
    assert!(
        l[6].contains(
            "set -a && . /dev/shm/demo-cdn.env && set +a && sh '/srv/demo/cdn/deploy/start.sh'"
        ),
        "{}",
        l[6]
    );
    assert_eq!(l[7], "shell ta [-] rm -f '/dev/shm/demo-cdn.env'");
    assert_eq!(l.len(), 8);
}

#[tokio::test]
async fn a_dry_run_touches_nothing_and_reads_no_secret() {
    let (s, log) = service(opts());
    let run = s.deploy("a", &manifest(), true).await.unwrap();
    assert_eq!(
        render("a", &run),
        "cdn-deploy prepare   would apply\ncdn-deploy copy      would apply\ncdn-deploy units     would apply\ncdn-deploy start     would apply\n"
    );
    assert!(log.all().is_empty());
}

#[tokio::test]
async fn a_missing_file_is_a_validation_error_naming_the_manifest_in_both_modes() {
    for dry in [false, true] {
        let (s, log) = service(Opts {
            missing: vec!["/src/cdn/quadlet".into()],
            ..opts()
        });
        let e = s.deploy("a", &manifest(), dry).await.unwrap_err();
        assert!(
            matches!(&e, DomainError::ValidationError(m) if m.contains("/src/cdn/quadlet") && m.contains("/src/cdn/deploy.toml")),
            "{e:?}"
        );
        assert!(log.all().is_empty());
    }
}

#[tokio::test]
async fn a_manifest_without_a_start_script_is_refused_in_both_modes_and_runs_nothing() {
    for dry in [false, true] {
        let (s, log) = service(opts());
        let e = s.deploy("a", &manifest_with(""), dry).await.unwrap_err();
        assert!(
            matches!(&e, DomainError::ValidationError(m) if m.contains("start")),
            "{e:?}"
        );
        assert!(log.all().is_empty());
    }
}

#[tokio::test]
async fn another_host_is_refused_before_anything_runs() {
    let (s, log) = service(Opts {
        host: "other",
        ..opts()
    });
    let run = s.deploy("a", &manifest(), false).await.unwrap();
    assert!(matches!(
        run,
        HardenRun::Refused(HostStatus::WrongHost { .. })
    ));
    assert!(log.all().is_empty());
}

#[tokio::test]
async fn a_locked_secret_stops_before_the_server_is_touched() {
    for locked in ["ghcr-read-packages", "demo-cdn-prod"] {
        let (s, log) = service(Opts {
            locked: vec![locked],
            ..opts()
        });
        let run = s.deploy("a", &manifest(), false).await.unwrap();
        let got = items(&run);
        assert!(
            matches!(&got[0], ("secrets", ItemOutcome::Failed(m)) if m.contains("locked")),
            "{got:?}"
        );
        assert_eq!(got.len(), 1);
        assert!(
            !log.all()
                .iter()
                .any(|l| l.starts_with("shell") || l.starts_with("copy"))
        );
    }
}

#[tokio::test]
async fn each_failing_step_stops_the_ones_after_it() {
    let cases: [(Opts, &str, usize); 3] = [
        (
            Opts {
                shell: vec![("mkdir", 1)],
                ..opts()
            },
            "prepare",
            1,
        ),
        (
            Opts {
                copy_rc: 1,
                ..opts()
            },
            "copy",
            2,
        ),
        (
            Opts {
                shell: vec![("for f in", 1)],
                ..opts()
            },
            "units",
            3,
        ),
    ];
    for (o, failing, count) in cases {
        let (s, log) = service(o);
        let run = s.deploy("a", &manifest(), false).await.unwrap();
        let got = items(&run);
        assert_eq!(got.len(), count, "{failing}: {got:?}");
        assert!(
            matches!(&got[count - 1], (n, ItemOutcome::Failed(_)) if *n == failing),
            "{got:?}"
        );
        assert_eq!(exit_code(&run), 1);
        assert!(
            !log.all().iter().any(|l| l.contains("podman login")),
            "{failing}"
        );
    }
}

#[tokio::test]
async fn a_failing_start_fails_the_deploy_and_still_removes_the_env_file() {
    let (s, log) = service(Opts {
        shell: vec![("podman login", 1)],
        ..opts()
    });
    let run = s.deploy("a", &manifest(), false).await.unwrap();
    let got = items(&run);
    assert!(
        matches!(&got[3], ("start", ItemOutcome::Failed(m)) if m.contains("boom")),
        "{got:?}"
    );
    assert_eq!(exit_code(&run), 1);
    assert_eq!(
        log.all().last().unwrap(),
        "shell ta [-] rm -f '/dev/shm/demo-cdn.env'"
    );
}

#[tokio::test]
async fn a_verified_target_runs_the_same_steps_without_asking_the_inventory() {
    let (s, log) = service(Opts {
        host: "someone-else",
        ..opts()
    });
    let reports = s.deploy_verified("ta", &manifest(), false).await.unwrap();
    let got: Vec<_> = reports
        .iter()
        .map(|r| (r.item, r.outcome.clone()))
        .collect();
    assert_eq!(
        got.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        ["prepare", "copy", "units", "start"]
    );
    assert!(got.iter().all(|(_, o)| *o == ItemOutcome::Applied));
    assert!(log.all()[2].starts_with("shell ta "));
}
