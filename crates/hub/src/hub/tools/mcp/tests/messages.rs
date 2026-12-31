use std::sync::Arc;

use protocol::link::Link;
use protocol::model::{ChatId, StoppedBy};
use protocol::prompt::PromptFrom;
use protocol::worker::{AttachmentWrite, ReadToolFiles};
use serde_json::{Value, json};

use super::support::Server;
use super::*;
use crate::hub::stand_in_workers::Asked;

/// Another project's chat, which was stopped, so what's queued there stays queued.
async fn stopped_chat() -> (Server, Arc<Asked>, ChatId, String) {
    let (server, asked) = Server::with_log().await;
    let id = server.foreign_chat().id;
    server.hub.stop_chat(id.clone(), StoppedBy::Person).await.unwrap();
    let link = Link::Chat(id.clone()).to_string();
    (server, asked, id, link)
}

fn queued(server: &Server, id: &ChatId) -> Vec<hub_scheduling::PromptRecord> {
    server.hub.store.queued(id).unwrap()
}

#[tokio::test]
async fn a_steer_sent_twice_at_once_enters_the_chat_once_with_its_file() {
    let (server, asked, id, chat) = stopped_chat().await;
    let args = json!({"chat":chat,"text":"Look at the logs","files":["parser.log"]});
    let send = || server.success("same", "prompt_chat", &args);

    let (first, again) = tokio::join!(send(), send());

    assert_eq!(first["delivery"], "sent");
    assert_eq!(first, again);
    assert_eq!(server.hub.store.chat(&id).unwrap().title.as_deref(), Some("Look at the logs"));

    let log = server.hub.store.read_events(&id, protocol::model::Seq::FIRST, 100, u64::MAX, false).unwrap();
    let logged: Vec<_> = log
        .into_iter()
        .filter_map(|e| {
            let protocol::event::EventBody::UserPrompt { prompt, from, .. } = e.body else { return None };
            Some((e.seq, prompt, from))
        })
        .collect();
    let [(seq, prompt, from)] = logged.as_slice() else { panic!("expected one prompt, got {logged:?}") };
    assert_eq!(*from, PromptFrom::Chat { chat: "s".into() });
    assert_eq!(prompt.text, "Look at the logs");
    let [file] = prompt.files.as_slice() else { panic!("expected one file, got {:?}", prompt.files) };
    assert_eq!(file.name, "parser.log");

    // The hub can let go of a non-image as soon as the worker places it.
    let given = asked.files_given(&id).await;
    assert_eq!(asked.prompts_given(&id), [*seq]);
    assert_eq!(asked.requests::<ReadToolFiles>().len(), 1);
    assert_eq!(asked.requests::<AttachmentWrite>().len(), 1);
    let path = server.hub.attachment_path(id, file.id.clone()).await.unwrap().unwrap();
    assert_eq!(given, [(path, b"oops".to_vec())]);
}

#[tokio::test]
async fn a_queued_message_can_be_edited_then_removed_and_no_retry_brings_it_back() {
    let (server, _, id, chat) = stopped_chat().await;
    let args = json!({"chat":chat,"text":"later","files":["parser.log"],"deliver":"queue","follow":true});
    let first = server.success("q", "prompt_chat", &args).await;
    // No worker has reached the next hub, so asking for the file again would fail.
    let server = server.restarted().await;
    assert_eq!(server.success("q", "prompt_chat", &args).await, first);
    let [message] = queued(&server, &id).try_into().unwrap();
    assert_eq!(first["queued_prompt_id"], message.id.as_str());

    let change = |action: &str| json!({"chat":chat,"queued_prompt_id":first["queued_prompt_id"],"action":action});
    let mut edit = change("edit");
    edit["text"] = json!("revised");
    server.success("edit", "change_chat_queue", &edit).await;
    let read = server.success("read", "get_chat", &json!({"chat":chat})).await;
    assert_eq!(read["queued"][0]["revision"], 1);
    edit["text"] = json!("changed again");
    let stale = server.call("stale", "change_chat_queue", &edit).await;
    assert_eq!(support::problem(&stale)["code"], "refused");
    assert_eq!(queued(&server, &id)[0].prompt.text, "revised");
    edit["revision"] = read["queued"][0]["revision"].clone();
    server.success("fresh", "change_chat_queue", &edit).await;
    assert_eq!(queued(&server, &id)[0].prompt.text, "changed again");

    let remove = change("remove");
    server.success("remove", "change_chat_queue", &remove).await;
    server.success("remove", "change_chat_queue", &remove).await;
    assert_eq!(server.call("late", "change_chat_queue", &edit).await["isError"], true);
    assert_eq!(server.call("q", "prompt_chat", &args).await["isError"], true);
    assert!(queued(&server, &id).is_empty());
    let follows = server.hub.store.open_follows(&"s".into()).unwrap();
    assert_eq!(first["follow_id"], follows[0].id.as_str(), "removing a message ends no follow");
    let file = message.prompt.files[0].id.clone();
    waiting::task::wait("the removed message's file is still there", || {
        server.hub.store.attachment(&id, &file).unwrap().is_none()
    })
    .await;
}

