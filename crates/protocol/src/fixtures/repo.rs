//! Made-up repositories.

use crate::model::{GithubRepositoryName, GithubRepositorySaid, Linking, Repo, RepoOrigin, RepoUrl, Rev};

/// The repository `id`, named for its ID, with its checkout at `/<id>` on the hub's machine, whose address no worker
/// has said.
pub fn repo(id: &str) -> Repo {
    Repo {
        id: id.into(),
        name: id.into(),
        origin: RepoOrigin::Checkout { path: format!("/{id}") },
        link: Linking::NoAddress,
        created_at_ms: 0,
        rev: Rev::default(),
    }
}

/// What GitHub says of `repository`, such as `example/project`: that it's called that, at GitHub's addresses for that
/// name.
#[expect(clippy::unwrap_used, reason = "a test gives an owner and a name, which make valid addresses")]
pub fn github_repository_said(repository: &str) -> GithubRepositorySaid {
    let address = |url: String| RepoUrl::try_from(url).unwrap();
    GithubRepositorySaid {
        repository: GithubRepositoryName::try_from(repository.to_owned()).unwrap(),
        https: address(format!("https://github.com/{repository}")),
        ssh: address(format!("git@github.com:{repository}.git")),
    }
}
