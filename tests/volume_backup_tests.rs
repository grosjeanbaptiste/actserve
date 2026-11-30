//! `VolumeBackupService`: a Podman volume exported to a local tar and imported back,
//! every port faked.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use actserve::application::volume_backup_service::{
    VolumeBackupService, VolumeRun, exit_code, render,
};
use actserve::domain::{
    backup::{
        RESTORE_DIR, VOLUME_DIR, export_script, import_script, valid_volume, volume_archive_name,
    },
    errors::DomainError,
    fleet::{FleetHost, HostStatus},
};
use actserve::ports::outbound::{
    hostname_probe::HostnameProbePort, remote_copy::RemoteCopyPort,
    remote_download::RemoteDownloadPort, remote_shell::RemoteOutput, remote_shell::RemoteShellPort,
    server_inventory::ServerInventoryPort,
};

type Log = Arc<Mutex<Vec<String>>>;

fn out(code: Option<i32>) -> RemoteOutput {
    RemoteOutput {
        code,
        stdout: String::new(),
        stderr: "boom".into(),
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
/// Answers `code` to every call and logs it.
struct Remote(Log, Option<i32>);
#[async_trait]
impl RemoteDownloadPort for Remote {
    async fn download(&self, t: &str, c: &str, d: &Path) -> Result<RemoteOutput, DomainError> {
        self.0
            .lock()
            .unwrap()
            .push(format!("download {t} | {c} | {}", d.display()));
        Ok(out(self.1))
    }
}
#[async_trait]
impl RemoteShellPort for Remote {
    async fn run(&self, t: &str, c: &str, _: Option<&str>) -> Result<RemoteOutput, DomainError> {
        self.0.lock().unwrap().push(format!("shell {t} | {c}"));
        Ok(out(self.1))
    }
}
#[async_trait]
impl RemoteCopyPort for Remote {
    async fn missing(&self, files: &[PathBuf]) -> Vec<PathBuf> {
        files
            .iter()
            .filter(|f| f.starts_with("/gone"))
            .cloned()
            .collect()
    }
    async fn copy(&self, t: &str, f: &[PathBuf], d: &str) -> Result<RemoteOutput, DomainError> {
        self.0
            .lock()
            .unwrap()
            .push(format!("copy {t} | {} | {d}", f[0].display()));
        Ok(out(self.1))
    }
}

fn service(host: &'static str, code: Option<i32>) -> (VolumeBackupService, Log) {
    let log: Log = Arc::default();
    let remote = Arc::new(Remote(log.clone(), code));
    let s = VolumeBackupService::new(
        Arc::new(Inventory),
        Arc::new(Probe(host)),
        remote.clone(),
        remote.clone(),
        remote,
    );
    (s, log)
}

#[test]
fn only_plain_podman_volume_names_are_valid() {
    for ok in [
        "acteble_cdn_minio_data",
        "a",
        "v-1.2",
        "x-20261130T101010.tar",
    ] {
        assert!(valid_volume(ok), "{ok}");
    }
    for bad in ["", "-a", ".a", "a b", "a;rm", "a/b", "$(x)", "a'b", "é"] {
        assert!(!valid_volume(bad), "{bad}");
    }
}

#[test]
fn archive_name_and_scripts() {
    assert_eq!(VOLUME_DIR, "Backups/actserve-volumes");
    assert_eq!(
        volume_archive_name("v", "20261130T101010"),
        "v-20261130T101010.tar"
    );
    assert_eq!(export_script("v"), "podman volume export v");
    let s = import_script("v", "v-t.tar");
    assert!(s.starts_with(&format!("f={RESTORE_DIR}/v-t.tar;")), "{s}");
    assert!(s.contains("podman ps -q --filter volume=v"), "{s}");
    assert!(s.contains("podman unshare ls -A"), "{s}");
    assert!(
        s.contains("podman volume exists v || podman volume create v"),
        "{s}"
    );
    assert!(s.contains(r#"podman volume import v "$f""#), "{s}");
    assert!(s.ends_with(r#"rm -f "$f"; exit $rc"#), "{s}");
    assert!(!s.contains("docker"));
}

#[tokio::test]
async fn a_backup_exports_the_volume_into_a_stamped_file() {
    let (s, log) = service("h1", Some(0));
    let run = s.backup("a", "v", Path::new("/b"), "t").await.unwrap();
    let dest = PathBuf::from("/b/v-t.tar");
    assert_eq!(run, VolumeRun::Saved(dest.clone()));
    assert_eq!(exit_code(&run), 0);
    assert_eq!(
        render("volume-backup", "a", &run),
        format!("==> Saved {}\n", dest.display())
    );
    assert_eq!(
        *log.lock().unwrap(),
        [format!(
            "download ta | podman volume export v | {}",
            dest.display()
        )]
    );
}

#[tokio::test]
async fn a_failed_export_says_nothing_was_saved() {
    let (s, _) = service("h1", Some(125));
    let run = s.backup("a", "v", Path::new("/b"), "t").await.unwrap();
    assert_eq!(exit_code(&run), 1);
    let text = render("volume-backup", "a", &run);
    assert!(
        text.starts_with("volume-backup: failed: exit 125: boom"),
        "{text}"
    );
}

#[tokio::test]
async fn an_invalid_volume_name_is_a_validation_error_and_nothing_runs() {
    let (s, log) = service("h1", Some(0));
    let e = s
        .backup("a", "a;rm -rf ~", Path::new("/b"), "t")
        .await
        .unwrap_err();
    assert!(matches!(e, DomainError::ValidationError(_)), "{e:?}");
    let e = s
        .restore("a", "v", Path::new("/b/bad name.tar"))
        .await
        .unwrap_err();
    assert!(matches!(e, DomainError::ValidationError(_)), "{e:?}");
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn another_host_is_refused_and_nothing_runs() {
    let (s, log) = service("someone-else", Some(0));
    let run = s.backup("a", "v", Path::new("/b"), "t").await.unwrap();
    assert!(matches!(
        run,
        VolumeRun::Refused(HostStatus::WrongHost { .. })
    ));
    assert_eq!(exit_code(&run), 3);
    let run = s.restore("a", "v", Path::new("/b/v-t.tar")).await.unwrap();
    assert_eq!(exit_code(&run), 3);
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_restore_prepares_the_private_dir_copies_then_imports() {
    let (s, log) = service("h1", Some(0));
    let run = s.restore("a", "v", Path::new("/b/v-t.tar")).await.unwrap();
    assert_eq!(run, VolumeRun::Restored("v".into()));
    assert_eq!(exit_code(&run), 0);
    assert_eq!(render("volume-restore", "a", &run), "==> Restored v on a\n");
    assert_eq!(
        *log.lock().unwrap(),
        [
            format!("shell ta | mkdir -p {RESTORE_DIR} && chmod 700 {RESTORE_DIR}"),
            format!("copy ta | /b/v-t.tar | {RESTORE_DIR}"),
            format!("shell ta | {}", import_script("v", "v-t.tar")),
        ]
    );
}

#[tokio::test]
async fn a_missing_archive_fails_before_touching_the_server() {
    let (s, log) = service("h1", Some(0));
    let run = s
        .restore("a", "v", Path::new("/gone/v-t.tar"))
        .await
        .unwrap();
    assert_eq!(exit_code(&run), 1);
    assert!(render("volume-restore", "a", &run).contains("/gone/v-t.tar"));
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_failing_step_stops_the_restore() {
    let (s, log) = service("h1", Some(4));
    let run = s.restore("a", "v", Path::new("/b/v-t.tar")).await.unwrap();
    assert_eq!(exit_code(&run), 1);
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn an_unknown_server_is_not_found() {
    let (s, _) = service("h1", Some(0));
    let e = s
        .backup("zzz", "v", Path::new("/b"), "t")
        .await
        .unwrap_err();
    assert!(matches!(e, DomainError::NotFound { .. }), "{e:?}");
}
