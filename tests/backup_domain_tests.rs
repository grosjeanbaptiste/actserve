//! The edge backup: archive name and the remote command, both from the manifest's values.
use actserve::domain::backup::{archive_name, backup_script};

fn script() -> String {
    backup_script("demo_edge-caddy")
}

#[test]
fn the_archive_name_carries_the_stack_and_the_stamp() {
    assert_eq!(
        archive_name("edge", "20261124T210000"),
        "edge-certs-20261124T210000.tar.gz"
    );
}

#[test]
fn the_script_finds_the_caddy_quadlet_container_and_fails_without_it() {
    assert!(script().starts_with(
        "c=$(podman ps -q --filter name=^systemd-demo_edge-caddy$) && [ -n \"$c\" ] && "
    ));
}

#[test]
fn the_script_asks_podman_for_the_image_of_that_container() {
    assert!(script().contains(r#""$(podman inspect -f '{{.Config.Image}}' "$c")""#));
}

#[test]
fn the_script_has_no_docker_command_or_compose_label() {
    assert!(!script().contains("docker"));
    assert!(!script().contains("com.docker"));
}

#[test]
fn the_script_reads_the_volume_read_only_and_streams_a_gzip_tar_to_stdout() {
    let s = script();
    assert!(s.contains(r#"--volumes-from "$c":ro"#));
    assert!(s.contains("--entrypoint tar"));
    assert!(s.ends_with("czf - -C /data ."));
    assert!(s.contains("podman run --rm"));
}
