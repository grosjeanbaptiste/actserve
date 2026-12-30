//! The names shared by the image deploys and the image tags they accept.
use actserve::domain::deploy::{GHCR_SECRET, valid_image_tag};
use actserve::domain::secret::valid_secret_name;

#[test]
fn the_ghcr_secret_is_a_valid_secret_name() {
    assert!(valid_secret_name(GHCR_SECRET));
    assert_eq!(GHCR_SECRET, "ghcr-read-packages");
}

#[test]
fn an_image_tag_that_could_break_the_quoting_is_refused() {
    for bad in ["", "a b", "a'b", "a;b", "$(x)", "-x", "a/b", ":latest"] {
        assert!(!valid_image_tag(bad), "{bad:?}");
    }
    for good in ["previous", "latest", "sha-0a1b2c", "v1.2.3", "A_b-c.d"] {
        assert!(valid_image_tag(good), "{good:?}");
    }
}
