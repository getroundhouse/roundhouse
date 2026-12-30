use std::time::Duration;

use hub::{GithubAnswer, GithubRepositories, GithubScript, GithubStandIn, Timers, Watchers};
use protocol::client::github_accounts::GithubAccountConnect;
use protocol::client::github_repositories::GithubRepositoryList;
use protocol::client::projects::ProjectsClient;
use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
use protocol::model::{AgentKind, GithubToken, LoginToken, Observation, Observed, WorkspaceStatus};
use protocol::testing::ENV_TEST_GITHUB_API;

use crate::support::gh::{LOGGED_IN_AS, LOGGED_IN_WITH};
use crate::support::{TestDaemon, assistant_text, git, wait_until};

/// Its limit for the hello here is far longer than the test waits for the hub to serve, so a hub that waited for the
/// hello first fails, however fast or slow the machine.
#[test]
fn a_hub_serves_while_a_providers_program_has_yet_to_say_hello() {
    let patient = Timers { provider_hello_within: Duration::from_mins(10), ..Timers::FOR_TESTS };
    let mut daemon = TestDaemon::prepared_with(vec![patient.env()]);
    // Reads what it's asked and never answers, until its stdin closes.
    let provider = daemon.path("silent-provider");
    process::testing::write_program(&provider, "#!/bin/sh\nwhile read -r line; do :; done\n").unwrap();
    let file = serde_json::json!({"default": "silent", "providers": [{"name": "silent", "program": provider}]});
    std::fs::write(daemon.path("home/providers.json"), file.to_string()).unwrap();

    daemon.start_hub();
    let client = daemon.client();

    assert!(client.records().is_ok());
    let listed = client.records().unwrap();
    let default = listed.providers.iter().find(|p| p.is_default).unwrap();
    assert_eq!(default.name.as_str(), "silent");
    assert_eq!(default.status, protocol::model::ProviderStatus::Connecting);
    assert!(listed.observations.iter().any(|o| matches!(o,
        Observation::ProviderDeclared { name, declaration: Observed::Current {value}, .. }
            if name.as_str() == "local" && value.environment == protocol::provider::WorkerEnvironment::HUB_MACHINE
    )));
    assert!(!listed.observations.iter().any(|o| matches!(o,
        Observation::ProviderDeclared { name, .. } if name == &default.name
    )));
}

#[test]
fn a_separate_provider_clones_from_the_repos_address_without_the_hubs_checkout() {
    let mut daemon = TestDaemon::prepared();
    std::fs::write(daemon.repo().join("tracked.txt"), "from remote\n").unwrap();
    git(&daemon.repo(), &["add", "tracked.txt"]);
    git(&daemon.repo(), &["commit", "-qm", "add tracked file"]);
    let remote = daemon.path("remote.git");
    git(&daemon.repo(), &["clone", "--bare", daemon.repo().to_str().unwrap(), remote.to_str().unwrap()]);
    git(&daemon.repo(), &["remote", "add", "origin", &format!("file://{}", remote.display())]);
    daemon.make_through_separate_provider();
    choose_default(&daemon, "local");
    let client = daemon.client();
    let repo = test_hub::add_checkout(&client, &daemon.repo());

    // One local workspace lets the hub's worker read the checkout's remote address onto the record, which links it.
    let local_ws = test_hub::create_workspace(&client, &repo.id).unwrap();
    wait_until("the repository to be linked by its address", || {
        client.records().unwrap().projects.into_iter().any(|r| r.id == repo.id && r.link.link().is_some())
    });
    client.workspace_archive(&local_ws.id, false).unwrap();

    choose_default(&daemon, "recording");
    daemon.restart_hub();
    std::fs::remove_dir_all(daemon.repo()).unwrap();

    let client = daemon.client();
    let ws = test_hub::create_workspace(&client, &repo.id).unwrap();
    assert_eq!(ws.status, WorkspaceStatus::Ready);
    assert_eq!(ws.provider.as_str(), "recording");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(ws.path.as_deref().unwrap()).join("tracked.txt")).unwrap(),
        "from remote\n"
    );
}

