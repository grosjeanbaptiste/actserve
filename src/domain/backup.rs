//! The edge backup: the certificates of the running edge, as a gzip tar.

/// Runs on the server as the rootless Podman user: finds the running container of the
/// Quadlet unit `service` (Quadlet names it `systemd-<service>`; fails when there is none),
/// reads its data volume read-only and writes a gzip tar of it to stdout.
/// `service` is checked by the manifest (`[A-Za-z0-9_.-]`).
pub fn backup_script(service: &str) -> String {
    format!(
        r#"c=$(podman ps -q --filter name=^systemd-{service}$) && [ -n "$c" ] && podman run --rm --volumes-from "$c":ro --entrypoint tar "$(podman inspect -f '{{{{.Config.Image}}}}' "$c")" czf - -C /data ."#
    )
}

/// `stack` is the manifest's `name`.
pub fn archive_name(stack: &str, stamp: &str) -> String {
    format!("{stack}-certs-{stamp}.tar.gz")
}

/// Volume archives, under `$HOME`.
pub const VOLUME_DIR: &str = "Backups/actserve-volumes";

/// Where a restore puts the archive on the server (relative to the ssh user's home, mode 0700).
pub const RESTORE_DIR: &str = ".cache/actserve-restore";

/// A Podman volume (or archive file) name: `[A-Za-z0-9][A-Za-z0-9_.-]*`. It is put
/// into a remote shell command, so nothing else passes.
pub fn valid_volume(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

pub fn volume_archive_name(volume: &str, stamp: &str) -> String {
    format!("{volume}-{stamp}.tar")
}

/// Streams the volume as a tar to stdout. The volume is read live: stop its
/// writers first for a consistent copy (MinIO, a database).
pub fn export_script(volume: &str) -> String {
    format!("podman volume export {volume}")
}

pub fn prepare_script() -> String {
    format!("mkdir -p {RESTORE_DIR} && chmod 700 {RESTORE_DIR}")
}

/// Imports the uploaded archive `file` into `volume`, created when missing. Refuses
/// (exit 4) a volume a running container uses or that holds data: a restore never
/// merges into live data. The archive is removed whatever happens.
pub fn import_script(volume: &str, file: &str) -> String {
    format!(
        r#"f={RESTORE_DIR}/{file}; fail() {{ echo "{volume}: $1" >&2; rm -f "$f"; exit 4; }}; [ -z "$(podman ps -q --filter volume={volume})" ] || fail "in use: stop its unit first"; if podman volume exists {volume}; then [ -z "$(podman unshare ls -A "$(podman volume inspect -f '{{{{.Mountpoint}}}}' {volume})")" ] || fail "not empty: restore into a new volume"; fi; podman volume exists {volume} || podman volume create {volume} >/dev/null; podman volume import {volume} "$f"; rc=$?; rm -f "$f"; exit $rc"#
    )
}
