//! Which account a chat is on, and what a move does, are proved in the hub's own tests in `hub/logins/tests/`. These
//! are what spans processes, on a machine with no login.

#![cfg(test)]

use client_core::Connection;
use hub::GithubPullRequestState::{Merged, Open};
use protocol::client::chat_controls::{ChatControlsClient, ChatStatus};
use protocol::event::{ChatEvent, EventBody};
use protocol::model::{Account, AgentKind, ChatId, FollowOf, LoginToken};
use protocol::prompt::PromptFrom;

use crate::accounts::log_out;
use crate::support::github::{StandInGithub, wait_for_link};
use crate::support::{TestDaemon, assistant_text};

const TOKEN: &str = "env:CLAUDE_CODE_OAUTH_TOKEN";
const FOLLOW: &str = r#"mcp:follow_pull_requests {"pull_requests":[7],"until":"merged"}"#;
const READ: &str = r#"mcp:get_pull_requests {"pull_requests":[7]}"#;

/// Two accounts the hub holds, Work, the default as the first added, and Personal, and a chat that has had a turn
/// under Work.
struct TwoAccounts {
    daemon: TestDaemon,
    personal: Account,
    chat: ChatId,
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
        let (_, chat) = daemon.workspace(&client);
        assert_eq!(token_in_turn(&daemon, &client, &chat.id, 1, "say:hello"), "work-token");
        TwoAccounts { daemon, personal, chat: chat.id }
    }

    fn move_to_personal(&self, client: &Connection) {
        client
            .send(|api: ChatControlsClient| api.assign_account(self.chat.clone(), self.personal.id.clone(), None))
            .wait()
            .unwrap()
            .expect("the move should succeed without confirmation");
    }

    fn client(&self) -> Connection {
        self.daemon.client()
    }

    /// Makes another chat in the same workspace, which is on no account until its agent first starts.
    fn another_chat(&self, client: &Connection) -> ChatId {
        let workspace = test_hub::listed_chat(client, &self.chat).workspace_id;
        test_hub::create_chat(client, &workspace, AgentKind::Claude)
    }
}

fn connect(client: &Connection, name: &str) -> Account {
    let token = LoginToken::new(format!("{}-token", name.to_lowercase()));
    client.account_connect(AgentKind::Claude, name, token, None).unwrap()
}

fn token_in_turn(daemon: &TestDaemon, client: &Connection, chat: &ChatId, turn: usize, then: &str) -> String {
    client.chat_prompt(chat, &format!("{then};{TOKEN}"), None).unwrap();
    let text = assistant_text(&daemon.wait_for_turn_end(client, chat, turn));
    text.rsplit("CLAUDE_CODE_OAUTH_TOKEN=").next().unwrap().to_string()
}

fn launches(events: &[ChatEvent]) -> Vec<bool> {
    let resumed = |e: &ChatEvent| match e.body {
        EventBody::AgentStarted { resumed, .. } => Some(resumed),
        _ => None,
    };
    events.iter().filter_map(resumed).collect()
}

/// Which account a chat is on is the hub's record, so the next hub launches it under the same one.
#[test]
fn a_chat_stays_on_the_account_it_was_moved_to_once_the_hub_restarts() {
    let mut chat = TwoAccounts::start();
    chat.move_to_personal(&chat.client());

    chat.daemon.stop_hub();
    chat.daemon.start_hub();
    let under = token_in_turn(&chat.daemon, &chat.client(), &chat.chat, 2, "say:after the restart");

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
    crate::support::prompt_and_wait(&client, &chat.chat, FOLLOW);

    chat.move_to_personal(&client);
    // The move can finish on the old agent's exit. Until the worker reports idle, the chat shows Working with no turn.
    let following = waiting::thread::wait_ok(|| {
        let state = test_hub::listed_chat(&client, &chat.chat);
        assert_eq!(state.agent.account.id.as_ref(), Some(&chat.personal.id));
        assert_eq!(state.activity.turn, None);
        assert!(!state.delivery.has_pending);
        if state.activity.status == ChatStatus::Working {
            return Err("the worker hasn't reported idle after the move");
        }
        Ok(state)
    });
    let work = test_hub::background(&client, &chat.chat);
    github.say(7, Merged);
    // Another chat's read finds the pull request merged, which ends the follow.
    client.chat_prompt(&chat.another_chat(&client), READ, None).unwrap();
    let told = chat.daemon.wait_for_turn_end(&client, &chat.chat, 3);
    let under = token_in_turn(&chat.daemon, &client, &chat.chat, 4, "say:still here");

    assert_eq!(following.activity.status, ChatStatus::Idle, "the follow leaves the chat idle");
    let FollowOf::PullRequests(request) = &work.follows[0].of else { panic!("a pull request follow") };
    assert_eq!(request.number, 7);
    let merged = |event: &ChatEvent| match &event.body {
        EventBody::UserPrompt { prompt, from: PromptFrom::Follow { .. }, .. } => prompt.text.starts_with("#7 merged"),
        _ => false,
    };
    assert!(told.iter().any(merged), "told it merged");
    assert_eq!(under, "personal-token");
    assert_eq!(launches(&chat.daemon.events(&chat.chat)), [false, true], "started again once, after the move");
}
