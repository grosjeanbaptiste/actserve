//! `actserve edge-backup SERVER FILE [DIR]` through the real binary, ssh replaced by a script.
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn stage(name: &str, ssh_body: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("actserve-eb-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("servers.txt"),
        "acteble|fake-target.invalid|host-1\n",
    )
    .unwrap();
    std::fs::write(dir.join("deploy.toml"), MANIFEST).unwrap();
    let ssh = dir.join("ssh");
    std::fs::write(&ssh, format!("#!/bin/sh\n{ssh_body}\n")).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    (dir, ssh)
}
const MANIFEST: &str = r#"
name = "edge"
remote_dir = "/srv/demo/edge"
files = ["Caddyfile"]
units = "quadlet"
image = "registry.example/demo_edge:1"
secret = "demo-edge-prod"
env_path = "/dev/shm/demo-edge.env"
service = "demo_edge-caddy"
backup_dir = "Backups/demo-edge"
"#;

/// `edge-backup SERVER <the staged manifest> [DIR]`.
fn backup(dir: &Path, ssh: &Path, server: &str, target: Option<&Path>) -> Output {
    let file = dir.join("deploy.toml");
    let mut args = vec!["edge-backup", server, file.to_str().unwrap()];
    if let Some(t) = target {
        args.push(t.to_str().unwrap());
    }
    run(dir, ssh, &args)
}

fn run(dir: &Path, ssh: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actserve"))
        .args(args)
        .env("ACTCONF_STATE_ROOT", dir)
        .env("ACTSERVE_SSH", ssh)
        .env("HOME", dir.join("home"))
        .output()
        .unwrap()
}
const SSH: &str = r#"case "$*" in *" hostname") echo "${HOST:-host-1}"; exit 0;; esac
printf 'TARBYTES'; [ -n "$FAILTAR" ] && { echo "no caddy" >&2; exit 1; }; exit 0"#;
fn files(d: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(d)
        .map(|r| r.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default()
}

#[test]
fn a_backup_is_saved_under_the_given_directory_and_its_path_printed() {
    let (dir, ssh) = stage("ok", SSH);
    let target = dir.join("bk");
    let out = backup(&dir, &ssh, "acteble", Some(&target));
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let saved = files(&target);
    assert_eq!(saved.len(), 1);
    let name = saved[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.starts_with("edge-certs-") && name.ends_with(".tar.gz"),
        "{name}"
    );
    assert_eq!(std::fs::read(&saved[0]).unwrap(), b"TARBYTES");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(text, format!("==> Saved {}\n", saved[0].display()));
}

#[test]
fn without_a_directory_it_uses_the_manifest_backup_dir_under_home() {
    let (dir, ssh) = stage("home", SSH);
    let out = backup(&dir, &ssh, "acteble", None);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(files(&dir.join("home/Backups/demo-edge")).len(), 1);
}

#[test]
fn without_a_directory_nor_a_backup_dir_it_exits_1_naming_the_key() {
    let (dir, ssh) = stage("nodir", SSH);
    let text = MANIFEST.replace("backup_dir = \"Backups/demo-edge\"\n", "");
    std::fs::write(dir.join("deploy.toml"), text).unwrap();
    let out = backup(&dir, &ssh, "acteble", None);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("backup_dir"));
    assert!(!dir.join("home").exists());
}

#[test]
fn a_missing_manifest_exits_1_naming_it() {
    let (dir, ssh) = stage("nomanifest", SSH);
    std::fs::remove_file(dir.join("deploy.toml")).unwrap();
    let out = backup(&dir, &ssh, "acteble", Some(&dir.join("bk")));
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("deploy.toml"));
    assert!(!dir.join("bk").exists());
}

#[test]
fn a_failed_transfer_exits_1_says_nothing_was_saved_and_leaves_no_file() {
    let (dir, ssh) = stage("fail", &format!("FAILTAR=1\n{SSH}"));
    let target = dir.join("bk");
    let out = backup(&dir, &ssh, "acteble", Some(&target));
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        err.contains("transfer failed, nothing saved") && err.contains("no caddy"),
        "{err}"
    );
    assert!(files(&target).is_empty());
}

#[test]
fn another_host_exits_3_and_downloads_nothing() {
    let (dir, ssh) = stage("wrong", &format!("HOST=other\n{SSH}"));
    let target = dir.join("bk");
    let out = backup(&dir, &ssh, "acteble", Some(&target));
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    assert!(!target.exists());
}

#[test]
fn an_unknown_name_and_bad_usage_exit_2() {
    let (dir, ssh) = stage("usage", SSH);
    assert_eq!(backup(&dir, &ssh, "nope", None).status.code(), Some(2));
    let file = dir.join("deploy.toml");
    let file = file.to_str().unwrap();
    for args in [
        vec!["edge-backup"],
        vec!["edge-backup", "acteble"],
        vec!["edge-backup", "acteble", file, "a", "b"],
        vec!["edge-backup", "--oops"],
        vec!["edge-backup", "acteble", file, "--oops"],
    ] {
        let out = run(&dir, &ssh, &args);
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
    }
}
