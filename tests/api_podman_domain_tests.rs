//! The API deploy: the required env keys and the rollback, every value read from the manifest.
use std::path::Path;

use actserve::domain::{
    api_podman::{missing_env_keys, rollback_script},
    errors::DomainError,
    stack_manifest::StackManifest,
};

mod common;

fn req() -> Vec<String> {
    common::api_manifest().required
}

#[test]
fn a_full_env_lacks_nothing_and_each_missing_key_is_named() {
    assert!(missing_env_keys(&common::full_api_env(), &req()).is_empty());
    let env = common::full_api_env().replace("TURNSTILE_SECRET=v\n", "");
    assert_eq!(missing_env_keys(&env, &req()), ["TURNSTILE_SECRET"]);
    let env = common::full_api_env().replace("LIVEKIT_URL=v\n", "");
    assert_eq!(missing_env_keys(&env, &req()), ["LIVEKIT_URL"]);
    assert_eq!(
        missing_env_keys("", &req()).len(),
        common::full_api_env().lines().count()
    );
}

#[test]
fn an_empty_or_commented_key_is_missing_and_the_last_value_wins() {
    let env = common::full_api_env().replace("TURNSTILE_SECRET=v\n", "TURNSTILE_SECRET=\n");
    assert_eq!(missing_env_keys(&env, &req()), ["TURNSTILE_SECRET"]);
    let env = common::full_api_env().replace("TURNSTILE_SECRET=v\n", "#TURNSTILE_SECRET=v\n");
    assert_eq!(missing_env_keys(&env, &req()), ["TURNSTILE_SECRET"]);
    let env = common::full_api_env().replace(
        "TURNSTILE_SECRET=v\n",
        "TURNSTILE_SECRET=v\nTURNSTILE_SECRET=\n",
    );
    assert_eq!(missing_env_keys(&env, &req()), ["TURNSTILE_SECRET"]);
    let env = common::full_api_env().replace(
        "TURNSTILE_SECRET=v\n",
        "TURNSTILE_SECRET=\nTURNSTILE_SECRET=v\n",
    );
    assert!(missing_env_keys(&env, &req()).is_empty());
    let env = common::full_api_env().replace("TURNSTILE_SECRET=v\n", "TURNSTILE_SECRET=''\n");
    assert_eq!(missing_env_keys(&env, &req()), ["TURNSTILE_SECRET"]);
}

#[test]
fn only_a_matching_pair_of_quotes_is_removed() {
    let with = |v: &str| {
        common::full_api_env().replace("TURNSTILE_SECRET=v\n", &format!("TURNSTILE_SECRET={v}\n"))
    };
    assert!(missing_env_keys(&with("\"\""), &req()).contains(&"TURNSTILE_SECRET"));
    assert!(
        missing_env_keys(&with("'\""), &req()).is_empty(),
        "mismatched quotes are a value"
    );
    assert!(
        missing_env_keys(&with("'"), &req()).is_empty(),
        "a lone quote is a value"
    );
}

#[test]
fn a_key_the_manifest_does_not_require_is_never_missing() {
    let env = common::full_api_env();
    assert!(missing_env_keys(&env, &req()).is_empty());
    assert!(missing_env_keys(&env, &[]).is_empty());
    assert!(missing_env_keys("", &[]).is_empty());
}

#[test]
fn a_rollback_to_previous_retags_and_restarts_without_pulling() {
    let s = rollback_script(&common::api_manifest(), "previous").unwrap();
    assert_eq!(
        s,
        "set -e\n\
         podman tag registry.example/demo_api:previous registry.example/demo_api:latest\n\
         systemctl --user restart demo_api-api.service"
    );
}

#[test]
fn a_rollback_to_a_tag_pulls_it_first() {
    let s = rollback_script(&common::api_manifest(), "sha-abc123").unwrap();
    assert_eq!(
        s,
        "set -e\n\
         podman pull registry.example/demo_api:sha-abc123\n\
         podman tag registry.example/demo_api:sha-abc123 registry.example/demo_api:latest\n\
         systemctl --user restart demo_api-api.service"
    );
}

fn with_image(image: &str) -> StackManifest {
    let text = common::API_MANIFEST.replace("registry.example/demo_api:latest", image);
    StackManifest::parse(&text, Path::new("/src/api/deploy.toml")).unwrap()
}

#[test]
fn the_repository_is_the_image_without_its_tag_even_behind_a_registry_port() {
    let s = rollback_script(
        &with_image("registry.example:5000/demo_api:latest"),
        "previous",
    )
    .unwrap();
    assert!(
        s.contains("podman tag registry.example:5000/demo_api:previous registry.example:5000/demo_api:latest\n"),
        "{s}"
    );
    let s = rollback_script(&with_image("registry.example:5000/demo_api"), "previous").unwrap();
    assert!(
        s.contains("podman tag registry.example:5000/demo_api:previous registry.example:5000/demo_api:latest\n"),
        "{s}"
    );
}

#[test]
fn a_rollback_without_a_service_is_refused_naming_the_manifest() {
    let text = common::API_MANIFEST.replace("service = \"demo_api-api\"\n", "");
    let m = StackManifest::parse(&text, Path::new("/src/api/deploy.toml")).unwrap();
    let e = rollback_script(&m, "previous").unwrap_err();
    assert!(
        matches!(&e, DomainError::ValidationError(t) if t.contains("service") && t.contains("/src/api/deploy.toml")),
        "{e:?}"
    );
}

#[test]
fn a_tag_that_could_break_the_quoting_is_refused() {
    for bad in ["", "a b", "a'b", "a;b", "$(x)", "-x", "a/b", ":latest"] {
        assert!(
            rollback_script(&common::api_manifest(), bad).is_err(),
            "{bad:?}"
        );
    }
}
