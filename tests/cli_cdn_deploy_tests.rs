//! `actserve cdn-deploy` through the real binary: ssh, scp and actesskey are scripts.
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

struct Env {
    dir: PathBuf,
}
impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("actserve-cdn-{}-{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("cdn/quadlet")).unwrap();
        std::fs::write(dir.join("servers.txt"), "acteble|api.acteble|host-1\n").unwrap();
        std::fs::create_dir_all(dir.join("cdn/deploy")).unwrap();
        std::fs::write(dir.join("cdn/quadlet/demo_cdn.network"), "x").unwrap();
        std::fs::write(dir.join("cdn/deploy/start.sh"), "x").unwrap();
        std::fs::write(dir.join("cdn/deploy.toml"), MANIFEST).unwrap();
        script(&dir.join("ssh"), SSH);
        script(
            &dir.join("scp"),
            "echo \"scp $*\" >> \"$LOG\"; exit ${SCP_RC:-0}",
        );
        script(&dir.join("actesskey"), r#"printf 'value-of-%s\n' "$2""#);
        Self { dir }
    }
    fn run(&self, args: &[&str], extra: &[(&str, &str)]) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_actserve"));
        c.args(args)
            .env("ACTCONF_STATE_ROOT", &self.dir)
            .env("ACTSERVE_SSH", self.dir.join("ssh"))
            .env("ACTSERVE_SCP", self.dir.join("scp"))
            .env("ACTSERVE_ACTESSKEY", self.dir.join("actesskey"))
            .env("LOG", self.dir.join("log"));
        for (k, v) in extra {
            c.env(k, v);
        }
        c.output().unwrap()
    }
    /// `cdn-deploy` with the staged manifest after `before`.
    fn deploy(&self, before: &[&str], extra: &[(&str, &str)]) -> Output {
        let file = self.dir.join("cdn/deploy.toml");
        let mut args = vec!["cdn-deploy"];
        args.extend(before);
        args.push(file.to_str().unwrap());
        self.run(&args, extra)
    }
    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("log")).unwrap_or_default()
    }
}

const MANIFEST: &str = r#"
name = "cdn"
remote_dir = "/srv/demo/cdn"
files = ["quadlet", "deploy"]
units = "quadlet"
image = "registry.example/demo_geo:1"
secret = "demo-cdn-prod"
env_path = "/dev/shm/demo-cdn.env"
start = "deploy/start.sh"
"#;

/// Answers the hostname probe; logs every other call (arguments, then stdin).
const SSH: &str = r#"case "$*" in *" hostname") echo host-1; exit 0;; esac
echo "ssh $*" >> "$LOG"
cat >> "$LOG"
case "$*" in *"deploy/start.sh"*) exit ${START_RC:-0};; esac
exit 0"#;

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn a_deploy_runs_the_four_steps_and_prints_them() {
    let e = Env::new("ok");
    let out = e.deploy(&["acteble"], &[]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(
        text(&out.stdout),
        "cdn-deploy prepare   applied\ncdn-deploy copy      applied\ncdn-deploy units     applied\ncdn-deploy start     applied\n"
    );
    let l = e.log();
    assert!(l.contains("api.acteble:/srv/demo/cdn/"), "{l}");
    assert!(l.contains("sh '/srv/demo/cdn/deploy/start.sh'"), "{l}");
    assert!(l.contains("value-of-demo-cdn-prod") && l.contains("value-of-ghcr-read-packages"));
    assert!(
        !l.lines()
            .filter(|x| x.starts_with("ssh"))
            .any(|x| x.contains("value-of"))
    );
}

#[test]
fn a_dry_run_runs_nothing_and_exits_0() {
    let e = Env::new("dry");
    let out = e.deploy(&["--dry-run", "acteble"], &[]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(text(&out.stdout).contains("cdn-deploy start     would apply"));
    assert_eq!(e.log(), "");
}

#[test]
fn a_missing_file_exits_1_naming_the_manifest_and_runs_nothing() {
    let e = Env::new("nofile");
    std::fs::remove_file(e.dir.join("cdn/deploy/start.sh")).unwrap();
    std::fs::remove_dir(e.dir.join("cdn/deploy")).unwrap();
    let out = e.deploy(&["acteble"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("deploy.toml"), "{out:?}");
    assert_eq!(e.log(), "");
}

#[test]
fn a_missing_manifest_exits_1_naming_it_and_runs_nothing() {
    let e = Env::new("nomanifest");
    let out = e.run(&["cdn-deploy", "acteble", "/nowhere/deploy.toml"], &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        text(&out.stderr).contains("/nowhere/deploy.toml"),
        "{out:?}"
    );
    assert_eq!(e.log(), "");
}

#[test]
fn a_failed_copy_exits_1_before_any_secret_reaches_the_server() {
    let e = Env::new("copyfail");
    let out = e.deploy(&["acteble"], &[("SCP_RC", "1")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stdout).contains("cdn-deploy copy      fail ("));
    assert!(!e.log().contains("value-of"));
}

#[test]
fn a_failed_start_exits_1_and_the_env_file_is_still_removed() {
    let e = Env::new("startfail");
    let out = e.deploy(&["acteble"], &[("START_RC", "9")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stdout).contains("cdn-deploy start     fail (exit 9"),
        "{out:?}"
    );
    assert!(
        e.log()
            .trim_end()
            .ends_with("rm -f '/dev/shm/demo-cdn.env'")
    );
}

#[test]
fn another_host_exits_3_and_usage_errors_exit_2() {
    let e = Env::new("wrong");
    script(&e.dir.join("ssh"), "echo other-host");
    assert_eq!(e.deploy(&["acteble"], &[]).status.code(), Some(3));
    let e = Env::new("usage");
    assert_eq!(e.deploy(&["nope"], &[]).status.code(), Some(2));
    assert_eq!(e.run(&["cdn-deploy"], &[]).status.code(), Some(2));
    assert_eq!(
        e.run(&["cdn-deploy", "acteble"], &[]).status.code(),
        Some(2)
    );
    assert_eq!(e.deploy(&["--x", "acteble"], &[]).status.code(), Some(2));
    assert_eq!(e.deploy(&["a", "b"], &[]).status.code(), Some(2));
}
