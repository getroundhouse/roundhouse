use protocol::client::prompts::{PromptRefusal, PromptsClient, Saved, Timing};
use protocol::computer::{Answer, ComputerAccessClient};
use protocol::event::EventBody;
use protocol::model::{ApprovalId, Seq};
use protocol::prompt::Prompt;
use serde_json::{Value, json};
use tokio::runtime::Handle;

use super::super::computers::{LIST, RUN, STOP, WATCH};
use super::support::{Server, Working, problem};
use crate::hub::computers::tests::Desk;

async fn success(work: &Working, key: &str, name: &str, args: &Value) -> Value {
    let result = work.calls_itself(key, name, args).await;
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
async fn here_means_the_device_that_wrote_the_named_prompt_even_when_another_sends_it() {
    let server = Server::new();
    let hub = &server.hub;
    let chat = "s".into();
    let client = |key| PromptsClient::new(hub.seven_for_test(key, Handle::current()));
    let (studio, laptop) = (client("studio"), client("laptop"));
    let prompt = || Prompt::new("look here").with_selection(hub.store.chat_selection(&chat).unwrap());
    let first = studio.submit(chat.clone(), "a".into(), prompt(), Timing::Now).await.unwrap().unwrap();
    let Saved::Sent { logged: first } = first else { panic!("expected a sent prompt") };
    let queued = studio.submit(chat.clone(), "b".into(), prompt(), Timing::Later).await.unwrap().unwrap();
    assert_eq!(queued, Saved::Queued);
    laptop.edit_queued(chat.clone(), "b".into(), 0, "build here".into()).await.unwrap().unwrap();
    let stale = studio.edit_queued(chat.clone(), "b".into(), 0, "run here".into()).await.unwrap();
    assert_eq!(stale, Err(PromptRefusal::EditConflict));
    studio.edit_queued(chat.clone(), "b".into(), 0, "build here".into()).await.unwrap().unwrap();
    studio.send_now(chat.clone(), "b".into()).await.unwrap().unwrap();
    let second = hub.store.submitted(&chat, &"b".into()).unwrap().unwrap().at.unwrap();

    let _studio = Desk::allowing(hub, "studio").await;
    let here = async |args| {
        let listed = server.success("listing", LIST, &args).await;
        let computers = listed["computers"].as_array().unwrap();
        computers.iter().filter(|c| c["prompt_sent_from"] == true).map(|c| c["id"].clone()).collect::<Vec<_>>()
    };
    assert!(here(json!({"prompt":second})).await.is_empty(), "no substitute for a missing computer");
    let _laptop = Desk::allowing(hub, "laptop").await;
    assert_eq!(here(json!({"prompt":first})).await, ["studio"]);
    assert_eq!(here(json!({"prompt":second})).await, ["laptop"]);
    assert!(here(json!({})).await.is_empty());
    assert!(here(json!({"prompt":9999})).await.is_empty());
    for invalid in [json!(0), json!("1"), json!(-1), json!(1.5)] {
        let error = server.call("invalid", LIST, &json!({"prompt":invalid})).await;
        assert_eq!(problem(&error)["code"], "invalid_input");
    }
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

    let (declined, ()) = tokio::join!(work.calls_itself("call-1", RUN, &command), answer(&work, Answer::Deny));
    let elsewhere = json!({"computer":"laptop","command":"touch ran","reason":"Check it"});
    let elsewhere = work.calls_itself("call-2", RUN, &elsewhere).await;
    let no_reason = work.calls_itself("call-3", RUN, &json!({"computer":"studio","command":"touch ran"})).await;
    let long = json!({"computer":"studio","command":"x".repeat(64 * 1024 + 1),"reason":"Check it"});
    let long = work.calls_itself("call-4", RUN, &long).await;
    let unknown = work.calls_itself("call-5", STOP, &json!({"command_id":"another"})).await;

    assert_eq!(problem(&declined)["code"], "declined");
    assert_eq!(problem(&elsewhere)["code"], "not_connected");
    assert_eq!([&problem(&no_reason)["code"], &problem(&long)["code"]], ["invalid_input", "invalid_input"]);
    assert_eq!(problem(&unknown)["code"], "unknown_command");
    assert!(!desk.has("ran"));
}
