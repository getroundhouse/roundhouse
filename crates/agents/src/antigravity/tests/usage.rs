#![cfg(test)]
use std::path::Path;
use std::time::{Duration, Instant};

use protocol::capability::Report;
use protocol::capability::conversation::Start;
use protocol::model::Seq;
use protocol::model::limits::Limit;
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::harness::{Harness, msg_chunk, update};
use crate::limits::Unsaid;
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

/// A CLI that says it's `version`, and answers each prompt with `turn`.
fn answers(version: Option<&str>, turn: &[Value]) -> Value {
    let said = version.map_or_else(|| json!({}), |version| json!({"agentInfo": {"name": "agy", "version": version}}));
    json!([{"on": "initialize", "actions": [{"result": said}]}, {"on": "session/prompt", "actions": turn}])
}

fn ends() -> Value {
    json!({"result": {"stopReason": "end_turn"}})
}

async fn limits_said(h: &mut Harness) -> (Vec<Limit>, bool) {
    loop {
        if let AgentOutput::Report(Report::AccountLimits { limits, complete, .. }) = h.next().await {
            return (limits, complete);
        }
    }
}

fn asks(h: &Harness) -> usize {
    std::fs::read_to_string(h.room.path().join("native-usage-asks")).unwrap().lines().count()
}

