//! ADR-190: actserve runs operations for any project, so its sources name none.
//! `ALLOWED` is the debt of 2026-12-27; a slice removes its files from it, never adds one.
use std::path::{Path, PathBuf};

const ALLOWED: &[&str] = &[
    "src/actif_cli.rs",
    "src/adapters/outbound/system/ssh_edge_audit.rs",
    "src/application/cdn_deploy_service.rs",
    "src/application/deploy_service.rs",
    "src/application/edge_deploy_service.rs",
    "src/backup_cli.rs",
    "src/cdn_cli.rs",
    "src/deploy_cli.rs",
    "src/domain/actif.rs",
    "src/domain/api_podman.rs",
    "src/domain/backup.rs",
    "src/domain/baseline.rs",
    "src/domain/cdn.rs",
    "src/domain/deploy.rs",
    "src/domain/edge_deploy.rs",
    "src/domain/geo_build.rs",
    "src/domain/observe.rs",
    "src/domain/rotate.rs",
    "src/domain/stacks.rs",
    "src/edge_cli.rs",
    "src/fleet_cli.rs",
    "src/rotate_cli.rs",
    "src/stack_wiring.rs",
];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn naming_the_project() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&root.join("src"), &mut files);
    let mut hits: Vec<String> = files
        .iter()
        .filter(|f| {
            std::fs::read_to_string(f)
                .unwrap()
                .to_lowercase()
                .contains("acteble")
        })
        .map(|f| f.strip_prefix(root).unwrap().display().to_string())
        .collect();
    hits.sort();
    hits
}

#[test]
fn no_source_names_the_project_outside_the_allowed_debt() {
    let new: Vec<_> = naming_the_project()
        .into_iter()
        .filter(|f| !ALLOWED.contains(&f.as_str()))
        .collect();
    assert!(
        new.is_empty(),
        "these sources name Acteble (ADR-190): {new:?}"
    );
}

#[test]
fn every_allowed_file_still_names_the_project_so_the_list_only_shrinks() {
    let hits = naming_the_project();
    let paid: Vec<_> = ALLOWED
        .iter()
        .filter(|f| !hits.iter().any(|h| h == *f))
        .collect();
    assert!(
        paid.is_empty(),
        "remove from ALLOWED, the debt is paid: {paid:?}"
    );
}