/// The repository is renamed, and the hub that starts again reads where it is now. The stand-in for GitHub says git
/// reaches it at a repository the test made.
#[test]
fn a_separate_provider_clones_a_project_on_github_from_where_github_says_it_is_now() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let repositories = GithubRepositories::default();
    repositories.set("R_project", "example/project");
    let users = vec![(LOGGED_IN_WITH, GithubAnswer::user(1, LOGGED_IN_AS, None))];
    let script = GithubScript { users, repositories: Some(repositories.clone()), ..GithubScript::default() };
    let github = runtime.block_on(GithubStandIn::with(script));
    let linking = Watchers { repo_links: true, ..Watchers::NONE };
    let mut daemon = TestDaemon::prepared_with(vec![(ENV_TEST_GITHUB_API, github.api()), linking.env()]);
    std::fs::write(daemon.repo().join("tracked.txt"), "from GitHub\n").unwrap();
    git(&daemon.repo(), &["add", "tracked.txt"]);
    git(&daemon.repo(), &["commit", "-qm", "add tracked file"]);
    let renamed = daemon.path("renamed.git");
    git(&daemon.repo(), &["clone", "--bare", daemon.repo().to_str().unwrap(), renamed.to_str().unwrap()]);
    git(&daemon.repo(), &["remote", "add", "origin", "https://github.com/example/project.git"]);
    daemon.make_through_separate_provider();
    choose_default(&daemon, "local");
    let client = daemon.client();
    client.call(GithubAccountConnect { token: GithubToken::new(LOGGED_IN_WITH), id: None }).unwrap();
    let repo = test_hub::add_checkout(&client, &daemon.repo());
    let local_ws = test_hub::create_workspace(&client, &repo.id).unwrap();
    wait_until("the repository to be linked to GitHub's", || {
        client.records().unwrap().projects.into_iter().any(|r| r.id == repo.id && r.link.github().is_some())
    });
    client.workspace_archive(&local_ws.id, false).unwrap();

    repositories.set("R_project", "example/renamed");
    repositories.serve_at("R_project", &format!("file://{}", renamed.display()));
    choose_default(&daemon, "recording");
    daemon.restart_hub();
    std::fs::remove_dir_all(daemon.repo()).unwrap();
    let client = daemon.client();
    wait_until("the hub to read the repository's new name", || {
        client.records().unwrap().observations.iter().any(|observation| {
            matches!(observation, Observation::GithubRepository { said: Observed::Current { value }, .. }
                if value.repository.as_str() == "example/renamed")
        })
    });
    let ws = test_hub::create_workspace(&client, &repo.id).unwrap();

    assert_eq!(ws.status, WorkspaceStatus::Ready);
    let cloned = std::path::Path::new(ws.path.as_deref().unwrap()).join("tracked.txt");
    assert_eq!(std::fs::read_to_string(cloned).unwrap(), "from GitHub\n");
}

/// The stand-in for GitHub says git reaches it at a repository the test made.
#[test]
fn a_separate_provider_clones_a_project_added_from_the_list_of_what_githubs_accounts_see() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let repositories = GithubRepositories::default();
    repositories.set("R_project", "example/project");
    let users = vec![(LOGGED_IN_WITH, GithubAnswer::user(1, LOGGED_IN_AS, None))];
    let script = GithubScript { users, repositories: Some(repositories.clone()), ..GithubScript::default() };
    let github = runtime.block_on(GithubStandIn::with(script));
    let mut daemon = TestDaemon::prepared_with(vec![(ENV_TEST_GITHUB_API, github.api())]);
    std::fs::write(daemon.repo().join("tracked.txt"), "from GitHub\n").unwrap();
    git(&daemon.repo(), &["add", "tracked.txt"]);
    git(&daemon.repo(), &["commit", "-qm", "add tracked file"]);
    let served = daemon.path("served.git");
    git(&daemon.repo(), &["clone", "--bare", daemon.repo().to_str().unwrap(), served.to_str().unwrap()]);
    repositories.serve_at("R_project", &format!("file://{}", served.display()));
    daemon.make_through_separate_provider();
    let client = daemon.client();
    client.call(GithubAccountConnect { token: GithubToken::new(LOGGED_IN_WITH), id: None }).unwrap();

    let search = GithubRepositoryList { search: "project".into(), after: None };
    let listed =
        client.send(|api: ProjectsClient| api.github_repositories(search)).wait().unwrap().into_result().unwrap();
    let [picked] = &listed.repositories[..] else { panic!("{listed:?}") };
    let added = test_hub::add_project(
        &client,
        ProjectAdd {
            client_request_id: client_core::new_request_id(),
            project: AddTo::New { name: "Project".into() },
            repositories: vec![RepositoryChoice::Github { id: picked.id.clone() }],
            clones: None,
        },
    )
    .unwrap()
    .added
    .unwrap();
    let ws = test_hub::create_workspace(&client, &added).unwrap();
    let listed = client.records().unwrap();
    let added = listed.projects.iter().find(|project| project.id == added).unwrap();

    assert_eq!((added.origin.checkout(), ws.status), (None, WorkspaceStatus::Ready));
    let cloned = std::path::Path::new(ws.path.as_deref().unwrap()).join("tracked.txt");
    assert_eq!(std::fs::read_to_string(cloned).unwrap(), "from GitHub\n");
}

