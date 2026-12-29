//! `actserve edge SERVER FILE` and `actserve stacks NAME` through the real binary, ssh replaced by a script.
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn stage(name: &str, ssh_body: &str, stacks: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("actserve-cs-{}-{name}", std::process::id()));
    std::fs::create_dir_all(dir.join("servers/acteble")).unwrap();
    std::fs::write(
        dir.join("servers.txt"),
        "acteble|fake-target.invalid|host-1\n",
    )
    .unwrap();
    std::fs::write(dir.join("servers/acteble/stacks.txt"), stacks).unwrap();
    // The edge manifest; its files are absent, so a deploy stops before any call.
    std::fs::create_dir_all(dir.join("edge")).unwrap();
    std::fs::write(dir.join("edge/deploy.toml"), MANIFEST).unwrap();
    let ssh = dir.join("ssh");
    std::fs::write(&ssh, format!("#!/bin/sh\n{ssh_body}\n")).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    (dir, ssh)
}

fn run(dir: &Path, ssh: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actserve"))
        .args(args)
        .env("ACTCONF_STATE_ROOT", dir)
        .env("ACTSERVE_SSH", ssh)
        // Nothing here may reach the network: scp and actesskey fail, and the local
        // edge and cdn directories do not exist, so a deploy stops before any call.
        .env("ACTSERVE_SCP", "/usr/bin/false")
        .env("ACTSERVE_ACTESSKEY", "/usr/bin/false")
        .env("ACTEBLE_EDGE_DIR", dir.join("no-edge"))
        .env("ACTEBLE_CDN_DIR", dir.join("no-cdn"))
        .output()
        .unwrap()
}

const SSH: &str = r#"case "$*" in *" hostname") echo host-1; exit 0;; esac
case "$*" in *"$FAIL"*) [ -n "$FAIL" ] && exit 1;; esac
exit 0"#;

const MANIFEST: &str = r#"
name = "edge"
remote_dir = "/srv/demo/edge"
files = ["Caddyfile"]
units = "quadlet"
image = "registry.example/demo_edge:1"
secret = "demo-edge-prod"
env_path = "/dev/shm/demo-edge.env"
service = "demo_edge-caddy"
network = "demo_edge"
"#;

/// `edge SERVER <the staged manifest> [more]`.
fn edge(dir: &Path, ssh: &Path, server: &str, more: &[&str]) -> Output {
    let file = dir.join("edge/deploy.toml");
    let mut args = vec!["edge", server, file.to_str().unwrap()];
    args.extend(more);
    run(dir, ssh, &args)
}

fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn an_edge_that_is_up_prints_ok_lines_and_exits_0() {
    let (dir, ssh) = stage("edge-ok", SSH, "cdn|run\n");
    let out = edge(&dir, &ssh, "acteble", &[]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(text(&out), "edge network   ok\nedge caddy     ok\n");
}

#[test]
fn a_missing_caddy_fails_naming_the_edge_files_the_deploy_needs() {
    let (dir, ssh) = stage(
        "edge-down",
        &format!("FAIL=demo_edge-caddy\n{SSH}"),
        "cdn|run\n",
    );
    let out = edge(&dir, &ssh, "acteble", &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        text(&out).contains("edge caddy     fail (") && text(&out).contains("edge/deploy.toml"),
        "{}",
        text(&out)
    );
}

#[test]
fn an_edge_dry_run_says_would_apply_and_exits_0() {
    let (dir, ssh) = stage(
        "edge-dry",
        &format!("FAIL=demo_edge-caddy\n{SSH}"),
        "cdn|run\n",
    );
    let out = edge(&dir, &ssh, "acteble", &["--dry-run"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(text(&out).contains("edge caddy     would apply\n"));
}

#[test]
fn stacks_print_a_line_per_declared_stack_with_held_ones_skipped() {
    let (dir, ssh) = stage("stacks", SSH, "cdn|run\napi|held\n");
    let out = run(&dir, &ssh, &["stacks", "acteble"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(
        text(&out),
        "stacks cdn       ok\nstacks api       skipped (held back)\n"
    );
}

#[test]
fn a_bad_stacks_file_exits_1_naming_the_file_and_line() {
    let (dir, ssh) = stage("bad", SSH, "api|run\n");
    let out = run(&dir, &ssh, &["stacks", "acteble"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("stacks.txt:1:"));
}

#[test]
fn another_host_exits_3_for_both_steps() {
    let (dir, ssh) = stage("wrong", "echo other-box", "cdn|run\n");
    assert_eq!(edge(&dir, &ssh, "acteble", &[]).status.code(), Some(3));
    assert_eq!(
        run(&dir, &ssh, &["stacks", "acteble"]).status.code(),
        Some(3)
    );
}

#[test]
fn usage_errors_and_unknown_names_exit_2() {
    let (dir, ssh) = stage("usage", SSH, "cdn|run\n");
    let file = dir.join("edge/deploy.toml");
    let file = file.to_str().unwrap();
    for (step, usage, cases) in [
        (
            "edge",
            "usage: actserve edge SERVER FILE [--dry-run]",
            vec![
                vec!["edge"],
                vec!["edge", "--dry-run"],
                vec!["edge", "acteble"],
                vec!["edge", "acteble", file, "--x"],
            ],
        ),
        (
            "stacks",
            "usage: actserve stacks NAME [--dry-run]",
            vec![
                vec!["stacks"],
                vec!["stacks", "--dry-run"],
                vec!["stacks", "acteble", "--x"],
            ],
        ),
    ] {
        for args in cases {
            let out = run(&dir, &ssh, &args);
            assert_eq!(out.status.code(), Some(2), "{args:?}");
            assert!(
                String::from_utf8_lossy(&out.stderr).contains(usage),
                "{args:?}"
            );
        }
        let out = if step == "edge" {
            edge(&dir, &ssh, "nope", &[])
        } else {
            run(&dir, &ssh, &[step, "nope"])
        };
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains("nope"));
    }
}

#[test]
fn running_applications_are_checked_by_their_units() {
    let (dir, ssh) = stage(
        "apps",
        &format!("FAIL=actedu.service\n{SSH}"),
        "actif|run\nactindexer|run\nactedu|run\n",
    );
    let out = run(&dir, &ssh, &["stacks", "acteble"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let t = text(&out);
    let lines: Vec<&str> = t.lines().collect();
    assert!(
        lines[0].starts_with("stacks actif ") && lines[0].ends_with(" ok"),
        "{t}"
    );
    assert!(
        lines[1].starts_with("stacks actindexer ") && lines[1].ends_with(" ok"),
        "{t}"
    );
    assert!(
        lines[2].starts_with("stacks actedu ") && lines[2].contains("not started by the bootstrap"),
        "{t}"
    );
}

#[test]
fn an_edge_without_its_manifest_fails_naming_it() {
    let (dir, ssh) = stage("edge-nomanifest", SSH, "cdn|run\n");
    std::fs::remove_file(dir.join("edge/deploy.toml")).unwrap();
    let out = edge(&dir, &ssh, "acteble", &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(text(&out).contains("edge/deploy.toml"), "{}", text(&out));
}
