#![cfg(test)]

use protocol::model::{RepoOrigin, RepoUrl};

use crate::support::{TestDaemon, git, wait_until};

/// One example of the wiring: what a worker says and what the hub keeps are each tested by their own crates.
#[test]
fn adding_a_checkout_keeps_its_address_without_its_credential() {
    let daemon = TestDaemon::start();
    git(&daemon.repo(), &["remote", "add", "origin", "https://ada:ghp_made_up@example.invalid/ada/repo.git"]);
    let client = daemon.client();
    let added = test_hub::add_checkout(&client, &daemon.repo());

    assert!(matches!(added.origin, RepoOrigin::Linked { .. }), "ProjectAdd read the checkout before adding it");
    let expected = RepoUrl::try_from("https://example.invalid/ada/repo.git".to_owned()).unwrap();
    assert_eq!(added.origin.url(), Some(&expected));
}

#[test]
fn preview_and_add_leave_a_folder_untouched_until_the_first_workspace_needs_a_commit() {
    use protocol::client::records::{AddTo, CheckProjectFolder, FolderState, ProjectAdd, RepositoryChoice};

    let daemon = TestDaemon::start();
    let client = daemon.client();
    let folder = daemon.path("drafts");
    std::fs::create_dir(&folder).unwrap();
    let file = folder.join("notes");
    std::fs::write(&file, "draft").unwrap();
    let preview =
        |path: &std::path::Path| client.call(CheckProjectFolder { path: path.to_string_lossy().into_owned() });
    assert!(preview(&file).is_err());
    assert_eq!(preview(&folder).unwrap().state, Some(FolderState::OutsideGit));
    assert!(!folder.join(".git").exists());

    git(&folder, &["init", "-q", "-b", "main"]);
    assert_eq!(preview(&folder).unwrap().state, Some(FolderState::NoCommits));
    assert!(git(&folder, &["ls-files"]).is_empty());
    assert!(git(&folder, &["branch", "--list"]).is_empty());
    git(&folder, &["config", "user.name", "Ada"]);
    git(&folder, &["config", "user.email", "ada@example.org"]);
    let result = client
        .call(ProjectAdd {
            client_request_id: client_core::new_request_id(),
            project: AddTo::New { name: "Drafts".into() },
            repositories: vec![RepositoryChoice::Folder { path: folder.to_string_lossy().into_owned() }],
            clones: None,
        })
        .unwrap();
    let project = result.added.unwrap();
    assert!(git(&folder, &["branch", "--list"]).is_empty());
    let workspace = test_hub::create_workspace(&client, &project).unwrap();
    assert_eq!(workspace.base_ref.as_deref(), Some("main"));
    let path = std::path::Path::new(workspace.path.as_deref().unwrap());
    assert!(git(path, &["ls-tree", "HEAD"]).is_empty());
    assert!(!path.join("notes").exists());
    assert_eq!(preview(&folder).unwrap().state, Some(FolderState::HasCommits));
    assert_eq!(std::fs::read_to_string(file).unwrap(), "draft");
}

