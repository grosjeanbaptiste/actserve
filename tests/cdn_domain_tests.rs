//! The CDN deploy: the commands run on the server, every value read from the stack manifest.
use std::path::Path;

use actserve::domain::{cdn::start_command, errors::DomainError, stack_manifest::StackManifest};

const CDN: &str = r#"
name = "cdn"
remote_dir = "/srv/demo/cdn"
files = ["quadlet", "deploy"]
units = "quadlet"
image = "registry.example/demo_geo:1"
secret = "demo-cdn-prod"
env_path = "/dev/shm/demo-cdn.env"
"#;

fn manifest(extra: &str) -> StackManifest {
    StackManifest::parse(&format!("{CDN}{extra}"), Path::new("/src/cdn/deploy.toml")).unwrap()
}

#[test]
fn the_start_runs_the_stack_script_with_the_env_exported() {
    assert_eq!(
        start_command(&manifest("start = \"deploy/start.sh\"\n")).unwrap(),
        "set -a && . /dev/shm/demo-cdn.env && set +a && sh '/srv/demo/cdn/deploy/start.sh'"
    );
}

#[test]
fn a_manifest_without_a_start_script_is_refused_naming_it() {
    let e = start_command(&manifest("")).unwrap_err();
    assert!(
        matches!(&e, DomainError::ValidationError(m) if m.contains("start") && m.contains("/src/cdn/deploy.toml")),
        "{e:?}"
    );
}
