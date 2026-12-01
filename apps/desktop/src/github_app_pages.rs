use protocol::model::{GithubAppSlug, GithubRepositoryName, GithubUsername};

/// GitHub's page of apps while what it calls the app isn't known, as `docs/spec/settings.md` says.
pub(crate) fn install_page(slug: Option<&GithubAppSlug>) -> String {
    match slug {
        Some(slug) => format!("https://github.com/apps/{slug}/installations/new"),
        None => "https://github.com/apps/".to_string(),
    }
}

/// Whether `on` owns `repository`, comparing names without case, as GitHub does. An app of your own is installed only
/// on its owner.
pub(crate) fn installed_on_owner(repository: &GithubRepositoryName, on: &GithubUsername) -> bool {
    repository.owner().eq_ignore_ascii_case(on.as_str())
}
