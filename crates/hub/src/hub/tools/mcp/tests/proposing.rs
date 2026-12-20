use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{OptionPlace, ToolUseId};
use protocol::worker::{ReadToolFiles, ToolFileKind, ToolFiles, WorkerRequest, WorkerResponse};
use serde_json::{Value, json};

use super::*;
use crate::hub::tests::hub_in_again;
use crate::worker_link::WorkerLink;

fn arguments() -> Value {
    json!({"title":"Search","context":"","questions":[{"header":"Index","question":"Where?",
        "options":[{"label":"Hub","description":"","body":""},{"label":"Client","description":"","body":""}]}]})
}

#[tokio::test]
async fn the_cli_call_names_the_proposal_and_its_revision_and_withdrawal() {
    let server = Server::new();
    let call = |name, input| offering_tasks("tools/call", &json!({"name":name,"arguments":input}));
    let head = |name| headers("tools/call", Some(name));
    let new = call(proposals::PROPOSE, arguments());
    let made = server.forward("first", head(proposals::PROPOSE), &new).await;
    let again = server.forward("again", head(proposals::PROPOSE), &new).await;
    assert_eq!(made, again);
    let body = &made["result"]["structuredContent"];
    assert_eq!(body["revision"], 1, "{made}");
    assert!(body["message"].as_str().unwrap().contains("prompt"));

    let link = &body["proposal"];
    let mut revised = arguments();
    revised["changed"] = "Dropped B.".into();
    revised["proposal"] = link.clone();
    revised["questions"][0]["options"][1]["letter"] = "c".into();
    revised["questions"][0]["recommended"] = "C".into();
    let change = call(proposals::REVISE, revised);
    let updated = server.forward("revision", head(proposals::REVISE), &change).await;
    assert_eq!(updated["result"]["structuredContent"]["revision"], 2, "{updated}");
    let withdraw = call(proposals::WITHDRAW, json!({"proposal":link,"why":"  Decided. "}));
    let withdrawn = server.forward("withdraw", head(proposals::WITHDRAW), &withdraw).await;
    assert_eq!(withdrawn["result"]["structuredContent"]["withdrawn"], true);
    let records = server.hub.session_records("s".into()).await.unwrap();
    let [kept] = records.proposals.as_slice() else { panic!("one proposal") };
    assert_eq!(kept.current.call.as_ref().map(ToolUseId::as_str), Some("toolu_1"));
    assert_eq!(kept.current.changed, "Dropped B.");
    let question = &kept.current.proposed.questions[0];
    assert_eq!(question.letter(OptionPlace(1)).unwrap().to_string(), "C");
    assert_eq!(question.recommended.as_ref().unwrap().option, OptionPlace(1));
    assert_eq!(kept.withdrawn.as_ref().unwrap().why, "Decided.");
}

#[tokio::test]
async fn a_replacement_hub_recognizes_an_unnamed_call_before_reading_its_images_again() {
    let mut server = Server::new();
    let batches = Arc::new(AtomicUsize::new(0));
    let sent = batches.clone();
    server.link = WorkerLink::answering(move |request| {
        let WorkerRequest::ReadToolFiles(ReadToolFiles { session_id, key, paths, kind: ToolFileKind::AvailableMedia }) =
            request
        else {
            panic!("expected a request for the images")
        };
        assert_eq!(session_id.as_str(), "s");
        assert_eq!(key.as_str(), "key");
        assert_eq!(paths, ["docs/flow diagram.svg", "new/chart.svg"]);
        sent.fetch_add(1, Ordering::Relaxed);
        Some(Ok(WorkerResponse::ToolFiles(ToolFiles::default())))
    });
    let mut input = arguments();
    input["context"] = "![Flow](docs/flow%20diagram.svg) ![a](https://example.org/logo.svg) `![code](no.png)`".into();
    input["questions"][0]["options"][0]["body"] =
        "![Flow](<docs/flow diagram.svg>) ![b][new]\n\n[new]: new/chart.svg".into();
    let call = |input| body("tools/call", &json!({"name":"propose","arguments":input}));
    let made = server.forward("key", said(), &call(input.clone())).await;
    assert_eq!(made["result"]["isError"], false, "{made}");
    assert_eq!(batches.load(Ordering::Relaxed), 1);
    drop(server.hub);
    server.hub = hub_in_again(server.dir.path());
    server.link = WorkerLink::unconnected();

    let replay = server.forward("key", said(), &call(input.clone())).await;
    assert_eq!(made, replay);
    input["title"] = "Different".into();
    let conflict = server.forward("key", said(), &call(input)).await;
    assert_eq!(conflict["result"]["isError"], true);
    assert!(conflict["result"]["content"][0]["text"].as_str().unwrap().contains("different arguments"));
    assert_eq!(server.hub.session_records("s".into()).await.unwrap().proposals.len(), 1);
}

#[tokio::test]
async fn a_file_the_worker_refuses_prevents_the_start() {
    let mut server = Server::new();
    server.link = WorkerLink::answering(|request| {
        let WorkerRequest::ReadToolFiles(ReadToolFiles { session_id, key, paths, kind: ToolFileKind::Required }) =
            request
        else {
            panic!("expected a request for files")
        };
        assert_eq!(session_id.as_str(), "s");
        assert_eq!(key.as_str(), "start");
        assert_eq!(paths, ["parser.log", "missing.log"]);
        Some(Err(ApiError::new(ErrorCode::InvalidRequest, "missing.log isn't there")))
    });
    let call = body(
        "tools/call",
        &json!({"name":"start_workspace","arguments":{"prompt":"Fix it","files":["parser.log","missing.log"]}}),
    );

    let before = server.hub.store.list_workspaces(true).unwrap();
    let answer = server.forward("start", said(), &call).await;
    assert_eq!(answer["result"]["isError"], true);
    let error: Value = serde_json::from_str(answer["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(error["code"], "invalid_input");
    assert_eq!(error["message"], "Roundhouse didn't start a workspace: missing.log isn't there.");
    assert_eq!(server.hub.store.list_workspaces(true).unwrap(), before);
    assert!(server.hub.store.follow_of_key(&"s".into(), &"start".into()).unwrap().is_none());
}
