use crate::model::{GithubRepositoryName, GithubRepositorySaid, Linking, Project, RepoOrigin, RepoUrl, Rev};

pub fn project(id: &str) -> Project {
    Project {
        archived_at_ms: None,
        id: id.into(),
        name: id.into(),
        origin: RepoOrigin::Checkout { path: format!("/{id}") },
        link: Linking::NoAddress,
        created_at_ms: 0,
        github_account: None,
        tool_servers: None,
        workspace_scripts: None,
        machines: std::collections::BTreeMap::new(),
        images: Vec::new(),
        rev: Rev::default(),
    }
}

#[expect(clippy::unwrap_used, reason = "a test gives an owner and a name, which make valid addresses")]
pub fn github_repository_said(repository: &str) -> GithubRepositorySaid {
    let address = |url: String| RepoUrl::try_from(url).unwrap();
    GithubRepositorySaid {
        repository: GithubRepositoryName::try_from(repository.to_owned()).unwrap(),
        https: address(format!("https://github.com/{repository}")),
        ssh: address(format!("git@github.com:{repository}.git")),
    }
}
