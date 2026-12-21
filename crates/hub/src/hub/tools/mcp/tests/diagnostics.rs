use protocol::event::diagnostic::{Initiator, LoginSource, Report, SuppliedLogin};
use protocol::event::{EventBody, FailureKind, TurnOutcome};
use protocol::fixtures::{self, events};
use protocol::model::{RunId, Seq};
use protocol::worker::reads::TARGET_ANSWER_BYTES;
use protocol::worker::{WorkerRequest, WorkerResponse};
use serde_json::json;

use super::reads::read;
use super::{Server, answered, body, said, support};
use crate::worker_link::WorkerLink;

fn started(expires_at_ms: i64) -> EventBody {
    let mut claims = protocol::capability::Capabilities::default();
    claims.account.credential_requests =
        Some(protocol::capability::account::CredentialRequests { refresh_interval_ms: Some(300_000) });
    claims.account.credential_delivery = Some(protocol::capability::Claimed {});
    let mut event = fixtures::started_claiming(claims);
    let EventBody::AgentStarted { login, .. } = &mut event else { unreachable!() };
    *login = Some(SuppliedLogin { source: LoginSource::HubChatgpt, expires_at_ms: Some(expires_at_ms) });
    event
}

#[tokio::test]
async fn another_chat_can_locate_both_refusals_after_the_worker_and_login_are_gone() {
    let server = Server::new();
    let target = server.foreign_chat();
    let chat = "roundhouse://chat/foreign";
    let mut refused = fixtures::request_failed("private provider message", None);
    let EventBody::RequestFailed { failure, .. } = &mut refused else { unreachable!() };
    failure.kind = FailureKind::Refused;
    failure.http_status = Some(400);
    let append = |n, event| {
        server.hub.store.append(&target.id, Some(RunId::new(n)), &event, Some("private log"), None, None).unwrap()
    };
    append(7, started(1000));
    append(7, fixtures::events::user_prompt("private message"));
    append(7, refused.clone());
    append(7, refused);
    append(7, EventBody::Diagnostic { fact: Box::new(Report::RestartRequested { initiator: Initiator::Person }) });
    append(8, started(8000));
    append(8, fixtures::turn_ended(TurnOutcome::Success));
    let now = read(&server, "get_diagnostics", &json!({"chat":chat})).await;
    assert_eq!(now["worker"]["connection"], "disconnected");
    assert_eq!(now["resources"]["reason"], "not_reported");
    assert!(server.hub.running_worker(&target.workspace_id).is_none());
    assert_eq!(now["failure"]["seq"], 4);
    assert_eq!(now["failure"]["previous_failure_seq"], 3);
    assert_eq!(now["failure"]["next_success_seq"], 7);
    assert_eq!(now["failure"]["derived"]["last_supply_seq"], 1);
    assert!(!now.to_string().contains("private"));
    let history =
        read(&server, "get_transcript", &json!({"view":"diagnostics","chat":chat,"around":4,"limit":3})).await;
    assert_eq!(history["events"][1]["data"]["http_status"], 400);
    assert_eq!(history["events"][1]["derived"], now["failure"]["derived"]);
    assert_eq!(history["events"][2]["kind"], "restart_requested");
    assert_eq!(history["before"], 3);
    assert_eq!(history["after"], 5);
    assert!(!history.to_string().contains("private"));
    check_timeline(&server, chat, &history).await;
    append(8, fixtures::events::user_prompt("later"));
    let earlier =
        read(&server, "get_transcript", &json!({"view":"diagnostics","chat":chat,"before":3,"through_seq":7})).await;
    assert_eq!(earlier["events"].as_array().unwrap().len(), 2);
    assert!(!earlier.to_string().contains("private"));
    let later = read(
        &server,
        "get_transcript",
        &json!({"view":"diagnostics","chat":chat,"after":5,"through_seq":7,"run":"r8"}),
    )
    .await;
    assert_eq!(later["events"].as_array().unwrap().len(), 2);
    assert_eq!(later["events"][1]["seq"], 7);
}

async fn check_timeline(server: &Server, chat: &str, history: &serde_json::Value) {
    let timeline = read(server, "get_transcript", &json!({"view":"timeline","chat":chat,"around":3,"limit":3})).await;
    let rows = &timeline["events"];
    assert_eq!(rows[0]["seq"], 2);
    assert_eq!(rows[0]["text"], "private message");
    assert_eq!(rows[0]["data"]["from"], "person");
    assert_eq!(rows[1]["text"], "private provider message");
    assert_eq!(rows[1]["data"]["http_status"], 400);
    assert_eq!(rows[1]["seq"], 3);
    assert_eq!(rows[2]["seq"], 4);
    assert_eq!(rows[2]["derived"], history["events"][1]["derived"]);
    assert_eq!(timeline["coverage"]["r7"]["delivery"], "complete");
    assert!(!timeline.to_string().contains("private log"));
}