fn one_week() -> Value {
    let week = json!({"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.4});
    json!({"command": {"name": "usage", "data": {"groups": [{"name": "Gemini Models", "buckets": [week]}]}}})
}

#[tokio::test]
async fn a_chat_and_its_limits_use_the_same_ssh_login_even_if_the_default_login_changes() {
    let seed = |room: &Path| {
        std::fs::write(room.join("native-login.txt"), "Error: not signed in; run 'agy login' to sign in").unwrap();
        std::fs::write(room.join("native-file-login.txt"), "Signed in as ssh@example.com (Google OAuth).").unwrap();
        std::fs::write(room.join("native-usage.json"), one_week().to_string()).unwrap();
    };
    let start = Start::New { conversation: None };
    let mut h = Harness::seeded(&answers(Some("1.6.1"), &[ends()]), super::super::claims::full_access(), start, seed);
    let agent = h.started().await;
    let room = h.room.path();
    let recorded = std::fs::read_to_string(room.join("native-requests.jsonl")).unwrap();
    let launch: Value = serde_json::from_str(recorded.lines().next().unwrap()).unwrap();
    let mac = cfg!(target_os = "macos");
    assert_eq!(launch["file_login"], mac);

    std::fs::write(room.join("native-login.txt"), "Signed in as local@example.com (Google OAuth).").unwrap();
    agent.prompt(Seq::FIRST, &Prompt::new("Go on")).await.unwrap();
    limits_said(&mut h).await;
    agent.stop().await;

    let used = std::fs::read_to_string(h.room.path().join("native-usage-asks")).unwrap();
    assert_eq!(used.trim(), if mac { "file" } else { "default" });
}

#[tokio::test]
async fn the_first_thing_the_agent_writes_asks_its_cli_for_every_limit_the_account_has() {
    let seed = |room: &Path| std::fs::write(room.join("native-usage.json"), one_week().to_string()).unwrap();
    let start = Start::New { conversation: None };
    // The turn doesn't end, so nothing but its writing asks.
    let writes = answers(Some("1.6.1"), &[msg_chunk("Working."), msg_chunk(" Still working.")]);
    let mut h = Harness::seeded(&writes, super::super::claims::full_access(), start, seed);
    let agent = h.started().await;

    agent.prompt(Seq::FIRST, &Prompt::new("Go on")).await.unwrap();
    let (limits, complete) = limits_said(&mut h).await;

    assert!(complete, "the CLI lists them all");
    let [week] = limits.as_slice() else { panic!("{limits:?}") };
    assert_eq!((week.id.as_str(), week.label.as_deref()), ("gemini-weekly", Some("Gemini Models")));
    assert_eq!(week.left_percent(), Some(40));
    assert!(h.room.path().join("pid").exists(), "the record of the conversation's process isn't the ask's to remove");
    agent.stop().await;
    assert_eq!(asks(&h), 1, "the turn's later writing is too soon to ask again");
}

#[tokio::test]
async fn an_answer_with_no_amounts_says_the_account_has_no_limits_left_to_tell_of() {
    let unread = json!({"id": "gemini-weekly", "window": "weekly"});
    let none =
        json!({"command": {"name": "usage", "data": {"groups": [{"name": "Gemini Models", "buckets": [unread]}]}}});
    let seed = |room: &Path| std::fs::write(room.join("native-usage.json"), none.to_string()).unwrap();
    let start = Start::New { conversation: None };
    let mut h = Harness::seeded(&answers(Some("1.6.1"), &[ends()]), super::super::claims::full_access(), start, seed);
    let agent = h.started().await;

    agent.prompt(Seq::FIRST, &Prompt::new("Go on")).await.unwrap();

    assert_eq!(limits_said(&mut h).await, (Vec::new(), true), "so the hub forgets those it heard earlier");
    agent.stop().await;
}

#[tokio::test]
async fn an_ask_is_recorded_beside_its_conversation_while_it_runs() {
    let seed = |room: &Path| {
        std::fs::write(room.join("native-usage.json"), one_week().to_string()).unwrap();
        std::fs::write(room.join("native-usage-held"), "").unwrap();
    };
    let start = Start::New { conversation: None };
    let writes = answers(Some("1.6.1"), &[msg_chunk("Working.")]);
    let mut h = Harness::seeded(&writes, super::super::claims::full_access(), start, seed);
    let agent = h.started().await;
    let (conversation, ask) = (h.room.path().join("pid"), h.room.path().join("pid.usage.pid"));

    agent.prompt(Seq::FIRST, &Prompt::new("Go on")).await.unwrap();
    let recorded = || process::ProcessRecord::read(&ask).is_some();
    waiting::task::until(Duration::from_secs(10), "the ask was never recorded", recorded).await;

    let (asking, conversing) =
        (process::ProcessRecord::read(&ask).unwrap(), process::ProcessRecord::read(&conversation));
    assert!(asking.is_running(), "what stops a killed worker's processes finds it by this");
    assert_ne!(Some(asking.pid), conversing.map(|record| record.pid), "the ask isn't the conversation's process");
    std::fs::remove_file(h.room.path().join("native-usage-held")).unwrap();
    limits_said(&mut h).await;
    assert!(!ask.exists(), "an ask that's over leaves no record");
    assert!(conversation.exists());
    agent.stop().await;
}

#[tokio::test]
async fn a_cli_that_says_it_wont_tell_is_told_from_one_that_failed_this_time() {
    let start = Start::New { conversation: None };
    // With no answer given it, the stand-in exits as the CLI does under a login that has no limits to tell of.
    let mut h = Harness::new(&answers(Some("1.6.1"), &[ends()]), super::super::claims::full_access(), start);
    let agent = h.started().await;

    assert_eq!(super::super::usage::ask(&agent.shared.context).await, Err(Unsaid::Ever), "so it's never asked again");
    agent.stop().await;
}

#[tokio::test]
async fn each_turns_end_asks_however_lately_the_last_did() {
    let seed = |room: &Path| std::fs::write(room.join("native-usage.json"), one_week().to_string()).unwrap();
    let start = Start::New { conversation: None };
    let silent = answers(Some("1.6.1"), &[ends()]);
    let mut h = Harness::seeded(&silent, super::super::claims::full_access(), start, seed);
    let agent = h.started().await;

    agent.prompt(Seq::FIRST, &Prompt::new("Go on")).await.unwrap();
    limits_said(&mut h).await;
    agent.prompt(Seq::FIRST.next(), &Prompt::new("And again")).await.unwrap();
    limits_said(&mut h).await;

    agent.stop().await;
    assert_eq!(asks(&h), 2);
}

#[tokio::test]
async fn a_cli_too_old_to_say_whose_limits_they_are_or_one_that_doesnt_say_its_version_is_never_asked() {
    for version in [Some("1.5.27"), None] {
        let start = Start::New { conversation: None };
        let script = answers(version, &[msg_chunk("Done."), ends()]);
        let mut h = Harness::new(&script, super::super::claims::full_access(), start);
        let agent = h.started().await;

        assert!(!agent.shared.usage.lock().begin(false, Instant::now()), "{version:?}");
        agent.stop().await;
    }
}

#[tokio::test]
async fn what_the_cli_says_of_itself_as_a_conversation_opens_asks_nothing() {
    let opened = json!({"sessionId": "session-1", "configOptions": []});
    let how_full = update(&json!({"sessionUpdate": "usage_update", "used": 0, "size": 1_048_576}));
    let script = json!([
        {"on": "initialize", "actions": [{"result": {"agentInfo": {"name": "agy", "version": "1.6.1"}}}]},
        {"on": "session/new", "actions": [{"result": opened}, how_full]},
    ]);
    let mut h = Harness::new(&script, super::super::claims::full_access(), Start::New { conversation: None });
    let agent = h.started().await;

    while !matches!(h.next().await, AgentOutput::Report(Report::Context { .. })) {}

    assert!(agent.shared.usage.lock().begin(false, Instant::now()), "the first ask is still to come");
    agent.stop().await;
}
