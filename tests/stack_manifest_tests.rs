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

#[test]
fn the_keys_of_one_kind_of_stack_are_optional() {
    let m = parse(EDGE).unwrap();
    assert_eq!((m.service, m.network, m.backup_dir), (None, None, None));
    let m = parse(&format!(
        "{EDGE}service = \"demo_edge-caddy\"\nnetwork = \"demo_edge\"\nbackup_dir = \"Backups/demo-edge\"\n"
    ))
    .unwrap();
    assert_eq!(m.service.as_deref(), Some("demo_edge-caddy"));
    assert_eq!(m.network.as_deref(), Some("demo_edge"));
    assert_eq!(m.backup_dir.as_deref(), Some("Backups/demo-edge"));
}

#[test]
fn a_unit_or_network_name_that_could_break_a_shell_command_is_refused() {
    for line in [
        "service = \"a b\"",
        "service = \"x;rm -rf ~\"",
        "service = \"-x\"",
        "network = \"n'$(id)\"",
        "network = \"\"",
    ] {
        let e = parse(&format!("{EDGE}{line}\n")).unwrap_err();
        assert!(
            matches!(&e, DomainError::ValidationError(m) if m.contains("/src/demo/deploy.toml")),
            "{line}: {e:?}"
        );
    }
}

#[test]
fn the_backup_directory_is_relative_to_home_and_never_climbs_out() {
    for bad in ["/tmp/x", "../x", "Backups/../../x", ""] {
        let e = parse(&format!("{EDGE}backup_dir = \"{bad}\"\n")).unwrap_err();
        assert!(
            matches!(&e, DomainError::ValidationError(m) if m.contains("backup_dir")),
            "{bad}: {e:?}"
        );
    }
}

#[test]
fn the_start_script_is_read_relative_to_the_remote_directory() {
    assert_eq!(parse(EDGE).unwrap().start, None);
    let m = parse(&format!("{EDGE}start = \"deploy/start.sh\"\n")).unwrap();
    assert_eq!(m.start.as_deref(), Some("deploy/start.sh"));
}

#[test]
fn the_start_script_never_leaves_the_remote_directory_nor_breaks_a_shell_command() {
    for bad in [
        "/tmp/x.sh",
        "../x.sh",
        "deploy/../../x.sh",
        "",
        "a'b.sh",
        "a b.sh",
    ] {
        let e = parse(&format!("{EDGE}start = \"{bad}\"\n")).unwrap_err();
        assert!(
            matches!(&e, DomainError::ValidationError(m) if m.contains("start")),
            "{bad}: {e:?}"
        );
    }
}

#[test]
fn the_build_script_follows_the_rules_of_the_start_script() {
    assert_eq!(parse(EDGE).unwrap().build, None);
    let m = parse(&format!("{EDGE}build = \"deploy/geo-build.sh\"\n")).unwrap();
    assert_eq!(m.build.as_deref(), Some("deploy/geo-build.sh"));
    for bad in ["/tmp/x.sh", "../x.sh", "", "a'b.sh", "a b.sh"] {
        let e = parse(&format!("{EDGE}build = \"{bad}\"\n")).unwrap_err();
        assert!(
            matches!(&e, DomainError::ValidationError(m) if m.contains("build")),
            "{bad}: {e:?}"
        );
    }
}

#[test]
fn the_required_env_keys_are_read_and_default_to_none() {
    assert!(parse(EDGE).unwrap().required.is_empty());
    let m = parse(&format!("{EDGE}required = [\"JWT_SECRET\", \"A_1\"]\n")).unwrap();
    assert_eq!(m.required, ["JWT_SECRET", "A_1"]);
}

#[test]
fn a_required_key_that_is_not_an_env_name_is_refused() {
    for bad in ["", "a", "A B", "A=B", "A;B", "$A"] {
        let e = parse(&format!("{EDGE}required = [\"{bad}\"]\n")).unwrap_err();
        assert!(
            matches!(&e, DomainError::ValidationError(m) if m.contains("required")),
            "{bad}: {e:?}"
        );
    }
}
