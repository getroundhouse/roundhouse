use protocol::computer::{Answer, ComputerAccessClient};
use protocol::event::EventBody;
use protocol::fixtures::mcp::{body, said};
use protocol::model::{ApprovalId, Seq};
use protocol::worker::{AskReply, ForwardMcp, WorkerAsk};
use serde_json::{Value, json};
use tokio::runtime::Handle;

use super::super::computers::{LIST, RUN, STOP, WATCH};
use super::support::{Working, problem};
use crate::hub::computers::tests::Desk;

/// As the working chat's agent calls it, through the worker it runs on.
async fn call(work: &Working, key: &str, name: &str, args: &Value) -> Value {
    let hub = &work.server.hub;
    let workspace = hub.session_get(work.id.clone()).await.unwrap().workspace_id;
    let link = hub.running_worker(&workspace).unwrap();
    let body = String::from_utf8(body("tools/call", &json!({"name":name,"arguments":args}))).unwrap();
    let ask = WorkerAsk::ForwardMcp(ForwardMcp { question_run: None, key: key.into(), headers: said(), body });
    let AskReply::Mcp(reply) = hub.answer_ask(&workspace, &link, work.id.clone(), ask).await.unwrap() else {
        panic!("expected an MCP reply")
    };
    reply.body.unwrap()["result"].clone()
}

async fn success(work: &Working, key: &str, name: &str, args: &Value) -> Value {
    let result = call(work, key, name, args).await;
    assert_eq!(result["isError"], false, "{result}");
    result["structuredContent"].clone()
}

async fn answer(work: &Working, answer: Answer) {
    let hub = &work.server.hub;
    let asked = || -> Option<ApprovalId> {
        let events = hub.store.read_events(&work.id, Seq::FIRST, 1000, u64::MAX, false).unwrap();
        events.into_iter().rev().find_map(|event| {
            let EventBody::ApprovalRequested { approval_id, .. } = event.body else { return None };
            Some(approval_id)
        })
    };
    let id = waiting::task::wait_ok(|| asked().ok_or("nobody is being asked")).await;
    let phone = ComputerAccessClient::new(hub.seven_for_test("phone", Handle::current()));
    phone.decide(work.id.clone(), id, answer).await.unwrap().unwrap();
}

#[tokio::test]
async fn an_agent_lists_computers_and_runs_a_command_a_person_allows_on_one() {
    let work = Working::new().await;
    let nothing = success(&work, "call-1", LIST, &json!({})).await;
    let _desk = Desk::allowing(&work.server.hub, "studio").await;

    let listed = success(&work, "call-2", LIST, &json!({})).await;
    let command = json!({"computer":"studio","command":"echo out; echo wrong >&2; exit 3","reason":"Check it"});
    let (ran, ()) = tokio::join!(success(&work, "call-3", RUN, &command), answer(&work, Answer::RunOnce));
    let id = ran["command_id"].clone();
    let read_again = success(&work, "call-4", WATCH, &json!({ "command_id":id })).await;

    assert_eq!(nothing, json!({"computers":[]}));
    let studio = json!({"id":"studio","name":"Studio","prompt_sent_from":false});
    assert_eq!(listed, json!({ "computers":[studio] }));
    assert_eq!(ran["computer"], json!({"id":"studio","name":"Studio"}));
    assert_eq!((&ran["state"], &ran["exit_code"]), (&json!("finished"), &json!(3)));
    assert_eq!((&ran["stdout"], &ran["stderr"]), (&json!("out\n"), &json!("wrong\n")));
    assert_eq!(read_again, ran);
}

#[tokio::test]
async fn an_agent_hears_why_a_command_didnt_run() {
    let work = Working::new().await;
    let desk = Desk::allowing(&work.server.hub, "studio").await;
    let command = json!({"computer":"studio","command":"touch ran","reason":"Check it"});

    let (declined, ()) = tokio::join!(call(&work, "call-1", RUN, &command), answer(&work, Answer::Deny));
    let elsewhere = json!({"computer":"laptop","command":"touch ran","reason":"Check it"});
    let elsewhere = call(&work, "call-2", RUN, &elsewhere).await;
    let no_reason = call(&work, "call-3", RUN, &json!({"computer":"studio","command":"touch ran"})).await;
    let long = json!({"computer":"studio","command":"x".repeat(64 * 1024 + 1),"reason":"Check it"});
    let long = call(&work, "call-4", RUN, &long).await;
    let unknown = call(&work, "call-5", STOP, &json!({"command_id":"another"})).await;

    assert_eq!(problem(&declined)["code"], "declined");
    assert_eq!(problem(&elsewhere)["code"], "not_connected");
    assert_eq!([&problem(&no_reason)["code"], &problem(&long)["code"]], ["invalid_input", "invalid_input"]);
    assert_eq!(problem(&unknown)["code"], "unknown_command");
    assert!(!desk.has("ran"));
}
