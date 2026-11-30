//! `actif-deploy`: the commands run on the server and the service, every port faked.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use actserve::application::{actif_deploy_service::ActifDeployService, harden_service::HardenRun};
use actserve::domain::{
    actif::{
        MIN_AVAILABLE_MB, build_command, health_command, install_command, memory_command,
        prepare_command, release_dir, valid_commit,
    },
    errors::DomainError,
    fleet::{FleetHost, HostStatus},
    harden::ItemOutcome,
};
use actserve::ports::outbound::{
    hostname_probe::HostnameProbePort,
    remote_copy::RemoteCopyPort,
    remote_shell::{RemoteOutput, RemoteShellPort},
    server_inventory::ServerInventoryPort,
    source_archive::SourceArchivePort,
};

const C: &str = "053389cc8cc1b15142803ab955180b846085d687";

#[test]
fn only_a_full_lowercase_sha1_is_a_commit() {
    assert!(valid_commit(C));
    for bad in [
        "",
        "main",
        "053389c",
        &C.to_uppercase(),
        &format!("{C}0"),
        "g".repeat(40).as_str(),
        "$(x)",
    ] {
        assert!(!valid_commit(bad), "{bad}");
    }
}

#[test]
fn the_release_lives_under_the_actif_releases_dir() {
    assert_eq!(release_dir(C), format!("/opt/acteble/actif/releases/{C}"));
    assert!(prepare_command(C).contains(&format!("mkdir -p '{}'", release_dir(C))));
}

#[test]
fn the_memory_guard_refuses_a_build_that_could_kill_the_server_and_exits_5() {
    assert_eq!(MIN_AVAILABLE_MB, 2048);
    let m = memory_command();
    assert!(m.contains("-ge 2048"), "{m}");
    assert!(m.contains("exit 5"), "{m}");
    assert!(m.contains("free -m"), "{m}");
}

#[test]
fn the_build_unpacks_the_source_and_tags_the_image_with_the_commit() {
    let b = build_command(C);
    assert!(
        b.starts_with(&format!(
            "cd '{}' && tar -xf source.tar && rm -f source.tar",
            release_dir(C)
        )),
        "{b}"
    );
    assert!(
        b.ends_with(&format!("podman build -t localhost/actif-api:{C} .")),
        "{b}"
    );
}

#[test]
fn the_install_puts_the_commit_in_the_manifest_then_restarts_the_unit() {
    let i = install_command(C);
    assert!(
        i.contains(&format!(
            "sed 's/COMMIT/{C}/' '{}/quadlet/actif-api.yaml'",
            release_dir(C)
        )),
        "{i}"
    );
    assert!(
        i.contains("\"$HOME/.config/containers/systemd/actif-api.yaml\""),
        "{i}"
    );
    assert!(i.contains("actif-api.kube"), "{i}");
    assert!(i.contains("systemctl --user daemon-reload"), "{i}");
    assert!(
        i.ends_with("systemctl --user restart actif-api.service"),
        "{i}"
    );
}

#[test]
fn the_health_check_runs_inside_the_edge_network_with_the_image_itself_and_no_docker() {
    let h = health_command(C);
    assert!(h.contains("--network acteble_edge"), "{h}");
    assert!(h.contains(&format!("localhost/actif-api:{C}")), "{h}");
    assert!(h.contains("/dev/tcp/actif-api/8790"), "{h}");
    assert!(h.contains("GET /health"), "{h}");
    assert!(h.contains("200"), "{h}");
    assert!(!h.contains("docker"));
}