#[test]
fn a_first_project_waits_for_both_checkouts_and_each_workspace_uses_the_one_picked() {
    use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice, RepositoryStep};
    use protocol::model::{AgentKind, NewWorkspaceDraftToKeep};

    let repositories = hub::GithubRepositories::default();
    repositories.set("R_project", "example/project");
    repositories.set("R_api", "example/api");
    let github = crate::support::github::StandInGithub::with_repositories(Some(repositories));
    let (daemon, _gh) = github.daemon();
    let client = daemon.client();
    let api = daemon.path("api");
    let plan = ProjectAdd {
        client_request_id: client_core::new_request_id(),
        project: AddTo::New { name: "Site".into() },
        repositories: [daemon.repo(), api.clone()]
            .map(|p| RepositoryChoice::Folder { path: p.to_string_lossy().into_owned() })
            .to_vec(),
        clones: None,
    };
    let failed = client.call(plan.clone()).unwrap();
    assert_eq!(failed.added, None);
    assert!(matches!(&failed.steps[..], [RepositoryStep::Ready, RepositoryStep::Failed { .. }]));
    let held = client.records().unwrap();
    assert!(held.projects.is_empty() && held.repositories.is_empty());

    process::testing::repository_with_a_commit(&api);
    let preview = protocol::client::records::CheckProjectFolder { path: api.to_string_lossy().into_owned() };
    assert!(!client.call(preview.clone()).unwrap().has_address);
    git(&api, &["remote", "add", "origin", "https://github.com/example/api.git"]);
    assert_eq!(client.call(preview).unwrap().github.unwrap().as_str(), "example/api");
    let done = client.call(plan.clone()).unwrap();
    let project_id = done.added.clone().unwrap();
    assert_eq!(client.call(plan).unwrap(), done);
    let held = client.records().unwrap();
    assert_eq!(held.projects.len(), 1);
    assert_eq!(held.projects[0].name, "Site");
    assert_eq!(held.repositories.len(), 2);
    assert!(client.records().unwrap().workspaces.is_empty());
    let (url, _heard) = crate::tool_servers::stand_in();
    crate::tool_servers::add_to(&client, crate::tool_servers::adding(url), project_id.clone());
    for (path, repository, number) in [(daemon.repo(), "example/project", 7), (api, "example/api", 8)] {
        let path = path.canonicalize().unwrap();
        let repo = held.repositories.iter().find(|r| r.origin.checkout() == path.to_str()).unwrap();
        let asked = NewWorkspaceDraftToKeep {
            project_id: Some(project_id.clone()),
            repository_id: Some(repo.id.clone()),
            agent: Some(AgentKind::Claude),
            ..Default::default()
        };
        let made = client.new_workspace_create(&asked, client_core::new_request_id()).unwrap();
        let (made, chat) = (made.workspace, made.session);
        assert_eq!(made.repository_id.as_ref(), Some(&repo.id));
        let replies = crate::support::calls::run(&client, &chat.id, crate::tool_servers::CALL, 1);
        assert_eq!(replies, [("Found issue 7".to_owned(), false)]);
        let branch = format!("{}/start", made.name);
        assert_eq!(made.branch.as_str(), branch);
        check_pull_request(&github, &client, &made, repository, number);
        assert!(git(&path, &["worktree", "list", "--porcelain"]).contains(&format!("branch refs/heads/{branch}")));
    }
}

fn check_pull_request(
    github: &crate::support::github::StandInGithub,
    client: &client_core::Connection,
    made: &protocol::model::Workspace,
    repository: &str,
    number: u64,
) {
    github.answer_for(repository);
    github.say_from(number, hub::GithubPullRequestState::Open, made.branch.as_str());
    github.push(made);
    let pr = crate::support::github::pull_request_on(client, &made.id, |pr| pr.pull_request.number.get() == number)
        .pull_request;
    assert_eq!(pr.number.get(), number);
    assert_eq!(pr.summary.about.url.as_str(), format!("https://github.com/{repository}/pull/{number}"));
}

