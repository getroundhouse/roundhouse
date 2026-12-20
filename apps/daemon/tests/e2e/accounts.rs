//! What the hub does with what it hears is proved on stand-ins for its workers in `hub/accounts/tests/`. These are the
//! whole path from the CLI's own words, a restart of the hub, and what the adapter asks the CLI.

#![cfg(test)]

use std::time::Instant;

use client_core::Connection;
use protocol::event::EventBody;
use protocol::model::limits::{A_WEEK, Amount, AtZero, Covers, Limit};
use protocol::model::{Account, AccountId, AgentAccount, Observation, Rev, Seq, SessionId, SessionStatus};
use serde_json::json;

use crate::support::{self, TIMEOUT, TestDaemon, wait_for_status, wait_for_turn_end, wait_until};

/// As the adapter names it and the hub keeps it.
pub(crate) fn the_week() -> Limit {
    Limit {
        id: "seven_days".into(),
        label: None,
        group: None,
        amount: Amount::Share { used_percent: 4 },
        window_minutes: Some(A_WEEK),
        resets_at_ms: Some(4_102_444_800_000),
        covers: Covers::Account,
        at_zero: AtZero::Stops,
        heard_at_ms: None,
    }
}

/// Said only when asked, since the fake agent's line of what's left names no model.
fn models_week(label: &str) -> Limit {
    Limit {
        id: format!("seven_days/{label}").into(),
        label: Some(label.to_string()),
        amount: Amount::Share { used_percent: 12 },
        covers: Covers::Other,
        ..the_week()
    }
}

pub(crate) fn ada() -> AgentAccount {
    AgentAccount {
        // What the adapter makes of the fake's organization and email, the same in every build.
        id: Some("claude-f5d9122be47487b6".into()),
        logged_in: true,
        model_provider: Some("Anthropic API".to_string()),
        plan: Some("Max".to_string()),
        login: Some("Claude account".to_string()),
        email: Some("ada@example.com".to_string()),
    }
}

pub(crate) fn log_in_as(daemon: &TestDaemon, status: &serde_json::Value) {
    std::fs::create_dir_all(daemon.agent_state()).unwrap();
    std::fs::write(daemon.agent_state().join("auth-status"), status.to_string()).unwrap();
}

/// How the real CLI says nobody is logged in hasn't been seen, as `docs/reference/claude-cli.md` says, so this is the
/// adapter's reading of it.
pub(crate) fn log_out(daemon: &TestDaemon) {
    log_in_as(daemon, &json!({"loggedIn": false, "authMethod": "none", "apiProvider": "firstParty"}));
}

fn account(client: &Connection, id: &AccountId) -> Option<Account> {
    client.records().unwrap().accounts.into_iter().find(|account| &account.id == id)
}

pub(crate) fn named_account(client: &Connection, session: &SessionId) -> Option<Account> {
    account(client, &test_hub::listed_session(client, session).account?)
}

pub(crate) fn wait_for_adas_week(client: &Connection, session: &SessionId) {
    wait_for_adas_limits(client, session, &[the_week()]);
}

/// The usage limits the hub holds for account `id`, without when each was heard, or none while it hasn't heard of any.
pub(crate) fn limits_of(client: &Connection, id: &AccountId) -> Vec<Limit> {
    let hub = client_core::Hub::caught_up_on(client);
    let heard = hub.watch_limits().wait_through(Rev::default(), Instant::now() + TIMEOUT).unwrap();
    heard.of(id).0.iter().map(|limit| Limit { heard_at_ms: None, ..limit.clone() }).collect()
}

fn wait_for_adas_limits(client: &Connection, session: &SessionId, limits: &[Limit]) {
    wait_until("the account to have its limits", || {
        named_account(client, session)
            .is_some_and(|account| Some(&account.id) == ada().id.as_ref() && limits_of(client, &account.id) == limits)
    });
}

#[test]
fn a_chat_names_the_account_its_agent_launched_under_and_a_client_reading_limits_is_told_what_its_agents_hear() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    assert_eq!(session.account, None, "no agent has launched yet");
    let reading = client_core::Hub::caught_up_on(&client);
    let limits = reading.watch_limits();

    client.session_prompt(&session.id, "say:hello", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    wait_for_adas_week(&client, &session.id);

    let account = named_account(&client, &session.id).unwrap();
    assert_eq!(Some(account.id.clone()), ada().id);
    let identity = support::at_the_hub(&client, |observation| match observation {
        Observation::AccountIdentity { account: of, identity, .. } if *of == account.id => {
            support::known(identity).cloned()
        }
        _ => None,
    });
    let identity = identity.expect("who it is");
    assert_eq!((identity.email, identity.plan), (ada().email, ada().plan), "who it is, as the worker read it");
    // A client already reading is told, so it shows the limits as soon as they're heard.
    wait_until("the reader to be told the limits", || !limits.heard().of(&account.id).0.is_empty());
}

#[test]
fn a_models_week_an_answer_no_longer_lists_is_forgotten_as_the_one_it_lists_is_kept() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    // As the real CLI after its first turn, which says what's left only once a process, so each launch is asked.
    std::fs::create_dir_all(daemon.agent_state()).unwrap();
    std::fs::write(daemon.agent_state().join("limits-unsaid"), "").unwrap();
    client.session_prompt(&session.id, "say:hello", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);
    wait_for_adas_limits(&client, &session.id, &[the_week(), models_week("Fable")]);
    client.session_prompt(&session.id, "crash:3", None).unwrap();
    wait_for_status(&client, &session.id, SessionStatus::Interrupted);

    // The provider labels the model anew, as for a newer version of it.
    std::fs::write(daemon.agent_state().join("model-label"), "Fable 5.1").unwrap();
    client.session_prompt(&session.id, "say:again", None).unwrap();
    wait_for_turn_end(&client, &session.id, 2);

    wait_for_adas_limits(&client, &session.id, &[the_week(), models_week("Fable 5.1")]);
}

#[test]
fn an_agent_that_doesnt_say_its_limits_by_itself_is_asked_and_the_answer_stays_out_of_the_log() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (_, session) = daemon.workspace(&client);
    std::fs::create_dir_all(daemon.agent_state()).unwrap();
    std::fs::write(daemon.agent_state().join("limits-unsaid"), "").unwrap();

    client.session_prompt(&session.id, "say:hello", None).unwrap();
    wait_for_turn_end(&client, &session.id, 1);

    // The answer has Fable's own week too, by the model's label, which the line of what's left doesn't say.
    wait_for_adas_limits(&client, &session.id, &[the_week(), models_week("Fable")]);
    // It answers the adapter's own question, so none of it is in the log.
    let (events, _) = client.session_read(&session.id, Seq::new(1), 500, true).unwrap();
    assert!(events.iter().all(|e| !matches!(e.body, EventBody::AgentLimits { .. })), "{events:?}");
    assert!(events.iter().all(|e| !e.raw.as_deref().unwrap_or_default().contains("get_usage")));
}
