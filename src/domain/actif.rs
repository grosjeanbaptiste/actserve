//! The Actif API deploy: a release exported from a commit, built on the server, run by the
//! Quadlet `.kube` unit the `Actif` repository ships (`quadlet/actif-api.{kube,yaml}`).

/// Releases of the source, one directory per commit.
pub const ACTIF_DIR: &str = "/opt/acteble/actif/releases";
const UNIT_DIR: &str = "$HOME/.config/containers/systemd";
/// Free memory a Rust release build needs: the VPS has 3.9 GiB and no swap, so a build that
/// runs out of it takes the other stacks down with it.
pub const MIN_AVAILABLE_MB: u32 = 2048;

/// A full lowercase SHA-1: it names a directory, an image tag and goes into shell commands.
pub fn valid_commit(commit: &str) -> bool {
    commit.len() == 40
        && commit
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn release_dir(commit: &str) -> String {
    format!("{ACTIF_DIR}/{commit}")
}

/// Fails with exit 5 and says why when the server has too little memory left to build.
pub fn memory_command() -> String {
    format!(
        "a=$(free -m | awk '/^Mem:/ {{print $7}}'); [ \"$a\" -ge {MIN_AVAILABLE_MB} ] || {{ echo \"only $a MiB available, {MIN_AVAILABLE_MB} needed: no build\" >&2; exit 5; }}"
    )
}

pub fn prepare_command(commit: &str) -> String {
    format!(
        "mkdir -p '{}' && mkdir -p \"{UNIT_DIR}\"",
        release_dir(commit)
    )
}

/// Unpacks the uploaded `source.tar` and builds the image, tagged with the commit.
pub fn build_command(commit: &str) -> String {
    format!(
        "cd '{}' && tar -xf source.tar && rm -f source.tar && podman build -t localhost/actif-api:{commit} .",
        release_dir(commit)
    )
}

/// The manifest names the image by commit; the unit comes from the same export. The previous
/// image and release stay on disk: deploying an older commit is the rollback.
pub fn install_command(commit: &str) -> String {
    let dir = release_dir(commit);
    format!(
        "sed 's/COMMIT/{commit}/' '{dir}/quadlet/actif-api.yaml' > \"{UNIT_DIR}/actif-api.yaml\" && cp '{dir}/quadlet/actif-api.kube' \"{UNIT_DIR}/actif-api.kube\" && systemctl --user daemon-reload && systemctl --user restart actif-api.service"
    )
}

/// `GET /health` from inside the edge network (the API publishes no host port), by the image
/// itself (bash and its `/dev/tcp`; no extra image), retried while the pod starts.
pub fn health_command(commit: &str) -> String {
    format!(
        "for i in 1 2 3 4 5 6 7 8 9 10; do podman run --rm --network acteble_edge --entrypoint /bin/bash localhost/actif-api:{commit} -c 'exec 3<>/dev/tcp/actif-api/8790 && printf \"GET /health HTTP/1.0\\r\\n\\r\\n\" >&3 && head -n 1 <&3' | grep -q ' 200' && exit 0; sleep 3; done; echo 'actif-api: /health did not answer 200' >&2; exit 1"
    )
}