#[test]
fn a_retry_uses_the_clone_already_in_place_and_only_finishes_once_both_succeed() {
    use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice, RepositoryStep};
    use protocol::model::CloneSettings;

    let repositories = hub::GithubRepositories::default();
    repositories.set("R_project", "example/project");
    repositories.set("R_api", "example/api");
    let github = crate::support::github::StandInGithub::with_repositories(Some(repositories.clone()));
    let (daemon, _gh) = github.daemon();
    let client = daemon.client();
    let api = daemon.path("source");
    repositories.serve_at("R_project", &format!("file://{}", daemon.repo().display()));
    repositories.serve_at("R_api", &format!("file://{}", api.display()));
    let parent = daemon.path("code");
    std::fs::create_dir(&parent).unwrap();
    let request = ProjectAdd {
        client_request_id: client_core::new_request_id(),
        project: AddTo::New { name: "Site".into() },
        repositories: ["R_project", "R_api"].map(|id| RepositoryChoice::Github { id: id.into() }).to_vec(),
        clones: Some(CloneSettings { managed: false, folder: Some(parent.to_string_lossy().into_owned()) }),
    };
    let target = parent.join("project");
    let other = parent.join("api");
    std::fs::write(&other, "already in use").unwrap();
    let blocked = client.call(request.clone()).unwrap();
    assert!(blocked.added.is_none() && !target.exists());
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "already in use");
    std::fs::remove_file(&other).unwrap();

    let failed = client.call(request.clone()).unwrap();
    assert!(matches!(&failed.steps[..], [RepositoryStep::Ready, RepositoryStep::Failed { .. }]), "{failed:?}");
    assert!(client.records().unwrap().projects.is_empty());
    let personal = target.join("local.txt");
    std::fs::write(&personal, "kept").unwrap();
    process::testing::repository_with_a_commit(&api);
    let done = client.call(request).unwrap();
    assert!(done.added.is_some(), "{done:?}");
    assert_eq!(std::fs::read_to_string(personal).unwrap(), "kept");
    assert!(other.join(".git").exists());
    let listed = client.records().unwrap();
    assert_eq!(listed.repositories.len(), 2);
    assert!(listed.repositories.iter().all(|r| matches!(r.origin, RepoOrigin::Linked { .. })));
    assert!(client.records().unwrap().workspaces.is_empty());
}

#[test]
fn after_a_disconnect_the_app_can_cancel_a_clone_and_retry_without_a_partial_checkout() {
    use std::net::TcpListener;

    use protocol::client::records::{AddTo, ProjectAdd, ProjectProgress, RepositoryChoice, RepositoryStep};
    use protocol::model::CloneSettings;

    // Accept Git's connection but never answer. By now Git has set origin and has no objects yet.
    let remote = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    remote.set_nonblocking(true).unwrap();
    let repositories = hub::GithubRepositories::default();
    repositories.set("R_project", "example/project");
    repositories.serve_at("R_project", &format!("git://{}/project", remote.local_addr().unwrap()));
    let github = crate::support::github::StandInGithub::with_repositories(Some(repositories.clone()));
    let (daemon, _gh) = github.daemon();
    let parent = daemon.path("code");
    std::fs::create_dir(&parent).unwrap();
    let target = parent.join("project");
    let request = ProjectAdd {
        client_request_id: client_core::new_request_id(),
        project: AddTo::New { name: "Site".into() },
        repositories: vec![RepositoryChoice::Github { id: "R_project".into() }],
        clones: Some(CloneSettings { managed: false, folder: Some(parent.to_string_lossy().into_owned()) }),
    };
    let app = daemon.hub();
    let client = app.hub();
    let round = client.round();
    let reply = client.ask(request.clone());
    let _fetch = waiting::thread::until_ok(crate::support::TIMEOUT, || remote.accept());
    app.reconnect();
    wait_until("the app to reconnect", || client.caught_up() && client.round() != round);
    assert!(matches!(reply.wait(), Err(client_core::ClientError::Rpc(rrpc::Error::Disconnected))));

    let progress = ProjectProgress { client_request_id: request.client_request_id.clone(), cancel: false };
    let steps = || client.ask(progress.clone()).wait().unwrap().steps;
    assert_eq!(steps(), [RepositoryStep::Cloning]);
    assert!(!target.exists(), "a retry could adopt a clone still fetching");
    let stopped = client.ask(ProjectProgress { cancel: true, ..progress.clone() }).wait().unwrap();
    assert_eq!(stopped.steps, [RepositoryStep::Cloning]);
    wait_until("the cancelled add to finish", || steps().is_empty());
    assert!(daemon.client().records().unwrap().projects.is_empty());
    assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 0, "no partial checkout left behind");

    repositories.serve_at("R_project", &format!("file://{}", daemon.repo().display()));
    let added = client.ask(request).wait().unwrap();
    assert!(added.added.is_some(), "{added:?}");
    assert_eq!(git(&target, &["rev-parse", "HEAD"]), git(&daemon.repo(), &["rev-parse", "HEAD"]));
    assert_eq!(daemon.client().records().unwrap().projects.len(), 1);
}

