#![cfg(test)]

use std::path::PathBuf;

use hub::{GithubAnswer, GithubGate, GithubRepositories, GithubScript, GithubStandIn, Watchers};
use protocol::client::github_accounts::{GithubAccountConnect, GithubAccountDisconnect, GithubLoginsClient};
use protocol::client::github_apps::{GithubAppMake, GithubManifestCode};
use protocol::client::switches::{SetOutcome, Switch};
use protocol::model::{
    GhLogin, GhLoginWorks, GithubRepositoryName, GithubToken, MachineLogins, Observation, Observed, Reach, SetupStatus,
    SshLogin,
};
use protocol::testing::ENV_TEST_GITHUB_API;

use crate::carrying_on::update;
use crate::support::gh::{LOGGED_IN_AS, LOGGED_IN_WITH, StandInGh};
use crate::support::{TestDaemon, commit_settings, git, wait_for_setup, wait_until};

/// Keeps git's first fill in `first`, then asks until git can't fill it, keeping what git said then in `said`.
const ASKS_GIT: &str = r"fill() { printf 'protocol=https\nhost=github.com\n\n' | git credential fill; }
fill > first.tmp 2>&1
mv first.tmp first
tries=0
while fill > /dev/null 2> said; do
  tries=$((tries + 1))
  [ $tries -lt 250 ] || exit 1
  sleep 0.01
done";

const TOKEN: &str = "github_pat_made_up_for_a_test";

#[test]
fn a_workspaces_git_gets_the_default_github_accounts_token_and_a_block_once_its_disconnected() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let github = runtime.block_on(GithubStandIn::start(vec![(TOKEN, GithubAnswer::user(7, "ada", None))]));
    let mut daemon = TestDaemon::prepared_with(vec![(ENV_TEST_GITHUB_API, github.api())]);
    daemon.make_through_a_provider();
    check_login_and_disconnect(&daemon);
}

#[test]
fn local_git_uses_the_project_login_and_loses_it_on_disconnect() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let github = runtime.block_on(GithubStandIn::start(vec![(TOKEN, GithubAnswer::user(7, "ada", None))]));
    let daemon = TestDaemon::start_with(vec![(ENV_TEST_GITHUB_API, github.api())]);
    assert_eq!(daemon.client().set_switch(Switch::LocalProjectGithub, true).unwrap(), SetOutcome::Applied);
    check_login_and_disconnect(&daemon);
}

fn check_login_and_disconnect(daemon: &TestDaemon) {
    commit_settings(daemon, &format!("[scripts]\nsetup = '''\n{ASKS_GIT}\n'''\n"));
    let client = daemon.client();
    // The first account the hub has a record of becomes the default.
    let account = client.call(GithubAccountConnect { token: GithubToken::new(TOKEN), id: None }).unwrap();
    let (workspace, _) = daemon.workspace(&client);
    let worktree = PathBuf::from(workspace.path.clone().unwrap());
    wait_until("the setup script's first ask", || worktree.join("first").exists());
    let first = std::fs::read_to_string(worktree.join("first")).unwrap();

    client.call(GithubAccountDisconnect { id: account.id }).unwrap();

    assert!(first.contains(&format!("username=ada\npassword={TOKEN}\n")), "{first}");
    assert_eq!(wait_for_setup(&client, &workspace.id), SetupStatus::Succeeded, "git was blocked");
    let said = std::fs::read_to_string(worktree.join("said")).unwrap();
    assert!(said.contains("Roundhouse has no GitHub account. Until"), "{said}");
}

/// The git config git is to include, and the directory `gh` keeps its logins in, each as an empty line where there's
/// none.
const GIVEN: &str = r#"printf '%s\n%s\n' "$(git config --get include.path)" "$GH_CONFIG_DIR" > given"#;

