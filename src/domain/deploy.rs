//! Names shared by the image deploys: the ghcr login and the image tags they accept.

pub const GHCR_SECRET: &str = "ghcr-read-packages";
pub(crate) const GHCR_USER: &str = "grosjeanbaptiste";
/// A GHCR tag: letters, digits, `_`, `-`, `.`; never leading `-` or `.`.
pub fn valid_image_tag(tag: &str) -> bool {
    !tag.is_empty()
        && !tag.starts_with(['-', '.'])
        && tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}
