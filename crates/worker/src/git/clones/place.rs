use std::path::PathBuf;

use protocol::model::ProjectId;
use protocol::worker::RepoSource;
use uuid::Uuid;

/// Starts with a dot, which no clone's name does, so the clones directory lists only whole clones.
pub(super) const MAKING: &str = ".making";

pub(crate) struct Clones {
    pub(super) dir: PathBuf,
}

impl Clones {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The checkout, or where the clone of the address is, whether or not it's there.
    pub(crate) fn repository(&self, source: &RepoSource) -> PathBuf {
        match source {
            RepoSource::Checkout { path } => PathBuf::from(path),
            RepoSource::Clone { url } => self.of(url),
            RepoSource::ProjectClone { project_id, url } => self.project(project_id).of(url),
        }
    }

    /// A project can be renamed. Its ID stays the same and needn't be a valid path component.
    pub(super) fn project(&self, id: &ProjectId) -> Self {
        let key = Uuid::new_v5(&Uuid::NAMESPACE_OID, id.as_str().as_bytes());
        Self::new(self.dir.join(key.simple().to_string()))
    }

    pub(super) fn of(&self, url: &str) -> PathBuf {
        self.dir.join(name(url))
    }

    /// The lock's file is never deleted, since workers share it.
    pub(super) fn making(&self, url: &str) -> (PathBuf, PathBuf) {
        let (making, name) = (self.dir.join(MAKING), name(url));
        (making.join(&name), making.join(format!("{name}.lock")))
    }
}

/// The repository's name, so a person can tell which each is, and the address's UUID, which every build works out the
/// same and no two addresses share.
fn name(url: &str) -> String {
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
