//! The edge deploy: the commands run on the server, every value read from the stack manifest.
//! What stays here is the contract (ADR-190 point 4): the image holds `/edge`, which answers
//! `edge up`; a `.socket` unit goes to systemd, the others to Quadlet.
use crate::domain::stack_manifest::StackManifest;

/// Where Quadlet reads the user units of the login user (rootless Podman).
const UNIT_DIR: &str = "$HOME/.config/containers/systemd";
/// Where systemd reads plain user units: Quadlet ignores `.socket` files.
const SOCKET_DIR: &str = "$HOME/.config/systemd/user";

pub fn prepare_command(m: &StackManifest) -> String {
    format!(
        "mkdir -p '{}' \"{UNIT_DIR}\" \"{SOCKET_DIR}\"",
        m.remote_dir
    )
}

/// Installs the copied units: `.socket` files to systemd, the others to Quadlet.
/// Nothing is enabled here; `edge up` starts the sockets.
pub fn units_command(m: &StackManifest) -> String {
    format!(
        "for f in '{}/{}'/*; do case \"$f\" in *.socket) cp \"$f\" \"{SOCKET_DIR}/\";; *) cp \"$f\" \"{UNIT_DIR}/\";; esac; done",
        m.remote_dir, m.units
    )
}

/// Pulls every image the units name (the server keeps no registry login, so a
/// private one would be missing when systemd starts its unit), then takes the
/// `/edge` binary out of the image; no socket is mounted. The temporary
/// container is removed whether the copy worked or not.
pub fn binary_script(m: &StackManifest) -> String {
    let (image, dir, units) = (&m.image, &m.remote_dir, &m.units);
    format!(
        "for i in $(sed -n 's/^Image=//p' '{dir}/{units}'/*.container); do podman pull \"$i\" || exit 1; done; podman pull {image} && id=$(podman create {image} /edge) && podman cp $id:/edge {dir}/edge; rc=$?; podman rm $id >/dev/null 2>&1; exit $rc"
    )
}

/// Keeps the config (domains only) where the Caddy unit reads it (`EnvironmentFile=`),
/// then lets the edge enable the sites, reload the units and start or reload Caddy.
/// The config arrives on the server's tmpfs; the caller removes that copy.
pub fn start_command(m: &StackManifest) -> String {
    let (env, dir) = (&m.env_path, &m.remote_dir);
    format!(
        "install -m 600 {env} '{dir}/.env' && cd '{dir}' && ./edge up --runtime podman --env-file {dir}/.env && (podman image prune -f >/dev/null 2>&1 || true)"
    )
}

/// The edge audits its own host (root needed: firewall, sshd); run where its binary lives.
pub fn audit_command(m: &StackManifest) -> String {
    format!(
        "cd '{}' && sudo -n ./edge audit --runtime podman",
        m.remote_dir
    )
}