#[test]
fn both_github_clones_take_their_owner_when_their_names_match() {
    use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
    use protocol::model::CloneSettings;

    let repositories = hub::GithubRepositories::default();
    repositories.set("R_left", "acme/api");
    repositories.set("R_right", "example/api");
    let github = crate::support::github::StandInGithub::with_repositories(Some(repositories.clone()));
    let (daemon, _gh) = github.daemon();
    let client = daemon.client();
    let other = daemon.path("source");
    process::testing::repository_with_a_commit(&other);
    repositories.serve_at("R_left", &format!("file://{}", daemon.repo().display()));
    repositories.serve_at("R_right", &format!("file://{}", other.display()));
    let parent = daemon.path("code");
    std::fs::create_dir(&parent).unwrap();
    let added = client
        .call(ProjectAdd {
            client_request_id: client_core::new_request_id(),
            project: AddTo::New { name: "Services".into() },
            repositories: ["R_left", "R_right"].map(|id| RepositoryChoice::Github { id: id.into() }).to_vec(),
            clones: Some(CloneSettings { managed: false, folder: Some(parent.to_string_lossy().into_owned()) }),
        })
        .unwrap();

    assert!(added.added.is_some(), "{added:?}");
    assert!(!parent.join("api").exists());
    let repos = client.records().unwrap().repositories;
    assert_eq!(repos.len(), 2);
    for (repo, name) in repos.iter().zip(["acme-api", "example-api"]) {
        assert_eq!(repo.name, name);
        assert_eq!(repo.short_name.as_deref(), Some("api"));
        let checkout = parent.join(name).canonicalize().unwrap();
        assert_eq!(repo.origin.checkout(), checkout.to_str());
        assert!(checkout.join(".git").is_dir());
    }
}

#[test]
fn adding_a_namesake_changes_future_worktree_paths_and_leaves_the_first_workspace_in_place() {
    use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let add = |project, path: &str| {
        let folder = daemon.path(path);
        std::fs::create_dir_all(folder.parent().unwrap()).unwrap();
        process::testing::repository_with_a_commit(&folder);
        let added = client
            .call(ProjectAdd {
                client_request_id: client_core::new_request_id(),
                project,
                repositories: vec![RepositoryChoice::Folder { path: folder.to_string_lossy().into_owned() }],
                clones: None,
            })
            .unwrap();
        added.added.unwrap()
    };
    let id = add(AddTo::New { name: "Services".into() }, "first/api");
    let first = test_hub::create_workspace(&client, &id).unwrap();
    let original = client.records().unwrap().repositories.remove(0);
    let earlier = std::path::Path::new(first.path.as_deref().unwrap());
    assert!(earlier.ends_with(std::path::Path::new("api").join(&first.name)));

    for path in ["second/API", "third/api"] {
        add(AddTo::Existing { id: id.clone() }, path);
    }
    let repos = client.records().unwrap().repositories;
    assert_eq!(repos.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["api-1", "API-2", "api-3"]);
    assert_eq!(repos[0].id, original.id);
    assert_eq!(repos[0].origin, original.origin);
    assert!(repos[0].rev > original.rev);
    let next = test_hub::create_workspace(&client, &id).unwrap();
    assert!(
        std::path::Path::new(next.path.as_deref().unwrap()).ends_with(std::path::Path::new("api-1").join(&next.name))
    );
    let old = client.records().unwrap().workspaces.into_iter().find(|w| w.id == first.id).unwrap();
    assert_eq!(old.path, first.path);
    assert!(earlier.join(".git").exists());
}

