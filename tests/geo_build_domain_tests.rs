//! The geo build: stages, the commands run on the server, the signing-key check.
use std::path::Path;

use actserve::domain::{
    errors::DomainError,
    geo_build::{GeoStage, SIGNING_KEY, build_command, env_has_value, follow_command},
    stack_manifest::StackManifest,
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

const CDN: &str = r#"
name = "cdn"
remote_dir = "/srv/demo/cdn"
files = ["deploy"]
units = "quadlet"
image = "registry.example/demo_geo:1"
secret = "demo-cdn-prod"
env_path = "/dev/shm/demo-cdn.env"
"#;

fn manifest(extra: &str) -> StackManifest {
    StackManifest::parse(&format!("{CDN}{extra}"), Path::new("/src/cdn/deploy.toml")).unwrap()
}

fn with_build() -> StackManifest {
    manifest("build = \"deploy/geo-build.sh\"\n")
}

#[test]
fn the_start_runs_the_stack_build_script_with_the_env_exported_and_the_stage() {
    for st in [
        GeoStage::Catalog,
        GeoStage::Tree,
        GeoStage::Publish,
        GeoStage::All,
    ] {
        assert_eq!(
            build_command(&with_build(), st).unwrap(),
            format!(
                "set -a && . /dev/shm/demo-cdn.env && set +a && sh '/srv/demo/cdn/deploy/geo-build.sh' start {}",
                st.as_str()
            )
        );
    }
}

#[test]
fn following_asks_the_same_script_for_the_build_s_logs_and_exit_code() {
    assert_eq!(
        follow_command(&with_build()).unwrap(),
        "sh '/srv/demo/cdn/deploy/geo-build.sh' follow"
    );
}

#[test]
fn a_manifest_without_a_build_script_is_refused_naming_it() {
    let m = manifest("");
    for e in [
        build_command(&m, GeoStage::All).unwrap_err(),
        follow_command(&m).unwrap_err(),
    ] {
        assert!(
            matches!(&e, DomainError::ValidationError(t) if t.contains("build") && t.contains("/src/cdn/deploy.toml")),
            "{e:?}"
        );
    }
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