#[tokio::test]
async fn reading_a_connected_worker_uses_only_hub_evidence() {
    let server = Server::new();
    let (sent, mut requests) = tokio::sync::mpsc::unbounded_channel();
    let link = WorkerLink::answering(move |request| {
        sent.send(request).unwrap();
        Some(Ok(WorkerResponse::Ok))
    });
    server.hub.workers.lock().insert("w".into(), link.clone());
    let failure = fixtures::request_failed("private message", None);
    server.hub.store.append(&"s".into(), Some(RunId::new(1)), &failure, None, None, None).unwrap();

    let unknown = json!({"state":"unknown","reason":"not_reported"});
    for input in [json!({}), json!({"detail":"full"})] {
        let chat = read(&server, "get_diagnostics", &input).await;
        assert_eq!(chat["worker"]["connection"], "connected");
        assert_eq!(chat["resources"], unknown);
        assert_eq!(chat["hub"]["process"], unknown);
        assert_eq!(chat["worker"]["process"], unknown);
        assert_eq!(chat["run"]["process"], unknown);
        assert_eq!(chat["failure"]["seq"], 1);
    }
    let workspace = read(&server, "get_diagnostics", &json!({"workspace":"roundhouse://workspace/w"})).await;
    assert_eq!(workspace["worker"]["connection"], "connected");
    assert_eq!(workspace["hub"]["process"], unknown);
    assert_eq!(workspace["worker"]["process"], unknown);
    assert_eq!(workspace["resources"], unknown);
    assert!(workspace.get("run").is_none());

    // Stop comes after any request the hub sent, even one it didn't wait for.
    link.close().await;
    let first = waiting::task::until_ok(std::time::Duration::from_secs(5), || requests.try_recv()).await;
    assert!(matches!(first, WorkerRequest::Stop), "{first:?}");
}

#[tokio::test]
async fn invalid_positions_or_targets_do_not_fall_back_to_another_view() {
    let server = Server::new();
    for (name, args) in [
        ("get_transcript", json!({"view":"diagnostics","turns":1})),
        ("get_transcript", json!({"view":"timeline","turns":1})),
        ("get_transcript", json!({"view":"timeline","before":1,"after":1})),
        ("get_transcript", json!({"view":"diagnostics","limit":0})),
        ("get_transcript", json!({"view":"diagnostics","through_seq":1})),
        ("get_transcript", json!({"view":"diagnostics","kinds":["anything"]})),
        ("get_transcript", json!({"view":"conversation","limit":3})),
        ("get_diagnostics", json!({"chat":"roundhouse://chat/s","workspace":"roundhouse://workspace/w"})),
        ("get_diagnostics", json!({"sections":[]})),
        ("get_diagnostics", json!({"workspace":"roundhouse://workspace/w","sections":["login"]})),
    ] {
        let call = body("tools/call", &json!({"name":name,"arguments":args}));
        let result = &answered(&server, &said(), &call).await.to_json()["result"];
        let error = support::problem(result);
        assert_eq!(error["code"], "invalid_input", "{args}");
        if args.get("turns").is_some() {
            assert_eq!(error["field"], "turns");
            assert!(error["message"].as_str().unwrap().contains("limit"));
        }
    }
}

#[tokio::test]
async fn a_timeline_shows_each_visible_message_once_and_only_markers_for_hidden_content() {
    let server = Server::new();
    let append = |event| {
        server.hub.store.append(&"s".into(), Some(RunId::new(2)), &event, Some("hidden raw"), None, None).unwrap()
    };
    for event in [
        events::user_prompt("Try again"),
        EventBody::Diagnostic { fact: Box::new(Report::PromptDispatched { prompt_seq: Seq::FIRST }) },
        events::taken(Seq::FIRST),
        events::thought("a", "hidden reasoning"),
        events::command("a", "call", "hidden command", None),
        events::printed("call", "hidden output"),
        events::within("child", events::text("child", "hidden reply")),
        fixtures::request_failed("hidden failure", Some("child")),
        events::text("b", "All done"),
        events::replied("All done", 1, 0.0),
        events::user_prompt("hidden prompt"),
        EventBody::PromptDropped { prompt: Seq::new(11) },
    ] {
        append(event);
    }
    let page = read(&server, "get_transcript", &json!({"view":"timeline","through_seq":11})).await;
    let rows = page["events"].as_array().unwrap();
    assert_eq!(rows.len(), 11);
    assert_eq!(rows[0]["text"], "Try again");
    assert_eq!(rows[1]["kind"], "prompt_dispatched");
    assert_eq!(rows[2]["kind"], "prompt_taken");
    assert_eq!(rows[8]["text"], "All done");
    assert_eq!(rows[9]["kind"], "turn_ended");
    assert_eq!(rows[10]["kind"], "user_prompt");
    assert_eq!(rows.iter().filter(|r| r.get("text").is_some()).count(), 2);
    assert!(!page.to_string().contains("hidden"));
    append(events::replied("Next reply", 1, 0.0));
    let filtered = read(
        &server,
        "get_transcript",
        &json!({
            "view":"timeline", "after":9, "categories":["model"], "run":"r2", "kinds":["turn_ended"]
        }),
    )
    .await;
    assert_eq!(filtered["events"].as_array().unwrap().len(), 2);
    assert!(filtered["events"][0].get("text").is_none());
    assert_eq!(filtered["events"][1]["text"], "Next reply");
}

