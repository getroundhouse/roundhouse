//! The hub can recognize a pre-existing clone even after the last workspace record is gone.
use uuid::Uuid;

pub fn project(id: &str) -> String {
    Uuid::new_v5(&Uuid::NAMESPACE_OID, id.as_bytes()).simple().to_string()
}

/// The repository's name, so a person can tell which each is, and the address's UUID, which every build works out the
/// same and no two addresses share.
pub fn name(url: &str) -> String {
    let last = url.trim_end_matches(['/', '\\']).rsplit(['/', '\\', ':']).next().unwrap_or_default();
    let repository: String = last
        .strip_suffix(".git")
        .unwrap_or(last)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '-' })
        .collect();
    let repository = match repository.trim_start_matches('.') {
        "" => "repository",
        named => named,
    };
    format!("{repository}-{}.git", Uuid::new_v5(&Uuid::NAMESPACE_URL, url.as_bytes()).simple())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_clone_is_named_for_its_repository_and_its_address() {
        let named = |url: &str| name(url).rsplit_once('-').unwrap().0.to_string();

        assert_eq!(named("https://github.com/ada/rails.git"), "rails");
        assert_eq!(named("git@github.com:ada/rails"), "rails");
        assert_eq!(named("https://github.com/ada/rails/"), "rails");
        assert_eq!(named(r"C:\code\my app.git"), "my-app");
        assert_eq!(named("https://example.com/.dotfiles"), "dotfiles");
        assert_eq!(named("https://example.com/"), "example.com");
        assert_eq!(named("/"), "repository");
        assert_ne!(name("https://github.com/ada/rails.git"), name("https://github.com/ada/rails"));
        assert_eq!(name("https://github.com/ada/rails"), name("https://github.com/ada/rails"));
        assert_eq!(Path::new(&name("https://github.com/ada/rails")).extension(), Some("git".as_ref()));
    }

    #[test]
    fn an_address_names_the_same_clone_on_every_build() {
        assert_eq!(name("https://github.com/ada/rails.git"), "rails-32c5b9a70a5f50d8b81edaaa133969f3.git");
    }
}
