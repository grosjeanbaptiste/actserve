//! The edge deploy: the commands run on the server (Podman, Quadlet), all read from the manifest.
use std::path::Path;

use actserve::domain::edge_deploy::{
    audit_command, binary_script, prepare_command, start_command, units_command,
};
use actserve::domain::stack_manifest::StackManifest;

fn manifest() -> StackManifest {
    StackManifest::parse(
        r#"
name = "edge"
remote_dir = "/srv/demo/edge"
files = ["Caddyfile", "quadlet"]
units = "quadlet"
image = "registry.example/demo_edge:1"
secret = "demo-edge-prod"
env_path = "/dev/shm/demo-edge.env"
"#,
        Path::new("/src/demo/deploy.toml"),
    )
    .unwrap()
}

#[test]
fn the_directories_are_created_idempotently() {
    assert_eq!(
        prepare_command(&manifest()),
        "mkdir -p '/srv/demo/edge' \"$HOME/.config/containers/systemd\" \"$HOME/.config/systemd/user\""
    );
}

#[test]
fn the_units_are_installed_where_quadlet_reads_them() {
    assert_eq!(
        units_command(&manifest()),
        "for f in '/srv/demo/edge/quadlet'/*; do case \"$f\" in *.socket) cp \"$f\" \"$HOME/.config/systemd/user/\";; *) cp \"$f\" \"$HOME/.config/containers/systemd/\";; esac; done"
    );
}

/// The server keeps no registry login: every image a unit names is pulled
/// here, logged in, or a private one is missing when systemd starts the unit.
#[test]
fn the_unit_images_are_pulled_then_the_binary_is_taken_out_and_the_container_removed() {
    assert_eq!(
        binary_script(&manifest()),
        "for i in $(sed -n 's/^Image=//p' '/srv/demo/edge/quadlet'/*.container); do podman pull \"$i\" || exit 1; done; podman pull registry.example/demo_edge:1 && id=$(podman create registry.example/demo_edge:1 /edge) && podman cp $id:/edge /srv/demo/edge/edge; rc=$?; podman rm $id >/dev/null 2>&1; exit $rc"
    );
}

#[test]
fn the_start_keeps_the_env_for_the_unit_then_runs_the_edge_under_podman() {
    assert_eq!(
        start_command(&manifest()),
        "install -m 600 /dev/shm/demo-edge.env '/srv/demo/edge/.env' && cd '/srv/demo/edge' && ./edge up --runtime podman --env-file /srv/demo/edge/.env && (podman image prune -f >/dev/null 2>&1 || true)"
    );
}

#[test]
fn no_command_names_docker() {
    let m = manifest();
    for c in [
        prepare_command(&m),
        units_command(&m),
        binary_script(&m),
        start_command(&m),
    ] {
        assert!(!c.contains("docker") && !c.contains("compose"), "{c}");
    }
}

#[test]
fn the_audit_runs_the_edge_binary_with_sudo_in_its_directory() {
    assert_eq!(
        audit_command(&manifest()),
        "cd '/srv/demo/edge' && sudo -n ./edge audit --runtime podman"
    );
}