#[test]
fn local_git_and_gh_keep_the_machines_login_by_default() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let github = runtime.block_on(GithubStandIn::start(vec![(TOKEN, GithubAnswer::user(7, "ada", None))]));
    // The stand-in serves HTTP, so connecting the account needs no certificates from the machine.
    let daemon = TestDaemon::start_with(vec![
        (ENV_TEST_GITHUB_API, github.api()),
        ("SSL_CERT_FILE", "no-such-file.pem".to_owned()),
        ("SSL_CERT_DIR", "no-such-directory".to_owned()),
    ]);
    commit_settings(&daemon, &format!("[scripts]\nsetup = '''\n{GIVEN}\n'''\n"));
    let client = daemon.client();
    client.call(GithubAccountConnect { token: GithubToken::new(TOKEN), id: None }).unwrap();

    let (workspace, _) = daemon.workspace(&client);

    assert_eq!(wait_for_setup(&client, &workspace.id), SetupStatus::Succeeded);
    let given = std::fs::read_to_string(PathBuf::from(workspace.path.unwrap()).join("given")).unwrap();
    assert_eq!(given, "\n\n");
}

/// `user.useConfigOnly` takes the name and email only from git's config, as on a machine with none set, rather
/// than guessing them from the machine.
const COMMITS: &str = "git -c user.useConfigOnly=true commit --allow-empty -qm 'by an agent'
git log -1 --format='%an <%ae>, %cn <%ce>' > by";

/// Her name, and the address GitHub gives her, since she shows no email.
#[test]
fn a_workspaces_commits_are_by_the_default_github_account_on_a_machine_with_no_git_identity() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let ada = GithubAnswer::user_with_profile(7, "ada", Some("Ada Lovelace"), None);
    let github = runtime.block_on(GithubStandIn::start(vec![(TOKEN, ada)]));
    let mut daemon = TestDaemon::prepared_with(vec![(ENV_TEST_GITHUB_API, github.api())]);
    daemon.make_through_a_provider();
    let _gh = StandInGh::start(&mut daemon);
    git(&daemon.repo(), &["remote", "add", "origin", "https://github.com/ada/rails.git"]);
    commit_settings(&daemon, &format!("[scripts]\nsetup = '''\n{COMMITS}\n'''\n"));
    let client = daemon.client();
    client.call(GithubAccountConnect { token: GithubToken::new(TOKEN), id: None }).unwrap();

    let (workspace, _) = daemon.workspace(&client);

    assert_eq!(wait_for_setup(&client, &workspace.id), SetupStatus::Succeeded, "git couldn't commit");
    let by = std::fs::read_to_string(PathBuf::from(workspace.path.unwrap()).join("by")).unwrap();
    let ada = "Ada Lovelace <7+ada@users.noreply.github.com>";
    assert_eq!(by, format!("{ada}, {ada}\n"));
}

const ASKS_GIT_UNTIL_FILLED: &str = r"tries=0
until printf 'protocol=https\nhost=github.com\n\n' | git credential fill > filled 2> said; do
  tries=$((tries + 1))
  [ $tries -lt 250 ] || exit 1
  sleep 0.01
done";

/// GitHub gives the installation's first token as having ended, so the default blocks. The hub checks its logins as it
/// starts and then once a minute, so only the hub that starts again makes the next token.
#[test]
fn a_workspaces_git_gets_the_token_the_check_makes_an_installation_as_the_hub_starts_again() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let tokens = vec![
        GithubAnswer::installation_token("ghs_made_up_and_ended", "2020-01-01T00:00:00Z"),
        GithubAnswer::installation_token("ghs_made_up_next", "2099-01-01T00:00:00Z"),
    ];
    let github = runtime.block_on(GithubStandIn::with(GithubScript {
        conversions: vec![("a-code", GithubAnswer::app_made(9, "ada-roundhouse", (2, "adalabs")))],
        named: vec![("ada-roundhouse[bot]", GithubAnswer::user(41, "ada-roundhouse[bot]", None))],
        installations: vec![GithubAnswer::installations(&[(70, 2, "adalabs")])],
        minted: vec![(70, tokens)],
        ..GithubScript::default()
    }));
    let watchers = Watchers { github_logins: true, ..Watchers::NONE };
    let mut daemon = TestDaemon::prepared_with(vec![(ENV_TEST_GITHUB_API, github.api()), watchers.env()]);
    daemon.make_through_a_provider();
    commit_settings(&daemon, &format!("[scripts]\nsetup = '''\n{ASKS_GIT_UNTIL_FILLED}\n'''\n"));
    daemon.client().call(GithubAppMake { code: GithubManifestCode::new("a-code") }).unwrap();

    update(&mut daemon);
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);

    assert_eq!(wait_for_setup(&client, &workspace.id), SetupStatus::Succeeded, "git never filled it");
    let filled = std::fs::read_to_string(PathBuf::from(workspace.path.unwrap()).join("filled")).unwrap();
    assert!(filled.contains("username=x-access-token\npassword=ghs_made_up_next\n"), "{filled}");
    let minted = github.asked().iter().filter(|asked| asked.starts_with("post /app/installations/70/")).count();
    assert_eq!(minted, 2, "as the app was made, and as the hub started again");
}