#[test]
fn an_ephemeral_provider_keeps_unpushed_commits_across_archive_and_restore() {
    let mut daemon = TestDaemon::prepared();
    let remote = daemon.path("remote.git");
    git(&daemon.repo(), &["clone", "--bare", daemon.repo().to_str().unwrap(), remote.to_str().unwrap()]);
    git(&daemon.repo(), &["remote", "add", "origin", &format!("file://{}", remote.display())]);
    daemon.make_through_ephemeral_provider();
    choose_default(&daemon, "local");
    let client = daemon.client();
    let repo = test_hub::add_checkout(&client, &daemon.repo());

    let local_ws = test_hub::create_workspace(&client, &repo.id).unwrap();
    wait_until("the repository to be linked by its address", || {
        client.records().unwrap().projects.into_iter().any(|r| r.id == repo.id && r.link.link().is_some())
    });
    client.workspace_archive(&local_ws.id, false).unwrap();

    choose_default(&daemon, "recording");
    daemon.restart_hub();
    let client = daemon.client();
    client.account_connect(AgentKind::Claude, "Work", LoginToken::new("a-made-up-token"), None).unwrap();
    let ws = test_hub::create_workspace(&client, &repo.id).unwrap();
    let wt = std::path::PathBuf::from(ws.path.as_deref().unwrap());
    assert_eq!(wt, daemon.path("provider-workspaces").join(&repo.name), "its repository's folder, whatever it's named");
    std::fs::write(wt.join("unpushed.txt"), "kept in hub bundle\n").unwrap();
    git(&wt, &["add", "unpushed.txt"]);
    git(&wt, &["commit", "-qm", "unpushed work"]);
    let expected_head = git(&wt, &["rev-parse", "HEAD"]);

    client.workspace_archive(&ws.id, false).unwrap();
    assert_eq!(crate::support::workspace(&client, &ws.id).status, WorkspaceStatus::Archived);
    assert!(!daemon.path("provider-clones").exists(), "ephemeral destroy wiped the provider's clones directory");
    let meta_path = daemon.path(&format!("home/bundles/{}.json", ws.id));
    let bundle_path = daemon.path(&format!("home/bundles/{}.bundle", ws.id));
    assert!(meta_path.exists(), "hub stored the archived metadata");
    assert!(bundle_path.exists(), "hub stored the raw archived commits bundle");

    client.workspace_restore(&ws.id).unwrap();
    assert_eq!(crate::support::workspace(&client, &ws.id).status, WorkspaceStatus::Ready);
    assert!(!meta_path.exists(), "hub removed the metadata once Ready was committed");
    assert!(!bundle_path.exists(), "hub removed the raw bundle once Ready was committed");
    let restored_wt = std::path::PathBuf::from(test_hub::workspace_detail(&client, &ws.id).path.unwrap());
    assert_eq!(git(&restored_wt, &["rev-parse", "HEAD"]), expected_head);
    assert_eq!(std::fs::read_to_string(restored_wt.join("unpushed.txt")).unwrap(), "kept in hub bundle\n");
}

