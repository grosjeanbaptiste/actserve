//! Fixtures shared by the integration tests of the API deploy.
#![allow(dead_code)]
use std::path::Path;

use actserve::domain::stack_manifest::StackManifest;

/// The API stack's manifest, as a stack repository would ship it (ADR-190).
pub const API_MANIFEST: &str = r#"
name = "api"
remote_dir = "/srv/demo/api"
files = ["server/quadlet", "server/deploy"]
units = "quadlet"
image = "registry.example/demo_api:latest"
secret = "demo-api-prod"
env_path = "/dev/shm/demo-api.env"
service = "demo_api-api"
start = "deploy/start.sh"
required = ["APP_AUTH__JWT_SECRET", "POSTGRES_PASSWORD", "TURNSTILE_SECRET", "LIVEKIT_URL"]
"#;

/// `API_MANIFEST`, read as if it were `/src/api/deploy.toml`.
pub fn api_manifest() -> StackManifest {
    StackManifest::parse(API_MANIFEST, Path::new("/src/api/deploy.toml")).unwrap()
}

/// A prod env holding every required key of the manifest, each set to `v`.
pub fn full_api_env() -> String {
    api_manifest()
        .required
        .iter()
        .map(|k| format!("{k}=v\n"))
        .collect()
}