#[tokio::test]
async fn a_queued_message_is_sent_now_once() {
    let (server, _, id, chat) = stopped_chat().await;
    let sent = server.success("q", "prompt_chat", &json!({"chat":chat,"text":"first","deliver":"queue"})).await;
    let now = json!({"chat":chat,"queued_prompt_id":sent["queued_prompt_id"],"action":"send_now"});
    server.success("now", "change_chat_queue", &now).await;
    server.success("now", "change_chat_queue", &now).await;
    assert!(queued(&server, &id).is_empty());
}

#[tokio::test]
async fn an_agent_cannot_reach_a_closed_or_missing_chat() {
    let (server, _, id, closed) = stopped_chat().await;
    server.success("use", "prompt_chat", &json!({"chat":closed,"text":"Go"})).await;
    server.hub.close_chat(id, true).await.unwrap();
    for chat in [closed, Link::Chat("missing".into()).to_string()] {
        let sent = server.call("", "prompt_chat", &json!({"chat":chat,"text":"Do this","files":["unread"]})).await;
        assert_eq!(sent["isError"], true);
        let change = json!({"chat":chat,"queued_prompt_id":"a","action":"remove"});
        assert_eq!(server.call("", "change_chat_queue", &change).await["content"], sent["content"]);
        assert_eq!(server.call("", "follow_chat", &json!({"chat":chat})).await["content"], sent["content"]);
    }
}

#[tokio::test]
async fn the_tools_refuse_the_calling_chat_and_only_an_edit_takes_text() {
    let server = Server::new();
    for (name, args, code) in [
        ("follow_chat", json!({"chat":"roundhouse://chat/s"}), "refused"),
        ("follow_chat", json!({"chat":"roundhouse://chat/s","until":"turn_end"}), "invalid_input"),
        ("prompt_chat", json!({"chat":"roundhouse://chat/s","text":"Go"}), "refused"),
        ("prompt_chat", json!({"chat":"roundhouse://chat/s","text":"Go","follow":"true"}), "invalid_input"),
        ("prompt_chat", json!({"chat":"roundhouse://chat/s","text":"Go","deliver":"now"}), "invalid_input"),
        ("prompt_chat", json!({"chat":"roundhouse://workspace/w","text":"Go"}), "invalid_input"),
        ("change_chat_queue", json!({"prompt":"roundhouse://chat/s/queued/a","action":"remove"}), "invalid_input"),
        ("change_chat_queue", json!({"queued_prompt_id":"a","action":"remove"}), "invalid_input"),
        ("change_chat_queue", json!({"chat":"roundhouse://chat/s","action":"remove"}), "invalid_input"),
        (
            "change_chat_queue",
            json!({"chat":"roundhouse://chat/s","queued_prompt_id":"","action":"remove"}),
            "invalid_input",
        ),
        (
            "change_chat_queue",
            json!({"chat":"roundhouse://chat/s","queued_prompt_id":"a","action":"edit"}),
            "invalid_input",
        ),
        (
            "change_chat_queue",
            json!({"chat":"roundhouse://chat/s","queued_prompt_id":"a","action":"remove","text":"x"}),
            "invalid_input",
        ),
        (
            "change_chat_queue",
            json!({"chat":"roundhouse://chat/s","queued_prompt_id":"a","action":"send_now"}),
            "refused",
        ),
        (
            "change_chat_queue",
            json!({"chat":"roundhouse://chat/s","queued_prompt_id":"a","action":"send_now","text":null}),
            "invalid_input",
        ),
    ] {
        let call = body("tools/call", &json!({"name":name,"arguments":args}));
        let result = &answered(&server, &said(), &call).await.to_json()["result"];
        assert_eq!(result["isError"], true, "{result}");
        assert!(result.get("structuredContent").is_none());
        let problem: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(problem["code"], code);
    }
}