/// The provider protocol's `Start` asks for them, so a provider can put the hub's own build of the worker on another
/// machine.
#[test]
fn a_hub_gives_a_provider_the_worker_builds_its_providers_file_names() {
    let mut daemon = TestDaemon::prepared();
    let worker = daemon.path("linux-roundhoused");
    std::fs::write(&worker, "a linux worker").unwrap();

    daemon.make_through_a_provider_given(
        &serde_json::json!([{"target": "aarch64-unknown-linux-gnu", "path": worker.to_str().unwrap()}]),
    );
    let client = daemon.client();
    let repo = test_hub::add_checkout(&client, &daemon.repo());
    test_hub::create_workspace(&client, &repo.id).unwrap();

    let given = protocol::provider::WorkerBinary {
        target: "aarch64-unknown-linux-gnu".into(),
        path: worker.to_string_lossy().into_owned(),
        sha256: "d9b8a662b18f6103eb2f4eae615868208ea5b44b00ab571fc8ad6582480597e2".into(),
    };
    let expected = protocol::provider::WorkerBuilds { files: vec![given], published: vec![] };
    let started = daemon.workers_started();
    assert!(!started.is_empty(), "provider must have started at least one worker");
    assert!(started.iter().all(|builds| builds == &expected), "{started:?}");
}

#[test]
fn a_providers_worker_dials_the_next_hub_after_a_restart_and_its_agent_carries_on() {
    let mut daemon = TestDaemon::prepared();
    daemon.make_through_a_provider();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    assert_eq!(workspace.provider.as_str(), "recording");

    crate::carrying_on::finish_during_restart(&mut daemon, client, &chat.id);

    let workspace_tickets: Vec<_> =
        daemon.tickets_given().into_iter().filter(|(id, _)| id == workspace.instance_id.as_str()).collect();
    assert_eq!(workspace_tickets.len(), 1, "the worker dialed the next hub without a second ticket");
}

#[test]
fn a_ticket_a_provider_was_given_admits_no_second_worker() {
    let mut daemon = TestDaemon::prepared();
    daemon.make_through_a_provider();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    let (_, ticket) = daemon
        .tickets_given()
        .into_iter()
        .find(|(id, _)| id == workspace.instance_id.as_str())
        .expect("workspace worker ticket");

    let second = process::testing::WholeEnvironment::for_a_test(&daemon.path("second-home"))
        .command(env!("CARGO_BIN_FILE_WORKER_BINARY_roundhouse-worker"))
        .args(["worker", "--ticket", &ticket, "--workspaces-root"])
        .arg(daemon.path("second-workspaces"))
        .arg("--state-dir")
        .arg(daemon.path("second-instance"))
        .arg("--clones-dir")
        .arg(daemon.path("second-clones"))
        .output()
        .unwrap();
    client.chat_prompt(&chat.id, "say:still here", None).unwrap();

    assert!(!second.status.success(), "{second:?}");
    let said = String::from_utf8_lossy(&second.stderr);
    assert!(said.contains("the hub refused this worker"), "{said}");
    assert_eq!(assistant_text(&daemon.wait_for_turn_end(&client, &chat.id, 1)), "still here");
}

#[test]
fn a_providers_worker_that_dials_is_sent_the_hubs_tool_servers() {
    use crate::tool_servers::{CALL, KEY, Took, add, stand_in};

    let (url, heard) = stand_in();
    let mut daemon = TestDaemon::prepared();
    daemon.make_through_a_provider();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    add(&client, workspace.project_id.clone(), url);

    let answered = crate::support::calls::run(&daemon, &client, &chat.id, CALL, 1);

    assert_eq!(workspace.provider.as_str(), "recording");
    assert_eq!(answered, [("Found issue 7".to_string(), false)]);
    let took = Took { method: "tools/call".into(), key: KEY.into(), path: "/mcp".into() };
    assert_eq!(heard.try_iter().last(), Some(took), "it took the key from the worker");
}

fn choose_default(daemon: &TestDaemon, name: &str) {
    use protocol::client::machines::{ChangeProvider, ProviderChange};
    let client = daemon.client();
    wait_until("the provider to connect", || {
        client
            .records()
            .unwrap()
            .providers
            .iter()
            .any(|p| p.name.as_str() == name && p.status == protocol::model::ProviderStatus::Connected)
    });
    let provider = client.records().unwrap().providers.into_iter().find(|p| p.name.as_str() == name).unwrap();
    client
        .call(ChangeProvider { name: provider.name, expected: Some(provider.rev), change: ProviderChange::MakeDefault })
        .unwrap();
}