#[test]
fn a_hub_says_who_gh_and_the_ssh_key_on_its_machine_are_as_a_client_asks() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let github = runtime.block_on(GithubStandIn::start(vec![(LOGGED_IN_WITH, GithubAnswer::user(7, "ada", None))]));
    let mut daemon = TestDaemon::start_with(vec![(ENV_TEST_GITHUB_API, github.api())]);
    let _gh = StandInGh::start(&mut daemon);
    let client = daemon.hub();

    let said = client.hub().send(|api: GithubLoginsClient| api.machine_logins()).wait().unwrap();

    let gh = GhLogin::LoggedIn { username: LOGGED_IN_AS.into(), works: GhLoginWorks::Yes };
    assert_eq!(said, MachineLogins { gh: Some(gh), ssh: SshLogin::Key { username: LOGGED_IN_AS.into() } });
}

/// GitHub holds back the check of a hub that starts again until the test has seen the last run's.
#[test]
fn a_hub_records_whether_the_default_can_push_to_a_workspaces_repository_on_github_and_when() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let refused = GithubAnswer::git_says(403, "Permission to cli/cli.git denied to ada.");
    let gate = GithubGate::closed();
    let held = GithubAnswer::After(gate.clone(), Box::new(refused.clone()));
    let repositories = GithubRepositories::default();
    repositories.set("R_cli", "cli/cli");
    let github = runtime.block_on(GithubStandIn::with(GithubScript {
        users: vec![(TOKEN, GithubAnswer::user(7, "ada", None))],
        pushes: vec![("cli/cli", vec![refused, held])],
        repositories: Some(repositories),
        ..GithubScript::default()
    }));
    let watchers = Watchers { github_reach: true, ..Watchers::NONE };
    let mut daemon = TestDaemon::start_with(vec![(ENV_TEST_GITHUB_API, github.api()), watchers.env()]);
    let repo = daemon.repo();
    git(&repo, &["remote", "add", "origin", "git@github.com:cli/cli.git"]);
    let client = daemon.client();
    client.call(GithubAccountConnect { token: GithubToken::new(TOKEN), id: None }).unwrap();
    // As the hub's level lists it to a client of this version: current while it's checked, and otherwise as of then.
    let listed = |daemon: &TestDaemon| -> Vec<Observed<Reach>> {
        let observations = daemon.client().records().unwrap().observations;
        let reach = observations.into_iter().filter_map(|observed| {
            let Observation::RepositoryReach { reach, .. } = observed else { return None };
            Some(reach)
        });
        reach.collect()
    };

    daemon.workspace(&client);
    wait_until("the repository's reach", || {
        listed(&daemon).iter().any(|reach| matches!(reach, Observed::Current { .. }))
    });
    let [checked] = &listed(&daemon)[..] else { panic!("{:?}", listed(&daemon)) };
    update(&mut daemon);
    let [left] = &listed(&daemon)[..] else { panic!("{:?}", listed(&daemon)) };
    gate.open();
    wait_until("it checked again", || {
        listed(&daemon).first().is_some_and(|reach| matches!(reach, Observed::Current { .. }))
    });

    let reason = "Permission to cli/cli.git denied to ada.".to_string();
    let cli = GithubRepositoryName::named("cli/cli");
    let refused = Reach::Refused { repository: cli, username: "ada".into(), reason, installation: None };
    assert_eq!(checked, &Observed::Current { value: refused.clone() });
    let Observed::AsOf { value, .. } = left else { panic!("{left:?}") };
    assert_eq!(value, &refused, "the last run's, as it was, as of when GitHub answered");
}