#[test]
fn every_script_is_valid_sh() {
    for s in [
        memory_command(),
        prepare_command(C),
        build_command(C),
        install_command(C),
        health_command(C),
    ] {
        let out = std::process::Command::new("sh")
            .args(["-n", "-c", &s])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{s}\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

type Log = Arc<Mutex<Vec<String>>>;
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
/// Shell answers 0 except for the command containing `fail_on`; everything is logged.
struct Fake {
    log: Log,
    fail_on: Option<&'static str>,
    archive_fails: bool,
}
#[async_trait]
impl RemoteShellPort for Fake {
    async fn run(&self, t: &str, c: &str, _: Option<&str>) -> Result<RemoteOutput, DomainError> {
        self.log.lock().unwrap().push(format!("shell {t} | {c}"));
        let code = if self.fail_on.is_some_and(|f| c.contains(f)) {
            5
        } else {
            0
        };
        Ok(RemoteOutput {
            code: Some(code),
            stdout: String::new(),
            stderr: "no".into(),
        })
    }
}
#[async_trait]
impl RemoteCopyPort for Fake {
    async fn missing(&self, _: &[PathBuf]) -> Vec<PathBuf> {
        vec![]
    }
    async fn copy(&self, t: &str, f: &[PathBuf], d: &str) -> Result<RemoteOutput, DomainError> {
        self.log
            .lock()
            .unwrap()
            .push(format!("copy {t} | {} | {d}", f[0].display()));
        Ok(RemoteOutput {
            code: Some(0),
            stdout: String::new(),
            stderr: String::new(),
        })
    }
}
#[async_trait]
impl SourceArchivePort for Fake {
    async fn archive(&self, repo: &Path, commit: &str, dest: &Path) -> Result<(), DomainError> {
        self.log.lock().unwrap().push(format!(
            "archive {} {commit} {}",
            repo.display(),
            dest.display()
        ));
        if self.archive_fails {
            return Err(DomainError::ExecutionFailed {
                reason: "git archive".into(),
                details: Some("bad object".into()),
            });
        }
        Ok(())
    }
}

fn service(
    host: &'static str,
    fail_on: Option<&'static str>,
    archive_fails: bool,
) -> (ActifDeployService, Log) {
    let log: Log = Arc::default();
    let f = Arc::new(Fake {
        log: log.clone(),
        fail_on,
        archive_fails,
    });
    (
        ActifDeployService::new(
            Arc::new(Inventory),
            Arc::new(Probe(host)),
            f.clone(),
            f.clone(),
            f,
        ),
        log,
    )
}
fn items(run: HardenRun) -> Vec<(&'static str, ItemOutcome)> {
    match run {
        HardenRun::Done(v) => v.into_iter().map(|i| (i.item, i.outcome)).collect(),
        other => panic!("{other:?}"),
    }
}
const REPO: &str = "/repo";
const TAR: &str = "/tmp/x/source.tar";

#[tokio::test]
async fn a_deploy_guards_memory_then_exports_uploads_builds_installs_and_checks_health() {
    let (s, log) = service("h1", None, false);
    let run = s
        .deploy("a", Path::new(REPO), C, Path::new(TAR), false)
        .await
        .unwrap();
    let names: Vec<_> = items(run)
        .into_iter()
        .map(|(n, o)| {
            assert_eq!(o, ItemOutcome::Applied);
            n
        })
        .collect();
    assert_eq!(
        names,
        [
            "memory", "prepare", "export", "upload", "build", "install", "health"
        ]
    );
    assert_eq!(
        *log.lock().unwrap(),
        [
            format!("shell ta | {}", memory_command()),
            format!("shell ta | {}", prepare_command(C)),
            format!("archive {REPO} {C} {TAR}"),
            format!("copy ta | {TAR} | {}", release_dir(C)),
            format!("shell ta | {}", build_command(C)),
            format!("shell ta | {}", install_command(C)),
            format!("shell ta | {}", health_command(C)),
        ]
    );
}

#[tokio::test]
async fn a_failing_step_stops_the_deploy_and_nothing_after_it_runs() {
    let (s, log) = service("h1", Some("free -m"), false);
    let run = s
        .deploy("a", Path::new(REPO), C, Path::new(TAR), false)
        .await
        .unwrap();
    let got = items(run);
    assert_eq!(got.len(), 1);
    assert!(
        matches!(&got[0], ("memory", ItemOutcome::Failed(m)) if m.contains("exit 5")),
        "{got:?}"
    );
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_failed_export_stops_before_anything_is_uploaded() {
    let (s, log) = service("h1", None, true);
    let got = items(
        s.deploy("a", Path::new(REPO), C, Path::new(TAR), false)
            .await
            .unwrap(),
    );
    assert!(
        matches!(got.last(), Some(("export", ItemOutcome::Failed(m))) if m.contains("bad object")),
        "{got:?}"
    );
    assert!(!log.lock().unwrap().iter().any(|l| l.starts_with("copy")));
}

#[tokio::test]
async fn a_dry_run_changes_nothing_and_names_every_step() {
    let (s, log) = service("h1", None, false);
    let got = items(
        s.deploy("a", Path::new(REPO), C, Path::new(TAR), true)
            .await
            .unwrap(),
    );
    assert_eq!(got.len(), 7);
    assert!(got.iter().all(|(_, o)| *o == ItemOutcome::WouldApply));
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_bad_commit_is_refused_before_anything_runs() {
    let (s, log) = service("h1", None, false);
    let e = s
        .deploy("a", Path::new(REPO), "main", Path::new(TAR), false)
        .await
        .unwrap_err();
    assert!(matches!(e, DomainError::ValidationError(_)), "{e:?}");
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn another_host_is_refused_and_unknown_server_not_found() {
    let (s, log) = service("someone-else", None, false);
    let run = s
        .deploy("a", Path::new(REPO), C, Path::new(TAR), false)
        .await
        .unwrap();
    assert!(matches!(
        run,
        HardenRun::Refused(HostStatus::WrongHost { .. })
    ));
    assert!(log.lock().unwrap().is_empty());
    let (s, _) = service("h1", None, false);
    let e = s
        .deploy("zzz", Path::new(REPO), C, Path::new(TAR), false)
        .await
        .unwrap_err();
    assert!(matches!(e, DomainError::NotFound { .. }), "{e:?}");
}
