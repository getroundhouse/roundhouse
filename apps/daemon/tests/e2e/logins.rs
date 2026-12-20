//! Which login a launch is handed, which account a chat is on and when every client hears an account was used are
//! proved in the hub's own tests in `hub/logins/tests/`.

#![cfg(test)]

use std::path::PathBuf;

use client_core::Connection;
use hub::{GithubAnswer, GithubStandIn};
use protocol::client::github_accounts::GithubAccountConnect;
use protocol::event::EventBody;
use protocol::model::{Account, AccountId, AgentKind, GithubToken, LoginToken, SetupStatus};
use protocol::testing::ENV_TEST_GITHUB_API;

use crate::accounts::{limits_of, log_out};
use crate::carrying_on::restart;
use crate::support::{TestDaemon, assistant_text, commit_settings, wait_for_setup, wait_for_turn_end, wait_until};
use crate::tool_servers::holding;

fn listed(client: &Connection, id: &AccountId) -> Account {
    client.records().unwrap().accounts.into_iter().find(|account| account.id == *id).unwrap()
}

fn tokens_kept(daemon: &TestDaemon) -> Vec<String> {
    let entries = std::fs::read_dir(daemon.paths().logins_dir).unwrap();
    let mut tokens: Vec<_> = entries.map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap()).collect();
    tokens.sort();
    tokens
}

#[test]
fn a_login_a_client_connects_is_kept_through_a_restart_until_its_disconnected() {
    let mut daemon = TestDaemon::start();
    let connected = connect_work(&daemon.client());
    // As a hub that stopped part way through connecting another would leave one.
    std::fs::write(daemon.paths().logins_dir.join("00000000-0000-4000-8000-000000000000"), "a-half-kept-token")
        .unwrap();

    daemon.restart_hub();
    let client = daemon.client();
    let after_restart = listed(&client, &connected.id);
    let kept_after_restart = tokens_kept(&daemon);
    let disconnected = client.account_disconnect(&connected.id).unwrap();

    assert_eq!(connected.login_agent, Some(AgentKind::Claude));
    assert!(connected.held_login.is_some());
    assert_eq!(after_restart.held_login, connected.held_login);
    assert_eq!(kept_after_restart, ["a-made-up-token"], "the file no account names went as the hub started");
    assert_eq!((disconnected.held_login, disconnected.name.as_deref()), (None, Some("Work")));
    assert_eq!(tokens_kept(&daemon), Vec::<String>::new());
}

fn connect_work(client: &Connection) -> Account {
    client.account_connect(AgentKind::Claude, "Work", LoginToken::new("a-made-up-token"), None).unwrap()
}

/// Only the hub's record can say whose a token is. Asking with none, as before a launch, is another matter.
fn asked_under_a_token(daemon: &TestDaemon) -> bool {
    let calls = std::fs::read_to_string(daemon.agent_state().join("auth-status-calls")).unwrap_or_default();
    calls.lines().any(|call| call.starts_with("asked under"))
}

/// The workspace is made through a provider, as on another provider's machine, which has no login.
#[test]
fn an_agent_on_another_machine_runs_under_the_login_the_hub_holds_and_its_chat_names_that_account() {
    let mut daemon = TestDaemon::prepared();
    daemon.make_through_a_provider();
    log_out(&daemon);
    let client = daemon.client();
    let connected = connect_work(&client);
    let (_, session) = daemon.workspace(&client);

    client.session_prompt(&session.id, "env:CLAUDE_CODE_OAUTH_TOKEN", None).unwrap();
    let text = assistant_text(&wait_for_turn_end(&client, &session.id, 1));
    wait_until("the chat to name the login's account, and the account what its agent heard of its limits", || {
        test_hub::listed_session(&client, &session.id).account.as_ref() == Some(&connected.id)
            && !limits_of(&client, &connected.id).is_empty()
    });

    assert!(text.contains("CLAUDE_CODE_OAUTH_TOKEN=a-made-up-token"), "{text}");
    assert_eq!(client.records().unwrap().accounts.len(), 1, "no account but the login's");
    assert!(!asked_under_a_token(&daemon), "nothing asked the CLI whose the token is");
}

