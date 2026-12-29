//! The geo build on the CDN host: stages and the commands run on the server.
use crate::domain::errors::DomainError;

/// The cdn stack's secret and its tmpfs copy (ADR-190 slice 3b moves them to the cdn manifest).
pub const CDN_SECRET: &str = "acteble-cdn-prod";
pub const CDN_ENV_PATH: &str = "/dev/shm/acteble-cdn.env";

/// Name of the container of the `acteble_cdn-geo-builder` Pod (`<pod>-<container>`).
pub const GEO_BUILD_NAME: &str = "acteble_cdn-geo-builder-geo-builder";
/// The secret key that signs the geo manifest; a build without it is refused.
pub const SIGNING_KEY: &str = "CDN_MANIFEST_SIGNING_KEY";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeoStage {
    Catalog,
    Tree,
    Publish,
    All,
}

impl GeoStage {
    pub fn parse(s: &str) -> Result<Self, DomainError> {
        match s {
            "catalog" => Ok(Self::Catalog),
            "tree" => Ok(Self::Tree),
            "publish" => Ok(Self::Publish),
            "all" => Ok(Self::All),
            other => Err(DomainError::ValidationError(format!(
                "cdn-build-geo: stage {other:?} must be catalog|tree|publish|all"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Catalog => "catalog",
            Self::Tree => "tree",
            Self::Publish => "publish",
            Self::All => "all",
        }
    }
}

const GEO_IMAGE: &str = "ghcr.io/acteble/acteble_geo:latest";
const GEO_CONFIG: &str = "/opt/acteble/cdn/geo-build-config.yaml";

/// Starts the `acteble_cdn-geo-builder` `.kube` unit of the CDN repository. The stage is the data
/// of its `geo-build` ConfigMap (a Pod argument is `$(GEO_STAGE)`); the signing key comes from
/// the `acteble-cdn` Secret that `cdn-deploy` wrote, so a missing key stops here. No value is
/// ever an argument.
pub fn build_script(stage: GeoStage) -> String {
    format!(
        "set -a && . {CDN_ENV_PATH} && set +a\n\
         podman secret inspect --showsecret acteble-cdn | grep -q manifest_signing_key || {{ echo 'manifest_signing_key missing from the acteble-cdn Secret: run cdn-deploy first' >&2; exit 1; }}\n\
         podman pull {GEO_IMAGE} || exit 1\n\
         printf 'apiVersion: v1\\nkind: ConfigMap\\nmetadata:\\n  name: geo-build\\ndata:\\n  GEO_STAGE: {stage}\\n' > {GEO_CONFIG} || exit 1\n\
         systemctl --user start acteble_cdn-geo-builder.service",
        stage = stage.as_str(),
    )
}

/// Streams the logs of the Pod's container, then reads its exit code from the Podman events: the
/// service ends with status 0 whatever the container did, and `kube down` removes the container
/// at once. ponytail: the last `died` event of 24 h; a start that never ran keeps the old code
/// (`start` fails first in that case).
pub fn follow_command() -> String {
    format!(
        "podman logs -f {GEO_BUILD_NAME}; sleep 2; rc=$(podman events --since 24h --stream=false --filter event=died --filter container={GEO_BUILD_NAME} --format '{{{{.ContainerExitCode}}}}' | tail -1); exit ${{rc:-1}}"
    )
}

/// True when `env` (KEY=VALUE lines) sets `key` to a non-empty value.
pub fn env_has_value(env: &str, key: &str) -> bool {
    env.lines()
        .filter_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .any(|v| !v.is_empty())
}
