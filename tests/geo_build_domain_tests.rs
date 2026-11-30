//! The geo build: stages, the commands run on the server, the signing-key check.
use actserve::domain::geo_build::{
    GEO_BUILD_NAME, GeoStage, SIGNING_KEY, build_script, env_has_value, follow_command,
};

#[test]
fn the_four_stages_parse_and_print_back() {
    for s in ["catalog", "tree", "publish", "all"] {
        assert_eq!(GeoStage::parse(s).unwrap().as_str(), s);
    }
}

#[test]
fn another_stage_is_refused_naming_the_four() {
    for s in ["", "All", "build", "tree;rm", "--stage"] {
        let e = GeoStage::parse(s).unwrap_err().to_string();
        assert!(e.contains("catalog|tree|publish|all"), "{e}");
    }
}

const IMAGE: &str = "ghcr.io/acteble/acteble_geo:latest";
const CONFIG: &str = "/opt/acteble/cdn/geo-build-config.yaml";

#[test]
fn the_script_sources_the_env_checks_the_secret_pulls_writes_the_config_then_starts_the_unit() {
    let s = build_script(GeoStage::Tree);
    let at = |p: &str| s.find(p).unwrap_or_else(|| panic!("{p}: {s}"));
    let source = at("set -a && . /dev/shm/acteble-cdn.env && set +a");
    let check = at("podman secret inspect --showsecret acteble-cdn | grep -q manifest_signing_key");
    let pull = at(&format!("podman pull {IMAGE}"));
    let config = at(&format!("> {CONFIG}"));
    let start = at("systemctl --user start acteble_cdn-geo-builder.service");
    assert!(
        source < check && check < pull && pull < config && config < start,
        "{s}"
    );
}

#[test]
fn a_missing_signing_key_in_the_secret_or_a_failed_pull_or_config_stops_before_the_start() {
    let s = build_script(GeoStage::All);
    assert!(s.contains("manifest_signing_key || {"), "{s}");
    assert!(
        s.contains(&format!("podman pull {IMAGE} || exit 1\n")),
        "{s}"
    );
    assert!(s.contains(&format!("> {CONFIG} || exit 1\n")), "{s}");
}

#[test]
fn the_stage_is_the_data_of_a_config_map_never_a_command_line() {
    for st in [
        GeoStage::Catalog,
        GeoStage::Tree,
        GeoStage::Publish,
        GeoStage::All,
    ] {
        let s = build_script(st);
        assert!(
            s.contains(&format!(
                "kind: ConfigMap\\nmetadata:\\n  name: geo-build\\ndata:\\n  GEO_STAGE: {}\\n",
                st.as_str()
            )),
            "{s}"
        );
        assert!(
            s.trim_end().ends_with("acteble_cdn-geo-builder.service"),
            "{s}"
        );
    }
}

#[test]
fn the_script_has_no_podman_run_and_no_docker_command() {
    let s = build_script(GeoStage::All);
    assert!(!s.contains("podman run"), "{s}");
    assert!(!s.contains("docker"), "{s}");
}

#[test]
fn the_build_name_is_the_container_of_the_kube_pod() {
    assert_eq!(GEO_BUILD_NAME, "acteble_cdn-geo-builder-geo-builder");
}

#[test]
fn following_streams_the_logs_then_reads_the_exit_code_from_the_events() {
    assert_eq!(
        follow_command(),
        "podman logs -f acteble_cdn-geo-builder-geo-builder; sleep 2; rc=$(podman events --since 24h --stream=false --filter event=died --filter container=acteble_cdn-geo-builder-geo-builder --format '{{.ContainerExitCode}}' | tail -1); exit ${rc:-1}"
    );
}

#[test]
fn a_set_signing_key_is_found() {
    assert!(env_has_value(
        "A=1\nCDN_MANIFEST_SIGNING_KEY=abc\nB=2\n",
        SIGNING_KEY
    ));
}

#[test]
fn a_missing_or_empty_signing_key_is_not_found() {
    assert!(!env_has_value("A=1\n", SIGNING_KEY));
    assert!(!env_has_value("CDN_MANIFEST_SIGNING_KEY=\n", SIGNING_KEY));
    assert!(!env_has_value(
        "# CDN_MANIFEST_SIGNING_KEY=abc\n",
        SIGNING_KEY
    ));
}

#[test]
fn a_key_that_only_ends_or_starts_like_the_wanted_one_does_not_count() {
    assert!(!env_has_value(
        "XCDN_MANIFEST_SIGNING_KEY=abc\n",
        SIGNING_KEY
    ));
    assert!(!env_has_value(
        "CDN_MANIFEST_SIGNING_KEY_OLD=abc\n",
        SIGNING_KEY
    ));
}

#[test]
fn only_the_first_line_of_the_key_is_what_counts() {
    assert!(env_has_value("CDN_MANIFEST_SIGNING_KEY=a=b\n", SIGNING_KEY));
    assert!(env_has_value("CDN_MANIFEST_SIGNING_KEY=abc", SIGNING_KEY));
}
