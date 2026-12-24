//! What the hub does with what it hears is proved on stand-ins for its workers in `hub/accounts/tests/`. These are the
//! whole path from the CLI's own words, a restart of the hub, and what the adapter asks the CLI.

#![cfg(test)]

use std::time::Instant;

use client_core::Connection;
use protocol::capability::settings::Settings;
use protocol::client::account_limits::AccountLimitsClient;
use protocol::event::EventBody;
use protocol::model::limits::{A_WEEK, Amount, AtZero, Covers, Limit, Limits, Standing};
use protocol::model::{
    Account, AccountId, AgentAccount, AgentKind, ModelName, Observation, Rev, Seq, SessionId, SessionStatus,
};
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
        standing: Standing::Primary,
    }
}

/// Said only when asked, since the fake agent's line of what's left names no model.
fn models_week(label: &str) -> Limit {
    Limit {
        id: format!("seven_days/{label}").into(),
        label: Some(label.to_string()),
        group: Some("Weekly by model".to_string()),
        amount: Amount::Share { used_percent: 12 },
        covers: Covers::Other,
        standing: Standing::Other,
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
    let heard = client_core::ListWatch::new(hub.client::<AccountLimitsClient>().heard())
        .wait_through(Rev::default(), Instant::now() + TIMEOUT)
        .unwrap();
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
    let limits = client_core::ListWatch::new(reading.client::<AccountLimitsClient>().heard());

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

/// What the stand-in CLI is told to answer: a conversation, new or resumed, that offers a model of each group.
fn a_conversation_offering_two_models() -> serde_json::Value {
    let wrote = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Done."}});
    let wrote = json!({"method": "session/update", "params": {"sessionId": "session-1", "update": wrote}});
    let efforts =
        json!({"id": "thought_level", "currentValue": "high", "options": [{"value": "high", "name": "High"}]});
    let offered = json!([{"value": "gemini-4-neon", "name": "Neon"}, {"value": "claude-opus-5-5", "name": "Opus"}]);
    let listed = json!([
        {"modelId": "gemini-4-neon-high", "name": "Neon"},
        {"modelId": "claude-opus-5-5-high", "name": "Opus"},
    ]);
    let opened = json!({
        "sessionId": "session-1",
        "models": {"currentModelId": "gemini-4-neon-high", "availableModels": listed},
        "configOptions": [{"id": "model", "currentValue": "gemini-4-neon", "options": offered}, efforts],
    });
    json!([
        {"on": "initialize", "actions": [{"result": {"agentInfo": {"name": "agy", "version": "1.6.1"}}}]},
        {"on": "session/new", "actions": [{"result": opened}]},
        {"on": "session/resume", "actions": [{"result": opened}]},
        {"on": "session/prompt", "actions": [wrote, {"result": {"stopReason": "end_turn"}}]},
    ])
}

/// This CLI says nothing of limits in a conversation, so the adapter runs it again beside the chat's, and the worker
/// once more for whose they are. Each group of models has its own week, and the chat's is the one its model is in.
#[test]
fn a_cli_asked_beside_its_chat_has_its_limits_kept_under_the_sign_in_it_names() {
    let program = env!("CARGO_BIN_FILE_NATIVE_STANDIN_native_standin").to_owned();
    let mut daemon = TestDaemon::prepared_with(vec![(agents::ENV_ANTIGRAVITY_BIN, program)]);
    let given = daemon.path("stand-in");
    std::fs::create_dir_all(&given).unwrap();
    daemon.env.set("NATIVE_STANDIN_DIR", given.to_string_lossy().as_ref());
    let script = a_conversation_offering_two_models();
    let group = |name: &str, models: &str, id: &str, left: f64| {
        let week = json!({"id": id, "window": "weekly", "remaining_fraction": left});
        json!({"name": name, "description": format!("Models within this group: {models}"), "buckets": [week]})
    };
    let groups =
        json!([group("Gemini Models", "Neon", "gemini-weekly", 0.4), group("Others", "Opus", "3p-weekly", 0.1)]);
    let usage = json!({"command": {"data": {"groups": groups}}});
    std::fs::write(given.join("native-script.json"), script.to_string()).unwrap();
    std::fs::write(given.join("native-usage.json"), usage.to_string()).unwrap();
    std::fs::write(given.join("native-login.txt"), "Signed in as dev@example.com (Google OAuth).").unwrap();
    daemon.start_hub();
    let client = daemon.client();
    let repo = test_hub::add_checkout(&client, &daemon.repo());
    let workspace = test_hub::create_workspace(&client, &repo.id).unwrap();
    let session = client.session_create(&workspace.id, AgentKind::Antigravity, Settings::default(), None).unwrap();
    assert_eq!(session.model, ModelName::named("gemini-4-neon"));

    client.session_prompt(&session.id, "go on", None).unwrap();

    let week = |id: &str, group: &str, model: &'static str, used_percent| Limit {
        id: id.into(),
        label: Some(group.to_string()),
        group: Some(group.to_string()),
        amount: Amount::Share { used_percent },
        resets_at_ms: None,
        covers: Covers::Models { models: vec![ModelName::named(model)] },
        at_zero: AtZero::Unknown,
        ..the_week()
    };
    let heard = [
        week("gemini-weekly", "Gemini Models", "gemini-4-neon", 60),
        week("3p-weekly", "Others", "claude-opus-5-5", 90),
    ];
    // What the adapter makes of the email, the same in every build.
    let sign_in = AccountId::from("antigravity-9ddca36f03eb7121");
    wait_until("the sign-in to have its limits", || {
        named_account(&client, &session.id).is_some_and(|account| account.id == sign_in)
            && limits_of(&client, &sign_in) == heard
    });
    let chats: Vec<String> =
        Limits(&heard).watched(Some(&session.model), 0).into_iter().map(|limit| limit.id.to_string()).collect();
    assert_eq!(chats, ["gemini-weekly"], "not the other group's, which has less left");

    // An answer that lists no limit says the account has none now, as every answer says all it has.
    wait_for_turn_end(&client, &session.id, 1);
    std::fs::write(given.join("native-usage.json"), json!({"command": {"data": {"groups": []}}}).to_string()).unwrap();
    client.session_prompt(&session.id, "and again", None).unwrap();
    wait_until("the sign-in's limits to be forgotten", || limits_of(&client, &sign_in).is_empty());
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
