//! The CDN stack deploy: names and the commands run on the server. The stack
//! is made of rootless Podman Quadlet units of the user session.
use crate::domain::observe::Stack;

/// The edge's network, which the cdn joins (ADR-190 slice 3 moves it to the cdn manifest).
const NETWORK_CHECK: &str = "podman network exists acteble_edge";
const NETWORK_APPLY: &str = "systemctl --user start acteble_edge-network.service";

pub const CDN_SECRET: &str = "acteble-cdn-prod";
pub const CDN_ENV_PATH: &str = "/dev/shm/acteble-cdn.env";
/// The Quadlet files copied from the CDN repository into the user's unit directory (relative to
/// the home of the server's user: `scp` resolves it there).
pub const CDN_UNIT_DIR: &str = ".config/containers/systemd";
pub const CDN_UNIT_FILES: [&str; 11] = [
    "quadlet/acteble_cdn.network",
    "quadlet/acteble_cdn_minio.volume",
    "quadlet/acteble_cdn_geo_work.volume",
    "quadlet/acteble_cdn-minio.kube",
    "quadlet/acteble_cdn-minio.yaml",
    "quadlet/acteble_cdn-checkpoint.kube",
    "quadlet/acteble_cdn-checkpoint.yaml",
    "quadlet/acteble_cdn-publisher.kube",
    "quadlet/acteble_cdn-publisher.yaml",
    "quadlet/acteble_cdn-geo-builder.kube",
    "quadlet/acteble_cdn-geo-builder.yaml",
];
/// The health scripts mounted read-only from the stack directory.
pub const CDN_HEALTH_SCRIPTS: [&str; 2] =
    ["quadlet/minio-health.sh", "quadlet/checkpoint-health.sh"];
const MC_IMAGE: &str = "cgr.dev/chainguard/minio-client@sha256:10388d580a724f356b94c9b2631b5a179039cabe8c76e9b37d86ed007d569b05";
const GEO_PREFIX: &str = "local/acteble-files/geo";
const CDN_PREFIX: &str = "local/acteble-files/cdn";

pub fn prepare_command() -> String {
    format!(
        "mkdir -p '{}' && mkdir -p \"$HOME/{CDN_UNIT_DIR}\"",
        Stack::Cdn.dir()
    )
}

/// Drops the `.container` units that the `.kube` units replace (two files for one service name
/// make Quadlet refuse both), loads the copied units, then the network the edge and the CDN
/// share: started (which creates it) only when absent.
pub fn network_command() -> String {
    format!(
        "rm -f \"$HOME/{CDN_UNIT_DIR}/acteble_cdn-minio.container\" \"$HOME/{CDN_UNIT_DIR}/acteble_cdn-checkpoint.container\" \"$HOME/{CDN_UNIT_DIR}/acteble_cdn-publisher.container\" \"$HOME/{CDN_UNIT_DIR}/acteble_cdn-geo-builder.container\" && systemctl --user daemon-reload && {{ {NETWORK_CHECK} || {NETWORK_APPLY}; }}"
    )
}

/// Pull the pinned image declared by the deployed checkpoint manifest, put the env file's values
/// in the Kubernetes `v1.Secret` `acteble-cdn` (read by all `.kube` units, never in a unit file),
/// then restart the units. The env file is on the server's tmpfs.
pub fn start_script() -> String {
    format!(
        "set -e\n\
         set -a && . {CDN_ENV_PATH} && set +a\n\
         cdn_image=$(awk '/^[[:space:]]*image:[[:space:]]*/ {{print $2; exit}}' \"$HOME/{CDN_UNIT_DIR}/acteble_cdn-checkpoint.yaml\")\n\
         [ -n \"$cdn_image\" ]\n\
         podman pull \"$cdn_image\"\n\
         b64() {{ printf %s \"$1\" | base64 | tr -d '\\n'; }}\n\
         {{ printf 'apiVersion: v1\\nkind: Secret\\nmetadata:\\n  name: acteble-cdn\\ndata:\\n  minio_root_user: %s\\n  minio_root_password: %s\\n  token_secret: %s\\n  manifest_publisher_key_id: %s\\n' \"$(b64 \"$MINIO_ROOT_USER\")\" \"$(b64 \"$MINIO_ROOT_PASSWORD\")\" \"$(b64 \"$CDN_TOKEN_SECRET\")\" \"$(b64 \"$CDN_MANIFEST_PUBLISHER_KEY_ID\")\"; \
         [ -z \"$CDN_MANIFEST_SIGNING_KEY\" ] || printf '  manifest_signing_key: %s\\n' \"$(b64 \"$CDN_MANIFEST_SIGNING_KEY\")\"; }} | podman secret create --replace acteble-cdn -\n\
         mkdir -p \"$HOME/.config/containers/containers.conf.d\"\n\
         printf '[containers]\\ndefault_ulimits = [\"nofile=262144:262144\"]\\n' > \"$HOME/.config/containers/containers.conf.d/acteble-cdn.conf\"\n\
         systemctl --user daemon-reload\n\
         systemctl --user restart acteble_cdn-minio.service acteble_cdn-checkpoint.service"
    )
}

/// Opens anonymous download on the `geo/` and `cdn/` prefixes on the private MinIO network
/// (`geo/` is read directly by `api.caddy`; `cdn/` is read anonymously by `cdn.caddy` only after
/// `forward_auth` validates the bearer token and strips `Authorization`). The credentials come from
/// the env file into the environment of a throwaway read-only client on the stack's network; none
/// is an argument. Retried: the store may still be starting.
pub fn geo_script() -> String {
    format!(
        "set -a && . {CDN_ENV_PATH} && set +a\n\
         export MC_HOST_local=\"http://$MINIO_ROOT_USER:$MINIO_ROOT_PASSWORD@cdn-minio:9000\"\n\
         for i in 1 2 3 4 5 6 7 8 9 10; do\n\
         podman run --rm --network acteble_cdn -e MC_HOST_local --cap-drop ALL --read-only --tmpfs /tmp {MC_IMAGE} --config-dir /tmp/.mc anonymous set download {GEO_PREFIX} && \
         podman run --rm --network acteble_cdn -e MC_HOST_local --cap-drop ALL --read-only --tmpfs /tmp {MC_IMAGE} --config-dir /tmp/.mc anonymous set download {CDN_PREFIX} && exit 0\n\
         sleep 3\n\
         done\n\
         exit 1"
    )
}