#[test]
fn plain_and_new_folders_wait_for_all_checks_and_get_a_commit_with_the_first_workspace() {
    use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
    use protocol::model::CloneSettings;

    let daemon = TestDaemon::start();
    let client = daemon.client();
    let parent = daemon.path("local");
    let folder = parent.join("drafts");
    let new = parent.join("notes");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("file"), "unfinished").unwrap();
    let add = |name: &str, repositories| ProjectAdd {
        client_request_id: client_core::new_request_id(),
        project: AddTo::New { name: name.into() },
        repositories,
        clones: Some(CloneSettings { managed: true, folder: Some(parent.to_string_lossy().into_owned()) }),
    };
    let drafts = RepositoryChoice::SetUpFolder {
        path: folder.to_string_lossy().into_owned(),
        initialize: true,
        repository: None,
        github: None,
    };
    let notes = RepositoryChoice::NewLocal { name: "notes".into() };
    let invalid = RepositoryChoice::NewLocal { name: "../outside".into() };
    let refused = client.call(add("Writing", vec![drafts.clone(), notes.clone(), invalid])).unwrap();
    assert!(refused.added.is_none());
    assert!(!folder.join(".git").exists() && !new.exists());
    for (name, choice, path) in [("Drafts", drafts, &folder), ("Notes", notes, &new)] {
        let project = client.call(add(name, vec![choice])).unwrap().added.unwrap();
        assert!(path.join(".git").is_dir());
        assert!(git(path, &["ls-files"]).is_empty());
        assert!(git(path, &["branch", "--list"]).is_empty());
        git(path, &["config", "user.name", "Ada"]);
        git(path, &["config", "user.email", "ada@example.org"]);
        let workspace = test_hub::create_workspace(&client, &project).unwrap();
        let checkout = std::path::Path::new(workspace.path.as_deref().unwrap());
        assert_eq!(git(checkout, &["rev-parse", "HEAD"]), git(path, &["rev-parse", "HEAD"]));
        assert!(git(checkout, &["ls-tree", "HEAD"]).is_empty());
    }
    assert_eq!(std::fs::read_to_string(folder.join("file")).unwrap(), "unfinished");
}

#[test]
fn sending_an_add_again_on_a_new_connection_reuses_the_prepared_folder() {
    use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice, RepositoryStep};
    use protocol::model::CloneSettings;

    let repositories = hub::GithubRepositories::default();
    repositories.set("R_api", "example/api");
    let github = crate::support::github::StandInGithub::with_repositories(Some(repositories.clone()));
    let (daemon, _gh) = github.daemon();
    let parent = daemon.path("code");
    let api = daemon.path("source");
    std::fs::create_dir(&parent).unwrap();
    repositories.serve_at("R_api", &format!("file://{}", api.display()));
    let mut plan = ProjectAdd {
        client_request_id: client_core::new_request_id(),
        project: AddTo::New { name: "Site".into() },
        repositories: vec![
            RepositoryChoice::NewLocal { name: "notes".into() },
            RepositoryChoice::Github { id: "R_api".into() },
        ],
        clones: Some(CloneSettings { managed: false, folder: Some(parent.to_string_lossy().into_owned()) }),
    };
    let failed = daemon.client().call(plan.clone()).unwrap();
    assert!(matches!(&failed.steps[..], [RepositoryStep::Ready, RepositoryStep::Failed { .. }]), "{failed:?}");
    process::testing::repository_with_a_commit(&api);
    let replay = daemon.client().call(plan.clone()).unwrap();
    assert_eq!(replay, failed);
    let [(0, folder @ RepositoryChoice::Folder { .. })] = replay.prepared.as_slice() else { panic!("{replay:?}") };
    plan.repositories[0] = folder.clone();
    plan.client_request_id = client_core::new_request_id();
    let added = daemon.client().call(plan).unwrap();
    assert!(added.added.is_some(), "{added:?}");
}
