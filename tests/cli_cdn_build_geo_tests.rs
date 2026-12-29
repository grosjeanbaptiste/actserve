//! `actserve cdn-build-geo` through the real binary: ssh and actesskey are scripts.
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
        let dir = std::env::temp_dir().join(format!("actserve-geo-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("deploy.toml"), MANIFEST).unwrap();
        std::fs::write(dir.join("servers.txt"), "acteble|api.acteble|host-1\n").unwrap();
        script(&dir.join("ssh"), SSH);
        script(
            &dir.join("actesskey"),
            r#"if [ "$2" = demo-cdn-prod ] && [ -z "$NOKEY" ]; then printf 'CDN_MANIFEST_SIGNING_KEY=key-1\n'; else printf 'value-of-%s\n' "$2"; fi"#,
        );
        Self { dir }
    }
    fn run(&self, args: &[&str], extra: &[(&str, &str)]) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_actserve"));
        c.args(args)
            .env("ACTCONF_STATE_ROOT", &self.dir)
            .env("ACTSERVE_SSH", self.dir.join("ssh"))
            .env("ACTSERVE_ACTESSKEY", self.dir.join("actesskey"))
            .env("LOG", self.dir.join("log"));
        for (k, v) in extra {
            c.env(k, v);
        }
        c.output().unwrap()
    }
    /// `cdn-build-geo SERVER <the staged manifest> more…`.
    fn geo(&self, server: &str, more: &[&str], extra: &[(&str, &str)]) -> Output {
        let file = self.dir.join("deploy.toml");
        let mut args = vec!["cdn-build-geo", server, file.to_str().unwrap()];
        args.extend(more);
        self.run(&args, extra)
    }
    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("log")).unwrap_or_default()
    }
}

const MANIFEST: &str = r#"
name = "cdn"
remote_dir = "/srv/demo/cdn"
files = ["deploy"]
units = "quadlet"
image = "registry.example/demo_geo:1"
secret = "demo-cdn-prod"
env_path = "/dev/shm/demo-cdn.env"
build = "deploy/geo-build.sh"
"#;

/// Answers the hostname probe; logs every other call (arguments, then stdin).
const SSH: &str = r#"case "$*" in *" hostname") echo host-1; exit 0;; esac
echo "ssh $*" >> "$LOG"
cat >> "$LOG" < /dev/null
case "$*" in *"geo-build.sh' follow"*) echo "build-line"; exit ${BUILD_RC:-0};; esac
case "$*" in *"geo-build.sh' start"*) exit ${START_RC:-0};; esac
exit 0"#;

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn a_build_starts_and_follows_then_prints_both_steps() {
    let e = Env::new("ok");
    let out = e.geo("acteble", &[], &[]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let o = text(&out.stdout);
    assert!(o.contains("start") && o.contains("follow"), "{o}");
    assert!(
        e.log().contains("geo-build.sh\' start all"),
        "default stage is all"
    );
}

#[test]
fn the_stage_flag_reaches_the_server() {
    let e = Env::new("stage");
    let out = e.geo("acteble", &["--stage", "tree"], &[]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(e.log().contains("geo-build.sh\' start tree"), "{}", e.log());
}

#[test]
fn a_bad_stage_exits_1_before_any_call() {
    let e = Env::new("bad");
    let out = e.geo("acteble", &["--stage", "nope"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("catalog|tree|publish|all"));
    assert_eq!(e.log(), "");
}

#[test]
fn a_dry_run_runs_nothing_and_exits_0() {
    let e = Env::new("dry");
    let out = e.geo("acteble", &["--dry-run"], &[]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(text(&out.stdout).contains("start"));
    assert_eq!(e.log(), "");
}

#[test]
fn a_missing_signing_key_exits_1_and_touches_nothing() {
    let e = Env::new("nokey");
    let out = e.geo("acteble", &[], &[("NOKEY", "1")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stdout).contains("CDN_MANIFEST_SIGNING_KEY"));
    assert_eq!(e.log(), "");
}

#[test]
fn a_failed_start_exits_1_and_does_not_follow() {
    let e = Env::new("start");
    let out = e.geo("acteble", &[], &[("START_RC", "1")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(!e.log().contains("geo-build.sh' follow"));
}

#[test]
fn a_failed_build_exits_1() {
    let e = Env::new("build");
    let out = e.geo("acteble", &[], &[("BUILD_RC", "4")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stdout).contains("exit 4"));
}

#[test]
fn another_host_exits_3_and_runs_nothing() {
    let e = Env::new("wrong");
    script(&e.dir.join("ssh"), "echo other-box");
    let out = e.geo("acteble", &[], &[]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    assert_eq!(e.log(), "");
}

#[test]
fn an_unknown_name_exits_2() {
    let e = Env::new("unk");
    let out = e.geo("nope", &[], &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("nope"));
}

#[test]
fn usage_errors_exit_2_and_never_start_the_server() {
    let e = Env::new("usage");
    for args in [
        vec!["cdn-build-geo"],
        vec!["cdn-build-geo", "acteble"],
        vec!["cdn-build-geo", "a", "b", "c"],
        vec!["cdn-build-geo", "acteble", "f", "--stage"],
        vec!["cdn-build-geo", "acteble", "f", "--wat"],
        vec!["cdn-build-geo", "--stage", "all"],
        vec!["cdn-build-geo", "--wat"],
        vec!["cdn-build-geo", "-n"],
    ] {
        let out = e.run(&args, &[]);
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
        assert!(
            text(&out.stderr).contains("usage: actserve cdn-build-geo SERVER FILE"),
            "{args:?}"
        );
    }
}

#[test]
fn a_missing_manifest_exits_1_naming_it_and_runs_nothing() {
    let e = Env::new("nomanifest");
    let out = e.run(&["cdn-build-geo", "acteble", "/nowhere/deploy.toml"], &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        text(&out.stderr).contains("/nowhere/deploy.toml"),
        "{out:?}"
    );
    assert_eq!(e.log(), "");
}