#[tokio::test]
async fn a_large_timeline_entry_keeps_its_anchor_and_pages_in_both_directions() {
    let server = Server::new();
    let long = format!("start{}end", "🪐\"\n".repeat(TARGET_ANSWER_BYTES));
    let mut message = events::text("b", &long);
    let EventBody::Assistant { blocks, .. } = &mut message else { unreachable!() };
    blocks.extend((0..32).map(|_| {
        fixtures::typed_call("tool", protocol::capability::calls::Call::Command(fixtures::typed_command("hidden")))
    }));
    let append = |event| server.hub.store.append(&"s".into(), Some(RunId::new(2)), &event, None, None, None).unwrap();
    append(events::user_prompt(&long));
    append(message);
    append(events::replied("A different reply", 1, 0.0));
    let page = read(&server, "get_transcript", &json!({"view":"timeline","around":2})).await;
    assert_eq!(page["before"], 2);
    assert_eq!(page["after"], 2);
    let row = &page["events"][0];
    assert_eq!(row["seq"], 2);
    assert_eq!(row["block_count"], 32);
    assert!(row["text"].as_str().unwrap().ends_with("end"));
    let more =
        read(&server, "get_transcript", &json!({"view":"timeline","block_cursor":row["block_cursor"],"through_seq":3}))
            .await;
    assert_eq!(more["seq"], 2);
    assert_eq!(more["blocks"].as_array().unwrap().len() + row["data"]["blocks"].as_array().unwrap().len(), 32);
    assert!(more.get("text").is_none());
    append(events::user_prompt("later"));
    let earlier =
        read(&server, "get_transcript", &json!({"view":"timeline","before":page["before"],"through_seq":3})).await;
    assert!(earlier["events"][0]["text"].as_str().unwrap().starts_with("start"));
    for result in [earlier, page.clone()] {
        assert!(result.to_string().len() <= TARGET_ANSWER_BYTES);
        let row = &result["events"][0];
        let omitted = usize::try_from(row["omitted_chars"].as_u64().unwrap()).unwrap();
        assert_eq!(row["text"].as_str().unwrap().chars().count() + omitted, long.chars().count());
        assert!(!result.to_string().contains("hidden"));
    }
    let later =
        read(&server, "get_transcript", &json!({"view":"timeline","after":page["after"],"through_seq":3})).await;
    assert_eq!(later["events"].as_array().unwrap().len(), 1);
    assert_eq!(later["events"][0]["text"], "A different reply");
}

#[tokio::test]
async fn login_counts_come_from_the_recorded_run_even_without_worker_measurements() {
    use protocol::model::RunCapabilities;

    use crate::store::SessionChange;

    let server = Server::new();
    let store = &server.hub.store;
    let session = "s".into();
    let start = |run, body: EventBody| {
        let EventBody::AgentStarted { capabilities: Some(claims), .. } = &body else { unreachable!() };
        let claims = Some(RunCapabilities { run, claims: claims.clone() });
        let change = SessionChange { claims, ..SessionChange::default() };
        store.append(&session, Some(run), &body, None, None, Some(change)).unwrap();
    };
    let run = RunId::new(1);
    start(run, started(1000));
    let input = json!({"sections":["login","resources"]});
    let complete = read(&server, "get_diagnostics", &input).await;
    assert!(["hub", "worker", "run"].iter().all(|section| complete.get(*section).is_none()));
    assert_eq!(complete["resources"]["reason"], "not_reported");
    assert_eq!(complete["login"]["helper"]["calls"], 0);
    assert_eq!(complete["login"]["refresh_interval_ms"], 300_000);

    let gap = EventBody::Diagnostic { fact: Box::new(Report::HelperGap {}) };
    store.append(&session, Some(run), &gap, None, None, None).unwrap();
    let partial = read(&server, "get_diagnostics", &input).await;
    assert_eq!(partial["login"]["coverage"]["helper"], "partial");
    assert!(partial["login"]["helper"].get("calls").is_none());
    assert_eq!(partial["login"]["replacement_requests"], 0);

    let mut other = started(5000);
    let EventBody::AgentStarted { capabilities, .. } = &mut other else { unreachable!() };
    *capabilities = Some(Box::default());
    start(RunId::new(2), other);
    let unsupported = read(&server, "get_diagnostics", &input).await;
    assert_eq!(unsupported["login"]["coverage"]["helper"], "unsupported");
    assert!(unsupported["login"]["helper"].get("calls").is_none());
    assert!(unsupported["login"].get("refresh_interval_ms").is_none());
    let timeline = read(&server, "get_transcript", &json!({"view":"timeline"})).await;
    assert_eq!(timeline["coverage"]["r1"], partial["login"]["coverage"]);
    assert_eq!(timeline["coverage"]["r2"], unsupported["login"]["coverage"]);
}