/// The case the hub's record of each run's login is for: the next hub carries the agent on, and nothing can say whose
/// its token is but that record.
#[test]
fn an_agent_left_running_under_a_held_login_is_still_filed_under_it_once_the_hub_has_restarted() {
    let mut daemon = TestDaemon::prepared();
    daemon.make_through_a_provider();
    log_out(&daemon);
    let client = daemon.client();
    let connected = connect_work(&client);
    let (_, session) = daemon.workspace(&client);
    client.session_prompt(&session.id, "say:hello", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);

    restart(&mut daemon);
    daemon.start_hub();
    let client = daemon.client();
    client.session_prompt(&session.id, "say:again", None).unwrap();
    let events = wait_for_turn_end(&client, &session.id, 2);

    let launches = events.iter().filter(|e| matches!(e.body, EventBody::AgentStarted { .. })).count();
    assert_eq!(launches, 1, "the agent the last hub launched carried on");
    assert_eq!(test_hub::listed_session(&client, &session.id).account, Some(connected.id));
    assert_eq!(client.records().unwrap().accounts.len(), 1, "no account but the login's");
    assert!(!asked_under_a_token(&daemon), "nothing asked the CLI whose the token is");
}

const GITHUB_TOKEN: &str = "github_pat_made_up_for_a_test";

/// Git asks for a login to GitHub, and keeps only the name it's given.
const FILLS_GIT: &str =
    r"printf 'protocol=https\nhost=github.com\n\n' | git credential fill | sed -n 's/^username=//p' > filled";

/// Each is used first, so what the hub and its worker log of what they pass on has had the chance to hold it: the
/// agent runs under the login, and the workspace's git is given the GitHub account's token. The hub has stopped, so
/// all it wrote is on disk.
#[test]
fn a_token_connected_to_the_hub_is_in_its_file_for_it_alone_once_its_used_and_the_hub_has_stopped() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let github = runtime.block_on(GithubStandIn::start(vec![(GITHUB_TOKEN, GithubAnswer::user(7, "ada", None))]));
    let mut daemon = TestDaemon::prepared_with(vec![(ENV_TEST_GITHUB_API, github.api())]);
    daemon.make_through_a_provider();
    log_out(&daemon);
    commit_settings(&daemon, &format!("[scripts]\nsetup = '''\n{FILLS_GIT}\n'''\n"));
    let client = daemon.client();
    let account = connect_work(&client);
    client.call(GithubAccountConnect { token: GithubToken::new(GITHUB_TOKEN), id: None }).unwrap();
    let (workspace, chat) = daemon.workspace(&client);
    client.session_prompt(&chat.id, "say:hello", None).unwrap();
    wait_for_turn_end(&client, &chat.id, 1);
    let is_the_logins = || test_hub::listed_session(&client, &chat.id).account.as_ref() == Some(&account.id);
    wait_until("the chat to name the login's account", is_the_logins);
    assert_eq!(wait_for_setup(&client, &workspace.id), SetupStatus::Succeeded);
    let filled = std::fs::read_to_string(PathBuf::from(workspace.path.unwrap()).join("filled")).unwrap();

    drop(client);
    daemon.stop_hub();

    assert_eq!(filled, "ada\n", "git was given the GitHub account's login");
    let paths = daemon.paths();
    let github_logins = paths.data_dir.join(protocol::paths::GITHUB_LOGINS_DIR);
    for (token, dir) in [("a-made-up-token", &paths.logins_dir), (GITHUB_TOKEN, &github_logins)] {
        let held = held_by_roundhouse(&daemon, token);
        let [file] = held.as_slice() else { panic!("{token} is held by more than the hub's file for it: {held:?}") };
        assert_eq!(file.parent(), Some(dir.as_path()), "{token}");
    }
}

/// The files under the test's directory that hold `text`, but for the fake agent's record of the token it titled the
/// chat under, which the fake agent keeps and Roundhouse doesn't.
fn held_by_roundhouse(daemon: &TestDaemon, text: &str) -> Vec<PathBuf> {
    let fake_agents = daemon.agent_state().join("title-token");
    holding(&daemon.path(""), text).into_iter().filter(|file| *file != fake_agents).collect()
}
