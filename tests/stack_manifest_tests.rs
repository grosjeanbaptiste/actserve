//! ADR-190: a stack describes its deploy in `deploy.toml`, at the root of its repository.
use std::path::{Path, PathBuf};

use actserve::domain::{errors::DomainError, stack_manifest::StackManifest};

const EDGE: &str = r#"
name = "edge"
remote_dir = "/srv/demo/edge"
files = ["Caddyfile", "sites", "quadlet"]
units = "quadlet"
image = "registry.example/demo_edge:1"
secret = "demo-edge-prod"
env_path = "/dev/shm/demo-edge.env"
"#;

fn parse(text: &str) -> Result<StackManifest, DomainError> {
    StackManifest::parse(text, Path::new("/src/demo/deploy.toml"))
}

#[test]
fn every_key_is_read_and_the_files_are_relative_to_the_manifest() {
    let m = parse(EDGE).unwrap();
    assert_eq!(m.name, "edge");
    assert_eq!(m.remote_dir, "/srv/demo/edge");
    assert_eq!(
        m.files,
        [
            PathBuf::from("/src/demo/Caddyfile"),
            PathBuf::from("/src/demo/sites"),
            PathBuf::from("/src/demo/quadlet"),
        ]
    );
    assert_eq!(m.units, "quadlet");
    assert_eq!(m.image, "registry.example/demo_edge:1");
    assert_eq!(m.secret, "demo-edge-prod");
    assert_eq!(m.env_path, "/dev/shm/demo-edge.env");
    assert_eq!(m.source, PathBuf::from("/src/demo/deploy.toml"));
}

#[test]
fn an_unknown_key_is_refused_naming_the_manifest() {
    let e = parse(&format!("{EDGE}extra = 1\n")).unwrap_err();
    assert!(
        matches!(&e, DomainError::ValidationError(m) if m.contains("extra") && m.contains("/src/demo/deploy.toml")),
        "{e:?}"
    );
}

#[test]
fn a_missing_key_is_refused() {
    let text = EDGE.replace("secret = \"demo-edge-prod\"\n", "");
    let e = parse(&text).unwrap_err();
    assert!(
        matches!(&e, DomainError::ValidationError(m) if m.contains("secret")),
        "{e:?}"
    );
}

#[test]
fn a_manifest_that_cannot_be_read_is_a_validation_error_naming_it() {
    let e = StackManifest::load(Path::new("/nowhere/deploy.toml")).unwrap_err();
    assert!(
        matches!(&e, DomainError::ValidationError(m) if m.contains("/nowhere/deploy.toml")),
        "{e:?}"
    );
}

#[test]
fn load_reads_the_file_from_disk() {
    let dir = std::env::temp_dir().join(format!("actserve-manifest-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("deploy.toml");
    std::fs::write(&path, EDGE).unwrap();
    let m = StackManifest::load(&path).unwrap();
    assert_eq!(m.files[0], dir.join("Caddyfile"));
    assert_eq!(m.source, path);
}
