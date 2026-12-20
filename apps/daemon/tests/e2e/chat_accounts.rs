//! Which account a chat is on, and what a move does, are proved in the hub's own tests in `hub/logins/tests/`. These
//! are what spans processes, on a machine with no login.

#![cfg(test)]

use client_core::Connection;
use hub::GithubPullRequestState::{Merged, Open};
use protocol::capability::settings::Settings;
use protocol::event::{EventBody, SessionEvent};
use protocol::fixtures::pull_requests_of;
use protocol::model::{Account, AgentKind, LoginToken, SessionId, SessionStatus};
use protocol::prompt::PromptFrom;

use crate::accounts::log_out;
use crate::support::github::{StandInGithub, wait_for_link};
use crate::support::{TestDaemon, assistant_text, read_all, wait_for_turn_end};

const TOKEN: &str = "env:CLAUDE_CODE_OAUTH_TOKEN";
const FOLLOW: &str = r#"mcp:follow_pull_requests {"pull_requests":[7],"until":"merged"}"#;
const READ: &str = r#"mcp:get_pull_requests {"pull_requests":[7]}"#;

/// Two accounts the hub holds, Work, the default as the first added, and Personal, and a chat that has had a turn
/// under Work.
struct TwoAccounts {
    daemon: TestDaemon,
    personal: Account,
    session: SessionId,
}

impl TwoAccounts {
    fn start() -> TwoAccounts {
        TwoAccounts::on(TestDaemon::start())
    }

    fn on(daemon: TestDaemon) -> TwoAccounts {
        log_out(&daemon);
        let client = daemon.client();
        connect(&client, "Work");
        let personal = connect(&client, "Personal");
        let (_, session) = daemon.workspace(&client);
        assert_eq!(token_in_turn(&client, &session.id, 1, "say:hello"), "work-token");
        TwoAccounts { daemon, personal, session: session.id }
    }

    fn client(&self) -> Connection {
        self.daemon.client()
    }

    /// Makes another chat in the same workspace, which is on no account until its agent first starts.
    fn another_chat(&self, client: &Connection) -> SessionId {
        let workspace = test_hub::listed_session(client, &self.session).workspace_id;
        client.session_create(&workspace, AgentKind::Claude, Settings::default(), None).unwrap().id
    }
}

fn connect(client: &Connection, name: &str) -> Account {
    let token = LoginToken::new(format!("{}-token", name.to_lowercase()));
    client.account_connect(AgentKind::Claude, name, token, None).unwrap()
}

fn token_in_turn(client: &Connection, session: &SessionId, turn: usize, then: &str) -> String {
    client.session_prompt(session, &format!("{then};{TOKEN}"), None).unwrap();
    let text = assistant_text(&wait_for_turn_end(client, session, turn));
    text.rsplit("CLAUDE_CODE_OAUTH_TOKEN=").next().unwrap().to_string()
}

fn launches(events: &[SessionEvent]) -> Vec<bool> {
    let resumed = |e: &SessionEvent| match e.body {
        EventBody::AgentStarted { resumed, .. } => Some(resumed),
        _ => None,
    };
    events.iter().filter_map(resumed).collect()
}

/// Which account a chat is on is the hub's record, so the next hub launches it under the same one.
#[test]
fn a_chat_stays_on_the_account_it_was_moved_to_once_the_hub_restarts() {
    let mut chat = TwoAccounts::start();
    chat.client().session_assign_account(&chat.session, &chat.personal.id, false).unwrap();

    chat.daemon.stop_hub();
    chat.daemon.start_hub();
    let under = token_in_turn(&chat.client(), &chat.session, 2, "say:after the restart");

    assert_eq!(under, "personal-token");
}

/// A chat only following a pull request has no turn going on, so moving it doesn't ask, and what the follow tells
/// comes under the account it was moved to.
#[test]
fn a_chat_only_following_a_pull_request_moves_without_asking_and_is_told_under_its_account() {
    let github = StandInGithub::start();
    github.say(7, Open);
    let (daemon, _gh) = github.daemon();
    let chat = TwoAccounts::on(daemon);
    let client = chat.client();
    wait_for_link(&client);
    client.session_prompt(&chat.session, FOLLOW, None).unwrap();
    wait_for_turn_end(&client, &chat.session, 2);

    let moved = client.session_assign_account(&chat.session, &chat.personal.id, false).unwrap();
    let following = test_hub::listed_session(&client, &chat.session);
    github.say(7, Merged);
    // Another chat's read finds the pull request merged, which ends the follow.
    client.session_prompt(&chat.another_chat(&client), READ, None).unwrap();
    let told = wait_for_turn_end(&client, &chat.session, 3);
    let under = token_in_turn(&client, &chat.session, 4, "say:still here");

    assert_eq!(moved.status, SessionStatus::Idle, "it was moved without asking");
    assert_eq!(following.follows.first().map(|follow| pull_requests_of(follow).number), Some(7));
    let merged = |event: &SessionEvent| match &event.body {
        EventBody::UserPrompt { prompt, from: PromptFrom::Follow { .. }, .. } => prompt.text.starts_with("#7 merged"),
        _ => false,
    };
    assert!(told.iter().any(merged), "told it merged");
    assert_eq!(under, "personal-token");
    assert_eq!(launches(&read_all(&client, &chat.session)), [false, true], "started again once, after the move");
}
