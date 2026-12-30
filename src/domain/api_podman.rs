//! The API stack deploy: rootless Podman Quadlet units of the ssh user, every value read from
//! the stack manifest. What stays here is the contract (ADR-190 point 4): the manifest's
//! `start` script keeps the image it replaces as `:previous`, so a rollback finds it.
use crate::domain::{deploy::valid_image_tag, errors::DomainError, stack_manifest::StackManifest};

/// The value of `key` in `env`: last occurrence wins, one pair of surrounding quotes is removed.
fn value<'a>(env: &'a str, key: &str) -> &'a str {
    let found = env
        .lines()
        .filter_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .next_back()
        .unwrap_or("");
    let bytes = found.as_bytes();
    match bytes {
        [q @ (b'\'' | b'"'), .., last] if q == last => &found[1..found.len() - 1],
        _ => found,
    }
}

/// The keys of `required` that `env` leaves out or empty.
pub fn missing_env_keys<'a>(env: &str, required: &'a [String]) -> Vec<&'a str> {
    required
        .iter()
        .map(String::as_str)
        .filter(|k| value(env, k).is_empty())
        .collect()
}

/// The manifest's image without its tag (a registry port is not a tag).
fn repository(image: &str) -> &str {
    let name_start = image.rfind('/').map_or(0, |i| i + 1);
    match image[name_start..].rfind(':') {
        Some(i) => &image[..name_start + i],
        None => image,
    }
}

/// Restart the stack on `tag`: retag it `:latest`, which the unit runs. `previous` is already on
/// the server (kept by the last deploy's `start`); any other tag is pulled first.
pub fn rollback_script(m: &StackManifest, tag: &str) -> Result<String, DomainError> {
    if !valid_image_tag(tag) {
        return Err(DomainError::ValidationError(format!(
            "invalid image tag {tag:?}"
        )));
    }
    let service = m.service.as_deref().ok_or_else(|| {
        DomainError::ValidationError(format!(
            "{}: no service to restart (key `service`)",
            m.source.display()
        ))
    })?;
    let repo = repository(&m.image);
    let image = format!("{repo}:{tag}");
    let pull = if tag == "previous" {
        String::new()
    } else {
        format!("podman pull {image}\n")
    };
    Ok(format!(
        "set -e\n{pull}podman tag {image} {repo}:latest\nsystemctl --user restart {service}.service"
    ))
}
